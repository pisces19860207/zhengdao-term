// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::policy` —— C oracle：`zd_sv.c:1213-1391` 的 `/proc`、`/sys` 只读
//! 暴露面策略，逐函数逐分支迁移（M2）。
//!
//! 等价性口径：
//! - 白名单/隐藏/只读/fail-closed 语义逐项对应，不扩大允许面、不丢拒绝分支；
//! - `zgettid`/`zgetpid`/`is_internal_fd` 在 C 侧为全局态，Rust 侧以参数
//!   （`pid`/`tid`）与谓词 `is_internal` 注入（差分驱动与 M3 引擎桥各自注入真实值）；
//! - `policy_check_resolved` 的 `fd_to_host_path` 为内核回查 glue：M2 差分驱动注入
//!   目录宿主路径，M3 引擎桥（`resolve.rs`）注入 Rust 侧 `fd_to_host_path` 结果；
//!   决策核 `policy_check_resolved_raw` 二者共用，逐字节等价。

use crate::util::{proc_lex_trim_dots, proc_parse_fd_digits, zscmp, zslen, zsncmp};

/// C `policy_comp_eq`（zd_sv.c:1213）。
pub fn policy_comp_eq(s: &[u8], lit: &[u8]) -> bool {
    s.len() == zslen(lit) && zsncmp(s, lit, lit.len()) == 0
}

/// C `proc_self_subpath_allowed`（zd_sv.c:1219）：/proc/<self|thread-self|
/// own-pid>/ 之下的白名单子路径决策。返回 1=允许、0=隐藏。
pub fn proc_self_subpath_allowed(sub: &[u8], tid: i32) -> i32 {
    if sub.is_empty() {
        return 1;
    }
    let mut p = 0usize;
    while p < sub.len() && sub[p] == b'/' {
        p += 1;
    }
    if p >= sub.len() {
        return 1;
    }
    let s = p;
    let mut e = p;
    while e < sub.len() && sub[e] != b'/' {
        e += 1;
    }
    let comp = &sub[s..e];
    let rest = &sub[e..];
    if policy_comp_eq(comp, b"status")
        || policy_comp_eq(comp, b"maps")
        || policy_comp_eq(comp, b"comm")
        || policy_comp_eq(comp, b"root")
        || policy_comp_eq(comp, b"exe")
        || policy_comp_eq(comp, b"cwd")
    {
        return if rest.is_empty() { 1 } else { 0 };
    }
    if policy_comp_eq(comp, b"task") {
        if rest.is_empty() {
            return 1;
        }
        if rest[0] != b'/' {
            return 0;
        }
        let t = &rest[1..];
        let mut te = 0usize;
        while te < t.len() && t[te].is_ascii_digit() {
            te += 1;
        }
        if te == 0 || te >= t.len() || t[te] != b'/' {
            return 0;
        }
        let parsed = match proc_parse_fd_digits(&t[..te]) {
            Some(v) => v,
            None => return 0,
        };
        if parsed != tid {
            return 0;
        }
        let leaf = &t[te + 1..];
        return if zscmp(leaf, b"exe") == 0
            || zscmp(leaf, b"cwd") == 0
            || zscmp(leaf, b"root") == 0
        {
            1
        } else {
            0
        };
    }
    if policy_comp_eq(comp, b"fd") {
        if rest.is_empty() {
            return 1;
        }
        if rest[0] != b'/' {
            return 0;
        }
        let q = &rest[1..];
        if q.is_empty() {
            return 0;
        }
        // /dev/fd/exe 经 /proc/self/fd/exe 虚拟链路（M3+ 虚拟视图）。
        if zscmp(q, b"exe") == 0 {
            return 1;
        }
        for &c in q {
            if !c.is_ascii_digit() {
                return 0;
            }
        }
        return 1;
    }
    0
}

/// C `proc_suffix_allowed`（zd_sv.c:1267）决策核：/proc bind 内宿主路径后缀决策。
/// 含内部 fd 目录项隐藏（/proc/**/fd/<internal> → 0）。零分配（引擎 no_std 路径共用）。
pub fn proc_suffix_allowed_with(
    suf: &[u8],
    pid: i32,
    tid: i32,
    is_internal: &dyn Fn(i32) -> bool,
) -> i32 {
    if suf.is_empty() || suf[0] != b'/' {
        return 0;
    }
    // 永不通过 /proc/self/fd/<n> 暴露 zd_sv 自身目录 fd。
    {
        let mut q = 0usize;
        while q < suf.len() {
            while q < suf.len() && suf[q] == b'/' {
                q += 1;
            }
            let cs = q;
            while q < suf.len() && suf[q] != b'/' {
                q += 1;
            }
            let comp = &suf[cs..q];
            if comp == b"fd" {
                while q < suf.len() && suf[q] == b'/' {
                    q += 1;
                }
                let mut fdn: i32 = 0;
                let mut digits = 0;
                while q < suf.len() && suf[q].is_ascii_digit() {
                    digits += 1;
                    if digits > 9 {
                        return 0;
                    }
                    fdn = fdn * 10 + (suf[q] - b'0') as i32;
                    q += 1;
                }
                if digits > 0 && q == suf.len() && is_internal(fdn) {
                    return 0;
                }
                break;
            }
        }
    }
    let p = 1usize;
    if p >= suf.len() {
        return 0;
    }
    let mut slash = 1usize;
    while slash < suf.len() && suf[slash] != b'/' {
        slash += 1;
    }
    let c1 = &suf[1..slash];
    let rest = &suf[slash..];
    if policy_comp_eq(c1, b"self") || policy_comp_eq(c1, b"thread-self") {
        if rest.is_empty() {
            return 1;
        }
        return proc_self_subpath_allowed(&rest[1..], tid);
    }
    const STATIC_FILES: [&[u8]; 4] = [b"cpuinfo", b"meminfo", b"stat", b"loadavg"];
    if rest.is_empty() {
        for f in STATIC_FILES {
            if policy_comp_eq(c1, f) {
                return 1;
            }
        }
    }
    // own-pid 分支：全数字、≤9 位（C: ++digits > 9 即拒）、等于 getpid。
    let mut pidv: i32 = 0;
    let mut digits = 0;
    for &c in c1.iter() {
        if !c.is_ascii_digit() {
            return 0;
        }
        digits += 1;
        if digits > 9 {
            return 0;
        }
        pidv = pidv.wrapping_mul(10).wrapping_add((c - b'0') as i32);
    }
    if digits == 0 || pidv != pid {
        return 0;
    }
    if rest.is_empty() {
        return 1;
    }
    if rest[0] != b'/' {
        return 0;
    }
    proc_self_subpath_allowed(&rest[1..], tid)
}

/// C `proc_suffix_allowed`（zd_sv.c:1267）的 `BindTable` 版（M2 差分驱动/host 测试用）。
#[cfg(feature = "std")]
pub fn proc_suffix_allowed(
    suf: &[u8],
    pid: i32,
    tid: i32,
    table: &crate::util::BindTable,
) -> i32 {
    proc_suffix_allowed_with(suf, pid, tid, &|fd| table.is_internal_fd(fd))
}

/// C `sys_suffix_allowed`（zd_sv.c:1321）：/sys bind 内仅三个 CPU 静态文件。
pub fn sys_suffix_allowed(suf: &[u8]) -> i32 {
    const ALLOWED: [&[u8]; 3] = [
        b"/devices/system/cpu/online",
        b"/devices/system/cpu/present",
        b"/devices/system/cpu/possible",
    ];
    for a in ALLOWED {
        if zscmp(suf, a) == 0 {
            return 1;
        }
    }
    0
}

/// C `policy_check_resolved`（zd_sv.c:1338）的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyCheck {
    /// 返回 0；`out_ro` 与 C 一致（normal bind 不置位，proc/sys 命中置 1）。
    Allowed { out_ro: i32 },
    /// -ENOENT：白名单外/隐藏/fail-closed。
    Hidden,
}

/// C `policy_check_resolved`（zd_sv.c:1338-1391）决策核（零分配；M2 差分驱动与
/// M3 引擎桥共用）：
/// - `kind`/`bind_host` 来自当前 bind（调用方已处理 NULL/NORMAL 早退语义——
///   这里同样先判 `kind == ZD_BIND_NORMAL` 返回 Allowed{0}）；
/// - `dir_host` 注入 `fd_to_host_path(dirfd)` 的结果（None = 查询失败 → 隐藏，
///   fail-closed；切片长度即 C 的 `zslen(dir)`，调用方负责为其内容）；
/// - `name` 为最终组件内容（空串或 "." 视作目录本身）；
/// - `pid`/`tid` 为 C `zgetpid()`/`zgettid()`；`is_internal` 为 C `is_internal_fd()`。
pub fn policy_check_resolved_raw(
    kind: i32,
    bind_host: &[u8],
    dir_host: Option<&[u8]>,
    name: &[u8],
    pid: i32,
    tid: i32,
    is_internal: &dyn Fn(i32) -> bool,
) -> PolicyCheck {
    if kind == crate::util::ZD_BIND_NORMAL {
        return PolicyCheck::Allowed { out_ro: 0 };
    }
    // char dir[1024]
    let dir: &[u8] = match dir_host {
        Some(d) if d.len() <= 1024 => d,
        _ => return PolicyCheck::Hidden,
    };
    let mut dl = zslen(dir);
    // while (dl > 1 && dir[dl-1] == '/') dl--;
    while dl > 1 && dir[dl - 1] == b'/' {
        dl -= 1;
    }
    let dir = &dir[..dl];
    let dot = name.is_empty() || zscmp(name, b".") == 0;
    // char host[2048]
    let mut host = [0u8; 2048];
    let hlen: usize;
    if !dot {
        let nl = zslen(name);
        if dl + 1 + nl + 1 > 2048 {
            return PolicyCheck::Hidden;
        }
        host[..dl].copy_from_slice(dir);
        host[dl] = b'/';
        host[dl + 1..dl + 1 + nl].copy_from_slice(&name[..nl]);
        hlen = dl + 1 + nl;
    } else {
        if dl + 1 > 2048 {
            return PolicyCheck::Hidden;
        }
        host[..dl].copy_from_slice(dir);
        hlen = dl;
    }
    let host = &host[..hlen];
    let mut bh = zslen(bind_host);
    while bh > 1 && bind_host[bh - 1] == b'/' {
        bh -= 1;
    }
    if bh == 0 || host.len() < bh || zsncmp(host, bind_host, bh) != 0 {
        return PolicyCheck::Hidden;
    }
    // C: host[bh] != 0 && host[bh] != '/' → 隐藏（host 为 NUL 结尾缓冲）。
    if host.len() > bh && host[bh] != b'/' {
        return PolicyCheck::Hidden;
    }
    let suf: &[u8] = if bh < host.len() { &host[bh..] } else { &[] };
    let ok = if kind == crate::util::ZD_BIND_PROC {
        proc_suffix_allowed_with(suf, pid, tid, is_internal)
    } else {
        sys_suffix_allowed(suf)
    };
    if ok == 0 {
        return PolicyCheck::Hidden;
    }
    PolicyCheck::Allowed { out_ro: 1 }
}

/// C `policy_check_resolved` 的 M2 差分/host 测试版（注入 `BindTable`，pid/tid=0，
/// 与 M2 差分驱动口径一致；引擎路径用 `policy_check_resolved_raw` 注入真实值）。
#[cfg(feature = "std")]
pub fn policy_check_resolved(
    entry: &crate::util::BindEntry,
    dir_host: Option<&[u8]>,
    name: &[u8],
    table: &crate::util::BindTable,
) -> PolicyCheck {
    policy_check_resolved_raw(
        entry.kind,
        &entry.host,
        dir_host,
        name,
        0,
        0,
        &|fd| table.is_internal_fd(fd),
    )
}

/// C `open_flags_need_write`（zd_sv.c:1374）。
pub fn open_flags_need_write(flags: i32) -> i32 {
    if (flags & crate::util::O_ACCMODE) != crate::util::O_RDONLY {
        return 1;
    }
    if flags & (crate::util::O_CREAT | crate::util::O_TRUNC | crate::util::O_APPEND) != 0 {
        return 1;
    }
    if (flags & crate::util::O_TMPFILE) == crate::util::O_TMPFILE {
        return 1;
    }
    0
}

/// C `policy_guest_path_protected`（zd_sv.c:1384）。
pub fn policy_guest_path_protected(gp: &[u8]) -> i32 {
    if gp.len() >= 5 && &gp[..5] == b"/proc" && (gp.len() == 5 || gp[5] == b'/') {
        return 1;
    }
    if gp.len() >= 4 && &gp[..4] == b"/sys" && (gp.len() == 4 || gp[4] == b'/') {
        return 1;
    }
    0
}

// 引用保持：proc_lex_trim_dots 属同 crate util（词法层回归仍由其差分覆盖）。
const _: fn(&[u8], &mut [u8]) -> i32 = proc_lex_trim_dots;

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::util::{BindEntry, BindTable, ZD_BIND_PROC};

    fn table(root: i32, seat: i32, binds: Vec<(Vec<u8>, i32, i32)>) -> BindTable {
        BindTable {
            root_fd: root,
            seat_fd: seat,
            binds: binds
                .into_iter()
                .map(|(g, fd, kind)| BindEntry {
                    guest: g,
                    host: b"/hostroot".to_vec(),
                    fd,
                    kind,
                })
                .collect(),
        }
    }

    #[test]
    fn proc_self_whitelist_matches_c() {
        let t = table(2048, 2049, vec![(b"/proc".to_vec(), 2050, ZD_BIND_PROC)]);
        assert_eq!(proc_self_subpath_allowed(b"status", 100), 1);
        assert_eq!(proc_self_subpath_allowed(b"status/x", 100), 0);
        assert_eq!(proc_self_subpath_allowed(b"task", 100), 1);
        assert_eq!(proc_self_subpath_allowed(b"task/100/exe", 100), 1);
        assert_eq!(proc_self_subpath_allowed(b"task/101/exe", 100), 0);
        assert_eq!(proc_self_subpath_allowed(b"task/100/foo", 100), 0);
        assert_eq!(proc_self_subpath_allowed(b"fd", 100), 1);
        assert_eq!(proc_self_subpath_allowed(b"fd/3", 100), 1);
        assert_eq!(proc_self_subpath_allowed(b"fd/3x", 100), 0);
        assert_eq!(proc_self_subpath_allowed(b"fd/exe", 100), 1);
        assert_eq!(proc_self_subpath_allowed(b"environ", 100), 0);
        let _ = &t;
    }

    #[test]
    fn proc_suffix_internal_fd_hidden() {
        let t = table(2048, 2049, vec![(b"/proc".to_vec(), 2050, ZD_BIND_PROC)]);
        let tid = 100;
        let pid = 4242;
        assert_eq!(proc_suffix_allowed(b"/self/status", pid, tid, &t), 1);
        assert_eq!(proc_suffix_allowed(b"/self/environ", pid, tid, &t), 0);
        assert_eq!(proc_suffix_allowed(b"/self", pid, tid, &t), 1);
        assert_eq!(proc_suffix_allowed(b"/cpuinfo", pid, tid, &t), 1);
        assert_eq!(proc_suffix_allowed(b"/uptime", pid, tid, &t), 0);
        assert_eq!(proc_suffix_allowed(b"/1/cmdline", pid, tid, &t), 0);
        assert_eq!(proc_suffix_allowed(b"/4242/maps", pid, tid, &t), 1);
        assert_eq!(proc_suffix_allowed(b"/4243/maps", pid, tid, &t), 0);
        // 内部 fd 2050（bind fd）不可经 /proc/self/fd/<n> 暴露。
        assert_eq!(proc_suffix_allowed(b"/self/fd/2050", pid, tid, &t), 0);
        // 非 internal 的 fd 数字仍允许（内核视图层面再过滤）。
        assert_eq!(proc_suffix_allowed(b"/self/fd/3", pid, tid, &t), 1);
        // 超过 9 位数字 → 拒绝。
        assert_eq!(proc_suffix_allowed(b"/self/fd/1234567890", pid, tid, &t), 0);
    }

    #[test]
    fn sys_allowlist_exact_only() {
        assert_eq!(sys_suffix_allowed(b"/devices/system/cpu/online"), 1);
        assert_eq!(sys_suffix_allowed(b"/devices/system/cpu/present"), 1);
        assert_eq!(sys_suffix_allowed(b"/devices/system/cpu/possible"), 1);
        assert_eq!(sys_suffix_allowed(b"/devices/system/cpu"), 0);
        assert_eq!(sys_suffix_allowed(b"/kernel/hostname"), 0);
        assert_eq!(sys_suffix_allowed(b""), 0);
    }

    #[test]
    fn write_flag_matrix_matches_c() {
        assert_eq!(open_flags_need_write(0), 0); // O_RDONLY
        assert_eq!(open_flags_need_write(1), 1); // O_WRONLY
        assert_eq!(open_flags_need_write(2), 1); // O_RDWR
        assert_eq!(open_flags_need_write(0 | 0x40), 1); // O_CREAT
        assert_eq!(open_flags_need_write(0 | 0x200), 1); // O_TRUNC
        assert_eq!(open_flags_need_write(0 | 0x400), 1); // O_APPEND
        assert_eq!(open_flags_need_write(0 | 0x410000), 1); // O_TMPFILE
        assert_eq!(open_flags_need_write(0 | 0x80000), 0); // O_CLOEXEC 读
    }

    #[test]
    fn guest_path_protected_prefixes() {
        assert_eq!(policy_guest_path_protected(b"/proc"), 1);
        assert_eq!(policy_guest_path_protected(b"/proc/self/maps"), 1);
        assert_eq!(policy_guest_path_protected(b"/procfoo"), 0);
        assert_eq!(policy_guest_path_protected(b"/sys"), 1);
        assert_eq!(policy_guest_path_protected(b"/sys/x"), 1);
        assert_eq!(policy_guest_path_protected(b"/system"), 0);
        assert_eq!(policy_guest_path_protected(b"/root"), 0);
    }

    #[test]
    fn check_resolved_hidden_when_host_outside_bind() {
        let e = BindEntry {
            guest: b"/proc".to_vec(),
            host: b"/hostroot/proc".to_vec(),
            fd: 2050,
            kind: ZD_BIND_PROC,
        };
        let t = table(2048, 2049, vec![(b"/proc".to_vec(), 2050, ZD_BIND_PROC)]);
        // dirfd 解析失败 → fail-closed 隐藏。
        assert_eq!(
            policy_check_resolved(&e, None, b".", &t),
            PolicyCheck::Hidden
        );
        // 目录不在 bind host 前缀下 → 隐藏。
        assert_eq!(
            policy_check_resolved(&e, Some(b"/elsewhere/proc"), b"status", &t),
            PolicyCheck::Hidden
        );
        // /hostroot/proc/self/status → suf=/self/status → 允许（只读）。
        assert_eq!(
            policy_check_resolved(&e, Some(b"/hostroot/proc/self"), b"status", &t),
            PolicyCheck::Allowed { out_ro: 1 }
        );
        // /hostroot/proc/status 不在白名单（status 仅在 self/ 下允许）→ 隐藏。
        assert_eq!(
            policy_check_resolved(&e, Some(b"/hostroot/proc"), b"status", &t),
            PolicyCheck::Hidden
        );
        // /hostroot/proc/uptime → 隐藏。
        assert_eq!(
            policy_check_resolved(&e, Some(b"/hostroot/proc"), b"uptime", &t),
            PolicyCheck::Hidden
        );
    }

    #[test]
    fn raw_decision_core_reports_ro_and_internal_fd() {
        let is_internal = |fd: i32| fd == 2050;
        // 引擎路径：真实 pid/tid 注入 + is_internal 谓词。
        assert_eq!(
            policy_check_resolved_raw(
                ZD_BIND_PROC,
                b"/hostroot/proc",
                Some(b"/hostroot/proc/self"),
                b"fd",
                4242,
                4242,
                &is_internal
            ),
            PolicyCheck::Allowed { out_ro: 1 }
        );
        assert_eq!(
            policy_check_resolved_raw(
                ZD_BIND_PROC,
                b"/hostroot/proc",
                Some(b"/hostroot/proc/self/fd"),
                b"2050",
                4242,
                4242,
                &is_internal
            ),
            PolicyCheck::Hidden
        );
        // 尾部斜杠裁剪 + bind_host 带尾斜杠。
        assert_eq!(
            policy_check_resolved_raw(
                ZD_BIND_PROC,
                b"/hostroot/proc/",
                Some(b"/hostroot/proc/self/"),
                b"maps",
                4242,
                4242,
                &is_internal
            ),
            PolicyCheck::Allowed { out_ro: 1 }
        );
        // own-pid 分支用注入 pid 匹配。
        assert_eq!(
            policy_check_resolved_raw(
                ZD_BIND_PROC,
                b"/hostroot/proc",
                Some(b"/hostroot/proc/4242"),
                b"maps",
                4242,
                4242,
                &is_internal
            ),
            PolicyCheck::Allowed { out_ro: 1 }
        );
        assert_eq!(
            policy_check_resolved_raw(
                ZD_BIND_PROC,
                b"/hostroot/proc",
                Some(b"/hostroot/proc/4243"),
                b"maps",
                4242,
                4242,
                &is_internal
            ),
            PolicyCheck::Hidden
        );
        // NORMAL bind 不置 ro。
        assert_eq!(
            policy_check_resolved_raw(0, b"", None, b".", 1, 1, &is_internal),
            PolicyCheck::Allowed { out_ro: 0 }
        );
    }
}
