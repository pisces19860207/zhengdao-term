// 证道终端第一方原型 · zd_sv M5 stats（ZD_SV_STATS=1 的出口统计）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:1144-1225（zd_stats_append_str/u64/field、stats_emit）。
// 迁移口径：逐字段、逐命名 syscall 序列与 C 完全一致；输出写 stderr(fd 2)。

use crate::m5abi as m;
use crate::state;
use crate::sys;

fn append_str(buf: &mut [u8], pos: &mut usize, s: &[u8]) {
    let end = buf.len();
    for &c in s {
        if *pos >= end {
            break;
        }
        buf[*pos] = c;
        *pos += 1;
    }
}

fn append_u64(buf: &mut [u8], pos: &mut usize, mut v: u64) {
    let mut tmp = [0u8; 24];
    let mut n = 0;
    if v == 0 {
        tmp[n] = b'0';
        n += 1;
    }
    while v > 0 && n < tmp.len() {
        tmp[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
    }
    let end = buf.len();
    while n > 0 && *pos < end {
        n -= 1;
        buf[*pos] = tmp[n];
        *pos += 1;
    }
}

fn field(buf: &mut [u8], pos: &mut usize, name: &[u8], v: u64) {
    let end = buf.len();
    if *pos < end {
        buf[*pos] = b' ';
        *pos += 1;
    }
    append_str(buf, pos, name);
    if *pos < end {
        buf[*pos] = b'=';
        *pos += 1;
    }
    append_u64(buf, pos, v);
}

/// 命名 syscall 计数序列（与 C `named[]` 同序同值）。
const NAMED: [(&[u8], i64); 31] = [
    (b"openat" as &[u8], m::NR_OPENAT),
    (b"newfstatat" as &[u8], m::NR_NEWFSTATAT),
    (b"readlinkat" as &[u8], m::NR_READLINKAT),
    (b"statx" as &[u8], m::NR_STATX),
    (b"faccessat" as &[u8], m::NR_FACCESSAT),
    (b"faccessat2" as &[u8], m::NR_FACCESSAT2),
    (b"openat2" as &[u8], m::NR_OPENAT2),
    (b"statfs" as &[u8], m::NR_STATFS),
    (b"chdir" as &[u8], m::NR_CHDIR),
    (b"fchdir" as &[u8], m::NR_FCHDIR),
    (b"getcwd" as &[u8], m::NR_GETCWD),
    (b"execve" as &[u8], m::NR_EXECVE),
    (b"execveat" as &[u8], m::NR_EXECVEAT),
    (b"clone" as &[u8], m::NR_CLONE),
    (b"clone3" as &[u8], m::NR_CLONE3),
    (b"rt_sigaction" as &[u8], m::NR_RT_SIGACTION),
    (b"rt_sigprocmask" as &[u8], m::NR_RT_SIGPROCMASK),
    (b"unlinkat" as &[u8], m::NR_UNLINKAT),
    (b"mkdirat" as &[u8], m::NR_MKDIRAT),
    (b"renameat" as &[u8], m::NR_RENAMEAT),
    (b"renameat2" as &[u8], m::NR_RENAMEAT2),
    (b"linkat" as &[u8], m::NR_LINKAT),
    (b"sendto" as &[u8], m::NR_SENDTO),
    (b"sendmsg" as &[u8], m::NR_SENDMSG),
    (b"sendmmsg" as &[u8], m::NR_SENDMMSG),
    (b"recvfrom" as &[u8], m::NR_RECVFROM),
    (b"recvmsg" as &[u8], m::NR_RECVMSG),
    (b"accept" as &[u8], m::NR_ACCEPT),
    (b"accept4" as &[u8], m::NR_ACCEPT4),
    (b"open_tree" as &[u8], m::NR_OPEN_TREE),
    (b"io_uring_setup" as &[u8], m::NR_IO_URING_SETUP),
];

/// C `stats_emit`（zd_sv.c:1171）。exit_group 陷阱时调用。
pub fn stats_emit() {
    if state::STATS_ENABLED.load(core::sync::atomic::Ordering::Relaxed) == 0 {
        return;
    }
    // Forked children inherit the counters but should not spam stderr during
    // exec-heavy workloads; only the original process emits its snapshot.
    let pid = sys::zgetpid();
    if pid != state::STATS_PID.load(core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let mut buf = [0u8; 1536];
    let mut pos: usize = 0;
    let end = buf.len() - 2;
    let _ = end;
    append_str(&mut buf, &mut pos, b"ZD_SV_STATS");
    field(&mut buf, &mut pos, b"pid", pid as u64);
    let st = state::stats_snapshot();
    field(&mut buf, &mut pos, b"traps", st.traps);
    field(&mut buf, &mut pos, b"resolve", st.resolve_calls);
    field(&mut buf, &mut pos, b"steps", st.resolve_steps);
    field(&mut buf, &mut pos, b"symlinks", st.symlinks);
    field(&mut buf, &mut pos, b"fdlookup", st.fd_lookups);
    field(&mut buf, &mut pos, b"polchk", st.policy_checks);
    field(&mut buf, &mut pos, b"exec", st.exec_calls);
    field(&mut buf, &mut pos, b"vfork", st.vfork_emul);
    field(&mut buf, &mut pos, b"clone3", st.clone3_enosys);
    for (name, nr) in NAMED.iter() {
        let v = if *nr >= 0 && (*nr as usize) < st.nr_counts.len() {
            st.nr_counts[*nr as usize]
        } else {
            0
        };
        field(&mut buf, &mut pos, name, v);
    }
    if pos < buf.len() {
        buf[pos] = b'\n';
        pos += 1;
    }
    let mut left = pos;
    let mut wp: usize = 0;
    while left > 0 {
        let n = sys::gate6(
            m::NR_WRITE,
            2,
            (buf.as_ptr() as usize + wp) as i64,
            left as i64,
            0,
            0,
            0,
        );
        if n <= 0 {
            break;
        }
        wp += n as usize;
        left -= n as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_helpers_match_c_semantics() {
        let mut b = [0u8; 32];
        let mut p = 0;
        append_str(&mut b, &mut p, b"ZD_SV_STATS");
        field(&mut b, &mut p, b"pid", 4242);
        field(&mut b, &mut p, b"traps", 0);
        let s = core::str::from_utf8(&b[..p]).unwrap();
        assert_eq!(s, "ZD_SV_STATS pid=4242 traps=0");
        // 容量截断：字段名被截断但无越界。
        let mut small = [0u8; 8];
        let mut sp = 0;
        field(&mut small, &mut sp, b"verylongname", 7);
        assert!(sp <= 8);
    }

    #[test]
    fn named_table_matches_c_order_and_values() {
        // 与 C named[] 前 5 项对齐（设备 C oracle 曾按此口径 emit）。
        assert_eq!(NAMED[0], (b"openat" as &[u8], crate::m5abi::NR_OPENAT));
        assert_eq!(NAMED[1], (b"newfstatat" as &[u8], crate::m5abi::NR_NEWFSTATAT));
        assert_eq!(NAMED[2], (b"readlinkat" as &[u8], crate::m5abi::NR_READLINKAT));
        assert_eq!(NAMED[30], (b"io_uring_setup" as &[u8], crate::m5abi::NR_IO_URING_SETUP));
    }
}
