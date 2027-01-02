// 证道终端第一方原型 · zd_sv M5 filter（seccomp BPF 安装，fail-closed KILL_PROCESS）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:9982-10131（install_filter）。程序布局/跳转回填/ trapped 表
// 与 C 逐项一致；arch 失配 fail-closed；仅 aarch64 目标有效。

use crate::m5abi as m;
use crate::state;
use crate::sys;

/// C `struct sock_filter`（BPF 指令，8 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
struct SockFilter {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

const _: () = assert!(core::mem::size_of::<SockFilter>() == 8);

/// C `struct sock_fprog`（{ u16 len; sock_filter* filter; }，16 字节）。
#[repr(C)]
struct SockFprog {
    len: u16,
    filter: *mut SockFilter,
}

const _: () = assert!(core::mem::size_of::<SockFprog>() == 16);

fn ld_abs(k: u32) -> SockFilter {
    SockFilter { code: (m::BPF_LD | m::BPF_W | m::BPF_ABS) as u16, jt: 0, jf: 0, k }
}
fn jeq(k: u32) -> SockFilter {
    SockFilter { code: (m::BPF_JMP | m::BPF_JEQ | m::BPF_K) as u16, jt: 0, jf: 0, k }
}
fn jge(jt: u8, k: u32) -> SockFilter {
    SockFilter { code: (m::BPF_JMP | m::BPF_JGE | m::BPF_K) as u16, jt, jf: 0, k }
}
fn jset(k: u32) -> SockFilter {
    SockFilter { code: (m::BPF_JMP | m::BPF_JSET | m::BPF_K) as u16, jt: 0, jf: 0, k }
}
fn ret(k: u32) -> SockFilter {
    SockFilter { code: (m::BPF_RET | m::BPF_K) as u16, jt: 0, jf: 0, k }
}

// trapped 表：C 79 项（aarch64：含 io_pgetevents、setsid；无 vfork/dup2）。
const TRAPPED: [i64; 85] = [
        m::NR_OPENAT, m::NR_NEWFSTATAT, m::NR_READLINKAT, m::NR_STATX,
        m::NR_FACCESSAT, m::NR_FACCESSAT2, m::NR_UNLINKAT, m::NR_MKDIRAT,
        m::NR_MKNODAT, m::NR_FCHMODAT, m::NR_FCHMODAT2, m::NR_FCHOWNAT,
        m::NR_UTIMENSAT, m::NR_SYMLINKAT, m::NR_RENAMEAT, m::NR_RENAMEAT2,
        m::NR_LINKAT, m::NR_CHDIR, m::NR_FCHDIR, m::NR_GETCWD, m::NR_EXECVE, m::NR_EXECVEAT,
        m::NR_RT_SIGACTION, m::NR_RT_SIGPROCMASK, m::NR_RT_SIGRETURN, m::NR_CLONE3,
        m::NR_RT_SIGSUSPEND, m::NR_RT_SIGTIMEDWAIT, m::NR_PPOLL,
        m::NR_PSELECT6, m::NR_EPOLL_PWAIT, m::NR_EPOLL_PWAIT2,
        m::NR_IO_PGETEVENTS_DEFINED,
        m::NR_OPENAT2, m::NR_STATFS, m::NR_INOTIFY_ADD_WATCH,
        m::NR_BIND, m::NR_CONNECT, m::NR_GETSOCKNAME, m::NR_GETPEERNAME,
        m::NR_TRUNCATE, m::NR_SETXATTR, m::NR_LSETXATTR, m::NR_GETXATTR,
        m::NR_LGETXATTR, m::NR_LISTXATTR, m::NR_LLISTXATTR, m::NR_REMOVEXATTR,
        m::NR_LREMOVEXATTR, m::NR_SENDTO, m::NR_SENDMSG, m::NR_SENDMMSG,
        m::NR_RECVFROM, m::NR_RECVMSG, m::NR_RECVMMSG,
        m::NR_ACCEPT, m::NR_ACCEPT4,
        m::NR_OPEN_TREE, m::NR_IO_URING_SETUP, m::NR_IO_URING_ENTER,
        m::NR_PIDFD_GETFD, m::NR_SET_ROBUST_LIST,
        m::NR_FSTATFS, m::NR_FCHMOD, m::NR_FCHOWN, m::NR_FTRUNCATE,
        m::NR_FSETXATTR, m::NR_FREMOVEXATTR,
        m::NR_CLOSE, m::NR_CLOSE_RANGE, m::NR_DUP, m::NR_DUP3, m::NR_FCNTL,
        m::NR_FSTAT, m::NR_IOCTL,
        m::NR_SETSID,
        m::NR_READ, m::NR_READV, m::NR_WRITE, m::NR_WRITEV,
        m::NR_GETDENTS64,
        m::NR_EXIT, m::NR_EXIT_GROUP, m::NR_TIMER_CREATE, m::NR_TIMER_DELETE,
    ];

// identity syscall 表（仅 ZD_SV_FAKE_ROOT=1 时挂入 filter）。
// NR_UNAME：fake-root 下把 uname(2) 的 nodename 改写为 guest hostname（zhengdao）。
// NR_GETGROUPS：fake-root 下只返回补充组 gid 0，不泄露宿主补充组列表。
const TRAPPED_IDENTITY: [i64; 21] = [
            m::NR_GETUID, m::NR_GETEUID, m::NR_GETGID, m::NR_GETEGID,
            m::NR_GETRESUID, m::NR_GETRESGID,
            m::NR_SETUID, m::NR_SETGID, m::NR_SETREUID, m::NR_SETREGID,
            m::NR_SETRESUID, m::NR_SETRESGID, m::NR_SETGROUPS, m::NR_CAPSET,
            m::NR_FSTAT, m::NR_GETSOCKOPT,
            m::NR_CHROOT, m::NR_SETHOSTNAME, m::NR_SETDOMAINNAME,
            m::NR_UNAME, m::NR_GETGROUPS,
        ];

/// C `install_filter`（zd_sv.c:9982）。
pub fn install_filter() -> i32 {
    let gs = sys::addr_gate_start();
    let ge = sys::addr_gate_end();
    let gate_lo = gs as u32;
    let gate_hi = (gs >> 32) as u32;
    let gate_end_lo = ge as u32;

    if (gs >> 32) != ((ge - 1) >> 32) || gate_end_lo <= gate_lo {
        return -1;
    }

    let mut filter = [SockFilter { code: 0, jt: 0, jf: 0, k: 0 }; 192];
    let mut n = 0usize;
    let mut ntrap = 0usize;
    let mut trap_jeq = [0usize; 192];

    // 跳转回填索引必须指向 JEQ/JGE 指令本身（与 C install_filter 的 n++ 口径一致），
    // normal_ld_nr 指向 ld_abs(nr) 而非其前的 ret(ALLOW)。
    filter[n] = ld_abs(m::OFF_SECCOMP_DATA_ARCH as u32);
    n += 1;
    let arch_jeq = n;
    filter[n] = jeq(m::AUDIT_ARCH_AARCH64 as u32);
    n += 1;
    filter[n] = ld_abs((m::OFF_SECCOMP_DATA_IP + 4) as u32);
    n += 1;
    let gate_hi_jeq = n;
    filter[n] = jeq(gate_hi);
    n += 1;
    filter[n] = ld_abs(m::OFF_SECCOMP_DATA_IP as u32);
    n += 1;
    let gate_lo_jge = n;
    filter[n] = jge(0, gate_lo);
    n += 1;
    filter[n] = jge(1, gate_end_lo);
    n += 1;
    let _gate_allow = n;
    filter[n] = ret(m::SECCOMP_RET_ALLOW as u32);
    n += 1;
    let normal_ld_nr = n;
    filter[n] = ld_abs(m::OFF_SECCOMP_DATA_NR as u32);
    n += 1;
    for t in TRAPPED.iter() {
        if n >= filter.len() || ntrap >= trap_jeq.len() {
            return -1;
        }
        trap_jeq[ntrap] = n;
        ntrap += 1;
        filter[n] = jeq(*t as u32);
        n += 1;
    }
    if state::FAKE_ROOT.load(core::sync::atomic::Ordering::Relaxed) != 0 {
        // Identity syscalls are trapped only when ZD_SV_FAKE_ROOT=1.
        for t in TRAPPED_IDENTITY.iter() {
            if n >= filter.len() || ntrap >= trap_jeq.len() {
                return -1;
            }
            trap_jeq[ntrap] = n;
            ntrap += 1;
            filter[n] = jeq(*t as u32);
            n += 1;
        }
    }
    // Legacy clone: only vfork-style (CLONE_VFORK) creation is trapped.
    let clone_jeq = n;
    filter[n] = jeq(m::NR_CLONE as u32);
    n += 1;
    filter[n] = ld_abs(m::OFF_SECCOMP_DATA_ARGS0 as u32);
    n += 1;
    let clone_vfork_js = n;
    filter[n] = jset(m::CLONE_VFORK as u32);
    n += 1;
    let trap_idx = n;
    filter[n] = ret(m::SECCOMP_RET_TRAP as u32);
    n += 1;
    let allow2_idx = n;
    filter[n] = ret(m::SECCOMP_RET_ALLOW as u32);
    n += 1;
    let kill_idx = n;
    filter[n] = ret(m::SECCOMP_RET_KILL_PROCESS as u32);
    n += 1;

    // Any arch mismatch must fail closed: no translation table exists for a
    // foreign ABI, so never fall through to ALLOW.
    // BPF 的 jt/jf 是 u8；相对偏移超过 255 会被截断成错误跳转目标，超限即 fail-closed。
    fn rel8(from: usize, to: usize) -> Option<u8> {
        let d = to.checked_sub(from + 1)?;
        if d <= u8::MAX as usize {
            Some(d as u8)
        } else {
            None
        }
    }
    let Some(k) = rel8(arch_jeq, kill_idx) else { return -1 };
    filter[arch_jeq].jf = k;
    let Some(k) = rel8(gate_hi_jeq, normal_ld_nr) else { return -1 };
    filter[gate_hi_jeq].jf = k;
    let Some(k) = rel8(gate_lo_jge, normal_ld_nr) else { return -1 };
    filter[gate_lo_jge].jf = k;
    for i in 0..ntrap {
        let Some(k) = rel8(trap_jeq[i], trap_idx) else { return -1 };
        filter[trap_jeq[i]].jt = k;
    }
    let Some(k) = rel8(clone_jeq, allow2_idx) else { return -1 };
    filter[clone_jeq].jf = k;
    let Some(k) = rel8(clone_vfork_js, trap_idx) else { return -1 };
    filter[clone_vfork_js].jt = k;
    let Some(k) = rel8(clone_vfork_js, allow2_idx) else { return -1 };
    filter[clone_vfork_js].jf = k;

    let mut prog = SockFprog { len: n as u16, filter: filter.as_mut_ptr() };
    if sys::gate6(m::NR_PRCTL, m::PR_SET_NO_NEW_PRIVS as i64, 1, 0, 0, 0, 0) != 0 {
        return -1;
    }
    if sys::gate6(
        m::NR_PRCTL,
        m::PR_SET_SECCOMP as i64,
        m::SECCOMP_MODE_FILTER as i64,
        &mut prog as *mut SockFprog as i64,
        0,
        0,
        0,
    ) != 0
    {
        return -1;
    }
    state::FILTER_READY.store(1, core::sync::atomic::Ordering::Relaxed);
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bpf_layout_and_trapped_count() {
        assert_eq!(core::mem::size_of::<SockFilter>(), 8);
        assert_eq!(core::mem::size_of::<SockFprog>(), 16);
        // trapped 表：C 79 项（aarch64：含 io_pgetevents、setsid；无 vfork/dup2）。
        assert_eq!(TRAPPED.len(), 85);
        // identity 表：C 19 项 + NR_UNAME（fake-root uname nodename 改写）+ NR_GETGROUPS。
        assert_eq!(TRAPPED_IDENTITY.len(), 21);
        assert!(TRAPPED_IDENTITY.contains(&m::NR_UNAME));
        assert!(TRAPPED_IDENTITY.contains(&m::NR_GETGROUPS));
        // 指令预算：前缀 9 条 + 每项 trap 一条 jeq + clone 段 6 条 ≤ 192 槽；
        // 最远跳转 ≤ 255（BPF jt/jf 为 u8）。加 trap 条目时若超限 install_filter 返回 -1。
        let insns = 9 + TRAPPED.len() + TRAPPED_IDENTITY.len() + 6;
        assert!(insns <= 192, "BPF 指令预算超限: {insns} > 192");
        assert!(insns - 1 <= u8::MAX as usize);
    }
}
