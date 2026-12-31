// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::resolve` —— C oracle `tools/zd-sv/zd_sv.c:1395-2631` resolve 区的逐函数
//! 等价迁移（M3）。
//!
//! 迁移口径：
//! - 以 `zd_sv.c` 同段 C 为 oracle，逐分支对齐：路径钳制、相对/dirfd（`AT_FDCWD`
//!   与 guest cwd 回退）、symlink/magic-link 展开、`/proc/self/fd/<n>` 虚拟视图、
//!   `openat2` BENEATH/IN_ROOT、错误码与 fail-closed 全部保持等价；不扩大允许面、
//!   不丢拒绝分支；
//! - 本模块是**纯安全 Rust**（无 `unsafe`）：指针/切片转换与引擎 glue 调用全部收敛
//!   在 `zd_sv::sys`（唯一 unsafe 边界）；C 侧经 `zd_rs_*` 同签名导出接入；
//! - 与 C 的差异仅限语言层：e.g. NUL 结尾缓冲以「内容切片 + 定长缓冲」表达，
//!   `at()` 对越过内容的读取等价于 C 读到缓冲内 NUL。

use crate::abi;
use crate::policy::PolicyCheck;
use crate::sys;
use crate::util::{proc_parse_fd_digits as util_parse_fd_digits, zscat, zscmp, zscpy, zsncmp};

/// `ZD_MAX_PATH`（C 同名宏）。
const ZD_MAX_PATH: usize = abi::ZD_MAX_PATH;

/// C `zslen`：NUL 前长度（缓冲切片输入）。
fn zlen(s: &[u8]) -> usize {
    match s.iter().position(|&b| b == 0) {
        Some(n) => n,
        None => s.len(),
    }
}

/// 取 NUL 结尾缓冲的 C 字符串内容。
fn content(s: &[u8]) -> &[u8] {
    &s[..zlen(s)]
}

/// C 对标量尾部 `s[i]` 的读取：越过内容等价于读到 NUL（0）。
fn at(s: &[u8], i: usize) -> u8 {
    if i < s.len() {
        s[i]
    } else {
        0
    }
}

/// C `skip_slashes`（zd_sv.c:1015）：跳过前导 '/'。
fn skip_slashes(p: &[u8]) -> &[u8] {
    let mut i = 0usize;
    while i < p.len() && p[i] == b'/' {
        i += 1;
    }
    &p[i..]
}

fn is_lnk(mode: u32) -> bool {
    (mode & abi::S_IFMT) == abi::S_IFLNK
}

/// 十进制 fd（正常位序）；C 侧按「倒序填 num 再反转输出」构造，结果一致。
fn fd_num(fd: i32) -> ([u8; 16], usize) {
    let mut rev = [0u8; 16];
    let mut n = 0usize;
    let mut v = fd;
    if v == 0 {
        rev[n] = b'0';
        n += 1;
    }
    while v > 0 && n < 15 {
        rev[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
    }
    let mut out = [0u8; 16];
    let mut i = 0usize;
    while i < n {
        out[i] = rev[n - 1 - i];
        i += 1;
    }
    (out, n)
}

/// C `match_bind`（zd_sv.c:1095）：最长 guest 前缀胜；命中时确保 bind fd 有效。
/// 返回 (bind 下标, 前缀长度)；失败 None（对应 C 返回 -1 或 out 未置）。
fn match_bind(path: &[u8]) -> Option<(usize, usize)> {
    let mut best: Option<usize> = None;
    let mut best_len = 0usize;
    for i in 0..sys::bind_count() {
        let g = sys::bind_guest(i);
        let n = g.len();
        if n == 0 || n <= best_len {
            continue;
        }
        if path.len() >= n && &path[..n] == g && (path.len() == n || path[n] == b'/') {
            best = Some(i);
            best_len = n;
        }
    }
    let idx = best?;
    sys::ensure_bindfd(idx);
    if sys::bind_fd(idx) < 0 {
        return None;
    }
    Some((idx, best_len))
}

/// C `policy_check_resolved`（zd_sv.c:1338）的引擎路径实现：绑定当前 bind 与
/// Rust `fd_to_host_path`/`policy_check_resolved_raw`（真实 pid/tid 与内部 fd 判定）。
fn policy_check_resolved_engine(
    cur_bind: Option<usize>,
    cur_fd: i32,
    name: &[u8],
    ro: &mut i32,
) -> i32 {
    let kind = match cur_bind {
        Some(i) => sys::bind_kind(i),
        None => abi::ZD_BIND_NORMAL,
    };
    if kind == abi::ZD_BIND_NORMAL {
        return 0;
    }
    sys::stat_inc(sys::STAT_POLICY_CHECKS);
    let mut dir = [0u8; 1024];
    if fd_to_host_path(cur_fd, &mut dir) != 0 {
        return -abi::ENOENT;
    }
    let dir_content = content(&dir);
    let bind_host = sys::bind_host(cur_bind.unwrap());
    let pid = sys::zgetpid();
    let tid = sys::zgettid();
    let res = crate::policy::policy_check_resolved_raw(
        kind,
        bind_host,
        Some(dir_content),
        name,
        pid,
        tid,
        &|fd| sys::is_internal_fd(fd),
    );
    match res {
        PolicyCheck::Allowed { out_ro } => {
            *ro = out_ro;
            0
        }
        PolicyCheck::Hidden => -abi::ENOENT,
    }
}

// ===========================================================================
// resolve_abs_ex / resolve_abs
// ===========================================================================

/// C `resolve_abs_ex`（zd_sv.c:1395-1721）。
pub fn resolve_abs_ex(
    path: &[u8],
    follow_final: bool,
    reject_symlinks: bool,
    no_magiclinks: bool,
    no_xdev: bool,
    out_dirfd: &mut i32,
    mut out_owned: Option<&mut i32>,
    out_name: &mut [u8],
    mut out_ro: Option<&mut i32>,
) -> i32 {
    let mut work = [0u8; ZD_MAX_PATH];
    let mut tmp = [0u8; ZD_MAX_PATH];
    let mut linkbuf = [0u8; ZD_MAX_PATH];
    let mut links: i32 = 0;
    let mut ro: i32 = 0;
    if let Some(r) = out_ro.as_deref_mut() {
        *r = 0;
    }

    if path.is_empty() || path[0] != b'/' {
        return -abi::ENOENT;
    }
    sys::stat_inc(sys::STAT_RESOLVE_CALLS);
    sys::ensure_rootfd();
    if sys::rootfd() < 0 {
        return -abi::EBADF;
    }

    let mut cur_bind: Option<usize> = None;
    let mut skip: usize = 0;
    let mut base_fd = sys::rootfd();
    if let Some((idx, sk)) = match_bind(path) {
        cur_bind = Some(idx);
        skip = sk;
        base_fd = sys::bind_fd(idx);
    }
    let path_tail: &[u8] = if skip <= path.len() {
        &path[skip..]
    } else {
        &path[path.len()..]
    };
    let p = skip_slashes(path_tail);
    if zscpy(&mut work, p) != 0 {
        return -abi::ENAMETOOLONG;
    }

    let mut cur_mount: i32 = match cur_bind {
        Some(i) => i as i32,
        None => -1,
    };
    let mut cur_fd = base_fd;
    let mut owned: i32 = 0;
    let mut depth: i32 = 0;

    macro_rules! fail {
        ($e:expr) => {{
            if owned != 0 {
                let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
            }
            return $e;
        }};
    }

    loop {
        sys::stat_inc(sys::STAT_RESOLVE_STEPS);

        let wlen = zlen(&work);
        let mut si = 0usize;
        while si < wlen && work[si] == b'/' {
            si += 1;
        }
        if si >= wlen {
            // path resolves to current directory
            let pr = policy_check_resolved_engine(cur_bind, cur_fd, b".", &mut ro);
            if pr != 0 {
                fail!(pr);
            }
            let cr = zscpy(out_name, b".");
            if cr != 0 {
                fail!(cr);
            }
            if let Some(r) = out_ro.as_deref_mut() {
                *r = ro;
            }
            if let Some(o) = out_owned.as_deref_mut() {
                *o = owned;
            }
            *out_dirfd = cur_fd;
            return 0;
        }

        // extract component
        let mut comp = [0u8; 256];
        let mut clen = 0usize;
        while si + clen < wlen && work[si + clen] != b'/' {
            if clen + 1 >= comp.len() {
                fail!(-abi::ENAMETOOLONG);
            }
            comp[clen] = work[si + clen];
            clen += 1;
        }
        let mut ri = si + clen;
        while ri < wlen && work[ri] == b'/' {
            ri += 1;
        }
        let has_more = ri < wlen;
        let is_dot = clen == 1 && comp[0] == b'.';
        let is_dotdot = clen == 2 && comp[0] == b'.' && comp[1] == b'.';

        if is_dot {
            let n = wlen - ri;
            work.copy_within(ri..wlen, 0);
            work[n] = 0;
            continue;
        }
        if is_dotdot {
            if owned != 0 && depth > 0 {
                let nfd = sys::gate6(
                    abi::NR_OPENAT,
                    cur_fd as i64,
                    b"..\0".as_ptr() as i64,
                    (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC | abi::O_NOFOLLOW) as i64,
                    0,
                    0,
                    0,
                );
                if nfd < 0 {
                    fail!(nfd as i32);
                }
                let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
                cur_fd = nfd as i32;
                depth -= 1;
            } else if depth == 0 && cur_bind.is_some() && sys::bind_guest(cur_bind.unwrap()) != b"/"
            {
                // ".." at a bind root crosses back to the guest parent mount
                // (e.g. /dev/.. -> /), matching kernel mount semantics instead
                // of clamping inside the bind. RESOLVE_NO_XDEV fails closed.
                if no_xdev {
                    fail!(-abi::EXDEV);
                }
                let bg = sys::bind_guest(cur_bind.unwrap());
                let parent: &[u8] = match bg.iter().rposition(|&c| c == b'/') {
                    Some(i) if i > 0 => &bg[..i],
                    _ => b"/",
                };
                let (nb, nskip) = match match_bind(parent) {
                    Some((i, s)) => (Some(i), s),
                    None => (None, 0usize),
                };
                if owned != 0 {
                    let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
                    owned = 0;
                }
                cur_bind = nb;
                cur_mount = match nb {
                    Some(i) => i as i32,
                    None => -1,
                };
                cur_fd = match nb {
                    Some(i) => sys::bind_fd(i),
                    None => sys::rootfd(),
                };
                depth = 0;
                let rem = skip_slashes(&parent[nskip.min(parent.len())..]);
                let mut nw = [0u8; ZD_MAX_PATH];
                if zscpy(&mut nw, rem) != 0 {
                    fail!(-abi::ENAMETOOLONG);
                }
                if has_more {
                    if !rem.is_empty() && zscat(&mut nw, b"/") != 0 {
                        fail!(-abi::ENAMETOOLONG);
                    }
                    if zscat(&mut nw, &work[ri..wlen]) != 0 {
                        fail!(-abi::ENAMETOOLONG);
                    }
                }
                if zscpy(&mut work, content(&nw)) != 0 {
                    fail!(-abi::ENAMETOOLONG);
                }
                continue;
            }
            let n = wlen - ri;
            work.copy_within(ri..wlen, 0);
            work[n] = 0;
            continue;
        }

        let comp_s: &[u8] = &comp[..clen];

        if !has_more {
            // final component
            if !follow_final {
                let pr = policy_check_resolved_engine(cur_bind, cur_fd, comp_s, &mut ro);
                if pr != 0 {
                    fail!(pr);
                }
                let cr = zscpy(out_name, comp_s);
                if cr != 0 {
                    fail!(cr);
                }
                if let Some(r) = out_ro.as_deref_mut() {
                    *r = ro;
                }
                if let Some(o) = out_owned.as_deref_mut() {
                    *o = owned;
                }
                *out_dirfd = cur_fd;
                return 0;
            }
            let mut final_magic_fd: i32 = -1;
            let final_is_magic =
                proc_fd_dir_comp_is_magic(cur_bind, cur_fd, comp_s, Some(&mut final_magic_fd));
            if final_is_magic != 0 && sys::is_internal_fd(final_magic_fd) {
                fail!(-abi::ENOENT);
            }
            let rl: i64;
            {
                let mut verr: i32 = 0;
                let is_proc = cur_bind.map(|i| sys::bind_kind(i)) == Some(abi::ZD_BIND_PROC);
                if is_proc
                    && proc_virtual_link_target_at(cur_fd, comp_s, &mut linkbuf, &mut verr)
                {
                    if verr != 0 {
                        fail!(verr);
                    }
                    let vl = zlen(&linkbuf);
                    if vl == 0 || vl >= ZD_MAX_PATH {
                        fail!(-abi::ENAMETOOLONG);
                    }
                    rl = vl as i64;
                } else {
                    rl = sys::gate6(
                        abi::NR_READLINKAT,
                        cur_fd as i64,
                        comp.as_ptr() as i64,
                        linkbuf.as_mut_ptr() as i64,
                        (ZD_MAX_PATH - 1) as i64,
                        0,
                        0,
                    );
                }
            }
            if rl > 0 {
                if reject_symlinks {
                    fail!(-abi::ELOOP);
                }
                if no_magiclinks
                    && cur_bind.map(|i| sys::bind_kind(i)) == Some(abi::ZD_BIND_PROC)
                {
                    fail!(-abi::ELOOP);
                }
                sys::stat_inc(sys::STAT_SYMLINKS);
                linkbuf[rl as usize] = 0;
                links += 1;
                if links > abi::ZD_MAX_LINKS as i32 {
                    fail!(-abi::ELOOP);
                }
                if final_is_magic != 0 {
                    let mut gview = [0u8; ZD_MAX_PATH];
                    let mut vpath = 0i32;
                    let mut vdel = 0i32;
                    let vr = proc_fd_target_to_guest(
                        content(&linkbuf),
                        &mut gview,
                        Some(&mut vpath),
                        Some(&mut vdel),
                    );
                    if vr != 0 {
                        fail!(vr);
                    }
                    if vpath == 0 {
                        fail!(-abi::ENXIO);
                    }
                    if vdel != 0 {
                        fail!(-abi::ENOENT);
                    }
                    if zscpy(&mut linkbuf, content(&gview)) != 0 {
                        fail!(-abi::ENAMETOOLONG);
                    }
                }
                if linkbuf[0] == b'/' {
                    let lb = content(&linkbuf);
                    let (nb, nskip) = match match_bind(lb) {
                        Some((i, s)) => (Some(i), s),
                        None => (None, 0usize),
                    };
                    let nmount = match nb {
                        Some(i) => i as i32,
                        None => -1,
                    };
                    if no_xdev && nmount != cur_mount {
                        fail!(-abi::EXDEV);
                    }
                    if owned != 0 {
                        let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
                        owned = 0;
                    }
                    cur_bind = nb;
                    cur_mount = nmount;
                    cur_fd = match nb {
                        Some(i) => sys::bind_fd(i),
                        None => sys::rootfd(),
                    };
                    depth = 0;
                    let np = skip_slashes(&lb[nskip.min(lb.len())..]);
                    if zscpy(&mut work, np) != 0 {
                        fail!(-abi::ENAMETOOLONG);
                    }
                } else if zscpy(&mut work, content(&linkbuf)) != 0 {
                    fail!(-abi::ENAMETOOLONG);
                }
                continue;
            }
            {
                let pr = policy_check_resolved_engine(cur_bind, cur_fd, comp_s, &mut ro);
                if pr != 0 {
                    fail!(pr);
                }
            }
            let cr = zscpy(out_name, comp_s);
            if cr != 0 {
                fail!(cr);
            }
            if let Some(r) = out_ro.as_deref_mut() {
                *r = ro;
            }
            if let Some(o) = out_owned.as_deref_mut() {
                *o = owned;
            }
            *out_dirfd = cur_fd;
            return 0;
        }

        // intermediate component
        let mut mid_magic_fd: i32 = -1;
        let mid_is_magic =
            proc_fd_dir_comp_is_magic(cur_bind, cur_fd, comp_s, Some(&mut mid_magic_fd));
        if mid_is_magic != 0 && sys::is_internal_fd(mid_magic_fd) {
            fail!(-abi::ENOENT);
        }
        let rl: i64;
        {
            let mut verr: i32 = 0;
            let is_proc = cur_bind.map(|i| sys::bind_kind(i)) == Some(abi::ZD_BIND_PROC);
            if is_proc
                && proc_virtual_link_target_at(cur_fd, comp_s, &mut linkbuf, &mut verr)
            {
                if verr != 0 {
                    fail!(verr);
                }
                let vl = zlen(&linkbuf);
                if vl == 0 || vl >= ZD_MAX_PATH {
                    fail!(-abi::ENAMETOOLONG);
                }
                rl = vl as i64;
            } else {
                rl = sys::gate6(
                    abi::NR_READLINKAT,
                    cur_fd as i64,
                    comp.as_ptr() as i64,
                    linkbuf.as_mut_ptr() as i64,
                    (ZD_MAX_PATH - 1) as i64,
                    0,
                    0,
                );
            }
        }
        if rl > 0 {
            if reject_symlinks
                || (no_magiclinks && cur_bind.map(|i| sys::bind_kind(i)) == Some(abi::ZD_BIND_PROC))
            {
                fail!(-abi::ELOOP);
            }
            sys::stat_inc(sys::STAT_SYMLINKS);
            linkbuf[rl as usize] = 0;
            links += 1;
            if links > abi::ZD_MAX_LINKS as i32 {
                fail!(-abi::ELOOP);
            }
            if mid_is_magic != 0 {
                let mut gview = [0u8; ZD_MAX_PATH];
                let mut vpath = 0i32;
                let mut vdel = 0i32;
                let vr = proc_fd_target_to_guest(
                    content(&linkbuf),
                    &mut gview,
                    Some(&mut vpath),
                    Some(&mut vdel),
                );
                if vr != 0 {
                    fail!(vr);
                }
                if vpath == 0 {
                    fail!(-abi::ENXIO);
                }
                if vdel != 0 {
                    fail!(-abi::ENOENT);
                }
                if zscpy(&mut linkbuf, content(&gview)) != 0 {
                    fail!(-abi::ENAMETOOLONG);
                }
            }
            if linkbuf[0] == b'/' {
                let lb = content(&linkbuf);
                let (nb, nskip) = match match_bind(lb) {
                    Some((i, s)) => (Some(i), s),
                    None => (None, 0usize),
                };
                let nmount = match nb {
                    Some(i) => i as i32,
                    None => -1,
                };
                if no_xdev && nmount != cur_mount {
                    fail!(-abi::EXDEV);
                }
                if owned != 0 {
                    let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
                    owned = 0;
                }
                cur_bind = nb;
                cur_mount = nmount;
                cur_fd = match nb {
                    Some(i) => sys::bind_fd(i),
                    None => sys::rootfd(),
                };
                depth = 0;
                let np = skip_slashes(&lb[nskip.min(lb.len())..]);
                if zscpy(&mut tmp, np) != 0 {
                    fail!(-abi::ENAMETOOLONG);
                }
            } else if zscpy(&mut tmp, content(&linkbuf)) != 0 {
                fail!(-abi::ENAMETOOLONG);
            }
            // append remaining components
            if has_more {
                if zscat(&mut tmp, b"/") != 0 || zscat(&mut tmp, &work[ri..wlen]) != 0 {
                    fail!(-abi::ENAMETOOLONG);
                }
            }
            if zscpy(&mut work, content(&tmp)) != 0 {
                fail!(-abi::ENAMETOOLONG);
            }
            continue;
        }
        let nfd = sys::gate6(
            abi::NR_OPENAT,
            cur_fd as i64,
            comp.as_ptr() as i64,
            (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC | abi::O_NOFOLLOW) as i64,
            0,
            0,
            0,
        );
        if nfd < 0 {
            fail!(nfd as i32);
        }
        if owned != 0 {
            let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
        }
        cur_fd = nfd as i32;
        owned = 1;
        depth += 1;
        let n = wlen - ri;
        work.copy_within(ri..wlen, 0);
        work[n] = 0;
    }
}

/// C `resolve_abs`（zd_sv.c:1723）。
pub fn resolve_abs(
    path: &[u8],
    follow_final: bool,
    out_dirfd: &mut i32,
    out_owned: Option<&mut i32>,
    out_name: &mut [u8],
) -> i32 {
    resolve_abs_ex(
        path,
        follow_final,
        false,
        false,
        false,
        out_dirfd,
        out_owned,
        out_name,
        None,
    )
}

// ===========================================================================
// fd / proc 视图回译辅助
// ===========================================================================

/// C `fd_to_host_path`（zd_sv.c:1732）：经 `/proc/self/fd/<fd>` 读宿主路径。
pub fn fd_to_host_path(fd: i32, out: &mut [u8]) -> i32 {
    let cap = out.len();
    if fd < 0 || cap < 2 {
        return -abi::EBADF;
    }
    sys::stat_inc(sys::STAT_FD_LOOKUPS);
    let mut proc = [0u8; 48];
    let _ = zscpy(&mut proc, b"/proc/self/fd/");
    let (num, n) = fd_num(fd);
    if n == 0 || zscat(&mut proc, &num[..n]) != 0 {
        return -abi::ENAMETOOLONG;
    }
    let rl = sys::gate6(
        abi::NR_READLINKAT,
        abi::AT_FDCWD as i64,
        proc.as_ptr() as i64,
        out.as_mut_ptr() as i64,
        (cap - 1) as i64,
        0,
        0,
    );
    if rl < 0 {
        return rl as i32;
    }
    out[rl as usize] = 0;
    0
}

/// C `fd_proc_path`（zd_sv.c:1758）：构造 `/proc/self/fd/<fd>`（容量不足 -EINVAL/-ENAMETOOLONG）。
pub fn fd_proc_path(fd: i32, out: &mut [u8]) -> i32 {
    let cap = out.len();
    if fd < 0 || cap < 20 {
        return -abi::EINVAL;
    }
    let pfx = b"/proc/self/fd/";
    let mut p = 0usize;
    while p < pfx.len() && p + 12 < cap {
        out[p] = pfx[p];
        p += 1;
    }
    let (num, n) = fd_num(fd);
    if n == 0 || p + n + 1 > cap {
        return -abi::ENAMETOOLONG;
    }
    out[p..p + n].copy_from_slice(&num[..n]);
    p += n;
    out[p] = 0;
    0
}

/// C `resolution_proc_path`（zd_sv.c:1777）：`/proc/self/fd/<dfd>[/name]`。
pub fn resolution_proc_path(
    dfd: i32,
    name: Option<&[u8]>,
    with_name: bool,
    out: &mut [u8],
) -> i32 {
    let rr = fd_proc_path(dfd, out);
    if rr != 0 {
        return rr;
    }
    if !with_name {
        return 0;
    }
    let name = match name {
        Some(n) if !n.is_empty() => n,
        _ => return 0,
    };
    // A resolved "." means the syscall targets the directory itself (for
    // example "/tmp/." or "/tmp/"). Append "/." so l*xattr and DONT_FOLLOW
    // inotify operate on the directory, not on the /proc/self/fd magic link.
    let tail: &[u8] = if zscmp(name, b".") == 0 { b"/." } else { name };
    let cap = out.len();
    let need_slash = tail[0] != b'/';
    let l = zlen(out);
    let nl = tail.len();
    if l + (need_slash as usize) + nl + 1 > cap {
        return -abi::ENAMETOOLONG;
    }
    let mut o = l;
    if need_slash {
        out[o] = b'/';
        o += 1;
    }
    out[o..o + nl].copy_from_slice(tail);
    out[o + nl] = 0;
    0
}

/// C `open_pinned_final`（zd_sv.c:1799）：O_PATH|O_NOFOLLOW 钉住最终组件并 fstat 拒绝 symlink。
pub fn open_pinned_final(dfd: i32, name: &[u8], out_fd: &mut i32) -> i32 {
    let pfd = sys::gate6(
        abi::NR_OPENAT,
        dfd as i64,
        name.as_ptr() as i64,
        (abi::O_PATH | abi::O_NOFOLLOW | abi::O_CLOEXEC) as i64,
        0,
        0,
        0,
    );
    if pfd < 0 {
        return pfd as i32;
    }
    let mut st = abi::Stat::zeroed();
    let fr = sys::gate6(
        abi::NR_FSTAT,
        pfd,
        &mut st as *mut abi::Stat as i64,
        0,
        0,
        0,
        0,
    );
    if fr < 0 {
        let _ = sys::gate6(abi::NR_CLOSE, pfd, 0, 0, 0, 0, 0);
        return fr as i32;
    }
    if is_lnk(st.st_mode) {
        let _ = sys::gate6(abi::NR_CLOSE, pfd, 0, 0, 0, 0, 0);
        return -abi::EAGAIN;
    }
    *out_fd = pfd as i32;
    0
}

/// C `open_final_atomic`（zd_sv.c:1822）。
pub fn open_final_atomic(
    dfd: i32,
    name: &[u8],
    flags: i32,
    mode: u64,
    follow: bool,
    retry: &mut i32,
) -> i64 {
    let use_flags = flags | if follow { abi::O_NOFOLLOW } else { 0 };
    let fd = sys::gate6(
        abi::NR_OPENAT,
        dfd as i64,
        name.as_ptr() as i64,
        use_flags as i64,
        mode as i64,
        0,
        0,
    );
    *retry = 0;
    if follow && fd >= 0 && (flags & abi::O_PATH) != 0 {
        let mut st = abi::Stat::zeroed();
        let fr = sys::gate6(
            abi::NR_FSTAT,
            fd,
            &mut st as *mut abi::Stat as i64,
            0,
            0,
            0,
            0,
        );
        if fr == 0 && is_lnk(st.st_mode) {
            let _ = sys::gate6(abi::NR_CLOSE, fd, 0, 0, 0, 0, 0);
            *retry = 1;
            return -(abi::EAGAIN as i64);
        }
    }
    fd
}

/// C `final_is_symlink_at`（zd_sv.c:1841）。
pub fn final_is_symlink_at(dfd: i32, name: &[u8]) -> i32 {
    let mut st = abi::Stat::zeroed();
    let r = sys::gate6(
        abi::NR_NEWFSTATAT,
        dfd as i64,
        name.as_ptr() as i64,
        &mut st as *mut abi::Stat as i64,
        abi::AT_SYMLINK_NOFOLLOW as i64,
        0,
        0,
    );
    if r == 0 && is_lnk(st.st_mode) {
        1
    } else {
        0
    }
}

/// C `fd_is_memfd`（zd_sv.c:1849）。
pub fn fd_is_memfd(fd: i32) -> i32 {
    let mut host = [0u8; 256];
    if fd_to_host_path(fd, &mut host) != 0 {
        return 0;
    }
    if zsncmp(content(&host), b"/memfd:", 7) == 0 {
        1
    } else {
        0
    }
}

/// C `host_path_to_guest`（zd_sv.c:1857）：rootfs/bind 宿主路径回译 guest 路径。
pub fn host_path_to_guest(host: &[u8], out: &mut [u8]) -> i32 {
    if host.is_empty() || host[0] != b'/' || out.len() < 2 {
        return -abi::ENOENT;
    }
    let mut best: i32 = -1; // -2 = rootfs, >=0 = bind index
    let mut best_len = 0usize;
    let root = sys::root_host();
    let rl = root.len();
    if rl > 0 && zsncmp(host, root, rl) == 0 && (at(host, rl) == 0 || at(host, rl) == b'/') {
        best = -2;
        best_len = rl;
    }
    for i in 0..sys::bind_count() {
        let bh = sys::bind_host(i);
        let hl = bh.len();
        if hl == 0 || zsncmp(host, bh, hl) != 0 {
            continue;
        }
        if at(host, hl) != 0 && at(host, hl) != b'/' {
            continue;
        }
        // A more specific bind (e.g. /dev/shm backed by a rootfs subdir)
        // must win over the shorter rootfs or parent bind prefix. Equal-length
        // ties keep the first declared bind, matching match_bind(); ambiguous
        // duplicate guest/host or rootfs-alias binds are rejected at startup.
        if best == -1 || hl > best_len {
            best = i as i32;
            best_len = hl;
        }
    }
    if best == -2 {
        if at(host, rl) == 0 {
            return zscpy(out, b"/");
        }
        return zscpy(out, &host[rl..]);
    }
    if best >= 0 {
        let mut tmp = [0u8; ZD_MAX_PATH];
        if zscpy(&mut tmp, sys::bind_guest(best as usize)) != 0 {
            return -abi::ENAMETOOLONG;
        }
        if at(host, best_len) == b'/' && zscat(&mut tmp, &host[best_len..]) != 0 {
            return -abi::ENAMETOOLONG;
        }
        return zscpy(out, content(&tmp));
    }
    -abi::ENOENT
}

/// C `capture_exec_guest_path`（zd_sv.c:1899）：exec 关键路径最小栈版本，
/// 结果写入 `g_exec_exe_host` / `g_exec_exe_guest`。
pub fn capture_exec_guest_path(fd: i32, guest_path: &[u8]) -> i32 {
    let mut host = sys::exec_exe_host();
    let mut guest = sys::exec_exe_guest();
    guest.as_mut_slice()[0] = 0;

    if fd >= 0 {
        let mut proc = [0u8; 48];
        if zscpy(&mut proc, b"/proc/self/fd/") == 0 {
            let (num, ni) = fd_num(fd);
            if ni > 0 && zscat(&mut proc, &num[..ni]) == 0 {
                let n = sys::gate6(
                    abi::NR_READLINKAT,
                    abi::AT_FDCWD as i64,
                    proc.as_ptr() as i64,
                    host.as_mut_ptr() as i64,
                    (ZD_MAX_PATH - 1) as i64,
                    0,
                    0,
                );
                if n > 0 && n < ZD_MAX_PATH as i64 {
                    host[n as usize] = 0;
                    let h = host.as_slice();
                    let root = sys::root_host();
                    let rl = root.len();
                    if rl > 0 && zsncmp(h, root, rl) == 0 && (at(h, rl) == 0 || at(h, rl) == b'/')
                    {
                        let src: &[u8] = if at(h, rl) == 0 { b"/" } else { &h[rl..] };
                        let _ = zscpy(guest.as_mut_slice(), src);
                    } else {
                        let mut best: i32 = -1;
                        let mut best_len = 0usize;
                        for i in 0..sys::bind_count() {
                            let bh = sys::bind_host(i);
                            let hl = bh.len();
                            if hl == 0 || zsncmp(h, bh, hl) != 0 {
                                continue;
                            }
                            if at(h, hl) != 0 && at(h, hl) != b'/' {
                                continue;
                            }
                            if best == -1 || hl > best_len {
                                best = i as i32;
                                best_len = hl;
                            }
                        }
                        if best >= 0
                            && zscpy(guest.as_mut_slice(), sys::bind_guest(best as usize)) == 0
                        {
                            if at(h, best_len) == b'/' {
                                let _ = zscat(guest.as_mut_slice(), &h[best_len..]);
                            }
                        } else if best >= 0 {
                            guest.as_mut_slice()[0] = 0;
                        }
                    }
                }
            }
        }
    }
    if guest.as_slice().first().copied() == Some(b'/') {
        return 1;
    }
    guest.as_mut_slice()[0] = 0;
    if !guest_path.is_empty()
        && guest_path[0] == b'/'
        && zsncmp(guest_path, b"/proc/", 6) != 0
        && zsncmp(guest_path, b"/dev/fd", 7) != 0
        && zscpy(guest.as_mut_slice(), guest_path) == 0
    {
        return 1;
    }
    0
}

/// C `fd_to_guest_path`（zd_sv.c:1976）。
pub fn fd_to_guest_path(fd: i32, out: &mut [u8]) -> i32 {
    if fd < 0 || out.len() < 2 {
        return -abi::EBADF;
    }
    sys::stat_inc(sys::STAT_FD_LOOKUPS);
    let mut proc = [0u8; 48];
    let _ = zscpy(&mut proc, b"/proc/self/fd/");
    let (num, ni) = fd_num(fd);
    if ni == 0 || zscat(&mut proc, &num[..ni]) != 0 {
        return -abi::ENAMETOOLONG;
    }
    let mut host = [0u8; ZD_MAX_PATH];
    let n = sys::gate6(
        abi::NR_READLINKAT,
        abi::AT_FDCWD as i64,
        proc.as_ptr() as i64,
        host.as_mut_ptr() as i64,
        (ZD_MAX_PATH - 1) as i64,
        0,
        0,
    );
    if n < 0 {
        return n as i32;
    }
    host[n as usize] = 0;
    host_path_to_guest(content(&host), out)
}

/// C `proc_comp_is`（zd_sv.c:2003）。
pub fn proc_comp_is(p: &[u8], n: usize, lit: &[u8]) -> i32 {
    if n == lit.len() && zsncmp(p, lit, lit.len()) == 0 {
        1
    } else {
        0
    }
}

/// C `proc_parse_fd_digits`（zd_sv.c:2009）：纯数字串 → fd；返回 1/0（写 out_fd）。
pub fn proc_parse_fd_digits(s: &[u8], n: usize, out_fd: &mut i32) -> i32 {
    if n == 0 || n > 10 || s.len() < n {
        return 0;
    }
    match util_parse_fd_digits(&s[..n]) {
        Some(v) => {
            *out_fd = v;
            1
        }
        None => 0,
    }
}

/// C `proc_fd_target_to_guest`（zd_sv.c:2027）：宿主 readlink 内容 → guest 视图。
pub fn proc_fd_target_to_guest(
    raw: &[u8],
    out: &mut [u8],
    mut out_is_path: Option<&mut i32>,
    mut out_deleted: Option<&mut i32>,
) -> i32 {
    if let Some(p) = out_is_path.as_deref_mut() {
        *p = 0;
    }
    if let Some(d) = out_deleted.as_deref_mut() {
        *d = 0;
    }
    if raw.is_empty() {
        return -abi::ENOENT;
    }
    const SUFFIX: &[u8] = b" (deleted)";
    let sl = SUFFIX.len();
    let mut len = raw.len();
    let mut deleted = 0i32;
    if len > sl && zsncmp(&raw[len - sl..], SUFFIX, sl) == 0 {
        deleted = 1;
        len -= sl;
    }
    if raw[0] != b'/' {
        if zscpy(out, raw) != 0 {
            return -abi::ENAMETOOLONG;
        }
        return 0;
    }
    if zsncmp(raw, b"/memfd:", 7) == 0 {
        if zscpy(out, raw) != 0 {
            return -abi::ENAMETOOLONG;
        }
        if let Some(d) = out_deleted.as_deref_mut() {
            *d = deleted;
        }
        return 0;
    }
    if len == 0 || len >= ZD_MAX_PATH {
        return -abi::ENAMETOOLONG;
    }
    let base = &raw[..len];
    let mut mapped = [0u8; ZD_MAX_PATH];
    let mr = host_path_to_guest(base, &mut mapped);
    if mr != 0 {
        return -abi::EACCES;
    }
    let mc = content(&mapped);
    if deleted != 0 {
        let need = mc.len() + sl + 1;
        if need > out.len() {
            return -abi::ENAMETOOLONG;
        }
        if zscpy(out, mc) != 0 || zscat(out, SUFFIX) != 0 {
            return -abi::ENAMETOOLONG;
        }
    } else if zscpy(out, mc) != 0 {
        return -abi::ENAMETOOLONG;
    }
    if let Some(p) = out_is_path.as_deref_mut() {
        *p = 1;
    }
    if let Some(d) = out_deleted.as_deref_mut() {
        *d = deleted;
    }
    0
}

/// C `proc_fd_guest_path_parse`（zd_sv.c:2074）：解析 guest `/proc/{self|thread-self|<own-pid>}/fd/<n>`。
pub fn proc_fd_guest_path_parse(abs: &[u8], out_fd: &mut i32) -> i32 {
    if abs.is_empty() || abs[0] != b'/' {
        return 0;
    }
    if zsncmp(abs, b"/proc/", 6) != 0 {
        return 0;
    }
    let p0 = 6usize;
    if p0 > abs.len() {
        return 0;
    }
    let mut e = p0;
    while e < abs.len() && abs[e] != b'/' {
        e += 1;
    }
    let comp = &abs[p0..e];
    let n = comp.len();
    let is_self =
        proc_comp_is(comp, n, b"self") != 0 || proc_comp_is(comp, n, b"thread-self") != 0;
    if !is_self {
        let mut pid = 0i32;
        if proc_parse_fd_digits(comp, n, &mut pid) == 0 || pid != sys::zgetpid() {
            return 0;
        }
    }
    if e >= abs.len() || abs[e] != b'/' {
        return 0;
    }
    let p1 = &abs[e + 1..];
    if zsncmp(p1, b"fd/", 3) != 0 {
        return 0;
    }
    if p1.len() <= 3 {
        return 0;
    }
    let p2 = &p1[3..];
    let mut ee = 0usize;
    while ee < p2.len() && p2[ee].is_ascii_digit() {
        ee += 1;
    }
    if ee != p2.len() {
        return 0;
    }
    proc_parse_fd_digits(p2, ee, out_fd)
}

/// C `proc_fd_readlink_view`（zd_sv.c:2134）：fd magic link 的 guest 视图写回。
pub fn proc_fd_readlink_view(pvfd: i32, ubuf: usize, ubufsz: usize) -> i64 {
    if sys::is_internal_fd(pvfd) || !sys::zfd_alive(pvfd) {
        return -(abi::ENOENT as i64);
    }
    if sys::vseat_configured() && sys::vseat_fd_is_seat(pvfd) {
        if !sys::vseat_active_ok() {
            return -(abi::EIO as i64);
        }
        if ubufsz == 0 {
            return -(abi::EINVAL as i64);
        }
        if ubuf == 0 {
            return -(abi::EFAULT as i64);
        }
        let view = abi::ZD_VSEAT_TTY_PATH;
        let copy = if view.len() < ubufsz { view.len() } else { ubufsz };
        if sys::user_write(ubuf, &view[..copy]) != 0 {
            return -(abi::EFAULT as i64);
        }
        return copy as i64;
    }
    let mut raw = [0u8; ZD_MAX_PATH];
    let fr = fd_to_host_path(pvfd, &mut raw);
    if fr != 0 {
        return fr as i64;
    }
    let mut view = [0u8; ZD_MAX_PATH];
    let mut vpath = 0i32;
    let mut vdel = 0i32;
    let tr = proc_fd_target_to_guest(
        content(&raw),
        &mut view,
        Some(&mut vpath),
        Some(&mut vdel),
    );
    if tr != 0 {
        return tr as i64;
    }
    let vc = content(&view);
    let vlen = vc.len();
    if ubufsz == 0 {
        return -(abi::EINVAL as i64);
    }
    if ubuf == 0 {
        return -(abi::EFAULT as i64);
    }
    let copy = if vlen < ubufsz { vlen } else { ubufsz };
    if sys::user_write(ubuf, &vc[..copy]) != 0 {
        return -(abi::EFAULT as i64);
    }
    copy as i64
}

/// C `proc_fd_dir_path_comp_is_magic`（zd_sv.c:2164）。
pub fn proc_fd_dir_path_comp_is_magic(
    dirfd: i32,
    comp: &[u8],
    out_fd: Option<&mut i32>,
) -> i32 {
    if comp.is_empty() {
        return 0;
    }
    let mut fd = -1i32;
    if proc_parse_fd_digits(comp, comp.len(), &mut fd) == 0 {
        return 0;
    }
    let mut hp = [0u8; 256];
    if fd_to_host_path(dirfd, &mut hp) != 0 {
        return 0;
    }
    let h = content(&hp);
    let l = h.len();
    if l < 4 || zscmp(&h[l - 3..], b"/fd") != 0 {
        return 0;
    }
    if zsncmp(h, b"/proc/", 6) != 0 {
        return 0;
    }
    if let Some(o) = out_fd {
        *o = fd;
    }
    1
}

/// C `proc_fd_dir_comp_is_magic`（zd_sv.c:2179）：仅 proc bind 下的 fd 数字组件。
pub fn proc_fd_dir_comp_is_magic(
    cur_bind: Option<usize>,
    dirfd: i32,
    comp: &[u8],
    out_fd: Option<&mut i32>,
) -> i32 {
    let kind = match cur_bind {
        Some(i) => sys::bind_kind(i),
        None => abi::ZD_BIND_NORMAL,
    };
    if cur_bind.is_none() || kind != abi::ZD_BIND_PROC {
        return 0;
    }
    proc_fd_dir_path_comp_is_magic(dirfd, comp, out_fd)
}

/// C `proc_virtual_link_target_at`（zd_sv.c:2193）：仅本进程的 proc 虚拟链接
/// （exe/cwd/root、/proc/<own-pid>、/proc/<own-tid>/task、fd/exe）。
/// 返回 true 表示 comp 已识别（结果/错误写 out/out_err）；false 走宿主 symlink 路径。
pub fn proc_virtual_link_target_at(
    dirfd: i32,
    comp: &[u8],
    out: &mut [u8],
    out_err: &mut i32,
) -> bool {
    *out_err = 0;
    if comp.is_empty() {
        return false;
    }
    let is_exe = zscmp(comp, b"exe") == 0;
    let is_cwd = zscmp(comp, b"cwd") == 0;
    let is_root = zscmp(comp, b"root") == 0;
    if !is_exe && !is_cwd && !is_root {
        return false;
    }
    let mut hp = [0u8; 256];
    if fd_to_host_path(dirfd, &mut hp) != 0 {
        return false;
    }
    let h = content(&hp);
    if zsncmp(h, b"/proc/", 6) != 0 {
        return false;
    }
    let p = &h[6..];
    let mut e = 0usize;
    while e < p.len() && p[e].is_ascii_digit() {
        e += 1;
    }
    let mut pid = 0i32;
    if e == 0 || proc_parse_fd_digits(p, e, &mut pid) == 0 {
        return false;
    }
    if pid != sys::zgetpid() {
        // Other guest PIDs are out of P0-2 scope; fail closed instead of
        // letting the resolver follow host /proc/<pid>/exe and leak host paths.
        *out_err = -abi::ENOENT;
        return true;
    }
    let rest = &p[e..];
    let mut is_fd_dir = false;
    if rest.is_empty() {
        // /proc/<own-pid>
    } else if zscmp(rest, b"/fd") == 0 {
        is_fd_dir = true;
    } else if zsncmp(rest, b"/task/", 6) == 0 {
        let t = &rest[6..];
        let mut te = 0usize;
        while te < t.len() && t[te].is_ascii_digit() {
            te += 1;
        }
        let mut tid = 0i32;
        if te == 0 || te != t.len() || proc_parse_fd_digits(t, te, &mut tid) == 0 {
            return false;
        }
        if tid != sys::zgettid() {
            *out_err = -abi::ENOENT;
            return true;
        }
    } else {
        return false;
    }
    if is_fd_dir && !is_exe {
        return false;
    }
    if is_root {
        if out.len() < 2 {
            *out_err = -abi::ENAMETOOLONG;
            return true;
        }
        out[0] = b'/';
        out[1] = 0;
        return true;
    }
    if is_cwd {
        if out.len() < 2 {
            *out_err = -abi::ENAMETOOLONG;
            return true;
        }
        if cwd_to_guest_base(out) != 0 {
            out[0] = b'/';
            out[1] = 0;
        }
        return true;
    }
    let gexe = sys::guest_exe();
    if gexe.is_empty() || gexe[0] != b'/' {
        *out_err = -abi::ENOENT;
        return true;
    }
    if zscpy(out, gexe) != 0 {
        *out_err = -abi::ENAMETOOLONG;
        return true;
    }
    true
}

/// C `proc_virtual_readlink_try`（zd_sv.c:2273）：虚拟 proc 链接 readlink 写回。
pub fn proc_virtual_readlink_try(
    dirfd: i32,
    comp: &[u8],
    ubuf: usize,
    ubufsz: usize,
    out_ret: &mut i64,
) -> i32 {
    let mut tgt = [0u8; ZD_MAX_PATH];
    let mut verr = 0i32;
    if !proc_virtual_link_target_at(dirfd, comp, &mut tgt, &mut verr) {
        return 0;
    }
    if verr != 0 {
        *out_ret = verr as i64;
        return 1;
    }
    if ubufsz == 0 {
        *out_ret = -(abi::EINVAL as i64);
        return 1;
    }
    if ubuf == 0 {
        *out_ret = -(abi::EFAULT as i64);
        return 1;
    }
    let tc = content(&tgt);
    let vlen = tc.len();
    let copy = if vlen < ubufsz { vlen } else { ubufsz };
    if copy != 0 && sys::user_write(ubuf, &tc[..copy]) != 0 {
        *out_ret = -(abi::EFAULT as i64);
        return 1;
    }
    *out_ret = copy as i64;
    1
}

/// C `cwd_to_guest_base`（zd_sv.c:2307）。
pub fn cwd_to_guest_base(out: &mut [u8]) -> i32 {
    let mut cwd = [0u8; ZD_MAX_PATH];
    let gr = sys::gate6(
        abi::NR_GETCWD,
        cwd.as_mut_ptr() as i64,
        ZD_MAX_PATH as i64,
        0,
        0,
        0,
        0,
    );
    if gr >= 0 && host_path_to_guest(content(&cwd), out) == 0 {
        return 0;
    }
    let fb: &[u8] = if sys::guest_cwd().first().copied() == Some(b'/') {
        sys::guest_cwd()
    } else {
        b"/"
    };
    zscpy(out, fb)
}

/// C `guest_abs_for_at`（zd_sv.c:2319）。
pub fn guest_abs_for_at(dirfd: i32, path: Option<&[u8]>, out: &mut [u8]) -> i32 {
    let path = match path {
        Some(p) => p,
        None => return -abi::EFAULT,
    };
    if !path.is_empty() && path[0] == b'/' {
        if path.len() + 1 > out.len() {
            return -abi::ENAMETOOLONG;
        }
        return zscpy(out, path);
    }
    let mut base = [0u8; ZD_MAX_PATH];
    let br: i32;
    if dirfd == abi::AT_FDCWD {
        br = cwd_to_guest_base(&mut base);
    } else {
        br = fd_to_guest_path(dirfd, &mut base);
        if br != 0 {
            return if sys::zfd_alive(dirfd) {
                -abi::EXDEV
            } else {
                -abi::EBADF
            };
        }
    }
    if br != 0 {
        return br;
    }
    let b = content(&base);
    if b.is_empty() || b[0] != b'/' {
        return -abi::ENOENT;
    }
    let bl = b.len();
    let pl = path.len();
    let extra = if bl > 0 && b[bl - 1] == b'/' { 0 } else { 1 };
    let need = bl + extra + pl + 1;
    if need > out.len() {
        return -abi::ENAMETOOLONG;
    }
    out[..bl].copy_from_slice(b);
    let mut o = bl;
    if o > 0 && out[o - 1] != b'/' && pl > 0 {
        out[o] = b'/';
        o += 1;
    }
    out[o..o + pl].copy_from_slice(path);
    out[o + pl] = 0;
    0
}

/// C `resolve_at_ex_flags_xdev`（zd_sv.c:2346）。
#[allow(clippy::too_many_arguments)]
pub fn resolve_at_ex_flags_xdev(
    dirfd: i32,
    path: Option<&[u8]>,
    follow_final: bool,
    reject_symlinks: bool,
    no_magiclinks: bool,
    no_xdev: bool,
    out_dirfd: &mut i32,
    out_owned: Option<&mut i32>,
    out_name: &mut [u8],
    out_ro: Option<&mut i32>,
) -> i32 {
    let path = match path {
        Some(p) => p,
        None => return -abi::EFAULT,
    };
    if path.is_empty() {
        return -abi::ENOENT;
    }
    let mut abs = [0u8; ZD_MAX_PATH];
    let rr = guest_abs_for_at(dirfd, Some(path), &mut abs);
    if rr != 0 {
        return rr;
    }
    let alen = zlen(&abs);
    resolve_abs_ex(
        &abs[..alen],
        follow_final,
        reject_symlinks,
        no_magiclinks,
        no_xdev,
        out_dirfd,
        out_owned,
        out_name,
        out_ro,
    )
}

/// C `resolve_at_ex_flags`（zd_sv.c:2361）。
#[allow(clippy::too_many_arguments)]
pub fn resolve_at_ex_flags(
    dirfd: i32,
    path: Option<&[u8]>,
    follow_final: bool,
    reject_symlinks: bool,
    no_magiclinks: bool,
    out_dirfd: &mut i32,
    out_owned: Option<&mut i32>,
    out_name: &mut [u8],
    out_ro: Option<&mut i32>,
) -> i32 {
    resolve_at_ex_flags_xdev(
        dirfd,
        path,
        follow_final,
        reject_symlinks,
        no_magiclinks,
        false,
        out_dirfd,
        out_owned,
        out_name,
        out_ro,
    )
}

/// C `resolve_at_ex`（zd_sv.c:2371）。
#[allow(clippy::too_many_arguments)]
pub fn resolve_at_ex(
    dirfd: i32,
    path: Option<&[u8]>,
    follow_final: bool,
    reject_symlinks: bool,
    out_dirfd: &mut i32,
    out_owned: Option<&mut i32>,
    out_name: &mut [u8],
    out_ro: Option<&mut i32>,
) -> i32 {
    resolve_at_ex_flags(
        dirfd,
        path,
        follow_final,
        reject_symlinks,
        false,
        out_dirfd,
        out_owned,
        out_name,
        out_ro,
    )
}

/// C `resolve_at`（zd_sv.c:2380）。
pub fn resolve_at(
    dirfd: i32,
    path: Option<&[u8]>,
    follow_final: bool,
    out_dirfd: &mut i32,
    out_owned: Option<&mut i32>,
    out_name: &mut [u8],
    out_ro: Option<&mut i32>,
) -> i32 {
    resolve_at_ex(
        dirfd,
        path,
        follow_final,
        false,
        out_dirfd,
        out_owned,
        out_name,
        out_ro,
    )
}

/// C `guest_base_for_dirfd`（zd_sv.c:2388）。
pub fn guest_base_for_dirfd(dirfd: i32, out: &mut [u8]) -> i32 {
    if dirfd == abi::AT_FDCWD {
        return cwd_to_guest_base(out);
    }
    let r = fd_to_guest_path(dirfd, out);
    if r != 0 {
        return if sys::zfd_alive(dirfd) {
            -abi::EXDEV
        } else {
            -abi::EBADF
        };
    }
    r
}

/// C `guest_matches_bind`（zd_sv.c:2396）。
pub fn guest_matches_bind(gp: &[u8], bguest: &[u8]) -> i32 {
    let bl = bguest.len();
    if bl == 0 {
        return 0;
    }
    if bl == 1 && bguest[0] == b'/' {
        return 1;
    }
    if zsncmp(gp, bguest, bl) != 0 {
        return 0;
    }
    let c = at(gp, bl);
    if c == 0 || c == b'/' {
        1
    } else {
        0
    }
}

/// C `guest_is_under_any_bind`（zd_sv.c:2405）。
pub fn guest_is_under_any_bind(gp: &[u8]) -> i32 {
    for i in 0..sys::bind_count() {
        if guest_matches_bind(gp, sys::bind_guest(i)) != 0 {
            return 1;
        }
    }
    0
}

/// C `guest_mount_index`（zd_sv.c:2413）。
pub fn guest_mount_index(gp: &[u8]) -> i32 {
    for i in 0..sys::bind_count() {
        if guest_matches_bind(gp, sys::bind_guest(i)) != 0 {
            return i as i32;
        }
    }
    -1
}

/// C `guest_is_bind_root`（zd_sv.c:2421）。
pub fn guest_is_bind_root(gp: &[u8]) -> i32 {
    for i in 0..sys::bind_count() {
        if zscmp(gp, sys::bind_guest(i)) == 0 {
            return 1;
        }
    }
    0
}

/// C `guest_path_from_resolution`（zd_sv.c:2429）。
pub fn guest_path_from_resolution(dfd: i32, name: &[u8], out: &mut [u8]) -> i32 {
    let mut dir = [0u8; 1024];
    let rr = fd_to_host_path(dfd, &mut dir);
    if rr != 0 {
        return rr;
    }
    let d = content(&dir);
    let dl = d.len();
    let nl = name.len();
    let extra = if dl > 0 && d[dl - 1] == b'/' { 0 } else { 1 };
    let need = dl + extra + nl + 1;
    if need > 2048 {
        return -abi::ENAMETOOLONG;
    }
    let mut host = [0u8; 2048];
    host[..dl].copy_from_slice(d);
    let mut p = dl;
    if p == 0 || host[p - 1] != b'/' {
        host[p] = b'/';
        p += 1;
    }
    host[p..p + nl].copy_from_slice(name);
    host[p + nl] = 0;
    host_path_to_guest(content(&host), out)
}

/// C `resolve_rooted_ex`（zd_sv.c:2450）：openat2 BENEATH/IN_ROOT 解析。
#[allow(clippy::too_many_arguments)]
pub fn resolve_rooted_ex(
    dirfd: i32,
    in_root: bool,
    path: Option<&[u8]>,
    follow_final: bool,
    reject_symlinks: bool,
    no_magiclinks: bool,
    out_dirfd: &mut i32,
    mut out_owned: Option<&mut i32>,
    out_name: &mut [u8],
    mut out_ro: Option<&mut i32>,
) -> i32 {
    let path = match path {
        Some(p) => p,
        None => return -abi::EFAULT,
    };
    if path.is_empty() {
        return -abi::ENOENT;
    }
    if !in_root && path[0] == b'/' {
        return -abi::EXDEV;
    }
    let mut base_guest = [0u8; ZD_MAX_PATH];
    let br = guest_base_for_dirfd(dirfd, &mut base_guest);
    if br != 0 {
        return br;
    }
    let bg = content(&base_guest);
    if guest_is_under_any_bind(bg) != 0 {
        return -abi::EACCES;
    }
    let bfd = sys::gate6(
        abi::NR_OPENAT,
        dirfd as i64,
        b".\0".as_ptr() as i64,
        (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC | abi::O_NOFOLLOW) as i64,
        0,
        0,
        0,
    );
    if bfd < 0 {
        return bfd as i32;
    }
    let base_fd = bfd as i32;
    let mut work = [0u8; ZD_MAX_PATH];
    let start = if in_root { skip_slashes(path) } else { path };
    if zscpy(&mut work, start) != 0 {
        let _ = sys::gate6(abi::NR_CLOSE, base_fd as i64, 0, 0, 0, 0, 0);
        return -abi::ENAMETOOLONG;
    }
    sys::stat_inc(sys::STAT_RESOLVE_CALLS);
    let mut cur_fd = base_fd;
    let mut cur_owned: i32 = 0;
    let mut depth: i32 = 0;
    let mut links: i32 = 0;

    macro_rules! fail {
        ($e:expr) => {{
            if cur_owned != 0 {
                let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
            }
            let _ = sys::gate6(abi::NR_CLOSE, base_fd as i64, 0, 0, 0, 0, 0);
            return $e;
        }};
    }

    loop {
        sys::stat_inc(sys::STAT_RESOLVE_STEPS);

        let wlen = zlen(&work);
        let mut si = 0usize;
        while si < wlen && work[si] == b'/' {
            si += 1;
        }
        if si >= wlen {
            if let Some(r) = out_ro.as_deref_mut() {
                *r = 0;
            }
            if let Some(o) = out_owned.as_deref_mut() {
                *o = 1;
            }
            if cur_owned != 0 {
                let _ = sys::gate6(abi::NR_CLOSE, base_fd as i64, 0, 0, 0, 0, 0);
                *out_dirfd = cur_fd;
            } else {
                *out_dirfd = base_fd;
            }
            return zscpy(out_name, b".");
        }

        let mut comp = [0u8; 256];
        let mut clen = 0usize;
        while si + clen < wlen && work[si + clen] != b'/' {
            if clen + 1 >= comp.len() {
                fail!(-abi::ENAMETOOLONG);
            }
            comp[clen] = work[si + clen];
            clen += 1;
        }
        let mut ri = si + clen;
        while ri < wlen && work[ri] == b'/' {
            ri += 1;
        }
        let has_more = ri < wlen;
        let comp_s: &[u8] = &comp[..clen];

        if clen == 1 && comp[0] == b'.' {
            let n = wlen - ri;
            work.copy_within(ri..wlen, 0);
            work[n] = 0;
            continue;
        }
        if clen == 2 && comp[0] == b'.' && comp[1] == b'.' {
            if depth == 0 {
                if in_root {
                    let n = wlen - ri;
                    work.copy_within(ri..wlen, 0);
                    work[n] = 0;
                    continue;
                }
                fail!(-abi::EXDEV);
            }
            let nfd = sys::gate6(
                abi::NR_OPENAT,
                cur_fd as i64,
                b"..\0".as_ptr() as i64,
                (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC | abi::O_NOFOLLOW) as i64,
                0,
                0,
                0,
            );
            if nfd < 0 {
                fail!(nfd as i32);
            }
            if cur_owned != 0 {
                let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
            }
            cur_fd = nfd as i32;
            cur_owned = 1;
            depth -= 1;
            let n = wlen - ri;
            work.copy_within(ri..wlen, 0);
            work[n] = 0;
            continue;
        }
        if depth == 0 && bg == b"/" {
            let mut cand = [0u8; 260];
            let cl = comp_s.len();
            if cl + 2 > cand.len() {
                fail!(-abi::ENAMETOOLONG);
            }
            cand[0] = b'/';
            cand[1..1 + cl].copy_from_slice(comp_s);
            cand[1 + cl] = 0;
            if guest_is_bind_root(content(&cand)) != 0 {
                fail!(-abi::EXDEV);
            }
        }
        let try_follow = has_more || follow_final;
        if try_follow {
            let mut linkbuf = [0u8; ZD_MAX_PATH];
            let rl = sys::gate6(
                abi::NR_READLINKAT,
                cur_fd as i64,
                comp.as_ptr() as i64,
                linkbuf.as_mut_ptr() as i64,
                (ZD_MAX_PATH - 1) as i64,
                0,
                0,
            );
            if rl > 0 {
                if reject_symlinks {
                    fail!(-abi::ELOOP);
                }
                linkbuf[rl as usize] = 0;
                let lb = content(&linkbuf);
                if no_magiclinks
                    && zsncmp(lb, b"/proc", 5) == 0
                    && (at(lb, 5) == 0 || at(lb, 5) == b'/')
                {
                    fail!(-abi::ELOOP);
                }
                links += 1;
                if links > abi::ZD_MAX_LINKS as i32 {
                    fail!(-abi::ELOOP);
                }
                sys::stat_inc(sys::STAT_SYMLINKS);
                if lb.first().copied() == Some(b'/') {
                    if !in_root {
                        fail!(-abi::EXDEV);
                    }
                    if cur_owned != 0 {
                        let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
                        cur_fd = base_fd;
                        cur_owned = 0;
                    }
                    depth = 0;
                    if zscpy(&mut work, skip_slashes(lb)) != 0 {
                        fail!(-abi::ENAMETOOLONG);
                    }
                } else {
                    let mut tmp = [0u8; ZD_MAX_PATH];
                    if zscpy(&mut tmp, lb) != 0 {
                        fail!(-abi::ENAMETOOLONG);
                    }
                    if has_more {
                        if zscat(&mut tmp, b"/") != 0 || zscat(&mut tmp, &work[ri..wlen]) != 0 {
                            fail!(-abi::ENAMETOOLONG);
                        }
                    }
                    if zscpy(&mut work, content(&tmp)) != 0 {
                        fail!(-abi::ENAMETOOLONG);
                    }
                }
                continue;
            }
        }
        if !has_more {
            if let Some(r) = out_ro.as_deref_mut() {
                *r = 0;
            }
            if let Some(o) = out_owned.as_deref_mut() {
                *o = 1;
            }
            if cur_owned != 0 {
                let _ = sys::gate6(abi::NR_CLOSE, base_fd as i64, 0, 0, 0, 0, 0);
                *out_dirfd = cur_fd;
            } else {
                *out_dirfd = base_fd;
            }
            return zscpy(out_name, comp_s);
        }
        let nfd = sys::gate6(
            abi::NR_OPENAT,
            cur_fd as i64,
            comp.as_ptr() as i64,
            (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC | abi::O_NOFOLLOW) as i64,
            0,
            0,
            0,
        );
        if nfd < 0 {
            fail!(nfd as i32);
        }
        if cur_owned != 0 {
            let _ = sys::gate6(abi::NR_CLOSE, cur_fd as i64, 0, 0, 0, 0, 0);
        }
        cur_fd = nfd as i32;
        cur_owned = 1;
        depth += 1;
        let n = wlen - ri;
        work.copy_within(ri..wlen, 0);
        work[n] = 0;
    }
}

/// C `make_guest_abs`（zd_sv.c:2615）。
pub fn make_guest_abs(base: &[u8], rel: &[u8], out: &mut [u8]) -> i32 {
    if rel.is_empty() {
        return -abi::ENOENT;
    }
    if rel[0] == b'/' {
        if rel.len() + 1 > out.len() {
            return -abi::ENAMETOOLONG;
        }
        return zscpy(out, rel);
    }
    let mut tmp = [0u8; ZD_MAX_PATH * 2];
    let b: &[u8] = if base.is_empty() { b"/" } else { base };
    if zscpy(&mut tmp, b) != 0 {
        return -abi::ENAMETOOLONG;
    }
    if zscat(&mut tmp, b"/") != 0 || zscat(&mut tmp, rel) != 0 {
        return -abi::ENAMETOOLONG;
    }
    // Do NOT lexically collapse ".." here: execve/execveat relative paths
    // must resolve symlinks component-by-component like the kernel, so
    // "symlink/../prog" follows "symlink" before applying "..".
    if zscpy(out, content(&tmp)) != 0 {
        return -abi::ENAMETOOLONG;
    }
    0
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    fn out_str(buf: &[u8]) -> &str {
        core::str::from_utf8(content(buf)).unwrap()
    }

    #[test]
    fn fd_num_decimal_matches_c() {
        assert_eq!(fd_num(0), ([b'0', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 1));
        let (b, n) = fd_num(2048);
        assert_eq!(&b[..n], b"2048");
        let (b, n) = fd_num(9);
        assert_eq!(&b[..n], b"9");
    }

    #[test]
    fn skip_slashes_and_at_semantics() {
        assert_eq!(skip_slashes(b"///a/b"), b"a/b");
        assert_eq!(skip_slashes(b"abc"), b"abc");
        assert_eq!(skip_slashes(b"/"), b"");
        assert_eq!(at(b"abc", 0), b'a');
        assert_eq!(at(b"abc", 3), 0);
        assert_eq!(at(b"abc", 99), 0);
        assert_eq!(zlen(b"ab\0cd"), 2);
        assert_eq!(content(b"ab\0cd"), b"ab");
    }

    #[test]
    fn proc_parse_fd_digits_edges() {
        let mut fd = -1;
        assert_eq!(proc_parse_fd_digits(b"12", 2, &mut fd), 1);
        assert_eq!(fd, 12);
        assert_eq!(proc_parse_fd_digits(b"x", 1, &mut fd), 0);
        assert_eq!(proc_parse_fd_digits(b"2147483647", 10, &mut fd), 1);
        assert_eq!(fd, 0x7fffffff);
        assert_eq!(proc_parse_fd_digits(b"2147483648", 10, &mut fd), 0);
        assert_eq!(proc_parse_fd_digits(b"12345678901", 11, &mut fd), 0);
        assert_eq!(proc_parse_fd_digits(b"", 0, &mut fd), 0);
        assert_eq!(proc_parse_fd_digits(b"1", 2, &mut fd), 0);
    }

    #[test]
    fn proc_comp_is_matches_c_prefix_len_semantics() {
        assert_eq!(proc_comp_is(b"self", 4, b"self"), 1);
        assert_eq!(proc_comp_is(b"selfx", 4, b"self"), 1);
        assert_eq!(proc_comp_is(b"self", 5, b"self"), 0);
        assert_eq!(proc_comp_is(b"thread-self", 11, b"thread-self"), 1);
        assert_eq!(proc_comp_is(b"self", 4, b"thread-self"), 0);
    }

    #[test]
    fn make_guest_abs_matches_c() {
        let mut out = [0u8; 256];
        assert_eq!(make_guest_abs(b"/root", b"x", &mut out), 0);
        assert_eq!(out_str(&out), "/root/x");
        assert_eq!(make_guest_abs(b"/root/", b"x", &mut out), 0);
        assert_eq!(out_str(&out), "/root//x");
        assert_eq!(make_guest_abs(b"", b"a", &mut out), 0);
        assert_eq!(out_str(&out), "//a");
        assert_eq!(make_guest_abs(b"/root", b"/abs", &mut out), 0);
        assert_eq!(out_str(&out), "/abs");
        assert_eq!(make_guest_abs(b"/root", b"", &mut out), -abi::ENOENT);
        // 不折叠 ".."（exec 相对路径组件解析语义）。
        assert_eq!(make_guest_abs(b"/root", b"sym/../prog", &mut out), 0);
        assert_eq!(out_str(&out), "/root/sym/../prog");
        // 超长相对路径 → ENAMETOOLONG（tmp 上限 2*ZD_MAX_PATH）。
        let mut big = [0u8; 8192];
        let long = [b'a'; 3000];
        assert_eq!(make_guest_abs(b"/root", &long, &mut big), 0);
        assert_eq!(content(&big).len(), 3006);
        let too_long = [b'b'; 4096];
        assert_eq!(make_guest_abs(b"/root", &too_long, &mut big), -abi::ENAMETOOLONG);
        let mut tiny = [0u8; 2];
        assert_eq!(make_guest_abs(b"/root", b"/abc", &mut tiny), -abi::ENAMETOOLONG);
        assert_eq!(make_guest_abs(b"/root", b"longrel", &mut tiny), -abi::ENAMETOOLONG);
    }

    #[test]
    fn guest_matches_bind_semantics() {
        assert_eq!(guest_matches_bind(b"/dev", b"/"), 1);
        assert_eq!(guest_matches_bind(b"/dev", b"/dev"), 1);
        assert_eq!(guest_matches_bind(b"/dev/shm", b"/dev"), 1);
        assert_eq!(guest_matches_bind(b"/device", b"/dev"), 0);
        assert_eq!(guest_matches_bind(b"/", b"/dev"), 0);
        assert_eq!(guest_matches_bind(b"/dev", b""), 0);
    }
}
