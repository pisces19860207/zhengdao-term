// 证道终端第一方原型 · zd_sv M5 dispatch（SIGSYS 陷阱的系统调用分发表）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:7245-7517（close_range_skip_internal / getdents64_filter /
// 热路径）与 7519-9795（handle_syscall 全部 trap 分支）。逐分支等价迁移：
// 翻译/拒绝/错误码/fail-closed 语义不变；已迁模块（resolve/exec/vseat/policy/
// identity/unixsock/fastpath）直接调用 Rust 实现。

use crate::abi;
use crate::exec;
use crate::fastpath;
use crate::identity;
use crate::m5abi as m;
use crate::resolve;
use crate::state;
use crate::sys;
use crate::unixsock;
use crate::userptr;
use crate::util;
use crate::vseat;
use core::sync::atomic::Ordering;

const ZD_MAX_PATH: usize = 2048;

/// C `syscall_err`（zd_sv.c:3076）：r<0 时返回 errno int，否则 0。
fn syscall_err(r: i64) -> i32 {
    if r < 0 {
        r as i32
    } else {
        0
    }
}

fn sigsys_bit() -> u64 {
    1u64 << ((m::SIGSYS - 1) as u32)
}

/// C `close_range_skip_internal`（zd_sv.c:7245）：真实执行版（gate6）。
pub fn close_range_skip_internal(first: u32, last: u32, flags: u32) -> i64 {
    let mut internal = [0u32; crate::abi::ZD_MAX_BINDS + 3];
    let mut n = 0usize;
    if first > last {
        return sys::gate6(m::NR_CLOSE_RANGE, first as i64, last as i64, flags as i64, 0, 0, 0);
    }
    if flags & !(m::CLOSE_RANGE_CLOEXEC | m::CLOSE_RANGE_UNSHARE) as u32 != 0 {
        return -(abi::EINVAL as i64);
    }
    let rootfd = sys::rootfd();
    if rootfd >= 0
        && (rootfd as u32) >= first
        && (rootfd as u32) <= last
    {
        internal[n] = rootfd as u32;
        n += 1;
    }
    if sys::vseat_configured() {
        let seat_fd = sys::vseat_seat_fd();
        if seat_fd >= 0 && (seat_fd as u32) >= first && (seat_fd as u32) <= last {
            internal[n] = seat_fd as u32;
            n += 1;
        }
    }
    let nb = sys::bind_count();
    for i in 0..nb {
        let fd = sys::bind_fd(i);
        if fd >= 0 && (fd as u32) >= first && (fd as u32) <= last {
            internal[n] = fd as u32;
            n += 1;
        }
    }
    if n == 0 {
        return sys::gate6(m::NR_CLOSE_RANGE, first as i64, last as i64, flags as i64, 0, 0, 0);
    }
    let mut flags = flags;
    if flags & m::CLOSE_RANGE_UNSHARE as u32 != 0 {
        // Trigger the kernel's files_struct unshare up front via CLOEXEC on an
        // internal fd that is already CLOEXEC.
        sys::ensure_rootfd();
        let rootfd = sys::rootfd();
        if rootfd < 0 {
            return -(abi::EBADF as i64);
        }
        let ur = sys::gate6(
            m::NR_CLOSE_RANGE,
            rootfd as i64,
            rootfd as i64,
            (m::CLOSE_RANGE_UNSHARE | m::CLOSE_RANGE_CLOEXEC) as i64,
            0,
            0,
            0,
        );
        if ur < 0 {
            return ur;
        }
        flags &= !(m::CLOSE_RANGE_UNSHARE as u32);
    }
    internal[..n].sort_unstable();
    let mut cur = first;
    let mut rr: i64 = 0;
    for i in 0..n {
        let fd = internal[i];
        if fd < cur {
            continue;
        }
        if fd > last {
            break;
        }
        if cur < fd {
            rr = sys::gate6(m::NR_CLOSE_RANGE, cur as i64, (fd - 1) as i64, flags as i64, 0, 0, 0);
            if rr < 0 {
                return rr;
            }
        }
        if fd == last {
            return rr;
        }
        cur = fd + 1;
    }
    if cur <= last {
        rr = sys::gate6(m::NR_CLOSE_RANGE, cur as i64, last as i64, flags as i64, 0, 0, 0);
    }
    rr
}

/// C `getdents64_filter`（zd_sv.c:7311）。
pub fn getdents64_filter(fd: i32, buf: usize, count: usize) -> i64 {
    let mut hp = [0u8; 2048];
    let mut filter = false;
    if resolve::fd_to_host_path(fd, &mut hp) == 0 {
        let h = util::content(&hp);
        let hl = h.len();
        if hl >= 9
            && util::zsncmp(h, b"/proc/", 6) == 0
            && util::zscmp(&h[hl - 3..], b"/fd") == 0
        {
            filter = true;
        }
    }
    loop {
        let n = sys::gate6(m::NR_GETDENTS64, fd as i64, buf as i64, count as i64, 0, 0, 0);
        if n <= 0 || !filter {
            return n;
        }
        let nb = buf as *mut u8;
        let mut pos = 0usize;
        let mut out = 0usize;
        while pos + m::OFF_DIRENT64_NAME as usize <= n as usize {
            // SAFETY: buf 为 getdents64 目标缓冲（count 字节内核可写），内核返回 n
            // 字节有效 dirent 流；pos < n 且偏移经 while 界定（dirent64 布局探针核验）。
            let reclen = u16::from_le_bytes([
                unsafe { nb.add(pos + m::OFF_DIRENT64_RECLEN as usize).read() },
                // SAFETY: 同上（reclen 低字节已读；pos < n 界定，字节流在内核返回范围内）。
                unsafe { nb.add(pos + m::OFF_DIRENT64_RECLEN as usize + 1).read() },
            ]) as usize;
            if reclen < m::OFF_DIRENT64_NAME as usize + 1 || pos + reclen > n as usize {
                break;
            }
            let mut keep = true;
            let mut val: i32 = 0;
            let mut digits = 0i32;
            let mut alldig = true;
            let maxn = reclen - m::OFF_DIRENT64_NAME as usize;
            for i in 0..maxn {
                // SAFETY: 同上（i < reclen - d_name 偏移，pos+reclen ≤ n，内核返回流内）。
                let c = unsafe { nb.add(pos + m::OFF_DIRENT64_NAME as usize + i).read() };
                if c == 0 {
                    break;
                }
                if c.is_ascii_digit() {
                    digits += 1;
                    if digits <= 9 {
                        val = val * 10 + (c - b'0') as i32;
                    }
                } else {
                    alldig = false;
                    break;
                }
            }
            if alldig && digits > 0 && digits <= 9 && sys::is_internal_fd(val) {
                keep = false;
            }
            if keep {
                if out != pos {
                    // SAFETY: 同缓冲内按 reclen 搬移（out ≤ pos，copy 前向无重叠危害）。
                    for k in 0..reclen {
                        unsafe {
                            nb.add(out + k)
                                .write(nb.add(pos + k).read());
                        }
                    }
                }
                out += reclen;
            }
            pos += reclen;
        }
        if out > 0 {
            return out as i64;
        }
    }
}

/// C `handle_syscall`（zd_sv.c:7519-9795）。
/// `r` 为 ucontext 寄存器数组基址（aarch64：uc_mcontext.regs，31 槽）；
/// 结果写回 r[0]；exec 成功时 `*jumped = 1` 且不写回。
pub fn handle_syscall(uc: usize, r: usize, nr: i64, jumped: &mut i32) {
    *jumped = 0;
    let mut ret: i64 = -(abi::ENOSYS as i64);

    // Opt-in fake-root virtual identity (ZD_SV_FAKE_ROOT=1).
    if state::FAKE_ROOT.load(Ordering::Relaxed) != 0 {
        if nr == m::NR_GETUID
            || nr == m::NR_GETEUID
            || nr == m::NR_GETGID
            || nr == m::NR_GETEGID
        {
            sys::regs_set(r, 0, 0);
            return;
        }
        if nr == m::NR_GETRESUID || nr == m::NR_GETRESGID {
            let v = identity::getresx(
                sys::regs_get(r, 0) as i64,
                sys::regs_get(r, 1) as i64,
                sys::regs_get(r, 2) as i64,
            );
            sys::regs_set(r, 0, v as u64);
            return;
        }
        if nr == m::NR_SETUID
            || nr == m::NR_SETGID
            || nr == m::NR_SETREUID
            || nr == m::NR_SETREGID
            || nr == m::NR_SETRESUID
            || nr == m::NR_SETRESGID
        {
            sys::regs_set(r, 0, 0);
            return;
        }
        if nr == m::NR_SETGROUPS {
            let v = identity::validate_setgroups(sys::regs_get(r, 0), sys::regs_get(r, 1));
            sys::regs_set(r, 0, v as u64);
            return;
        }
        if nr == m::NR_GETGROUPS {
            let v = identity::getgroups_guest(sys::regs_get(r, 0), sys::regs_get(r, 1));
            sys::regs_set(r, 0, v as u64);
            return;
        }
        if nr == m::NR_CAPSET {
            let v = identity::validate_capset(sys::regs_get(r, 0), sys::regs_get(r, 1));
            sys::regs_set(r, 0, v as u64);
            return;
        }
        if nr == m::NR_FCHOWN || nr == m::NR_FCHOWNAT {
            sys::regs_set(r, 0, 0);
            return;
        }
        if nr == m::NR_CHROOT || nr == m::NR_SETHOSTNAME || nr == m::NR_SETDOMAINNAME {
            sys::regs_set(r, 0, 0);
            return;
        }
        if nr == m::NR_UNAME {
            let v = identity::uname_guest(sys::regs_get(r, 0));
            sys::regs_set(r, 0, v as u64);
            return;
        }
        if nr == m::NR_FSTAT {
            let v = identity::fstat_guest(sys::regs_get(r, 0) as i32, sys::regs_get(r, 1));
            sys::regs_set(r, 0, v as u64);
            return;
        }
        if nr == m::NR_GETSOCKOPT {
            let mut ra = [0u64; 7];
            for i in 0..7 {
                ra[i] = sys::regs_get(r, i);
            }
            let v = identity::getsockopt(&ra);
            sys::regs_set(r, 0, v as u64);
            return;
        }
    }

    if nr == m::NR_GETDENTS64 {
        if sys::is_internal_fd(sys::regs_get(r, 0) as i32) {
            sys::regs_set(r, 0, -(abi::EBADF as i64) as u64);
            return;
        }
        ret = getdents64_filter(
            sys::regs_get(r, 0) as i32,
            sys::regs_get(r, 1) as usize,
            sys::regs_get(r, 2) as usize,
        );
        sys::regs_set(r, 0, ret as u64);
        return;
    }
    if nr == m::NR_CLOSE {
        let fd = sys::regs_get(r, 0) as i32;
        if sys::is_internal_fd(fd) {
            sys::regs_set(r, 0, -(abi::EBADF as i64) as u64);
            return;
        }
        ret = sys::gate6(m::NR_CLOSE, fd as i64, 0, 0, 0, 0, 0);
        sys::regs_set(r, 0, ret as u64);
        return;
    }
    if nr == m::NR_DUP {
        if sys::is_internal_fd(sys::regs_get(r, 0) as i32) {
            sys::regs_set(r, 0, -(abi::EBADF as i64) as u64);
            return;
        }
        sys::regs_set(r, 0, sys::gate6(m::NR_DUP, sys::regs_get(r, 0) as i64, 0, 0, 0, 0, 0) as u64);
        return;
    }
    if m::NR_DUP2_DEFINED >= 0 && nr == m::NR_DUP2_DEFINED {
        if sys::is_internal_fd(sys::regs_get(r, 0) as i32)
            || sys::is_internal_fd(sys::regs_get(r, 1) as i32)
        {
            sys::regs_set(r, 0, -(abi::EBADF as i64) as u64);
            return;
        }
        sys::regs_set(
            r,
            0,
            sys::gate6(m::NR_DUP2_DEFINED, sys::regs_get(r, 0) as i64, sys::regs_get(r, 1) as i64, 0, 0, 0, 0) as u64,
        );
        return;
    }
    if nr == m::NR_DUP3 {
        if sys::is_internal_fd(sys::regs_get(r, 0) as i32)
            || sys::is_internal_fd(sys::regs_get(r, 1) as i32)
        {
            sys::regs_set(r, 0, -(abi::EBADF as i64) as u64);
            return;
        }
        sys::regs_set(
            r,
            0,
            sys::gate6(
                m::NR_DUP3,
                sys::regs_get(r, 0) as i64,
                sys::regs_get(r, 1) as i64,
                sys::regs_get(r, 2) as i64,
                0,
                0,
                0,
            ) as u64,
        );
        return;
    }
    if nr == m::NR_FSTAT {
        let fd = sys::regs_get(r, 0) as i32;
        if fd < 0 || sys::is_internal_fd(fd) {
            sys::regs_set(r, 0, -(abi::EBADF as i64) as u64);
            return;
        }
        if sys::vseat_configured() && vseat::fd_is_seat(fd) != 0 {
            if !sys::vseat_active_ok() {
                sys::regs_set(r, 0, -(abi::EIO as i64) as u64);
                return;
            }
            let mut st = abi::Stat::zeroed();
            vseat::fill_fake_stat(&mut st);
            if userptr::user_write(sys::regs_get(r, 1) as usize, sys::bytes_of(&st)) != 0 {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
            sys::regs_set(r, 0, 0);
            return;
        }
        sys::regs_set(
            r,
            0,
            sys::gate6(m::NR_FSTAT, fd as i64, sys::regs_get(r, 1) as i64, 0, 0, 0, 0) as u64,
        );
        return;
    }
    if nr == m::NR_IOCTL {
        let v = vseat::handle_ioctl(
            sys::regs_get(r, 0) as i32,
            sys::regs_get(r, 1),
            sys::regs_get(r, 2) as usize,
            uc,
        );
        sys::regs_set(r, 0, v as u64);
        return;
    }
    if nr == m::NR_SETSID {
        if !sys::vseat_configured() {
            ret = sys::gate6(m::NR_SETSID, 0, 0, 0, 0, 0, 0);
            sys::regs_set(r, 0, ret as u64);
            return;
        }
        /* Single-seat/single-session boundary: guest code may not create a
         * new kernel session and escape the seat's session ownership. */
        sys::regs_set(r, 0, -(abi::EPERM as i64) as u64);
        return;
    }
    if nr == m::NR_READ {
        let v = vseat::handle_read(
            sys::regs_get(r, 0) as i32,
            sys::regs_get(r, 1) as usize,
            sys::regs_get(r, 2) as usize,
            uc,
            false,
            0,
        );
        sys::regs_set(r, 0, v as u64);
        return;
    }
    if nr == m::NR_READV {
        let v = vseat::handle_read(
            sys::regs_get(r, 0) as i32,
            sys::regs_get(r, 1) as usize,
            sys::regs_get(r, 2) as usize,
            uc,
            true,
            sys::regs_get(r, 2) as i64,
        );
        sys::regs_set(r, 0, v as u64);
        return;
    }
    if nr == m::NR_WRITE {
        let v = vseat::handle_write(
            sys::regs_get(r, 0) as i32,
            sys::regs_get(r, 1) as usize,
            sys::regs_get(r, 2) as usize,
            uc,
            false,
            0,
        );
        sys::regs_set(r, 0, v as u64);
        return;
    }
    if nr == m::NR_WRITEV {
        let v = vseat::handle_write(
            sys::regs_get(r, 0) as i32,
            sys::regs_get(r, 1) as usize,
            sys::regs_get(r, 2) as usize,
            uc,
            true,
            sys::regs_get(r, 2) as i64,
        );
        sys::regs_set(r, 0, v as u64);
        return;
    }
    if nr == m::NR_FCNTL {
        if sys::is_internal_fd(sys::regs_get(r, 0) as i32) {
            sys::regs_set(r, 0, -(abi::EBADF as i64) as u64);
            return;
        }
        sys::regs_set(
            r,
            0,
            sys::gate6(
                m::NR_FCNTL,
                sys::regs_get(r, 0) as i64,
                sys::regs_get(r, 1) as i64,
                sys::regs_get(r, 2) as i64,
                0,
                0,
                0,
            ) as u64,
        );
        return;
    }
    if nr == m::NR_CLOSE_RANGE {
        let v = close_range_skip_internal(
            sys::regs_get(r, 0) as u32,
            sys::regs_get(r, 1) as u32,
            sys::regs_get(r, 2) as u32,
        );
        sys::regs_set(r, 0, v as u64);
        return;
    }
    if nr == m::NR_EXIT_GROUP {
        if sys::exec_notify_active().get() != 0 {
            exec::notify_exec_parent(-(abi::EIO as i32));
        }
        if state::STATS_ENABLED.load(Ordering::Relaxed) != 0 {
            crate::stats::stats_emit();
        }
        ret = sys::gate6(m::NR_EXIT_GROUP, sys::regs_get(r, 0) as i64, 0, 0, 0, 0, 0);
        sys::regs_set(r, 0, ret as u64);
        return;
    }
    if nr == m::NR_EXIT {
        if sys::exec_notify_active().get() != 0 {
            exec::notify_exec_parent(-(abi::EIO as i32));
        }
        ret = sys::gate6(m::NR_EXIT, sys::regs_get(r, 0) as i64, 0, 0, 0, 0, 0);
        sys::regs_set(r, 0, ret as u64);
        return;
    }
    if nr == m::NR_TIMER_CREATE {
        let rr = sys::gate6(nr, sys::regs_get(r, 0) as i64, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, 0, 0, 0);
        if rr == 0 && sys::regs_get(r, 2) != 0 && sys::ntimers().get() < crate::exec_abi::ZD_MAX_TIMERS as i32 {
            let mut id_buf = [0u8; 4];
            if userptr::user_read(&mut id_buf, sys::regs_get(r, 2) as usize, 4) == 0 {
                let id = i32::from_le_bytes(id_buf);
                let nt = sys::ntimers();
                let i = nt.get() as usize;
                sys::timer_id_set(i, id);
                nt.set(nt.get() + 1);
            }
        }
        sys::regs_set(r, 0, rr as u64);
        return;
    }
    if nr == m::NR_TIMER_DELETE {
        let id = sys::regs_get(r, 0) as i32;
        let rr = sys::gate6(nr, sys::regs_get(r, 0) as i64, 0, 0, 0, 0, 0);
        if rr == 0 || rr == -(abi::EINVAL as i64) {
            let nt = sys::ntimers();
            let mut cnt = nt.get();
            let mut i = 0usize;
            while (i as i32) < cnt {
                if sys::timer_id_get(i) == id {
                    // g_timer_ids[i] = g_timer_ids[--g_ntimers];
                    cnt -= 1;
                    let last = sys::timer_id_get(cnt as usize);
                    sys::timer_id_set(i, last);
                    break;
                }
                i += 1;
            }
            nt.set(cnt);
        }
        sys::regs_set(r, 0, rr as u64);
        return;
    }

    // Force glibc to fall back from clone3; convert vfork-style process creation
    // into a private-mm fork, then let sigreturn resume the child.
    if nr == m::NR_CLONE3 {
        if state::STATS_ENABLED.load(Ordering::Relaxed) != 0 {
            state::stats_inc(7); // clone3_enosys
        }
        sys::regs_set(r, 0, -(abi::ENOSYS as i64) as u64);
        return;
    }
    if nr == m::NR_CLONE {
        let flags = sys::regs_get(r, 0);
        if flags & m::CLONE_VFORK as u64 != 0 {
            if state::STATS_ENABLED.load(Ordering::Relaxed) != 0 {
                state::stats_inc(6); // vfork_emul
            }
            exec::emulate_vfork_clone(uc, r, true);
            return;
        }
    }

    if nr == m::NR_SENDTO {
        if sys::regs_get(r, 4) == 0 || sys::regs_get(r, 5) == 0 {
            ret = sys::gate6(
                nr,
                sys::regs_get(r, 0) as i64,
                sys::regs_get(r, 1) as i64,
                sys::regs_get(r, 2) as i64,
                sys::regs_get(r, 3) as i64,
                sys::regs_get(r, 4) as i64,
                sys::regs_get(r, 5) as i64,
            );
        } else {
            let mut su = unixsock::SockaddrUn { family: 0, path: [0; 108] };
            let mut sul = 0u32;
            let mut pin = -1i32;
            let tr = unixsock::translate_unix_sockaddr(
                sys::regs_get(r, 4) as usize,
                sys::regs_get(r, 5) as u32,
                false,
                true,
                &mut su,
                &mut sul,
                Some(&mut pin),
            );
            if tr == 0 {
                ret = sys::gate6(
                    nr,
                    sys::regs_get(r, 0) as i64,
                    sys::regs_get(r, 1) as i64,
                    sys::regs_get(r, 2) as i64,
                    sys::regs_get(r, 3) as i64,
                    &su as *const unixsock::SockaddrUn as i64,
                    sul as i64,
                );
                if pin >= 0 {
                    let _ = sys::gate6(m::NR_CLOSE, pin as i64, 0, 0, 0, 0, 0);
                }
            } else if tr < 0 {
                ret = tr as i64;
            } else {
                ret = sys::gate6(
                    nr,
                    sys::regs_get(r, 0) as i64,
                    sys::regs_get(r, 1) as i64,
                    sys::regs_get(r, 2) as i64,
                    sys::regs_get(r, 3) as i64,
                    sys::regs_get(r, 4) as i64,
                    sys::regs_get(r, 5) as i64,
                );
            }
        }
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_SENDMSG {
        if sys::regs_get(r, 1) == 0 {
            ret = sys::gate6(nr, sys::regs_get(r, 0) as i64, 0, sys::regs_get(r, 2) as i64, 0, 0, 0);
        } else {
            let mut mh = unixsock::Msghdr {
                msg_name: 0,
                msg_namelen: 0,
                pad1: 0,
                msg_iov: 0,
                msg_iovlen: 0,
                msg_control: 0,
                msg_controllen: 0,
                msg_flags: 0,
                pad2: 0,
            };
            if userptr::user_read(
                sys::bytes_mut_of(&mut mh),
                sys::regs_get(r, 1) as usize,
                core::mem::size_of::<unixsock::Msghdr>(),
            ) != 0
            {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
            let mut tr = 1i32;
            let mut su = unixsock::SockaddrUn { family: 0, path: [0; 108] };
            let mut sul = 0u32;
            let mut pin = -1i32;
            if mh.msg_name != 0 && mh.msg_namelen != 0 {
                tr = unixsock::translate_unix_sockaddr(
                    mh.msg_name as usize,
                    mh.msg_namelen,
                    false,
                    true,
                    &mut su,
                    &mut sul,
                    Some(&mut pin),
                );
            }
            if tr == 0 {
                mh.msg_name = &su as *const unixsock::SockaddrUn as u64;
                mh.msg_namelen = sul;
                ret = sys::gate6(
                    nr,
                    sys::regs_get(r, 0) as i64,
                    &mh as *const unixsock::Msghdr as i64,
                    sys::regs_get(r, 2) as i64,
                    0,
                    0,
                    0,
                );
                if pin >= 0 {
                    let _ = sys::gate6(m::NR_CLOSE, pin as i64, 0, 0, 0, 0, 0);
                }
            } else if tr < 0 {
                ret = tr as i64;
            } else {
                ret = sys::gate6(
                    nr,
                    sys::regs_get(r, 0) as i64,
                    sys::regs_get(r, 1) as i64,
                    sys::regs_get(r, 2) as i64,
                    0,
                    0,
                    0,
                );
            }
        }
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_SENDMMSG {
        sendmmsg_dispatch(r, &mut ret);
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_BIND || nr == m::NR_CONNECT {
        let mut su = unixsock::SockaddrUn { family: 0, path: [0; 108] };
        let mut sul = 0u32;
        let mut pin = -1i32;
        let is_bind = nr == m::NR_BIND;
        let tr = unixsock::translate_unix_sockaddr(
            sys::regs_get(r, 1) as usize,
            sys::regs_get(r, 2) as u32,
            is_bind,
            !is_bind,
            &mut su,
            &mut sul,
            Some(&mut pin),
        );
        if tr == 0 {
            ret = sys::gate6(
                nr,
                sys::regs_get(r, 0) as i64,
                &su as *const unixsock::SockaddrUn as i64,
                sul as i64,
                0,
                0,
                0,
            );
            if pin >= 0 {
                let _ = sys::gate6(m::NR_CLOSE, pin as i64, 0, 0, 0, 0, 0);
            }
        } else if tr < 0 {
            ret = tr as i64;
        } else {
            ret = sys::gate6(
                nr,
                sys::regs_get(r, 0) as i64,
                sys::regs_get(r, 1) as i64,
                sys::regs_get(r, 2) as i64,
                0,
                0,
                0,
            );
        }
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_GETSOCKNAME || nr == m::NR_GETPEERNAME {
        if sys::regs_get(r, 1) == 0 || sys::regs_get(r, 2) == 0 {
            sys::regs_set(
                r,
                0,
                sys::gate6(
                    nr,
                    sys::regs_get(r, 0) as i64,
                    sys::regs_get(r, 1) as i64,
                    sys::regs_get(r, 2) as i64,
                    0,
                    0,
                    0,
                ) as u64,
            );
            return;
        }
        let mut cap_buf = [0u8; 4];
        if userptr::user_read(&mut cap_buf, sys::regs_get(r, 2) as usize, 4) != 0 {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        let cap = u32::from_le_bytes(cap_buf);
        let mut sbuf = unixsock::SockaddrUn { family: 0, path: [0; 108] };
        // Always give the kernel a full sockaddr_un buffer.
        let mut sl = m::SIZEOF_SOCKADDR_UN as u32;
        let mut rr = sys::gate6(
            nr,
            sys::regs_get(r, 0) as i64,
            &mut sbuf as *mut unixsock::SockaddrUn as i64,
            &mut sl as *mut u32 as i64,
            0,
            0,
            0,
        );
        if rr == 0 {
            let ur = unixsock::copy_addr_to_guest(
                sys::regs_get(r, 1) as usize,
                sys::regs_get(r, 2) as usize,
                cap,
                sys::bytes_of(&sbuf),
                sl,
            );
            if ur != 0 {
                rr = ur as i64;
            }
        }
        sys::regs_set(r, 0, rr as u64);
        return;
    }

    if nr == m::NR_RECVFROM {
        if sys::regs_get(r, 4) == 0 || sys::regs_get(r, 5) == 0 {
            sys::regs_set(
                r,
                0,
                sys::gate6(
                    nr,
                    sys::regs_get(r, 0) as i64,
                    sys::regs_get(r, 1) as i64,
                    sys::regs_get(r, 2) as i64,
                    sys::regs_get(r, 3) as i64,
                    sys::regs_get(r, 4) as i64,
                    sys::regs_get(r, 5) as i64,
                ) as u64,
            );
            return;
        }
        let mut cap_buf = [0u8; 4];
        if userptr::user_read(&mut cap_buf, sys::regs_get(r, 5) as usize, 4) != 0 {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        let cap = u32::from_le_bytes(cap_buf);
        let mut sbuf = unixsock::SockaddrUn { family: 0, path: [0; 108] };
        // Capture the complete stored host/guest address first.
        let mut sl = m::SIZEOF_SOCKADDR_UN as u32;
        let mut rr = sys::gate6(
            nr,
            sys::regs_get(r, 0) as i64,
            sys::regs_get(r, 1) as i64,
            sys::regs_get(r, 2) as i64,
            sys::regs_get(r, 3) as i64,
            &mut sbuf as *mut unixsock::SockaddrUn as i64,
            &mut sl as *mut u32 as i64,
        );
        if rr >= 0 {
            let ur = unixsock::copy_addr_to_guest(
                sys::regs_get(r, 4) as usize,
                sys::regs_get(r, 5) as usize,
                cap,
                sys::bytes_of(&sbuf),
                sl,
            );
            if ur != 0 {
                rr = ur as i64;
            }
        }
        sys::regs_set(r, 0, rr as u64);
        return;
    }

    if nr == m::NR_RECVMSG {
        recvmsg_dispatch(r, &mut ret);
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_RECVMMSG {
        recvmmsg_dispatch(r);
        return;
    }

    if nr == m::NR_ACCEPT || nr == m::NR_ACCEPT4 {
        let has_addr = sys::regs_get(r, 1) != 0 && sys::regs_get(r, 2) != 0;
        let mut cap = 0u32;
        if has_addr {
            let mut cap_buf = [0u8; 4];
            if userptr::user_read(&mut cap_buf, sys::regs_get(r, 2) as usize, 4) != 0 {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
            cap = u32::from_le_bytes(cap_buf);
        }
        let flags = if nr == m::NR_ACCEPT4 { sys::regs_get(r, 3) as i64 } else { 0 };
        let mut sbuf = unixsock::SockaddrUn { family: 0, path: [0; 108] };
        let mut sl = m::SIZEOF_SOCKADDR_UN as u32;
        let rr;
        if has_addr {
            rr = sys::gate6(
                m::NR_ACCEPT4,
                sys::regs_get(r, 0) as i64,
                &mut sbuf as *mut unixsock::SockaddrUn as i64,
                &mut sl as *mut u32 as i64,
                flags,
                0,
                0,
            );
        } else {
            rr = sys::gate6(
                m::NR_ACCEPT4,
                sys::regs_get(r, 0) as i64,
                sys::regs_get(r, 1) as i64,
                sys::regs_get(r, 2) as i64,
                flags,
                0,
                0,
            );
        }
        if rr >= 0 && has_addr {
            let _ur = unixsock::copy_addr_to_guest(
                sys::regs_get(r, 1) as usize,
                sys::regs_get(r, 2) as usize,
                cap,
                sys::bytes_of(&sbuf),
                sl,
            );
            // accept already succeeded: if address write-back fails, keep the
            // accepted fd open instead of closing it.
        }
        sys::regs_set(r, 0, rr as u64);
        return;
    }

    if nr == m::NR_STATFS {
        let mut pathbuf = [0u8; ZD_MAX_PATH];
        let uerr = userptr::user_strcpy(&mut pathbuf, sys::regs_get(r, 0) as usize);
        ret = if uerr != 0 { uerr as i64 } else { -(abi::EFAULT as i64) };
        let path = util::content(&pathbuf);
        if uerr == 0 && !path.is_empty() {
            ret = -(abi::ENOENT as i64);
            for _attempt in 0..8 {
                let mut dfd = -1i32;
                let mut owned = 0i32;
                let mut ro = 0i32;
                let mut name = [0u8; 256];
                let rr = resolve::resolve_at(
                    abi::AT_FDCWD,
                    Some(path),
                    true,
                    &mut dfd,
                    Some(&mut owned),
                    &mut name,
                    Some(&mut ro),
                );
                if rr != 0 {
                    ret = rr as i64;
                    break;
                }
                let mut pfd = -1i32;
                let pin = resolve::open_pinned_final(dfd, util::content(&name), &mut pfd);
                if owned != 0 {
                    let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
                }
                if pin == -(abi::EAGAIN as i32) {
                    continue;
                }
                if pin != 0 {
                    ret = pin as i64;
                    break;
                }
                let mut host = [0u8; ZD_MAX_PATH];
                let _ = resolve::fd_proc_path(pfd, &mut host);
                let h = util::content(&host);
                ret = sys::gate6(
                    m::NR_STATFS,
                    h.as_ptr() as i64,
                    sys::regs_get(r, 1) as i64,
                    0,
                    0,
                    0,
                    0,
                ) as i32 as i64;
                let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
                break;
            }
        }
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_INOTIFY_ADD_WATCH {
        let mut pathbuf = [0u8; ZD_MAX_PATH];
        let uerr = userptr::user_strcpy(&mut pathbuf, sys::regs_get(r, 1) as usize);
        ret = if uerr != 0 { uerr as i64 } else { -(abi::EFAULT as i64) };
        let path = util::content(&pathbuf);
        if uerr == 0 && !path.is_empty() {
            let follow = (sys::regs_get(r, 2) & m::IN_DONT_FOLLOW as u64) == 0;
            ret = -(abi::ENOENT as i64);
            let attempts = if follow { 8 } else { 1 };
            for _attempt in 0..attempts {
                let mut dfd = -1i32;
                let mut owned = 0i32;
                let mut ro = 0i32;
                let mut name = [0u8; 256];
                let rr = resolve::resolve_at(
                    abi::AT_FDCWD,
                    Some(path),
                    follow,
                    &mut dfd,
                    Some(&mut owned),
                    &mut name,
                    Some(&mut ro),
                );
                if rr != 0 {
                    ret = rr as i64;
                    break;
                }
                if !follow {
                    let mut host = [0u8; ZD_MAX_PATH];
                    let pr = resolve::resolution_proc_path(dfd, Some(util::content(&name)), true, &mut host);
                    if pr != 0 {
                        ret = pr as i64;
                    } else {
                        let h = util::content(&host);
                        ret = sys::gate6(
                            m::NR_INOTIFY_ADD_WATCH,
                            sys::regs_get(r, 0) as i64,
                            h.as_ptr() as i64,
                            sys::regs_get(r, 2) as i64,
                            0,
                            0,
                            0,
                        ) as i32 as i64;
                    }
                    if owned != 0 {
                        let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
                    }
                    break;
                }
                let mut pfd = -1i32;
                let pin = resolve::open_pinned_final(dfd, util::content(&name), &mut pfd);
                if owned != 0 {
                    let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
                }
                if pin == -(abi::EAGAIN as i32) {
                    continue;
                }
                if pin != 0 {
                    ret = pin as i64;
                    break;
                }
                let mut host = [0u8; ZD_MAX_PATH];
                let _ = resolve::fd_proc_path(pfd, &mut host);
                let h = util::content(&host);
                ret = sys::gate6(
                    m::NR_INOTIFY_ADD_WATCH,
                    sys::regs_get(r, 0) as i64,
                    h.as_ptr() as i64,
                    (sys::regs_get(r, 2) & !(m::IN_DONT_FOLLOW as u64)) as i64,
                    0,
                    0,
                    0,
                ) as i32 as i64;
                let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
                break;
            }
        }
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_OPENAT2 {
        openat2_dispatch(r, &mut ret);
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_TRUNCATE
        || nr == m::NR_SETXATTR
        || nr == m::NR_LSETXATTR
        || nr == m::NR_GETXATTR
        || nr == m::NR_LGETXATTR
        || nr == m::NR_LISTXATTR
        || nr == m::NR_LLISTXATTR
        || nr == m::NR_REMOVEXATTR
        || nr == m::NR_LREMOVEXATTR
    {
        xattr_dispatch(r, nr, &mut ret);
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_FSTATFS
        || nr == m::NR_FCHMOD
        || nr == m::NR_FCHOWN
        || nr == m::NR_FTRUNCATE
        || nr == m::NR_FSETXATTR
        || nr == m::NR_FREMOVEXATTR
    {
        // fd 型元数据 syscall：先拒绝非法/内部 fd，再对变更类入口校验受保护路径。
        let meta_fd = sys::regs_get(r, 0) as i32;
        if meta_fd < 0 || sys::is_internal_fd(meta_fd) || !sys::zfd_alive(meta_fd) {
            sys::regs_set(r, 0, -(abi::EBADF as i64) as u64);
            return;
        }
        if nr != m::NR_FSTATFS {
            let mut meta_guest = [0u8; ZD_MAX_PATH];
            if resolve::fd_to_guest_path(meta_fd, &mut meta_guest) == 0
                && crate::policy::policy_guest_path_protected(util::content(&meta_guest)) != 0
            {
                sys::regs_set(r, 0, -(abi::EACCES as i64) as u64);
                return;
            }
        }
        sys::regs_set(
            r,
            0,
            sys::gate6(
                nr,
                sys::regs_get(r, 0) as i64,
                sys::regs_get(r, 1) as i64,
                sys::regs_get(r, 2) as i64,
                sys::regs_get(r, 3) as i64,
                sys::regs_get(r, 4) as i64,
                sys::regs_get(r, 5) as i64,
            ) as u64,
        );
        return;
    }

    if nr == m::NR_OPEN_TREE
        || nr == m::NR_IO_URING_SETUP
        || nr == m::NR_IO_URING_ENTER
        || nr == m::NR_PIDFD_GETFD
    {
        // These syscalls can bypass seccomp path translation or duplicate an
        // internal fd into a low-numbered guest fd. Fail closed with ENOSYS.
        sys::regs_set(r, 0, -(abi::ENOSYS as i64) as u64);
        return;
    }

    // T35 A parity P0: seat-aware poll/epoll.
    if sys::vseat_configured() && nr == m::NR_PPOLL {
        let mut vh = 0i32;
        let vr = vseat::handle_ppoll_syscall(
            sys::regs_get(r, 0) as i64,
            sys::regs_get(r, 1) as i64,
            sys::regs_get(r, 2) as i64,
            sys::regs_get(r, 3) as i64,
            sys::regs_get(r, 4) as i64,
            &mut vh,
        );
        if vh != 0 {
            sys::regs_set(r, 0, vr as u64);
            return;
        }
    }
    if sys::vseat_configured() && (nr == m::NR_EPOLL_PWAIT || nr == m::NR_EPOLL_PWAIT2) {
        let mut vh = 0i32;
        let vr = vseat::handle_epoll_syscall(
            sys::regs_get(r, 0) as i64,
            sys::regs_get(r, 1) as i64,
            sys::regs_get(r, 2) as i64,
            sys::regs_get(r, 3) as i64,
            sys::regs_get(r, 4) as i64,
            sys::regs_get(r, 5) as i64,
            nr == m::NR_EPOLL_PWAIT2,
            &mut vh,
        );
        if vh != 0 {
            sys::regs_set(r, 0, vr as u64);
            return;
        }
    }

    // Temporary signal masks supplied to these syscalls are copied and have
    // SIGSYS stripped before forwarding.
    if nr == m::NR_RT_SIGSUSPEND
        || nr == m::NR_RT_SIGTIMEDWAIT
        || nr == m::NR_PPOLL
        || nr == m::NR_PSELECT6
        || nr == m::NR_EPOLL_PWAIT
        || nr == m::NR_EPOLL_PWAIT2
        || nr == m::NR_IO_PGETEVENTS_DEFINED
    {
        sigmask_dispatch(uc, r, nr);
        return;
    }

    if nr == m::NR_RT_SIGPROCMASK {
        rt_sigprocmask_dispatch(uc, r);
        return;
    }

    if nr == m::NR_EXECVE || nr == m::NR_EXECVEAT {
        execve_dispatch(uc, r, nr, jumped);
        return;
    }

    if nr == m::NR_RT_SIGACTION {
        rt_sigaction_dispatch(r);
        return;
    }

    if nr == m::NR_UNLINKAT
        || nr == m::NR_MKDIRAT
        || nr == m::NR_MKNODAT
        || nr == m::NR_FCHMODAT
        || nr == m::NR_FCHMODAT2
        || nr == m::NR_FCHOWNAT
        || nr == m::NR_UTIMENSAT
    {
        at_meta_dispatch(r, nr, &mut ret);
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_SYMLINKAT {
        let mut pathbuf = [0u8; ZD_MAX_PATH];
        let uerr = userptr::user_strcpy(&mut pathbuf, sys::regs_get(r, 2) as usize);
        if uerr != 0 {
            sys::regs_set(r, 0, uerr as u64);
            return;
        }
        let linkpath = util::content(&pathbuf);
        let mut dfd = -1i32;
        let mut owned = 0i32;
        let mut ro = 0i32;
        let mut name = [0u8; 256];
        let rr = resolve::resolve_at(
            sys::regs_get(r, 1) as i32,
            Some(linkpath),
            false,
            &mut dfd,
            Some(&mut owned),
            &mut name,
            Some(&mut ro),
        );
        if rr != 0 {
            ret = rr as i64;
        } else if ro != 0 {
            ret = -(abi::EACCES as i64);
        } else {
            ret = sys::gate6(
                m::NR_SYMLINKAT,
                sys::regs_get(r, 0) as i64,
                dfd as i64,
                util::content(&name).as_ptr() as i64,
                0,
                0,
                0,
            );
        }
        if owned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
        }
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_RENAMEAT || nr == m::NR_RENAMEAT2 {
        let mut oldbuf = [0u8; ZD_MAX_PATH];
        let mut newbuf = [0u8; ZD_MAX_PATH];
        let mut uerr = userptr::user_strcpy(&mut oldbuf, sys::regs_get(r, 1) as usize);
        if uerr == 0 {
            uerr = userptr::user_strcpy(&mut newbuf, sys::regs_get(r, 3) as usize);
        }
        if uerr != 0 {
            sys::regs_set(r, 0, uerr as u64);
            return;
        }
        let oldp = util::content(&oldbuf);
        let newp = util::content(&newbuf);
        let mut odfd = -1i32;
        let mut oowned = 0i32;
        let mut ndfd = -1i32;
        let mut nowned = 0i32;
        let mut oname = [0u8; 256];
        let mut nname = [0u8; 256];
        let mut ro1 = 0i32;
        let mut ro2 = 0i32;
        let rr1 = resolve::resolve_at(
            sys::regs_get(r, 0) as i32,
            Some(oldp),
            false,
            &mut odfd,
            Some(&mut oowned),
            &mut oname,
            Some(&mut ro1),
        );
        if rr1 != 0 {
            ret = rr1 as i64;
        } else if ro1 != 0 {
            ret = -(abi::EACCES as i64);
        } else {
            let rr2 = resolve::resolve_at(
                sys::regs_get(r, 2) as i32,
                Some(newp),
                false,
                &mut ndfd,
                Some(&mut nowned),
                &mut nname,
                Some(&mut ro2),
            );
            if rr2 != 0 {
                ret = rr2 as i64;
            } else if ro2 != 0 {
                ret = -(abi::EACCES as i64);
            } else if nr == m::NR_RENAMEAT {
                ret = sys::gate6(
                    m::NR_RENAMEAT,
                    odfd as i64,
                    util::content(&oname).as_ptr() as i64,
                    ndfd as i64,
                    util::content(&nname).as_ptr() as i64,
                    0,
                    0,
                );
            } else {
                ret = sys::gate6(
                    m::NR_RENAMEAT2,
                    odfd as i64,
                    util::content(&oname).as_ptr() as i64,
                    ndfd as i64,
                    util::content(&nname).as_ptr() as i64,
                    sys::regs_get(r, 4) as i64,
                    0,
                );
            }
        }
        if oowned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, odfd as i64, 0, 0, 0, 0, 0);
        }
        if nowned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, ndfd as i64, 0, 0, 0, 0, 0);
        }
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_LINKAT {
        linkat_dispatch(r, &mut ret);
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_FCHDIR {
        let fd = sys::regs_get(r, 0) as i32;
        let mut gp = [0u8; ZD_MAX_PATH];
        let rr = resolve::fd_to_guest_path(fd, &mut gp);
        if rr != 0 {
            ret = if sys::zfd_alive(fd) { -(abi::EXDEV as i64) } else { -(abi::EBADF as i64) };
        } else if crate::policy::policy_guest_path_protected(util::content(&gp)) != 0 {
            ret = -(abi::EACCES as i64);
        } else {
            ret = sys::gate6(m::NR_FCHDIR, fd as i64, 0, 0, 0, 0, 0);
            if ret == 0 {
                // zscpy(g_guest_cwd, gp)
                let mut cwd = sys::guest_cwd_mut();
                let g = util::content(&gp);
                let _ = util::zscpy(&mut cwd, g);
            }
        }
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_CHDIR {
        chdir_dispatch(r, &mut ret);
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_GETCWD {
        getcwd_dispatch(r);
        return;
    }

    if nr == m::NR_OPENAT
        || nr == m::NR_NEWFSTATAT
        || nr == m::NR_READLINKAT
        || nr == m::NR_STATX
        || nr == m::NR_FACCESSAT
        || nr == m::NR_FACCESSAT2
    {
        openat_family_dispatch(uc, r, nr, &mut ret);
        sys::regs_set(r, 0, ret as u64);
        return;
    }

    if nr == m::NR_SET_ROBUST_LIST {
        // Validate the 64-bit ABI length (24 bytes) and accept a valid call as
        // an explicit no-op. Robust-futex owner-death cleanup is NOT provided.
        if sys::regs_get(r, 1) == m::SIZEOF_ROBUST_LIST_HEAD as u64 {
            sys::regs_set(r, 0, 0);
        } else {
            sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
        }
        return;
    }

    // Foreign seccomp traps (e.g. Android app policy) stay -ENOSYS.
    sys::regs_set(r, 0, ret as u64);
}

// ---------------------------------------------------------------------------
// dispatch 分族实现（与 C handle_syscall 各分支逐行对应）
// ---------------------------------------------------------------------------

/// C `zfd_is_socket`（zd_sv.c:1031）。
fn zfd_is_socket(fd: i32) -> bool {
    if fd < 0 || !sys::zfd_alive(fd) {
        return false;
    }
    let fl = sys::gate6(m::NR_FCNTL, fd as i64, 3, 0, 0, 0, 0); // F_GETFL
    if fl < 0 {
        return false;
    }
    if fl & abi::O_PATH as i64 != 0 {
        return false; // O_PATH fd has no socket f_op
    }
    let mut st = abi::Stat::zeroed();
    let fr = sys::gate6(m::NR_FSTAT, fd as i64, &mut st as *mut abi::Stat as i64, 0, 0, 0, 0);
    fr == 0 && (st.st_mode & abi::S_IFMT) == m::S_IFSOCK as u32
}

/// C `__NR_sendmmsg` 分支（zd_sv.c:7819-7893）。
fn sendmmsg_dispatch(r: usize, ret: &mut i64) {
    let vlen = sys::regs_get(r, 2) as u32;
    let arr = sys::regs_get(r, 1) as usize;
    let fd = sys::regs_get(r, 0) as i32;
    // Match __sys_sendmmsg error ordering: resolve the fd before reading mvec.
    if fd < 0 || sys::is_internal_fd(fd) || !sys::zfd_alive(fd) {
        *ret = -(abi::EBADF as i64);
        return;
    }
    if !zfd_is_socket(fd) {
        *ret = -(abi::ENOTSOCK as i64);
        return;
    }
    if vlen == 0 {
        // __sys_sendmmsg zeroes/loops after socket lookup without ever
        // dereferencing mmsg when vlen == 0, even if mvec is NULL.
        *ret = 0;
        return;
    }
    if arr == 0 {
        *ret = -(abi::EFAULT as i64);
        return;
    }
    // Kernel sendmmsg clamps vlen to UIO_MAXIOV (1024).
    let n = vlen.min(1024) as usize;
    let mut sent = 0i32;
    *ret = 0;
    for i in 0..n {
        let mut mm = unixsock::Mmsghdr {
            msg: unixsock::Msghdr { msg_name: 0, msg_namelen: 0, pad1: 0, msg_iov: 0, msg_iovlen: 0, msg_control: 0, msg_controllen: 0, msg_flags: 0, pad2: 0 },
            msg_len: 0,
            pad: 0,
        };
        if userptr::user_read(sys::bytes_mut_of(&mut mm), arr + i * 64, 64) != 0 {
            *ret = if sent != 0 { sent as i64 } else { -(abi::EFAULT as i64) };
            return;
        }
        let mut total_iov = 0usize;
        let tiov = unixsock::msghdr_iov_total(&mm.msg, &mut total_iov);
        if tiov != 0 {
            *ret = if sent != 0 { sent as i64 } else { tiov as i64 };
            return;
        }
        let mut su = unixsock::SockaddrUn { family: 0, path: [0; 108] };
        let mut sul = 0u32;
        let mut pin = -1i32;
        let mut tr = 1i32;
        if mm.msg.msg_name != 0 && mm.msg.msg_namelen != 0 {
            tr = unixsock::translate_unix_sockaddr(
                mm.msg.msg_name as usize,
                mm.msg.msg_namelen,
                false,
                true,
                &mut su,
                &mut sul,
                Some(&mut pin),
            );
        }
        if tr < 0 {
            *ret = if sent != 0 { sent as i64 } else { tr as i64 };
            return;
        }
        if tr == 0 {
            mm.msg.msg_name = &su as *const unixsock::SockaddrUn as u64;
            mm.msg.msg_namelen = sul;
        }
        let sr = sys::gate6(
            m::NR_SENDMSG,
            sys::regs_get(r, 0) as i64,
            &mm.msg as *const unixsock::Msghdr as i64,
            sys::regs_get(r, 3) as i64,
            0,
            0,
            0,
        );
        if pin >= 0 {
            let _ = sys::gate6(m::NR_CLOSE, pin as i64, 0, 0, 0, 0, 0);
        }
        if sr < 0 {
            *ret = if sent != 0 { sent as i64 } else { sr };
            return;
        }
        let ulen = sr as u32;
        if userptr::user_write(arr + i * 64 + 56, &ulen.to_le_bytes()) != 0 {
            *ret = if sent != 0 { sent as i64 } else { -(abi::EFAULT as i64) };
            return;
        }
        sent += 1;
        *ret = sent as i64;
        // A partial first message on a stream socket terminates the batch.
        if (sr as usize) < total_iov {
            return;
        }
    }
}

/// C `__NR_recvmsg` 分支（zd_sv.c:7972-8031）。
fn recvmsg_dispatch(r: usize, ret: &mut i64) {
    if sys::regs_get(r, 1) == 0 {
        *ret = sys::gate6(
            m::NR_RECVMSG,
            sys::regs_get(r, 0) as i64,
            sys::regs_get(r, 1) as i64,
            sys::regs_get(r, 2) as i64,
            0,
            0,
            0,
        );
        return;
    }
    let mut mh = unixsock::Msghdr { msg_name: 0, msg_namelen: 0, pad1: 0, msg_iov: 0, msg_iovlen: 0, msg_control: 0, msg_controllen: 0, msg_flags: 0, pad2: 0 };
    if userptr::user_read(
        sys::bytes_mut_of(&mut mh),
        sys::regs_get(r, 1) as usize,
        core::mem::size_of::<unixsock::Msghdr>(),
    ) != 0
    {
        *ret = -(abi::EFAULT as i64);
        return;
    }
    let mut lmh = mh;
    let mut sbuf = unixsock::SockaddrUn { family: 0, path: [0; 108] };
    let mut cap = 0u32;
    let has_name = mh.msg_name != 0 && mh.msg_namelen != 0;
    if has_name {
        cap = mh.msg_namelen;
        lmh.msg_name = &mut sbuf as *mut unixsock::SockaddrUn as u64;
        // Full kernel buffer so the stored path is never truncated.
        lmh.msg_namelen = m::SIZEOF_SOCKADDR_UN as u32;
    } else {
        lmh.msg_name = 0;
        lmh.msg_namelen = 0;
    }
    let rr = sys::gate6(
        m::NR_RECVMSG,
        sys::regs_get(r, 0) as i64,
        &mut lmh as *mut unixsock::Msghdr as i64,
        sys::regs_get(r, 2) as i64,
        0,
        0,
        0,
    );
    if rr >= 0 {
        let gh = sys::regs_get(r, 1) as usize;
        if has_name {
            let ur = unixsock::copy_addr_to_guest(
                mh.msg_name as usize,
                gh + m::OFF_MSGHDR_NAMELEN as usize,
                cap,
                sys::bytes_of(&sbuf),
                lmh.msg_namelen,
            );
            if ur != 0 {
                *ret = ur as i64;
                return;
            }
        } else {
            let nl = lmh.msg_namelen;
            if userptr::user_write(gh + m::OFF_MSGHDR_NAMELEN as usize, &nl.to_le_bytes()) != 0 {
                *ret = -(abi::EFAULT as i64);
                return;
            }
        }
        let fl = lmh.msg_flags;
        let cl = lmh.msg_controllen;
        if userptr::user_write(gh + m::OFF_MSGHDR_FLAGS as usize, &fl.to_le_bytes()) != 0
            || userptr::user_write(gh + m::OFF_MSGHDR_CONTROLLEN as usize, &cl.to_le_bytes()) != 0
        {
            *ret = -(abi::EFAULT as i64);
            return;
        }
    }
    *ret = rr;
}

/// C `__NR_recvmmsg` 分支（zd_sv.c:8033-8137）。
fn recvmmsg_dispatch(r: usize) {
    let vlen = sys::regs_get(r, 2) as u32;
    let arr = sys::regs_get(r, 1) as usize;
    if arr == 0 {
        sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
        return;
    }
    if vlen == 0 {
        sys::regs_set(r, 0, 0);
        return;
    }
    let n = vlen.min(1024) as usize;
    // 缓冲布局：[lm: n*64][对齐][names: n*110][对齐][orig: n*16]
    let sz_mm = n * 64;
    let sz_un = n * 110;
    let sz_or = n * 16;
    let off_un = (sz_mm + 7) & !7usize;
    let off_or = (off_un + sz_un + 7) & !7usize;
    let total = off_or + sz_or;
    let mem = sys::gate6(
        m::NR_MMAP,
        0,
        total as i64,
        (m::PROT_READ | m::PROT_WRITE) as i64,
        (m::MAP_PRIVATE | m::MAP_ANONYMOUS) as i64,
        -1,
        0,
    );
    if syscall_err(mem) != 0 {
        sys::regs_set(r, 0, mem as u64);
        return;
    }
    let mb = mem as usize;
    let lm = mb;
    let names = mb + off_un;
    let orig = mb + off_or;
    // memset(lm, 0, sz_mm) —— recvmmsg 本地 msg_len 清零。
    sys::zero_mem(lm, sz_mm);
    for i in 0..n {
        let mut gm = unixsock::Mmsghdr { msg: unixsock::Msghdr { msg_name: 0, msg_namelen: 0, pad1: 0, msg_iov: 0, msg_iovlen: 0, msg_control: 0, msg_controllen: 0, msg_flags: 0, pad2: 0 }, msg_len: 0, pad: 0 };
        if userptr::user_read(sys::bytes_mut_of(&mut gm), arr + i * 64, 64) != 0 {
            let _ = sys::gate6(m::NR_MUNMAP, mb as i64, total as i64, 0, 0, 0, 0);
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        // orig[i] = {name, cap, pad}
        let o = orig + i * 16;
        sys::write_u64_at(o, 0);
        sys::write_u32_at(o + 8, 0);
        // lm[i].msg = gm.msg; lm[i].msg_len = 0;
        sys::write_mem(lm + i * 64, sys::bytes_of(&gm.msg));
        if gm.msg.msg_name != 0 && gm.msg.msg_namelen != 0 {
            sys::write_u64_at(o, gm.msg.msg_name);
            sys::write_u32_at(o + 8, gm.msg.msg_namelen);
            sys::write_u64_at(lm + i * 64, names as u64 + (i as u64) * 110);
            sys::write_u32_at(lm + i * 64 + 8, m::SIZEOF_SOCKADDR_UN as u32);
            sys::zero_mem(names + i * 110, 110);
        } else {
            sys::write_u64_at(lm + i * 64, 0);
            sys::write_u32_at(lm + i * 64 + 8, 0);
        }
    }
    let rr = sys::gate6(
        m::NR_RECVMMSG,
        sys::regs_get(r, 0) as i64,
        lm as i64,
        n as i64,
        sys::regs_get(r, 3) as i64,
        sys::regs_get(r, 4) as i64,
        0,
    );
    if rr < 0 {
        let _ = sys::gate6(m::NR_MUNMAP, mb as i64, total as i64, 0, 0, 0, 0);
        sys::regs_set(r, 0, rr as u64);
        return;
    }
    let mut done = 0i32;
    let mut werr = 0i32;
    for i in 0..rr as usize {
        let gh = arr + i * 64;
        let o = orig + i * 16;
        let oname = sys::read_u64_at(o) as usize;
        let ocap = sys::read_u32_at(o + 8);
        let lmnamelen = sys::read_u32_at(lm + i * 64 + 8);
        if oname != 0 && ocap != 0 {
            // names[i] 的 110 字节快照。
            let mut nbuf = [0u8; 110];
            sys::seat_copy_names(names + i * 110, &mut nbuf);
            let ur = unixsock::copy_addr_to_guest(
                oname,
                gh + m::OFF_MMSGHDR_MSG as usize + m::OFF_MSGHDR_NAMELEN as usize,
                ocap,
                &nbuf,
                lmnamelen,
            );
            if ur != 0 {
                werr = ur;
                break;
            }
        } else {
            let nl = lmnamelen;
            if userptr::user_write(gh + m::OFF_MMSGHDR_MSG as usize + m::OFF_MSGHDR_NAMELEN as usize, &nl.to_le_bytes()) != 0 {
                werr = -(abi::EFAULT as i32);
                break;
            }
        }
        let fl = sys::read_u32_at(lm + i * 64 + m::OFF_MSGHDR_FLAGS as usize);
        let cl = sys::read_u64_at(lm + i * 64 + m::OFF_MSGHDR_CONTROLLEN as usize);
        let ml = sys::read_u32_at(lm + i * 64 + m::OFF_MMSGHDR_MSGLEN as usize);
        if userptr::user_write(gh + m::OFF_MMSGHDR_MSG as usize + m::OFF_MSGHDR_FLAGS as usize, &fl.to_le_bytes()) != 0
            || userptr::user_write(gh + m::OFF_MMSGHDR_MSG as usize + m::OFF_MSGHDR_CONTROLLEN as usize, &cl.to_le_bytes()) != 0
            || userptr::user_write(gh + m::OFF_MMSGHDR_MSGLEN as usize, &ml.to_le_bytes()) != 0
        {
            werr = -(abi::EFAULT as i32);
            break;
        }
        done += 1;
    }
    let _ = sys::gate6(m::NR_MUNMAP, mb as i64, total as i64, 0, 0, 0, 0);
    if werr != 0 && done == 0 {
        sys::regs_set(r, 0, werr as u64);
    } else {
        sys::regs_set(r, 0, done as u64);
    }
}

/// C `__NR_openat2` 分支（zd_sv.c:8249-8367）。
fn openat2_dispatch(r: usize, ret: &mut i64) {
    let mut pathbuf = [0u8; ZD_MAX_PATH];
    let uerr = userptr::user_strcpy(&mut pathbuf, sys::regs_get(r, 1) as usize);
    let path = util::content(&pathbuf);
    let mut how = fastpath::OpenHow { flags: 0, mode: 0, resolve: 0 };
    let known_resolve = (m::RESOLVE_NO_XDEV
        | m::RESOLVE_NO_MAGICLINKS
        | m::RESOLVE_NO_SYMLINKS
        | m::RESOLVE_BENEATH
        | m::RESOLVE_IN_ROOT
        | m::RESOLVE_CACHED) as u64;
    if sys::regs_get(r, 3) < 24 {
        *ret = -(abi::EINVAL as i64);
    } else if sys::regs_get(r, 3) > 24 {
        *ret = -(m::E2BIG);
    } else if sys::regs_get(r, 2) == 0 {
        *ret = -(abi::EFAULT as i64);
    } else if userptr::user_read(
        sys::bytes_mut_of(&mut how),
        sys::regs_get(r, 2) as usize,
        24,
    ) != 0
    {
        *ret = -(abi::EFAULT as i64);
    } else if uerr != 0 {
        *ret = uerr as i64;
    } else {
        let in_root = (how.resolve & m::RESOLVE_IN_ROOT as u64) != 0;
        let beneath = (how.resolve & m::RESOLVE_BENEATH as u64) != 0;
        if path.is_empty() {
            *ret = -(abi::ENOENT as i64);
        } else if (how.resolve & !known_resolve) != 0 || (in_root && beneath) {
            *ret = -(abi::EINVAL as i64);
        } else if (how.resolve & m::RESOLVE_CACHED as u64) != 0 {
            // No kernel dcache visibility in the in-process resolver.
            *ret = -(abi::EAGAIN as i64);
        } else {
            let excl =
                (how.flags as i32 & (abi::O_CREAT | abi::O_EXCL)) == (abi::O_CREAT | abi::O_EXCL);
            let follow = (how.flags as i32 & abi::O_NOFOLLOW) == 0
                && !excl
                && (how.resolve & m::RESOLVE_NO_SYMLINKS as u64) == 0;
            let reject = (how.resolve & m::RESOLVE_NO_SYMLINKS as u64) != 0;
            let check_xdev = (how.resolve & m::RESOLVE_NO_XDEV as u64) != 0;
            let no_magic = (how.resolve & m::RESOLVE_NO_MAGICLINKS as u64) != 0;
            let mut base_guest = [0u8; ZD_MAX_PATH];
            let mut rr = 0i32;
            if check_xdev {
                if path[0] == b'/' && !in_root {
                    rr = util::zscpy(&mut base_guest, b"/");
                } else {
                    rr = resolve::guest_base_for_dirfd(sys::regs_get(r, 0) as i32, &mut base_guest);
                }
            }
            if rr != 0 {
                *ret = rr as i64;
            } else {
                let mut done = false;
                let attempts = if follow { 8 } else { 1 };
                for _attempt in 0..attempts {
                    if done {
                        break;
                    }
                    let mut dfd = -1i32;
                    let mut owned = 0i32;
                    let mut ro = 0i32;
                    let mut name = [0u8; 256];
                    rr = if in_root || beneath {
                        resolve::resolve_rooted_ex(
                            sys::regs_get(r, 0) as i32,
                            in_root,
                            Some(path),
                            follow,
                            reject,
                            no_magic,
                            &mut dfd,
                            Some(&mut owned),
                            &mut name,
                            Some(&mut ro),
                        )
                    } else {
                        resolve::resolve_at_ex_flags_xdev(
                            sys::regs_get(r, 0) as i32,
                            Some(path),
                            follow,
                            reject,
                            no_magic,
                            check_xdev,
                            &mut dfd,
                            Some(&mut owned),
                            &mut name,
                            Some(&mut ro),
                        )
                    };
                    if rr != 0 {
                        *ret = rr as i64;
                        done = true;
                        break;
                    }
                    let mut xdev_fail = false;
                    if check_xdev {
                        let mut final_guest = [0u8; ZD_MAX_PATH];
                        let fr = resolve::guest_path_from_resolution(
                            dfd,
                            util::content(&name),
                            &mut final_guest,
                        );
                        if fr != 0
                            || resolve::guest_mount_index(util::content(&base_guest))
                                != resolve::guest_mount_index(util::content(&final_guest))
                        {
                            xdev_fail = true;
                        }
                    }
                    if xdev_fail {
                        *ret = -(abi::EXDEV as i64);
                        done = true;
                    } else if ro != 0 && crate::policy::open_flags_need_write(how.flags as i32) != 0 {
                        *ret = -(abi::EACCES as i64);
                        done = true;
                    } else if excl != false
                        && resolve::final_is_symlink_at(dfd, util::content(&name)) != 0
                    {
                        // O_CREAT|O_EXCL must never follow a final symlink.
                        *ret = -(abi::EEXIST as i64);
                        done = true;
                    } else {
                        let mut how2 = how;
                        if follow {
                            how2.resolve |= m::RESOLVE_NO_SYMLINKS as u64;
                        }
                        let oret = sys::gate6(
                            m::NR_OPENAT2,
                            dfd as i64,
                            util::content(&name).as_ptr() as i64,
                            &how2 as *const fastpath::OpenHow as i64,
                            24,
                            0,
                            0,
                        );
                        if follow && oret == -(abi::ELOOP as i64) {
                            // final component raced into a symlink; retry from
                            // the guest path instead of following it.
                            *ret = -(abi::ELOOP as i64);
                        } else {
                            *ret = oret;
                            done = true;
                        }
                    }
                    if owned != 0 {
                        let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
                    }
                }
            }
        }
    }
}

/// C truncate/xattr 路径型分支（zd_sv.c:8369-8445）。
fn xattr_dispatch(r: usize, nr: i64, ret: &mut i64) {
    let mut pathbuf = [0u8; ZD_MAX_PATH];
    let uerr = userptr::user_strcpy(&mut pathbuf, sys::regs_get(r, 0) as usize);
    if uerr != 0 {
        *ret = uerr as i64;
        return;
    }
    let path = util::content(&pathbuf);
    if path.is_empty() {
        *ret = -(abi::ENOENT as i64);
        return;
    }
    let follow = !(nr == m::NR_LSETXATTR
        || nr == m::NR_LGETXATTR
        || nr == m::NR_LLISTXATTR
        || nr == m::NR_LREMOVEXATTR);
    let is_write = nr == m::NR_TRUNCATE
        || nr == m::NR_SETXATTR
        || nr == m::NR_LSETXATTR
        || nr == m::NR_REMOVEXATTR
        || nr == m::NR_LREMOVEXATTR;
    let attempts = if follow { 8 } else { 1 };
    *ret = -(abi::ENOENT as i64);
    for _attempt in 0..attempts {
        let mut dfd = -1i32;
        let mut owned = 0i32;
        let mut ro = 0i32;
        let mut name = [0u8; 256];
        let rr = resolve::resolve_at(
            abi::AT_FDCWD,
            Some(path),
            follow,
            &mut dfd,
            Some(&mut owned),
            &mut name,
            Some(&mut ro),
        );
        if rr != 0 {
            *ret = rr as i64;
            break;
        }
        if ro != 0 && is_write {
            *ret = -(abi::EACCES as i64);
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            break;
        }
        let mut host = [0u8; ZD_MAX_PATH];
        let mut pfd = -1i32;
        let pr;
        if follow {
            let pin = resolve::open_pinned_final(dfd, util::content(&name), &mut pfd);
            if pin == -(abi::EAGAIN as i32) {
                if owned != 0 {
                    let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
                }
                continue;
            }
            if pin != 0 {
                *ret = pin as i64;
                if owned != 0 {
                    let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
                }
                break;
            }
            pr = resolve::fd_proc_path(pfd, &mut host);
        } else {
            pr = resolve::resolution_proc_path(dfd, Some(util::content(&name)), true, &mut host);
        }
        if pr != 0 {
            *ret = pr as i64;
        } else {
            let h = util::content(&host);
            let hp = h.as_ptr() as i64;
            *ret = if nr == m::NR_TRUNCATE {
                sys::gate6(nr, hp, sys::regs_get(r, 1) as i64, 0, 0, 0, 0)
            } else if nr == m::NR_SETXATTR || nr == m::NR_LSETXATTR {
                sys::gate6(nr, hp, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, sys::regs_get(r, 4) as i64, 0)
            } else if nr == m::NR_GETXATTR || nr == m::NR_LGETXATTR {
                sys::gate6(nr, hp, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, 0, 0)
            } else if nr == m::NR_LISTXATTR || nr == m::NR_LLISTXATTR {
                sys::gate6(nr, hp, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, 0, 0, 0)
            } else {
                sys::gate6(nr, hp, sys::regs_get(r, 1) as i64, 0, 0, 0, 0)
            };
        }
        if pfd >= 0 {
            let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
        }
        if owned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
        }
        break;
    }
}

/// C 临时 sigset 清洗族（zd_sv.c:8511-8650）。
fn sigmask_dispatch(_uc: usize, r: usize, nr: i64) {
    let ssz = m::SIZEOF_ULONG as usize;
    let sigsys_bit = sigsys_bit();
    let mut setv: u64 = 0;
    // struct zd_pselect6_sigsetp { void *ss; size_t ss_len; }
    let mut pss = [0u8; 16];
    // struct zd_aio_sigset_arg { void *sigmask; size_t sigsetsize; }
    let mut ausig = [0u8; 16];
    let mut use_copy = 0i32;
    if nr == m::NR_RT_SIGSUSPEND {
        if sys::regs_get(r, 0) == 0 {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        if sys::regs_get(r, 1) != ssz as u64 {
            sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
            return;
        }
        if userptr::user_read(bytes_u64(&mut setv), sys::regs_get(r, 0) as usize, ssz) != 0 {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        use_copy = 1;
    } else if nr == m::NR_RT_SIGTIMEDWAIT {
        if sys::regs_get(r, 0) == 0 {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        if sys::regs_get(r, 3) != ssz as u64 {
            sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
            return;
        }
        if userptr::user_read(bytes_u64(&mut setv), sys::regs_get(r, 0) as usize, ssz) != 0 {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        use_copy = 1;
    } else if nr == m::NR_PPOLL {
        if sys::regs_get(r, 3) != 0 {
            if sys::regs_get(r, 4) != ssz as u64 {
                sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
                return;
            }
            if userptr::user_read(bytes_u64(&mut setv), sys::regs_get(r, 3) as usize, ssz) != 0 {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
            use_copy = 1;
        }
    } else if nr == m::NR_PSELECT6 {
        if sys::regs_get(r, 5) != 0 {
            if userptr::user_read(&mut pss, sys::regs_get(r, 5) as usize, 16) != 0 {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
            let pss_ss = u64::from_le_bytes([pss[0], pss[1], pss[2], pss[3], pss[4], pss[5], pss[6], pss[7]]);
            let pss_len = u64::from_le_bytes([pss[8], pss[9], pss[10], pss[11], pss[12], pss[13], pss[14], pss[15]]);
            if pss_ss != 0 {
                if pss_len != ssz as u64 {
                    sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
                    return;
                }
                if userptr::user_read(bytes_u64(&mut setv), pss_ss as usize, ssz) != 0 {
                    sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                    return;
                }
                use_copy = 2;
            }
        }
    } else if nr == m::NR_IO_PGETEVENTS_DEFINED {
        // Linux copies/validates the timeout before reading the 6th arg.
        if sys::regs_get(r, 4) != 0 {
            let mut tbuf = [0u8; 16];
            if userptr::user_read(&mut tbuf, sys::regs_get(r, 4) as usize, 16) != 0 {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
        }
        if sys::regs_get(r, 5) != 0 {
            if userptr::user_read(&mut ausig, sys::regs_get(r, 5) as usize, 16) != 0 {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
            let ausig_mask = u64::from_le_bytes([ausig[0], ausig[1], ausig[2], ausig[3], ausig[4], ausig[5], ausig[6], ausig[7]]);
            let ausig_size = u64::from_le_bytes([ausig[8], ausig[9], ausig[10], ausig[11], ausig[12], ausig[13], ausig[14], ausig[15]]);
            if ausig_mask != 0 {
                if ausig_size != ssz as u64 {
                    sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
                    return;
                }
                if userptr::user_read(bytes_u64(&mut setv), ausig_mask as usize, ssz) != 0 {
                    sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                    return;
                }
                use_copy = 3;
            } else {
                use_copy = 3; // preserve a NULL sigmask explicitly
            }
        }
    } else {
        // epoll_pwait / epoll_pwait2
        if sys::regs_get(r, 4) != 0 {
            if sys::regs_get(r, 5) != ssz as u64 {
                sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
                return;
            }
            if userptr::user_read(bytes_u64(&mut setv), sys::regs_get(r, 4) as usize, ssz) != 0 {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
            use_copy = 1;
        }
    }
    if use_copy == 0 {
        let rr = sys::gate6(
            nr,
            sys::regs_get(r, 0) as i64,
            sys::regs_get(r, 1) as i64,
            sys::regs_get(r, 2) as i64,
            sys::regs_get(r, 3) as i64,
            sys::regs_get(r, 4) as i64,
            sys::regs_get(r, 5) as i64,
        );
        sys::regs_set(r, 0, rr as u64);
        return;
    }
    setv &= !sigsys_bit;
    let rr = if nr == m::NR_RT_SIGSUSPEND || nr == m::NR_RT_SIGTIMEDWAIT {
        sys::gate6(nr, setv_addr(&mut setv) as i64, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, sys::regs_get(r, 4) as i64, sys::regs_get(r, 5) as i64)
    } else if nr == m::NR_PPOLL {
        sys::gate6(nr, sys::regs_get(r, 0) as i64, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, setv_addr(&mut setv) as i64, sys::regs_get(r, 4) as i64, 0)
    } else if nr == m::NR_PSELECT6 {
        // pss.ss = &setv; pss.ss_len = ssz;
        sys::write_u64_at(pss.as_mut_ptr() as usize, setv_addr(&mut setv) as u64);
        sys::write_u64_at(pss.as_mut_ptr() as usize + 8, ssz as u64);
        sys::gate6(nr, sys::regs_get(r, 0) as i64, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, sys::regs_get(r, 4) as i64, pss.as_ptr() as i64)
    } else if nr == m::NR_IO_PGETEVENTS_DEFINED {
        let ausig_mask = u64::from_le_bytes([ausig[0], ausig[1], ausig[2], ausig[3], ausig[4], ausig[5], ausig[6], ausig[7]]);
        if ausig_mask != 0 {
            sys::write_u64_at(ausig.as_mut_ptr() as usize, setv_addr(&mut setv) as u64);
        }
        sys::gate6(nr, sys::regs_get(r, 0) as i64, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, sys::regs_get(r, 4) as i64, ausig.as_ptr() as i64)
    } else {
        sys::gate6(nr, sys::regs_get(r, 0) as i64, sys::regs_get(r, 1) as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, setv_addr(&mut setv) as i64, sys::regs_get(r, 5) as i64)
    };
    sys::regs_set(r, 0, rr as u64);
}

/// u64 的可写字节视图（栈上变量）。
fn bytes_u64(v: &mut u64) -> &mut [u8] {
    // SAFETY: u64 与 [u8;8] 等尺寸互转，栈上独占借用。
    unsafe { core::slice::from_raw_parts_mut(v as *mut u64 as *mut u8, 8) }
}

fn setv_addr(v: &mut u64) -> usize {
    v as *mut u64 as usize
}

/// C `__NR_rt_sigprocmask` 分支（zd_sv.c:8652-8707）。
fn rt_sigprocmask_dispatch(uc: usize, r: usize) {
    let ssz = m::SIZEOF_ULONG as usize;
    if sys::regs_get(r, 3) != m::SIZEOF_ULONG as u64 {
        sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
        return;
    }
    let sigsys_bit = sigsys_bit();
    let how = sys::regs_get(r, 0) as i32;
    let mut setv: u64 = 0;
    let has_set = sys::regs_get(r, 1) != 0;
    if has_set {
        if how != m::SIG_BLOCK as i32 && how != m::SIG_UNBLOCK as i32 && how != m::SIG_SETMASK as i32 {
            sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
            return;
        }
        if userptr::user_read(bytes_u64(&mut setv), sys::regs_get(r, 1) as usize, ssz) != 0 {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        setv &= !sigsys_bit;
    }
    let mut kcur: u64 = 0;
    let qr = sys::gate6(
        m::NR_RT_SIGPROCMASK,
        0,
        0,
        setv_addr(&mut kcur) as i64,
        ssz as i64,
        0,
        0,
    );
    if qr < 0 {
        sys::regs_set(r, 0, qr as u64);
        return;
    }
    let cur = kcur & !sigsys_bit;
    if sys::regs_get(r, 2) != 0 {
        let mut cur_out = cur;
        if userptr::user_write(sys::regs_get(r, 2) as usize, bytes_u64(&mut cur_out)) != 0 {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
    }
    if !has_set {
        sys::regs_set(r, 0, 0);
        return;
    }
    let mut nm = cur;
    if how == m::SIG_BLOCK as i32 {
        nm = cur | setv;
    } else if how == m::SIG_UNBLOCK as i32 {
        nm = cur & !setv;
    } else {
        nm = setv;
    }
    let mut actual = nm & !sigsys_bit;
    let rr = sys::gate6(
        m::NR_RT_SIGPROCMASK,
        m::SIG_SETMASK as i64,
        setv_addr(&mut actual) as i64,
        0,
        ssz as i64,
        0,
        0,
    );
    if rr == 0 {
        // uc->uc_sigmask = actual
        sys::write_mem(uc + m::OFF_UC_SIGMASK as usize, bytes_u64(&mut actual));
        sys::regs_set(r, 0, 0);
    } else {
        sys::regs_set(r, 0, rr as u64);
    }
}

// ---------------------------------------------------------------------------
// dispatch 分族实现（续）：execve / rt_sigaction / at-meta / linkat / chdir /
// getcwd / openat 家族
// ---------------------------------------------------------------------------

/// C execve/execveat 分支（zd_sv.c:8709-8886）。
fn execve_dispatch(uc: usize, r: usize, nr: i64, jumped: &mut i32) {
    if state::STATS_ENABLED.load(Ordering::Relaxed) != 0 {
        state::stats_inc(5); // exec_calls
    }
    let mut er = exec::exec_lock_acquire();
    if er != 0 {
        // Fail closed before touching g_spawn_child / vfork notify state.
        sys::regs_set(r, 0, er as u64);
        return;
    }
    let mut held_exec_lock = true;
    er = -(abi::EINVAL as i32);

    let mut gpath = [0u8; ZD_MAX_PATH];
    let mut upath = [0u8; ZD_MAX_PATH];
    let mut open_fd = -1i32;
    let mut direct_fd = -1i32;
    let mut have_gp = false;
    let mut follow = true;
    let mut entry: u64 = 0;
    let mut newsp: u64 = 0;
    let mut eused: usize = 0;
    // eargv/eenvp：拷贝后的引擎静态指针数组（PtrList 视图）。
    let mut argv_list: Option<sys::PtrList> = None;
    let mut envp_list: Option<sys::PtrList> = None;

    'exec_body: {
        if nr == m::NR_EXECVE {
            let rawpath_addr = sys::regs_get(r, 0) as usize;
            let eargv = sys::regs_get(r, 1) as usize;
            let eenvp = sys::regs_get(r, 2) as usize;
            if rawpath_addr == 0 {
                er = -(abi::EFAULT as i32);
                break 'exec_body;
            }
            let ev = userptr::user_strcpy(&mut upath, rawpath_addr);
            if ev != 0 {
                er = ev;
                break 'exec_body;
            }
            let mut rawpath: &[u8] = util::content(&upath);
            if eargv != 0 {
                let ev = userptr::copy_user_vec(
                    eargv,
                    state::exec_user_argv_list(),
                    state::exec_user_buf_mut(),
                    &mut eused,
                );
                if ev != 0 {
                    er = ev;
                    break 'exec_body;
                }
                argv_list = Some(sys::PtrList::new(
                    state::exec_user_argv_base(),
                    crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
                ));
            }
            if eenvp != 0 {
                let ev = userptr::copy_user_vec(
                    eenvp,
                    state::exec_user_envp_list(),
                    state::exec_user_buf_mut(),
                    &mut eused,
                );
                if ev != 0 {
                    er = ev;
                    break 'exec_body;
                }
                envp_list = Some(sys::PtrList::new(
                    state::exec_user_envp_base(),
                    crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
                ));
            }
            if rawpath[0] == b'/' {
                let n = rawpath.len();
                gpath[..n].copy_from_slice(rawpath);
            } else {
                let cwd = sys::guest_cwd();
                let rr = resolve::make_guest_abs(util::content(&cwd), rawpath, &mut gpath);
                if rr != 0 {
                    er = rr;
                    break 'exec_body;
                }
            }
            rawpath = &[];
            let _ = rawpath;
            let gp = util::content(&gpath);
            open_fd = exec::open_guest_file_follow(gp, true);
            if open_fd < 0 {
                er = open_fd;
                break 'exec_body;
            }
        } else {
            let dirfd = sys::regs_get(r, 0) as i32;
            let rawpath_addr = sys::regs_get(r, 1) as usize;
            let eargv = sys::regs_get(r, 2) as usize;
            let eenvp = sys::regs_get(r, 3) as usize;
            let flags = sys::regs_get(r, 4) as i32;
            if rawpath_addr == 0 {
                er = -(abi::EFAULT as i32);
                break 'exec_body;
            }
            let ev = userptr::user_strcpy(&mut upath, rawpath_addr);
            if ev != 0 {
                er = ev;
                break 'exec_body;
            }
            let rawpath = util::content(&upath);
            if eargv != 0 {
                let ev = userptr::copy_user_vec(
                    eargv,
                    state::exec_user_argv_list(),
                    state::exec_user_buf_mut(),
                    &mut eused,
                );
                if ev != 0 {
                    er = ev;
                    break 'exec_body;
                }
                argv_list = Some(sys::PtrList::new(
                    state::exec_user_argv_base(),
                    crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
                ));
            }
            if eenvp != 0 {
                let ev = userptr::copy_user_vec(
                    eenvp,
                    state::exec_user_envp_list(),
                    state::exec_user_buf_mut(),
                    &mut eused,
                );
                if ev != 0 {
                    er = ev;
                    break 'exec_body;
                }
                envp_list = Some(sys::PtrList::new(
                    state::exec_user_envp_base(),
                    crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
                ));
            }
            if rawpath.is_empty() {
                if flags & m::AT_EMPTY_PATH as i32 == 0 {
                    er = -(abi::ENOENT as i32);
                    break 'exec_body;
                }
                if dirfd < 0 {
                    er = -(abi::EBADF as i32);
                    break 'exec_body;
                }
                if !sys::zfd_alive(dirfd) {
                    er = -(abi::EBADF as i32);
                    break 'exec_body;
                }
                direct_fd = dirfd;
                have_gp = resolve::fd_to_guest_path(dirfd, &mut gpath) == 0;
                if !have_gp {
                    if sys::is_internal_fd(dirfd) || resolve::fd_is_memfd(dirfd) == 0 {
                        er = -(abi::EACCES as i32);
                        break 'exec_body;
                    }
                    let _ = util::zscpy(&mut gpath, b"/memfd");
                }
            } else {
                follow = (flags & m::AT_SYMLINK_NOFOLLOW as i32) == 0;
                let rr;
                if rawpath[0] == b'/' {
                    let n = rawpath.len();
                    gpath[..n].copy_from_slice(rawpath);
                    rr = 0;
                } else if dirfd == abi::AT_FDCWD {
                    let cwd = sys::guest_cwd();
                    rr = resolve::make_guest_abs(util::content(&cwd), rawpath, &mut gpath);
                } else {
                    let mut base = [0u8; ZD_MAX_PATH];
                    let rr2 = resolve::fd_to_guest_path(dirfd, &mut base);
                    rr = if rr2 != 0 {
                        rr2
                    } else {
                        resolve::make_guest_abs(util::content(&base), rawpath, &mut gpath)
                    };
                }
                if rr != 0 {
                    er = rr;
                    break 'exec_body;
                }
                let gp = util::content(&gpath);
                open_fd = exec::open_guest_file_follow(gp, follow);
                if open_fd < 0 {
                    er = open_fd;
                    break 'exec_body;
                }
            }
        }
        if sys::spawn_child().get() != 0 {
            sys::ensure_rootfd();
            let nb = sys::bind_count();
            for bi in 0..nb {
                sys::ensure_bindfd(bi);
            }
        }
        if direct_fd >= 0 {
            er = exec::do_execve_fd(
                direct_fd,
                false,
                Some(util::content(&gpath)),
                argv_list,
                envp_list,
                &mut entry,
                &mut newsp,
                0,
            );
            if er == -(abi::EBADF as i32) && have_gp {
                let f2 = exec::open_guest_file_follow(util::content(&gpath), true);
                if f2 >= 0 {
                    er = exec::do_execve_fd(
                        f2,
                        true,
                        Some(util::content(&gpath)),
                        argv_list,
                        envp_list,
                        &mut entry,
                        &mut newsp,
                        0,
                    );
                }
            }
        } else {
            er = exec::do_execve_fd(
                open_fd,
                true,
                Some(util::content(&gpath)),
                argv_list,
                envp_list,
                &mut entry,
                &mut newsp,
                0,
            );
        }
    }

    // exec_finish:
    sys::spawn_child().set(0);
    exec::notify_exec_parent(er);
    if er == 0 {
        let sigsys_bit = sigsys_bit();
        let mut sm = sys::uc_sigmask_get(uc);
        sm &= !sigsys_bit;
        // uc->uc_sigmask = sm
        sys::write_mem(uc + m::OFF_UC_SIGMASK as usize, &sm.to_le_bytes());
        let ua = sys::pending_stack_addr().get();
        let ul = sys::pending_stack_len().get();
        sys::pending_stack_addr().set(0);
        sys::pending_stack_len().set(0);
        if ua != 0 && ul != 0 {
            exec::exec_success_trampoline(uc, r, entry, newsp, ua, ul);
        } else {
            exec::exec_success(uc, r, entry, newsp);
        }
        exec::exec_lock_reset_after_exec();
        held_exec_lock = false;
        *jumped = 1;
        return;
    }
    if held_exec_lock {
        exec::exec_lock_release();
    }
    sys::regs_set(r, 0, er as u64);
}

/// C `__NR_rt_sigaction` 分支（zd_sv.c:8888-8959）。
fn rt_sigaction_dispatch(r: usize) {
    let sig = sys::regs_get(r, 0) as i32;
    if sys::regs_get(r, 3) != m::SIZEOF_ULONG as u64 {
        sys::regs_set(r, 0, -(abi::EINVAL as i64) as u64);
        return;
    }
    if sig < 1 || sig > 64 {
        sys::regs_set(
            r,
            0,
            sys::gate6(
                m::NR_RT_SIGACTION,
                sys::regs_get(r, 0) as i64,
                sys::regs_get(r, 1) as i64,
                sys::regs_get(r, 2) as i64,
                sys::regs_get(r, 3) as i64,
                0,
                0,
            ) as u64,
        );
        return;
    }
    let mut newact = abi::Ksigaction { handler: 0, flags: 0, restorer: 0, mask: 0 };
    let has_new = sys::regs_get(r, 1) != 0;
    if has_new {
        if userptr::user_read(
            sys::bytes_mut_of(&mut newact),
            sys::regs_get(r, 1) as usize,
            core::mem::size_of::<abi::Ksigaction>(),
        ) != 0
        {
            sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
            return;
        }
        newact.mask &= !(sigsys_bit() as usize);
    }
    if sig as i64 == m::SIGSYS {
        let acts = sys::guest_sigacts();
        if sys::regs_get(r, 2) != 0 {
            let ga = acts.get(sig as usize);
            let olda = abi::Ksigaction {
                handler: ga.handler,
                flags: ga.flags,
                restorer: ga.restorer,
                mask: ga.mask,
            };
            if userptr::user_write(
                sys::regs_get(r, 2) as usize,
                sys::bytes_of(&olda),
            ) != 0
            {
                sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
                return;
            }
        }
        if has_new {
            acts.set(
                sig as usize,
                abi::GuestSigaction {
                    handler: newact.handler,
                    flags: newact.flags,
                    restorer: newact.restorer,
                    mask: newact.mask & !(sigsys_bit() as usize),
                },
            );
        }
        sys::regs_set(r, 0, 0);
        return;
    }
    // 非 SIGSYS：act 指针直接透传（has_new 时传本地 newact，否则原样）。
    let actp = if has_new {
        &newact as *const abi::Ksigaction as i64
    } else {
        sys::regs_get(r, 1) as i64
    };
    let rr = sys::gate6(
        m::NR_RT_SIGACTION,
        sys::regs_get(r, 0) as i64,
        actp,
        sys::regs_get(r, 2) as i64,
        sys::regs_get(r, 3) as i64,
        0,
        0,
    );
    if rr == 0 && has_new {
        let acts = sys::guest_sigacts();
        acts.set(
            sig as usize,
            abi::GuestSigaction {
                handler: newact.handler,
                flags: newact.flags,
                restorer: newact.restorer,
                mask: newact.mask,
            },
        );
    }
    sys::regs_set(r, 0, rr as u64);
}

/// C unlinkat/mkdirat/mknodat/fchmodat/fchmodat2/fchownat/utimensat 分支
/// （zd_sv.c:8961-9113）。
fn at_meta_dispatch(r: usize, nr: i64, ret: &mut i64) {
    let mut pathbuf = [0u8; ZD_MAX_PATH];
    let mut have_path = false;
    if sys::regs_get(r, 1) != 0 {
        let uerr = userptr::user_strcpy(&mut pathbuf, sys::regs_get(r, 1) as usize);
        if uerr != 0 {
            *ret = uerr as i64;
            return;
        }
        have_path = true;
    }
    if !have_path {
        if nr == m::NR_UTIMENSAT {
            let dfd = sys::regs_get(r, 0) as i32;
            let mut fdok = 0i32;
            if dfd == abi::AT_FDCWD {
                fdok = 1;
            } else if !sys::is_internal_fd(dfd) {
                let mut gp = [0u8; ZD_MAX_PATH];
                let gr = resolve::fd_to_guest_path(dfd, &mut gp);
                if gr == 0 {
                    if crate::policy::policy_guest_path_protected(util::content(&gp)) != 0 {
                        *ret = -(abi::EACCES as i64);
                        fdok = -1;
                    } else {
                        fdok = 1;
                    }
                } else if resolve::fd_is_memfd(dfd) != 0 {
                    fdok = 1;
                }
            }
            if fdok < 0 {
                *ret = -(abi::EACCES as i64);
            } else if fdok == 0 {
                *ret = -(abi::EBADF as i64);
            } else {
                *ret = sys::gate6(
                    nr,
                    sys::regs_get(r, 0) as i64,
                    sys::regs_get(r, 1) as i64,
                    sys::regs_get(r, 2) as i64,
                    sys::regs_get(r, 3) as i64,
                    0,
                    0,
                );
            }
            return;
        }
        *ret = -(abi::EFAULT as i64);
        return;
    }
    let path = util::content(&pathbuf);
    if path.is_empty() {
        let empty_fd = if nr == m::NR_FCHMODAT2 {
            (sys::regs_get(r, 3) & m::AT_EMPTY_PATH as u64) != 0
        } else if nr == m::NR_FCHOWNAT {
            (sys::regs_get(r, 4) & m::AT_EMPTY_PATH as u64) != 0
        } else if nr == m::NR_UTIMENSAT {
            (sys::regs_get(r, 3) & m::AT_EMPTY_PATH as u64) != 0
        } else {
            false
        };
        if empty_fd {
            let dfd = sys::regs_get(r, 0) as i32;
            let mut fdok = 0i32;
            if !sys::is_internal_fd(dfd) {
                let mut gp = [0u8; ZD_MAX_PATH];
                let gr = resolve::fd_to_guest_path(dfd, &mut gp);
                if gr == 0 {
                    if crate::policy::policy_guest_path_protected(util::content(&gp)) != 0 {
                        fdok = -1;
                    } else {
                        fdok = 1;
                    }
                } else if resolve::fd_is_memfd(dfd) != 0 {
                    fdok = 1;
                }
            }
            if fdok < 0 {
                *ret = -(abi::EACCES as i64);
            } else if fdok == 0 {
                *ret = -(abi::EBADF as i64);
            } else {
                *ret = sys::gate6(
                    nr,
                    sys::regs_get(r, 0) as i64,
                    sys::regs_get(r, 1) as i64,
                    sys::regs_get(r, 2) as i64,
                    sys::regs_get(r, 3) as i64,
                    sys::regs_get(r, 4) as i64,
                    0,
                );
            }
            return;
        }
    }
    let follow = if nr == m::NR_FCHMODAT {
        // C at_meta 默认 follow=1；fchmodat 无 AT_SYMLINK_NOFOLLOW 语义，
        // 必须跟随 /proc/self/fd/<n> magic link（glibc fchmodat2 ENOSYS 回退路径）。
        true
    } else if nr == m::NR_FCHMODAT2 {
        (sys::regs_get(r, 3) & m::AT_SYMLINK_NOFOLLOW as u64) == 0
    } else if nr == m::NR_FCHOWNAT {
        (sys::regs_get(r, 4) & m::AT_SYMLINK_NOFOLLOW as u64) == 0
    } else if nr == m::NR_UTIMENSAT {
        (sys::regs_get(r, 3) & m::AT_SYMLINK_NOFOLLOW as u64) == 0
    } else {
        // unlinkat / mkdirat / mknodat
        false
    };
    let attempts = if follow { 8 } else { 1 };
    *ret = -(abi::ENOENT as i64);
    for _attempt in 0..attempts {
        let mut dfd = -1i32;
        let mut owned = 0i32;
        let mut ro = 0i32;
        let mut name = [0u8; 256];
        let rr = resolve::resolve_at(
            sys::regs_get(r, 0) as i32,
            Some(path),
            follow,
            &mut dfd,
            Some(&mut owned),
            &mut name,
            Some(&mut ro),
        );
        if rr != 0 {
            *ret = rr as i64;
            break;
        }
        if ro != 0 {
            *ret = -(abi::EACCES as i64);
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            break;
        }
        let mut pfd = -1i32;
        let mut host = [0u8; ZD_MAX_PATH];
        if follow {
            let pin = resolve::open_pinned_final(dfd, util::content(&name), &mut pfd);
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            if pin == -(abi::EAGAIN as i32) {
                continue;
            }
            if pin != 0 {
                *ret = pin as i64;
                break;
            }
            if resolve::fd_proc_path(pfd, &mut host) != 0 {
                *ret = -(abi::ENAMETOOLONG as i64);
            } else if nr == m::NR_FCHMODAT {
                *ret = sys::gate6(
                    m::NR_FCHMODAT,
                    abi::AT_FDCWD as i64,
                    util::content(&host).as_ptr() as i64,
                    sys::regs_get(r, 2) as i64,
                    0,
                    0,
                    0,
                );
            } else if nr == m::NR_FCHMODAT2 {
                *ret = sys::gate6(
                    m::NR_FCHMODAT2,
                    abi::AT_FDCWD as i64,
                    util::content(&host).as_ptr() as i64,
                    sys::regs_get(r, 2) as i64,
                    (sys::regs_get(r, 3) & !(m::AT_SYMLINK_NOFOLLOW | m::AT_EMPTY_PATH) as u64) as i64,
                    0,
                    0,
                );
            } else if nr == m::NR_FCHOWNAT {
                *ret = sys::gate6(
                    m::NR_FCHOWNAT,
                    abi::AT_FDCWD as i64,
                    util::content(&host).as_ptr() as i64,
                    sys::regs_get(r, 2) as i64,
                    sys::regs_get(r, 3) as i64,
                    (sys::regs_get(r, 4) & !(m::AT_SYMLINK_NOFOLLOW | m::AT_EMPTY_PATH) as u64) as i64,
                    0,
                );
            } else {
                *ret = sys::gate6(
                    m::NR_UTIMENSAT,
                    abi::AT_FDCWD as i64,
                    util::content(&host).as_ptr() as i64,
                    sys::regs_get(r, 2) as i64,
                    (sys::regs_get(r, 3) & !(m::AT_SYMLINK_NOFOLLOW | m::AT_EMPTY_PATH) as u64) as i64,
                    0,
                    0,
                );
            }
            let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
        } else {
            let np = util::content(&name);
            if nr == m::NR_UNLINKAT {
                *ret = sys::gate6(m::NR_UNLINKAT, dfd as i64, np.as_ptr() as i64, sys::regs_get(r, 2) as i64, 0, 0, 0);
            } else if nr == m::NR_MKDIRAT {
                *ret = sys::gate6(m::NR_MKDIRAT, dfd as i64, np.as_ptr() as i64, sys::regs_get(r, 2) as i64, 0, 0, 0);
            } else if nr == m::NR_MKNODAT {
                *ret = sys::gate6(m::NR_MKNODAT, dfd as i64, np.as_ptr() as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, 0, 0);
            } else if nr == m::NR_FCHMODAT {
                *ret = sys::gate6(m::NR_FCHMODAT, dfd as i64, np.as_ptr() as i64, sys::regs_get(r, 2) as i64, 0, 0, 0);
            } else if nr == m::NR_FCHMODAT2 {
                *ret = sys::gate6(m::NR_FCHMODAT2, dfd as i64, np.as_ptr() as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, 0, 0);
            } else if nr == m::NR_FCHOWNAT {
                *ret = sys::gate6(m::NR_FCHOWNAT, dfd as i64, np.as_ptr() as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, sys::regs_get(r, 4) as i64, 0);
            } else {
                *ret = sys::gate6(m::NR_UTIMENSAT, dfd as i64, np.as_ptr() as i64, sys::regs_get(r, 2) as i64, sys::regs_get(r, 3) as i64, 0, 0);
            }
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
        }
        break;
    }
}

/// C `__NR_linkat` 分支（zd_sv.c:9181-9302）。
fn linkat_dispatch(r: usize, ret: &mut i64) {
    let mut oldbuf = [0u8; ZD_MAX_PATH];
    let mut newbuf = [0u8; ZD_MAX_PATH];
    let mut uerr = userptr::user_strcpy(&mut oldbuf, sys::regs_get(r, 1) as usize);
    if uerr == 0 {
        uerr = userptr::user_strcpy(&mut newbuf, sys::regs_get(r, 3) as usize);
    }
    if uerr != 0 {
        *ret = uerr as i64;
        return;
    }
    let oldp = util::content(&oldbuf);
    let newp = util::content(&newbuf);
    let flags = sys::regs_get(r, 4) as i32;
    if oldp.is_empty() && (flags & m::AT_EMPTY_PATH as i32) != 0 {
        let ofd = sys::regs_get(r, 0) as i32;
        let mut fdok = 0i32;
        if !sys::is_internal_fd(ofd) {
            let mut ogp = [0u8; ZD_MAX_PATH];
            let gr = resolve::fd_to_guest_path(ofd, &mut ogp);
            if gr == 0 {
                if crate::policy::policy_guest_path_protected(util::content(&ogp)) != 0 {
                    fdok = -1;
                } else {
                    fdok = 1;
                }
            } else if resolve::fd_is_memfd(ofd) != 0 {
                fdok = 1;
            }
        }
        if fdok < 0 {
            *ret = -(abi::EACCES as i64);
            return;
        }
        if fdok == 0 {
            *ret = -(abi::EBADF as i64);
            return;
        }
        let mut ndfd = -1i32;
        let mut nowned = 0i32;
        let mut ro = 0i32;
        let mut nname = [0u8; 256];
        let rr = resolve::resolve_at(
            sys::regs_get(r, 2) as i32,
            Some(newp),
            false,
            &mut ndfd,
            Some(&mut nowned),
            &mut nname,
            Some(&mut ro),
        );
        if rr != 0 {
            *ret = rr as i64;
        } else if ro != 0 {
            *ret = -(abi::EACCES as i64);
        } else {
            *ret = sys::gate6(
                m::NR_LINKAT,
                sys::regs_get(r, 0) as i64,
                oldp.as_ptr() as i64,
                ndfd as i64,
                util::content(&nname).as_ptr() as i64,
                flags as i64,
                0,
            );
        }
        if nowned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, ndfd as i64, 0, 0, 0, 0, 0);
        }
        return;
    }
    let follow_old = (flags & m::AT_SYMLINK_FOLLOW as i32) != 0;
    let mut odfd = -1i32;
    let mut oowned = 0i32;
    let mut ndfd = -1i32;
    let mut nowned = 0i32;
    let mut oname = [0u8; 256];
    let mut nname = [0u8; 256];
    let mut ro1 = 0i32;
    let mut ro2 = 0i32;
    let mut old_pin = -1i32;
    let mut old_host = [0u8; ZD_MAX_PATH];
    let mut old_arg_dfd: i32 = -1;
    let mut old_arg_is_host = false;
    let mut old_done = false;
    *ret = -(abi::ENOENT as i64);
    let old_attempts = if follow_old { 8 } else { 1 };
    for _oa in 0..old_attempts {
        odfd = -1;
        oowned = 0;
        ro1 = 0;
        let rr1 = resolve::resolve_at(
            sys::regs_get(r, 0) as i32,
            Some(oldp),
            follow_old,
            &mut odfd,
            Some(&mut oowned),
            &mut oname,
            Some(&mut ro1),
        );
        if rr1 != 0 {
            *ret = rr1 as i64;
            old_done = true;
            break;
        }
        if ro1 != 0 {
            *ret = -(abi::EACCES as i64);
            if oowned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, odfd as i64, 0, 0, 0, 0, 0);
            }
            old_done = true;
            break;
        }
        if follow_old {
            old_pin = -1;
            let pin = resolve::open_pinned_final(odfd, util::content(&oname), &mut old_pin);
            if oowned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, odfd as i64, 0, 0, 0, 0, 0);
            }
            oowned = 0;
            odfd = -1;
            if pin == -(abi::EAGAIN as i32) {
                continue;
            }
            if pin != 0 {
                *ret = pin as i64;
                old_done = true;
                break;
            }
            if resolve::fd_proc_path(old_pin, &mut old_host) != 0 {
                *ret = -(abi::ENAMETOOLONG as i64);
                old_done = true;
                break;
            }
            old_arg_dfd = abi::AT_FDCWD;
            old_arg_is_host = true;
        } else {
            old_arg_dfd = odfd;
            old_arg_is_host = false;
        }
        old_done = true;
        break;
    }
    if !old_done {
        *ret = -(abi::ELOOP as i64);
    }
    if old_done && *ret == -(abi::ENOENT as i64) && old_arg_dfd == -1 && old_pin < 0 {
        // old resolve failed and set ret; keep it
    } else if old_done && old_arg_dfd != -1 {
        *ret = 0;
        let rr2 = resolve::resolve_at(
            sys::regs_get(r, 2) as i32,
            Some(newp),
            false,
            &mut ndfd,
            Some(&mut nowned),
            &mut nname,
            Some(&mut ro2),
        );
        if rr2 != 0 {
            *ret = rr2 as i64;
        } else if ro2 != 0 {
            *ret = -(abi::EACCES as i64);
        } else {
            let arg_path: &[u8] = if old_arg_is_host {
                util::content(&old_host)
            } else {
                util::content(&oname)
            };
            *ret = sys::gate6(
                m::NR_LINKAT,
                old_arg_dfd as i64,
                arg_path.as_ptr() as i64,
                ndfd as i64,
                util::content(&nname).as_ptr() as i64,
                flags as i64,
                0,
            );
            if *ret == -(abi::EACCES as i64) || *ret == -(abi::EPERM as i64) {
                *ret = unixsock::copy_link_fallback(
                    old_arg_dfd,
                    arg_path,
                    ndfd,
                    util::content(&nname),
                    flags,
                ) as i64;
            }
        }
    }
    if oowned != 0 && odfd >= 0 {
        let _ = sys::gate6(m::NR_CLOSE, odfd as i64, 0, 0, 0, 0, 0);
    }
    if old_pin >= 0 {
        let _ = sys::gate6(m::NR_CLOSE, old_pin as i64, 0, 0, 0, 0, 0);
    }
    if nowned != 0 && ndfd >= 0 {
        let _ = sys::gate6(m::NR_CLOSE, ndfd as i64, 0, 0, 0, 0, 0);
    }
}

/// C `__NR_chdir` 分支（zd_sv.c:9320-9387）。
fn chdir_dispatch(r: usize, ret: &mut i64) {
    let mut pathbuf = [0u8; ZD_MAX_PATH];
    let uerr = userptr::user_strcpy(&mut pathbuf, sys::regs_get(r, 0) as usize);
    if uerr != 0 {
        *ret = uerr as i64;
        return;
    }
    let path = util::content(&pathbuf);
    if path.is_empty() {
        *ret = -(abi::ENOENT as i64);
        return;
    }
    let mut logical = [0u8; ZD_MAX_PATH];
    let mut have_logical = false;
    {
        let mut raw = [0u8; ZD_MAX_PATH];
        if resolve::guest_abs_for_at(abi::AT_FDCWD, Some(path), &mut raw) == 0
            && util::zlex_norm(util::content(&raw), &mut logical) == 0
        {
            have_logical = true;
        }
    }
    let mut fd: i64 = -(abi::ELOOP as i64);
    for _attempt in 0..8 {
        let mut dfd = -1i32;
        let mut owned = 0i32;
        let mut ro = 0i32;
        let mut name = [0u8; 256];
        let rr = resolve::resolve_at(
            abi::AT_FDCWD,
            Some(path),
            true,
            &mut dfd,
            Some(&mut owned),
            &mut name,
            Some(&mut ro),
        );
        if rr != 0 {
            fd = rr as i64;
            break;
        }
        if ro != 0 {
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            fd = -(abi::EACCES as i64);
            break;
        }
        let mut retry = 0i32;
        let orr = resolve::open_final_atomic(
            dfd,
            util::content(&name),
            abi::O_RDONLY | abi::O_DIRECTORY | abi::O_CLOEXEC,
            0,
            true,
            &mut retry,
        );
        if owned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
        }
        if retry != 0 || orr == -(abi::ELOOP as i64) {
            continue;
        }
        if orr < 0 {
            fd = orr as i32 as i64;
            break;
        }
        fd = orr;
        break;
    }
    if fd < 0 {
        *ret = fd;
        return;
    }
    let cr = sys::gate6(m::NR_FCHDIR, fd, 0, 0, 0, 0, 0);
    let _ = sys::gate6(m::NR_CLOSE, fd, 0, 0, 0, 0, 0);
    if cr == 0 {
        let mut updated = false;
        let mut real = [0u8; ZD_MAX_PATH];
        let gr = sys::gate6(
            m::NR_GETCWD,
            real.as_mut_ptr() as i64,
            real.len() as i64,
            0,
            0,
            0,
            0,
        );
        if gr >= 0 {
            let mut guest = [0u8; ZD_MAX_PATH];
            if resolve::host_path_to_guest(util::content(&real), &mut guest) == 0 {
                let mut cwd = sys::guest_cwd_mut();
                let _ = util::zscpy(&mut cwd, util::content(&guest));
                updated = true;
            }
        }
        if !updated {
            let mut cwd = sys::guest_cwd_mut();
            if !have_logical || util::zscpy(&mut cwd, util::content(&logical)) != 0 {
                let _ = util::zscpy(&mut cwd, b"/");
            }
        }
    }
    *ret = cr;
}

/// C `__NR_getcwd` 分支（zd_sv.c:9389-9422）。
fn getcwd_dispatch(r: usize) {
    let ubuf = sys::regs_get(r, 0) as usize;
    let usize_ = sys::regs_get(r, 1) as usize;
    let mut tmp = [0u8; 2048];
    let mut rewritten = [0u8; 2048];
    let gr = sys::gate6(
        m::NR_GETCWD,
        tmp.as_mut_ptr() as i64,
        tmp.len() as i64,
        0,
        0,
        0,
        0,
    );
    if gr < 0 {
        if gr != -(abi::ENOSYS as i64) {
            sys::regs_set(r, 0, gr as u64);
            return;
        }
        // Outer seccomp filter traps the host getcwd syscall; serve the
        // tracked logical guest cwd instead of failing the guest.
        let cwd = sys::guest_cwd();
        getcwd_write(r, ubuf, usize_, cwd);
        return;
    }
    if resolve::host_path_to_guest(util::content(&tmp), &mut rewritten) == 0 {
        getcwd_write(r, ubuf, usize_, util::content(&rewritten));
        return;
    }
    // Host cwd is outside rootfs/binds: never leak the host path.
    let cwd = sys::guest_cwd();
    getcwd_write(r, ubuf, usize_, cwd);
}

fn getcwd_write(r: usize, ubuf: usize, usize_: usize, out: &[u8]) {
    let ol = out.len() + 1;
    if ubuf == 0 {
        sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
        return;
    }
    if ol > usize_ {
        sys::regs_set(r, 0, -(abi::ERANGE as i64) as u64);
        return;
    }
    let mut all = [0u8; 2049];
    all[..out.len()].copy_from_slice(out);
    all[out.len()] = 0;
    if userptr::user_write(ubuf, &all[..ol]) != 0 {
        sys::regs_set(r, 0, -(abi::EFAULT as i64) as u64);
    } else {
        // The getcwd syscall ABI returns the length including the NUL.
        sys::regs_set(r, 0, ol as u64);
    }
}

/// C openat/newfstatat/readlinkat/statx/faccessat/faccessat2 家族分支
/// （zd_sv.c:9424-9770）。
fn openat_family_dispatch(_uc: usize, r: usize, nr: i64, ret: &mut i64) {
    let mut pathbuf = [0u8; ZD_MAX_PATH];
    let uerr = userptr::user_strcpy(&mut pathbuf, sys::regs_get(r, 1) as usize);
    if uerr != 0 {
        *ret = uerr as i64;
        return;
    }
    let mut path: &[u8] = util::content(&pathbuf);
    let mut empty_fd_op = false;
    if path.is_empty() {
        if nr == m::NR_NEWFSTATAT && (sys::regs_get(r, 3) & m::AT_EMPTY_PATH as u64) != 0 {
            empty_fd_op = true;
        } else if nr == m::NR_STATX && (sys::regs_get(r, 2) & m::AT_EMPTY_PATH as u64) != 0 {
            empty_fd_op = true;
        } else if nr == m::NR_FACCESSAT2 && (sys::regs_get(r, 3) & m::AT_EMPTY_PATH as u64) != 0 {
            empty_fd_op = true;
        }
    }
    if empty_fd_op {
        let fd = sys::regs_get(r, 0) as i32;
        if sys::vseat_configured()
            && vseat::fd_is_seat(fd) != 0
            && (nr == m::NR_NEWFSTATAT || nr == m::NR_STATX)
        {
            if !sys::vseat_active_ok() {
                *ret = -(abi::EIO as i64);
                return;
            }
            if nr == m::NR_NEWFSTATAT {
                let mut st = abi::Stat::zeroed();
                vseat::fill_fake_stat(&mut st);
                *ret = if userptr::user_write(sys::regs_get(r, 2) as usize, sys::bytes_of(&st)) == 0 {
                    0
                } else {
                    -(abi::EFAULT as i64)
                };
            } else {
                let mut sx = abi::VseatStatx::zeroed();
                vseat::fill_fake_statx(&mut sx);
                *ret = if userptr::user_write(sys::regs_get(r, 4) as usize, sys::bytes_of(&sx)) == 0 {
                    0
                } else {
                    -(abi::EFAULT as i64)
                };
            }
            return;
        }
        let fdok = fd == abi::AT_FDCWD
            || (fd >= 0 && !sys::is_internal_fd(fd) && sys::zfd_alive(fd));
        *ret = if fdok {
            sys::gate6(
                nr,
                sys::regs_get(r, 0) as i64,
                path.as_ptr() as i64,
                sys::regs_get(r, 2) as i64,
                sys::regs_get(r, 3) as i64,
                sys::regs_get(r, 4) as i64,
                sys::regs_get(r, 5) as i64,
            )
        } else {
            -(abi::EBADF as i64)
        };
        if nr == m::NR_NEWFSTATAT {
            *ret = identity::fixup_stat_result(nr, *ret, sys::regs_get(r, 2));
        } else if nr == m::NR_STATX {
            *ret = identity::fixup_stat_result(nr, *ret, sys::regs_get(r, 4));
        }
        return;
    }
    /* T35 A vseat virtual tty identity / path contract. Handled before
     * the generic proc-fd and fast-path resolvers so /dev/pts/0,
     * /dev/tty and /proc/self/fd/<seat> never leak host paths. */
    if sys::vseat_configured() && !path.is_empty() {
        let mut vnorm = [0u8; ZD_MAX_PATH];
        if vseat::guest_norm(sys::regs_get(r, 0) as i32, path, &mut vnorm) == 0 {
            let vn = util::content(&vnorm);
            let is_pts0 = util::zscmp(vn, abi::ZD_VSEAT_TTY_PATH) == 0;
            let is_devtty = util::zscmp(vn, b"/dev/tty") == 0;
            let is_tty_node = is_pts0 || is_devtty;
            if nr == m::NR_OPENAT && is_tty_node {
                *ret = vseat::open_seat_stream(sys::regs_get(r, 2) as i32);
                return;
            }
            if (nr == m::NR_NEWFSTATAT || nr == m::NR_STATX) && is_tty_node {
                if !sys::vseat_active_ok() {
                    *ret = -(abi::EIO as i64);
                    return;
                }
                if nr == m::NR_NEWFSTATAT {
                    let mut st = abi::Stat::zeroed();
                    vseat::fill_fake_stat(&mut st);
                    *ret = if userptr::user_write(sys::regs_get(r, 2) as usize, sys::bytes_of(&st)) == 0 {
                        0
                    } else {
                        -(abi::EFAULT as i64)
                    };
                } else {
                    let mut sx = abi::VseatStatx::zeroed();
                    vseat::fill_fake_statx(&mut sx);
                    *ret = if userptr::user_write(sys::regs_get(r, 4) as usize, sys::bytes_of(&sx)) == 0 {
                        0
                    } else {
                        -(abi::EFAULT as i64)
                    };
                }
                return;
            }
            if (nr == m::NR_FACCESSAT || nr == m::NR_FACCESSAT2) && is_tty_node {
                if !sys::vseat_active_ok() {
                    *ret = -(abi::EIO as i64);
                    return;
                }
                let mode = sys::regs_get(r, 2) as i32;
                if mode & !((m::R_OK | m::W_OK | m::X_OK) as i32) != 0 {
                    *ret = -(abi::EINVAL as i64);
                } else if mode & m::X_OK as i32 != 0 {
                    *ret = -(abi::EACCES as i64);
                } else {
                    *ret = 0;
                }
                return;
            }
            if nr == m::NR_READLINKAT && is_tty_node {
                *ret = -(abi::EINVAL as i64);
                return;
            }
            let mut pvfd = -1i32;
            if resolve::proc_fd_guest_path_parse(vn, &mut pvfd) != 0 {
                if nr == m::NR_OPENAT && vseat::fd_is_seat(pvfd) != 0 {
                    let oflags = sys::regs_get(r, 2) as i32;
                    let mut ofollow = (oflags & abi::O_NOFOLLOW) == 0;
                    if (oflags & (abi::O_CREAT | abi::O_EXCL)) == (abi::O_CREAT | abi::O_EXCL) {
                        ofollow = false;
                    }
                    if !ofollow {
                        *ret = -(abi::ELOOP as i64);
                        return;
                    }
                    *ret = vseat::open_seat_stream(oflags);
                    return;
                }
                let mut follow_flag = true;
                if nr == m::NR_NEWFSTATAT {
                    follow_flag = (sys::regs_get(r, 3) & m::AT_SYMLINK_NOFOLLOW as u64) == 0;
                } else if nr == m::NR_STATX {
                    follow_flag = (sys::regs_get(r, 2) & m::AT_SYMLINK_NOFOLLOW as u64) == 0;
                }
                if (nr == m::NR_NEWFSTATAT || nr == m::NR_STATX) && follow_flag && vseat::fd_is_seat(pvfd) != 0 {
                    if !sys::vseat_active_ok() {
                        *ret = -(abi::EIO as i64);
                        return;
                    }
                    if nr == m::NR_NEWFSTATAT {
                        let mut st = abi::Stat::zeroed();
                        vseat::fill_fake_stat(&mut st);
                        *ret = if userptr::user_write(sys::regs_get(r, 2) as usize, sys::bytes_of(&st)) == 0 {
                            0
                        } else {
                            -(abi::EFAULT as i64)
                        };
                    } else {
                        let mut sx = abi::VseatStatx::zeroed();
                        vseat::fill_fake_statx(&mut sx);
                        *ret = if userptr::user_write(sys::regs_get(r, 4) as usize, sys::bytes_of(&sx)) == 0 {
                            0
                        } else {
                            -(abi::EFAULT as i64)
                        };
                    }
                    return;
                }
            }
        }
    }
    if (nr == m::NR_READLINKAT || nr == m::NR_OPENAT) && !path.is_empty() {
        let mut pview = [0u8; ZD_MAX_PATH];
        let mut pnorm = [0u8; ZD_MAX_PATH];
        let mut pvfd = -1i32;
        let mut pvok = false;
        if resolve::guest_abs_for_at(sys::regs_get(r, 0) as i32, Some(path), &mut pview) == 0
            && util::proc_lex_trim_dots(util::content(&pview), &mut pnorm) == 0
        {
            pvok = resolve::proc_fd_guest_path_parse(util::content(&pnorm), &mut pvfd) != 0;
        }
        if pvok {
            if nr == m::NR_READLINKAT {
                *ret = resolve::proc_fd_readlink_view(pvfd, sys::regs_get(r, 2) as usize, sys::regs_get(r, 3) as usize);
                return;
            }
            if sys::is_internal_fd(pvfd) || !sys::zfd_alive(pvfd) {
                *ret = -(abi::ENOENT as i64);
                return;
            }
            // openat on /proc/self/fd/<n>: for followed opens translate the
            // magic-link host path back to its guest path and run the
            // existing guest resolution chain.
            let oflags = sys::regs_get(r, 2) as i32;
            let mut ofollow = (oflags & abi::O_NOFOLLOW) == 0;
            if (oflags & (abi::O_CREAT | abi::O_EXCL)) == (abi::O_CREAT | abi::O_EXCL) {
                ofollow = false;
            }
            if ofollow {
                let mut raw = [0u8; ZD_MAX_PATH];
                let mut view = [0u8; ZD_MAX_PATH];
                let fr = resolve::fd_to_host_path(pvfd, &mut raw);
                if fr != 0 {
                    *ret = fr as i64;
                    return;
                }
                let mut vpath = 0i32;
                let mut vdel = 0i32;
                let tr = resolve::proc_fd_target_to_guest(
                    util::content(&raw),
                    &mut view,
                    Some(&mut vpath),
                    Some(&mut vdel),
                );
                if tr != 0 {
                    *ret = tr as i64;
                    return;
                }
                if vpath == 0 {
                    *ret = -(abi::ENXIO as i64);
                    return;
                }
                if vdel != 0 {
                    *ret = -(abi::ENOENT as i64);
                    return;
                }
                if util::zscpy(&mut pathbuf, util::content(&view)) != 0 {
                    *ret = -(abi::ENAMETOOLONG as i64);
                    return;
                }
                path = util::content(&pathbuf);
            }
        }
    }
    // v2 热路径：简单绝对路径直接尝试一次内核 openat2；失败/符号链接等
    // 回退原有 resolve_at()，不改变语义与错误码。
    if nr == m::NR_OPENAT {
        if let Some(ffd) = fastpath::fast_open_simple(
            path,
            sys::regs_get(r, 2) as i32,
            sys::regs_get(r, 3),
        ) {
            *ret = ffd;
            return;
        }
    } else if nr == m::NR_NEWFSTATAT {
        let stat_follow = (sys::regs_get(r, 3) & m::AT_SYMLINK_NOFOLLOW as u64) == 0;
        if let Some(fret) = fastpath::fast_stat_simple(
            path,
            stat_follow,
            sys::regs_get(r, 3) as i64,
            sys::regs_get(r, 2) as usize,
        ) {
            *ret = fret;
            return;
        }
    } else if nr == m::NR_READLINKAT {
        if let Some(rret) = fastpath::fast_readlink_simple(
            path,
            sys::regs_get(r, 2) as usize,
            sys::regs_get(r, 3) as usize,
        ) {
            *ret = rret;
            return;
        }
    }
    let mut follow = true;
    if nr == m::NR_OPENAT {
        follow = (sys::regs_get(r, 2) & abi::O_NOFOLLOW as u64) == 0;
        if (sys::regs_get(r, 2) & (abi::O_CREAT | abi::O_EXCL) as u64)
            == (abi::O_CREAT | abi::O_EXCL) as u64
        {
            // O_EXCL disables following a final symlink; resolve the
            // parent only and let the final component check fail EEXIST.
            follow = false;
        }
    } else if nr == m::NR_NEWFSTATAT {
        follow = (sys::regs_get(r, 3) & m::AT_SYMLINK_NOFOLLOW as u64) == 0;
    } else if nr == m::NR_READLINKAT {
        follow = false;
    } else if nr == m::NR_STATX {
        follow = (sys::regs_get(r, 2) & m::AT_SYMLINK_NOFOLLOW as u64) == 0;
    } else if nr == m::NR_FACCESSAT2 {
        follow = (sys::regs_get(r, 3) & m::AT_SYMLINK_NOFOLLOW as u64) == 0;
    }
    let attempts = if follow { 8 } else { 1 };
    *ret = -(abi::ENOENT as i64);
    for _attempt in 0..attempts {
        let mut dfd = -1i32;
        let mut owned = 0i32;
        let mut ro = 0i32;
        let mut name = [0u8; 256];
        let rr = resolve::resolve_at(
            sys::regs_get(r, 0) as i32,
            Some(path),
            follow,
            &mut dfd,
            Some(&mut owned),
            &mut name,
            Some(&mut ro),
        );
        if rr != 0 {
            *ret = rr as i64;
            break;
        }
        if nr == m::NR_READLINKAT {
            let mut vret: i64 = -(abi::ENOENT as i64);
            let mut magic_fd = -1i32;
            let nm = util::content(&name);
            let maybe_vlink =
                util::zscmp(nm, b"exe") == 0 || util::zscmp(nm, b"cwd") == 0 || util::zscmp(nm, b"root") == 0;
            if maybe_vlink
                && resolve::proc_virtual_readlink_try(
                    dfd,
                    nm,
                    sys::regs_get(r, 2) as usize,
                    sys::regs_get(r, 3) as usize,
                    &mut vret,
                ) != 0
            {
                *ret = vret;
            } else if resolve::proc_fd_dir_path_comp_is_magic(dfd, nm, Some(&mut magic_fd)) != 0 {
                *ret = resolve::proc_fd_readlink_view(
                    magic_fd,
                    sys::regs_get(r, 2) as usize,
                    sys::regs_get(r, 3) as usize,
                );
            } else {
                *ret = sys::gate5(
                    m::NR_READLINKAT,
                    dfd as i64,
                    nm.as_ptr() as i64,
                    sys::regs_get(r, 2) as i64,
                    sys::regs_get(r, 3) as i64,
                );
            }
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            break;
        }
        if nr == m::NR_OPENAT && !follow {
            if ro != 0 && crate::policy::open_flags_need_write(sys::regs_get(r, 2) as i32) != 0 {
                *ret = -(abi::EACCES as i64);
            } else if (sys::regs_get(r, 2) & (abi::O_CREAT | abi::O_EXCL) as u64)
                == (abi::O_CREAT | abi::O_EXCL) as u64
                && resolve::final_is_symlink_at(dfd, util::content(&name)) != 0
            {
                *ret = -(abi::EEXIST as i64);
            } else {
                *ret = sys::gate5(
                    m::NR_OPENAT,
                    dfd as i64,
                    util::content(&name).as_ptr() as i64,
                    sys::regs_get(r, 2) as i64,
                    sys::regs_get(r, 3) as i64,
                );
            }
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            break;
        }
        if nr == m::NR_OPENAT && follow {
            if ro != 0 && crate::policy::open_flags_need_write(sys::regs_get(r, 2) as i32) != 0 {
                *ret = -(abi::EACCES as i64);
                if owned != 0 {
                    let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
                }
                break;
            }
            let mut retry = 0i32;
            let ofd = resolve::open_final_atomic(
                dfd,
                util::content(&name),
                sys::regs_get(r, 2) as i32,
                sys::regs_get(r, 3),
                true,
                &mut retry,
            );
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            if retry != 0 || ofd == -(abi::ELOOP as i64) {
                continue;
            }
            *ret = ofd;
            break;
        }
        if follow {
            let mut pfd = -1i32;
            let pin = resolve::open_pinned_final(dfd, util::content(&name), &mut pfd);
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            if pin == -(abi::EAGAIN as i32) {
                continue;
            }
            if pin != 0 {
                *ret = pin as i64;
                break;
            }
            let mut host = [0u8; ZD_MAX_PATH];
            let pr = resolve::fd_proc_path(pfd, &mut host);
            if pr != 0 {
                *ret = pr as i64;
            } else {
                let h = util::content(&host);
                let hp = h.as_ptr() as i64;
                if nr == m::NR_NEWFSTATAT {
                    *ret = sys::gate5(
                        m::NR_NEWFSTATAT,
                        abi::AT_FDCWD as i64,
                        hp,
                        sys::regs_get(r, 2) as i64,
                        (sys::regs_get(r, 3)
                            & !(m::AT_SYMLINK_NOFOLLOW as u64)
                            & !(m::AT_EMPTY_PATH as u64)) as i64,
                    );
                } else if nr == m::NR_STATX {
                    *ret = sys::gate6(
                        m::NR_STATX,
                        abi::AT_FDCWD as i64,
                        hp,
                        (sys::regs_get(r, 2)
                            & !(m::AT_SYMLINK_NOFOLLOW as u64)
                            & !(m::AT_EMPTY_PATH as u64)) as i64,
                        sys::regs_get(r, 3) as i64,
                        sys::regs_get(r, 4) as i64,
                        0,
                    );
                } else if nr == m::NR_FACCESSAT {
                    *ret = sys::gate6(
                        m::NR_FACCESSAT,
                        abi::AT_FDCWD as i64,
                        hp,
                        sys::regs_get(r, 2) as i64,
                        0,
                        0,
                        0,
                    );
                } else {
                    *ret = sys::gate6(
                        m::NR_FACCESSAT2,
                        abi::AT_FDCWD as i64,
                        hp,
                        sys::regs_get(r, 2) as i64,
                        (sys::regs_get(r, 3)
                            & !(m::AT_SYMLINK_NOFOLLOW as u64)
                            & !(m::AT_EMPTY_PATH as u64)) as i64,
                        0,
                        0,
                    );
                }
            }
            let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
            break;
        }
        // follow == 0 (non-openat): final component is intentionally not
        // followed; dfd is pinned so only the final component can race.
        let np = util::content(&name);
        if nr == m::NR_NEWFSTATAT {
            *ret = sys::gate5(
                m::NR_NEWFSTATAT,
                dfd as i64,
                np.as_ptr() as i64,
                sys::regs_get(r, 2) as i64,
                sys::regs_get(r, 3) as i64,
            );
        } else if nr == m::NR_STATX {
            *ret = sys::gate6(
                m::NR_STATX,
                dfd as i64,
                np.as_ptr() as i64,
                sys::regs_get(r, 2) as i64,
                sys::regs_get(r, 3) as i64,
                sys::regs_get(r, 4) as i64,
                0,
            );
        } else if nr == m::NR_FACCESSAT {
            *ret = sys::gate6(
                m::NR_FACCESSAT,
                dfd as i64,
                np.as_ptr() as i64,
                sys::regs_get(r, 2) as i64,
                0,
                0,
                0,
            );
        } else {
            *ret = sys::gate6(
                m::NR_FACCESSAT2,
                dfd as i64,
                np.as_ptr() as i64,
                sys::regs_get(r, 2) as i64,
                sys::regs_get(r, 3) as i64,
                0,
                0,
            );
        }
        if owned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
        }
        break;
    }
    if nr == m::NR_NEWFSTATAT {
        *ret = identity::fixup_stat_result(nr, *ret, sys::regs_get(r, 2));
    } else if nr == m::NR_STATX {
        *ret = identity::fixup_stat_result(nr, *ret, sys::regs_get(r, 4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syscall_err_matches_c() {
        assert_eq!(syscall_err(-2), -2);
        assert_eq!(syscall_err(0), 0);
        assert_eq!(syscall_err(42), 0);
    }

    #[test]
    fn close_range_flags_fail_closed_on_host_stubs() {
        // 未知 flags 直接 -EINVAL（先于任何 gate6 调用）。
        assert_eq!(close_range_skip_internal(0, 10, 0xdead), -(abi::EINVAL as i64));
        // host 桩 gate6 返回 -ENOSYS：透传 first>last 分支。
        assert_eq!(close_range_skip_internal(3, 2, 0), -(abi::ENOSYS as i64));
    }

    #[test]
    fn sigsys_bit_layout() {
        assert_eq!(sigsys_bit(), 1u64 << 30); // aarch64 SIGSYS=31
    }
}
