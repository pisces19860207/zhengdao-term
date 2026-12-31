// 证道终端第一方原型 · zd_sv M5 identity（fake-root 虚拟身份）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:4907-5086（identity_zero_guest_u32 / getresx /
// fixup_stat_result / validate_setgroups / validate_capset / fd_is_unix /
// getsockopt / fstat_guest）。仅 ZD_SV_FAKE_ROOT=1 时可达（filter 表在开关
// 关闭时不挂 identity syscall）。不改宿主凭证/文件/UTS。

use crate::abi;
use crate::m5abi as m;
use crate::state;
use crate::sys;
use crate::userptr;
use crate::vseat;
use core::sync::atomic::Ordering;

/// C `identity_zero_guest_u32`（zd_sv.c:4907）。
pub fn zero_guest_u32(base: usize, off: usize) -> i32 {
    if base != 0 && base > usize::MAX - off {
        return -(abi::EFAULT as i32);
    }
    let zero = 0u32;
    if userptr::user_write(base + off, &zero.to_le_bytes()) != 0 {
        return -(abi::EFAULT as i32);
    }
    0
}

/// C `identity_getresx`（zd_sv.c:4918）：getresuid/getresgid 虚拟全零。
pub fn getresx(p0: i64, p1: i64, p2: i64) -> i64 {
    if p0 == 0 || p1 == 0 || p2 == 0 {
        return -(abi::EFAULT as i64);
    }
    let zero = 0u32;
    if userptr::user_write(p0 as usize, &zero.to_le_bytes()) != 0
        || userptr::user_write(p1 as usize, &zero.to_le_bytes()) != 0
        || userptr::user_write(p2 as usize, &zero.to_le_bytes()) != 0
    {
        return -(abi::EFAULT as i64);
    }
    0
}

/// C `identity_fixup_stat_result`（zd_sv.c:4930）：stat/statx 成功后清 uid/gid。
pub fn fixup_stat_result(nr: i64, ret: i64, guest_ptr: u64) -> i64 {
    if state::FAKE_ROOT.load(Ordering::Relaxed) == 0 || ret != 0 {
        return ret;
    }
    if nr == m::NR_NEWFSTATAT {
        if zero_guest_u32(guest_ptr as usize, m::OFF_STAT_UID as usize) != 0
            || zero_guest_u32(guest_ptr as usize, m::OFF_STAT_GID as usize) != 0
        {
            return -(abi::EFAULT as i64);
        }
    } else if nr == m::NR_STATX {
        if zero_guest_u32(guest_ptr as usize, m::OFF_STATX_UID as usize) != 0
            || zero_guest_u32(guest_ptr as usize, m::OFF_STATX_GID as usize) != 0
        {
            return -(abi::EFAULT as i64);
        }
    }
    ret
}

/// C `identity_validate_setgroups`（zd_sv.c:4951）。
pub fn validate_setgroups(size: u64, listp: u64) -> i64 {
    // Production zd_proot -0 treats a well-formed setgroups call as success.
    if size > 65536u64 {
        return -(abi::EINVAL as i64);
    }
    if size == 0 {
        return 0;
    }
    if listp == 0 {
        return -(abi::EFAULT as i64);
    }
    let mut gid_buf = [0u8; 4];
    for i in 0..size {
        let off = (i as usize).wrapping_mul(4);
        if listp as usize > usize::MAX - off {
            return -(abi::EFAULT as i64);
        }
        if userptr::user_read(&mut gid_buf, (listp as usize) + off, 4) != 0 {
            return -(abi::EFAULT as i64);
        }
    }
    0
}

/// C `identity_validate_capset`（zd_sv.c:4981）：capset(NULL,NULL) 为成功 no-op；
/// 非空参数只校验 guest 内存可读，不改宿主能力。
pub fn validate_capset(hdr: u64, data: u64) -> i64 {
    if hdr != 0 {
        // zd_cap_header_local: u32 version + i32 pid = 8 字节。
        let mut h = [0u8; 8];
        if userptr::user_read(&mut h, hdr as usize, 8) != 0 {
            return -(abi::EFAULT as i64);
        }
    }
    if data != 0 {
        // zd_cap_data_local d[2]: (3 * u32) * 2 = 24 字节。
        let mut d = [0u8; 24];
        if userptr::user_read(&mut d, data as usize, 24) != 0 {
            return -(abi::EFAULT as i64);
        }
    }
    0
}

/// C `identity_fd_is_unix`（zd_sv.c:5001）：getsockname == AF_UNIX。
pub fn fd_is_unix(fd: i32) -> bool {
    let mut ss = [0u8; m::SIZEOF_SOCKADDR_STORAGE as usize];
    let mut sl = m::SIZEOF_SOCKADDR_STORAGE as u32;
    let gr = sys::gate6(
        m::NR_GETSOCKNAME,
        fd as i64,
        ss.as_mut_ptr() as i64,
        &mut sl as *mut u32 as i64,
        0,
        0,
        0,
    );
    let fam = u16::from_le_bytes([ss[0], ss[1]]);
    gr == 0
        && sl as usize >= m::OFF_SOCKADDR_STORAGE_FAMILY as usize
        && (fam as i64) == m::AF_UNIX
}

/// C `identity_getsockopt`（zd_sv.c:5012）：SO_PEERCRED 的 uid/gid 清零。
pub fn getsockopt(r: &[u64; 7]) -> i64 {
    let level = r[1] as i32;
    let optname = r[2] as i32;
    if level != m::SOL_SOCKET as i32 || optname != m::SO_PEERCRED as i32 {
        // Every other getsockopt is an untouched direct pass-through.
        return sys::gate6(m::NR_GETSOCKOPT, r[0] as i64, r[1] as i64, r[2] as i64, r[3] as i64, r[4] as i64, 0);
    }
    // For SO_PEERCRED, if optlen itself is unreadable let the kernel produce
    // the exact error for the original call (including EBADF ordering).
    let mut in_len_buf = [0u8; 4];
    if r[4] == 0 || userptr::user_read(&mut in_len_buf, r[4] as usize, 4) != 0 {
        return sys::gate6(m::NR_GETSOCKOPT, r[0] as i64, r[1] as i64, r[2] as i64, r[3] as i64, r[4] as i64, 0);
    }
    let in_len = i32::from_le_bytes(in_len_buf);
    if in_len < 0 {
        return -(abi::EINVAL as i64);
    }
    let mut buf = [0u8; 128];
    let mut out_len = in_len;
    if out_len > buf.len() as i32 {
        out_len = buf.len() as i32;
    }
    let rr = sys::gate6(
        m::NR_GETSOCKOPT,
        r[0] as i64,
        level as i64,
        optname as i64,
        buf.as_mut_ptr() as i64,
        &mut out_len as *mut i32 as i64,
        0,
    );
    if rr != 0 {
        return rr;
    }
    if out_len < 0 || out_len > buf.len() as i32 {
        return -(abi::EINVAL as i64);
    }
    if fd_is_unix(r[0] as i32) {
        // Linux copies min(optlen, sizeof(struct ucred)) bytes: bytes 0..3
        // are pid, bytes 4..11 are uid/gid. Keep pid and clear every returned
        // uid/gid byte, including short buffers (e.g. optlen 5..11).
        let clear_start = m::OFF_UCRED_UID as usize;
        let clear_end = if (out_len as usize) < m::SIZEOF_UCRED as usize {
            out_len as usize
        } else {
            m::SIZEOF_UCRED as usize
        };
        if clear_end > clear_start {
            buf[clear_start..clear_end].fill(0);
        }
    }
    if out_len > 0 && userptr::user_write(r[3] as usize, &buf[..out_len as usize]) != 0 {
        return -(abi::EFAULT as i64);
    }
    if userptr::user_write(r[4] as usize, &out_len.to_le_bytes()) != 0 {
        return -(abi::EFAULT as i64);
    }
    0
}

/// C `identity_fstat_guest`（zd_sv.c:5061）：fake_root 下 fstat 走虚拟身份。
pub fn fstat_guest(fd: i32, ustat: u64) -> i64 {
    if fd < 0 || sys::is_internal_fd(fd) || !sys::zfd_alive(fd) {
        return -(abi::EBADF as i64);
    }
    /* T35 A/E4 收口：fake_root 下 fstat 走本分支，此前只做 raw fstat+uid 改写，
     * 使 seat fd 在 glibc ttyname_r() 的 fstat-vs-stat("/dev/pts/0") rdev 校验
     * 中露出宿主 socket 真身（真机实测 ttyname 失败根因）。这里先于 raw fstat
     * 应用虚拟 tty 身份，与路径 stat("/dev/pts/0") 的合成身份保持一致。 */
    if sys::vseat_configured() && vseat::fd_is_seat(fd) != 0 {
        if !sys::vseat_active_ok() {
            return -(abi::EIO as i64);
        }
        let mut st = abi::Stat::zeroed();
        vseat::fill_fake_stat(&mut st);
        if userptr::user_write(ustat as usize, sys::bytes_of(&st)) != 0 {
            return -(abi::EFAULT as i64);
        }
        return 0;
    }
    let mut st = abi::Stat::zeroed();
    let rr = sys::gate6(
        m::NR_FSTAT,
        fd as i64,
        &mut st as *mut abi::Stat as i64,
        0,
        0,
        0,
        0,
    );
    if rr != 0 {
        return rr;
    }
    st.st_uid = 0;
    st.st_gid = 0;
    if userptr::user_write(ustat as usize, sys::bytes_of(&st)) != 0 {
        return -(abi::EFAULT as i64);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_setgroups_bounds() {
        // >65536 → EINVAL；0 → 成功；NULL list 非零 size → EFAULT（host 桩 gate 不参与）。
        assert_eq!(validate_setgroups(65537, 0), -(abi::EINVAL as i64));
        assert_eq!(validate_setgroups(0, 0), 0);
        assert_eq!(validate_setgroups(4, 0), -(abi::EFAULT as i64));
    }

    #[test]
    fn validate_capset_null_noop() {
        assert_eq!(validate_capset(0, 0), 0);
    }
}
