// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! 第一方 Rust `/tmp` 管理模块（FEATURE-LEDGER P0 第 7 项）。
//!
//! proot 无挂载权限，guest 的 `/tmp` 只是 rootfs 里的普通目录，不会自动获得 1777；
//! 这里负责：
//! - 确保 `rootfs/tmp` 是**真实目录**（拒绝软链）且权限 `1777`；
//! - 有界清理陈旧条目：只动 `tmp` 顶层、不跟随软链、删除时不越界、限制扫描/删除数量；
//! - 可选容量/条目数上限：超出时从最旧条目开始回收，并保护最近 [TmpPolicy::protect_age_secs] 内的新文件；
//! - 提供 guest 环境条目 `TMPDIR=/tmp`。
//!
//! Unix 实现全程基于目录句柄（`openat`/`fstatat(AT_SYMLINK_NOFOLLOW)`/`unlinkat`/`fchmod`），
//! 扫描与删除都相对同一个已校验的 `/tmp` 目录 fd 完成；子目录以
//! `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC` 打开，不把路径字符串拼出来再操作，避免 1777
//! 共享目录里的软链替换竞态。递归只保留当前层的目录 fd，并设最大深度；`ENOTEMPTY` 视为
//! 并发写入、本轮跳过而不是 fatal。
//!
//! 所有输出都用纯文本（不依赖 JSON），调用方经 `CoreNative.op("tmp.*", ...)`。

use std::io;
use std::path::Path;
#[cfg(any(not(unix), test))]
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// 递归打开子目录的最大深度；超过时保守跳过（不删），避免深路径拖死或 fd 预算失控。
const MAX_TREE_DEPTH: usize = 64;

/// 清理策略。默认值刻意保守：7 天陈旧线、256MiB 上限、最多 4096 顶层条目。
#[derive(Debug, Clone, Copy)]
pub struct TmpPolicy {
    /// 超过这个年龄（秒）的顶层条目一律视为陈旧并删除。
    pub max_age_secs: u64,
    /// 容量/条目数回收时，比这个年龄（秒）新的条目受保护（避免删掉正在写的临时文件）。
    pub protect_age_secs: u64,
    /// 顶层内容总字节上限；0 = 不按容量回收。
    pub max_bytes: u64,
    /// 顶层条目数上限；0 = 不按条目数回收。
    pub max_entries: usize,
    /// 单次最多删除多少个顶层条目（防止一次清理卡住主流程）。
    pub max_delete_entries: usize,
    /// 单次最多扫描多少个顶层条目。
    pub max_scan_entries: usize,
    /// 单棵树统计/删除时最多访问的节点数（防止超大树拖死或删一半）。
    pub max_tree_nodes: usize,
}

impl Default for TmpPolicy {
    fn default() -> Self {
        Self {
            max_age_secs: 7 * 24 * 3600,
            protect_age_secs: 60,
            max_bytes: 256 * 1024 * 1024,
            max_entries: 4096,
            max_delete_entries: 512,
            max_scan_entries: 8192,
            max_tree_nodes: 100_000,
        }
    }
}

/// 清理/确保目录的统计结果。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TmpStats {
    /// 本轮创建了 `rootfs/tmp`。
    pub created: bool,
    /// 本轮修正了 `rootfs/tmp` 权限。
    pub chmodded: bool,
    /// 扫描到的顶层条目数。
    pub scanned: usize,
    /// 删除的顶层条目数。
    pub deleted: usize,
    /// 释放的字节数。
    pub freed_bytes: u64,
    /// 清理后仍保留的顶层字节数（仅统计首轮扫描到的条目）。
    pub remaining_bytes: u64,
    /// 清理后仍保留的顶层条目数（仅统计首轮扫描到的条目）。
    pub remaining_entries: usize,
    /// 因扫描/树大小/删除预算上限而提前停止。
    pub truncated: bool,
    /// 因统计超限或异常而跳过的条目数。
    pub skipped: usize,
}

/// 输出供 Kotlin 解析的制表符分隔统计行。
pub fn encode_stats(s: &TmpStats) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        if s.created { 1 } else { 0 },
        if s.chmodded { 1 } else { 0 },
        s.scanned,
        s.deleted,
        s.freed_bytes,
        s.remaining_bytes,
        s.remaining_entries,
        if s.truncated { 1 } else { 0 },
        s.skipped,
    )
}

/// 确保 `tmp` 是真实目录（拒绝软链）且权限为 `1777`。
/// 返回 `(created, chmodded)`。
///
/// 并发安全的创建/打开：先 `open(O_DIRECTORY|O_NOFOLLOW)`；`ENOENT` 才 `mkdir`，
/// 若 `mkdir` 遇到 `EEXIST`（另一终端同时创建）则重新打开校验，不把竞态当启动失败。
/// 权限修正通过已打开的目录 fd 执行 `fchmod`，不做「先查路径、再改路径」。
#[cfg(unix)]
pub fn ensure_tmp_dir(tmp: &Path) -> Result<(bool, bool), String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::{AsRawFd, OwnedFd};

    let cpath = CString::new(tmp.as_os_str().as_bytes())
        .map_err(|_| format!("{} 路径包含 NUL", tmp.display()))?;
    let classify = |e: io::Error| -> String {
        if e.raw_os_error() == Some(libc::ELOOP) || e.raw_os_error() == Some(libc::ENOTDIR) {
            if std::fs::symlink_metadata(tmp)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
            {
                return format!("{} 是软链，拒绝使用", tmp.display());
            }
            if e.raw_os_error() == Some(libc::ENOTDIR) {
                return format!("{} 不是目录", tmp.display());
            }
        }
        format!("读取 {} 失败: {e}", tmp.display())
    };
    let mut created = false;
    let fd: OwnedFd = match open_dir_nofollow(&cpath) {
        Ok(fd) => fd,
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => {
            let r = unsafe { libc::mkdir(cpath.as_ptr(), 0o700) };
            if r == 0 {
                created = true;
            } else {
                let e = io::Error::last_os_error();
                if e.raw_os_error() != Some(libc::EEXIST) {
                    return Err(format!("创建 {} 失败: {e}", tmp.display()));
                }
                // AlreadyExists：另一路同时创建，继续走打开+校验。
            }
            open_dir_nofollow(&cpath).map_err(classify)?
        }
        Err(e) => return Err(classify(e)),
    };
    let _ = fd.as_raw_fd();
    let changed = verify_and_fchmod_1777(&fd, tmp)
        .map_err(|e| format!("设置 {} 权限失败: {e}", tmp.display()))?;
    Ok((created, changed))
}

#[cfg(not(unix))]
pub fn ensure_tmp_dir(tmp: &Path) -> Result<(bool, bool), String> {
    use std::fs;
    match fs::symlink_metadata(tmp) {
        Ok(md) => {
            if md.file_type().is_symlink() {
                return Err(format!("{} 是软链，拒绝使用", tmp.display()));
            }
            if !md.is_dir() {
                return Err(format!("{} 不是目录", tmp.display()));
            }
            let changed = set_mode_1777(tmp).map_err(|e| format!("设置 {} 权限失败: {e}", tmp.display()))?;
            Ok((false, changed))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::create_dir(tmp) {
            Ok(()) => {
                let changed = set_mode_1777(tmp).map_err(|e| format!("设置 {} 权限失败: {e}", tmp.display()))?;
                Ok((true, changed))
            }
            Err(ce) if ce.kind() == io::ErrorKind::AlreadyExists => {
                // 并发创建竞态：重新校验确实是真实目录。
                let md = fs::symlink_metadata(tmp)
                    .map_err(|e| format!("读取 {} 失败: {e}", tmp.display()))?;
                if md.file_type().is_symlink() || !md.is_dir() {
                    return Err(format!("{} 不是真实目录", tmp.display()));
                }
                let changed =
                    set_mode_1777(tmp).map_err(|e| format!("设置 {} 权限失败: {e}", tmp.display()))?;
                Ok((false, changed))
            }
            Err(ce) => Err(format!("创建 {} 失败: {ce}", tmp.display())),
        },
        Err(e) => Err(format!("读取 {} 失败: {e}", tmp.display())),
    }
}

/// 确保 `rootfs/tmp` 存在且权限 1777。
pub fn ensure_rootfs_tmp(rootfs: &Path) -> Result<(bool, bool), String> {
    match std::fs::symlink_metadata(rootfs) {
        Ok(md) if md.is_dir() && !md.file_type().is_symlink() => {}
        Ok(_) => return Err(format!("{} 不是目录或为软链", rootfs.display())),
        Err(e) => return Err(format!("rootfs 不可用（{}）: {e}", rootfs.display())),
    }
    ensure_tmp_dir(&rootfs.join("tmp"))
}

#[cfg(not(unix))]
fn set_mode_1777(path: &Path) -> io::Result<bool> {
    use std::fs;
    let md = fs::symlink_metadata(path)?;
    let perms = md.permissions();
    // 非 Unix 没有 1777 语义。
    let _ = perms;
    Ok(false)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ===========================================================================
// Unix：目录句柄实现
// ===========================================================================

#[cfg(unix)]
mod unix_impl {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::io;
    use std::os::raw::{c_char, c_int};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::path::Path;

    pub fn cpath(p: &Path) -> io::Result<CString> {
        CString::new(p.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))
    }

    pub fn open_dir_nofollow(path: &CStr) -> io::Result<OwnedFd> {
        let raw = unsafe {
            libc::open(
                path.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(unsafe { OwnedFd::from_raw_fd(raw) })
        }
    }

    fn openat_dir_nofollow(parent: RawFd, name: &CStr) -> io::Result<OwnedFd> {
        let raw = unsafe {
            libc::openat(
                parent,
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(unsafe { OwnedFd::from_raw_fd(raw) })
        }
    }

    pub fn fstat_fd(fd: RawFd) -> io::Result<libc::stat> {
        let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstat(fd, st.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { st.assume_init() })
    }

    pub fn fstatat_nofollow(parent: RawFd, name: &CStr) -> io::Result<libc::stat> {
        let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstatat(parent, name.as_ptr(), st.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { st.assume_init() })
    }

    pub fn st_mode(st: &libc::stat) -> u32 {
        st.st_mode as u32
    }

    pub fn is_dir(st: &libc::stat) -> bool {
        (st_mode(st) & libc::S_IFMT) == libc::S_IFDIR
    }

    pub fn is_reg(st: &libc::stat) -> bool {
        (st_mode(st) & libc::S_IFMT) == libc::S_IFREG
    }

    pub fn is_lnk(st: &libc::stat) -> bool {
        (st_mode(st) & libc::S_IFMT) == libc::S_IFLNK
    }

    pub fn st_mtime(st: &libc::stat) -> u64 {
        let t = st.st_mtime;
        if t <= 0 { 0 } else { t as u64 }
    }

    pub fn st_size(st: &libc::stat) -> u64 {
        let s = st.st_size;
        if s <= 0 { 0 } else { s as u64 }
    }

    /// 校验已打开的目录 fd：是目录、属主为 root 或当前 euid，然后按需 `fchmod(1777)`。
    pub fn verify_and_fchmod_1777(fd: &OwnedFd, display: &Path) -> io::Result<bool> {
        let st = fstat_fd(fd.as_raw_fd())?;
        if !is_dir(&st) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{} 不是目录", display.display())));
        }
        let euid = unsafe { libc::geteuid() };
        if st.st_uid != 0 && st.st_uid != euid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{} 属主不符（uid={}，当前 uid={}）", display.display(), st.st_uid, euid),
            ));
        }
        let mode = st_mode(&st) & 0o7777;
        if mode == 0o1777 {
            return Ok(false);
        }
        if unsafe { libc::fchmod(fd.as_raw_fd(), 0o1777) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(true)
    }

    /// 校验已打开的目录 fd 只是目录且属主可信（清理场景不修改权限）。
    pub fn verify_owned_dir(fd: &OwnedFd, display: &Path) -> io::Result<()> {
        let st = fstat_fd(fd.as_raw_fd())?;
        if !is_dir(&st) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{} 不是目录", display.display())));
        }
        let euid = unsafe { libc::geteuid() };
        if st.st_uid != 0 && st.st_uid != euid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{} 属主不符（uid={}，当前 uid={}）", display.display(), st.st_uid, euid),
            ));
        }
        Ok(())
    }

    #[cfg(target_os = "android")]
    unsafe fn errno_ptr() -> *mut c_int {
        libc::__errno()
    }

    #[cfg(not(target_os = "android"))]
    unsafe fn errno_ptr() -> *mut c_int {
        libc::__errno_location()
    }

    /// 通过目录 fd 列出目录项名字（不含 `.`/`..`）。
    /// 用 `dup` 出来的 fd 交给 `fdopendir`，不改变调用方目录 fd 的所有权。
    pub fn list_dir_names(dirfd: RawFd) -> io::Result<Vec<CString>> {
        let dupfd = unsafe { libc::dup(dirfd) };
        if dupfd < 0 {
            return Err(io::Error::last_os_error());
        }
        let dirp = unsafe { libc::fdopendir(dupfd) };
        if dirp.is_null() {
            let e = io::Error::last_os_error();
            unsafe { libc::close(dupfd) };
            return Err(e);
        }
        let mut names = Vec::new();
        loop {
            unsafe {
                *errno_ptr() = 0;
            }
            let ent = unsafe { libc::readdir(dirp) };
            if ent.is_null() {
                let err = io::Error::last_os_error();
                let raw = unsafe { *errno_ptr() };
                unsafe { libc::closedir(dirp) };
                if raw != 0 {
                    return Err(err);
                }
                return Ok(names);
            }
            let name_ptr = unsafe { (*ent).d_name.as_ptr() as *const c_char };
            let bytes = unsafe { CStr::from_ptr(name_ptr) }.to_bytes();
            if bytes == b"." || bytes == b".." {
                continue;
            }
            if let Ok(c) = CString::new(bytes) {
                names.push(c);
            }
        }
    }

    /// 统计一棵树的 `(字节数, 最近活动时间)`；不跟随软链，深/大超限返回 `None`。
    /// 最近活动时间取整棵树（目录本身 + 所有后代文件/软链）mtime 的最大值，
    /// 避免「顶层目录旧 mtime 但深层文件刚改过」被误判陈旧。
    pub fn tree_metrics_at(
        parent: RawFd,
        name: &CStr,
        max_nodes: usize,
        depth: usize,
        nodes: &mut usize,
    ) -> Option<(u64, u64)> {
        let st = fstatat_nofollow(parent, name).ok()?;
        *nodes = nodes.saturating_add(1);
        if *nodes > max_nodes {
            return None;
        }
        let mut latest = st_mtime(&st);
        if !is_dir(&st) || is_lnk(&st) {
            let bytes = if is_reg(&st) { st_size(&st) } else { 0 };
            return Some((bytes, latest));
        }
        if depth >= MAX_TREE_DEPTH {
            return None;
        }
        let dir = openat_dir_nofollow(parent, name).ok()?;
        let names = list_dir_names(dir.as_raw_fd()).ok()?;
        let mut bytes = 0u64;
        for child in &names {
            match tree_metrics_at(dir.as_raw_fd(), child, max_nodes, depth + 1, nodes) {
                Some((b, m)) => {
                    bytes = bytes.saturating_add(b);
                    if m > latest {
                        latest = m;
                    }
                }
                None => return None,
            }
        }
        Some((bytes, latest))
    }

    /// 测试注入点：`fstatat` 之后、`openat` 之前调用（仅 `cfg(test)` 有实现）。
    #[cfg(test)]
    pub fn run_test_hook(_name: &CStr) {
        super::test_hook::invoke(_name);
    }

    #[cfg(not(test))]
    #[inline]
    pub fn run_test_hook(_name: &CStr) {}

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum RemoveOutcome {
        Done,
        Skipped,
    }

    /// 相对目录 fd 删除一个条目，不跟随软链，最多访问 `max_nodes` 个节点。
    /// `ENOTEMPTY`（并发创建/删除竞态）视为本轮跳过而非 fatal。
    pub fn remove_tree_at(
        parent: RawFd,
        name: &CStr,
        max_nodes: usize,
        depth: usize,
        nodes: &mut usize,
    ) -> RemoveOutcome {
        let st = match fstatat_nofollow(parent, name) {
            Ok(st) => st,
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return RemoveOutcome::Done,
            Err(_) => return RemoveOutcome::Skipped,
        };
        *nodes = nodes.saturating_add(1);
        if *nodes > max_nodes {
            return RemoveOutcome::Skipped;
        }
        if !is_dir(&st) || is_lnk(&st) {
            // 文件或软链：只删名字本身，不跟到目标。
            let r = unsafe { libc::unlinkat(parent, name.as_ptr(), 0) };
            if r == 0 {
                return RemoveOutcome::Done;
            }
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(libc::ENOENT) {
                RemoveOutcome::Done
            } else {
                RemoveOutcome::Skipped
            };
        }
        if depth >= MAX_TREE_DEPTH {
            return RemoveOutcome::Skipped;
        }
        run_test_hook(name);
        let dir = match openat_dir_nofollow(parent, name) {
            Ok(d) => d,
            Err(e) => {
                // ELOOP：fstatat 之后被换成软链；ENOENT：期间被删；ENOTDIR：被换成文件。
                // 都不能越界，按本轮跳过处理。
                let _ = e;
                return RemoveOutcome::Skipped;
            }
        };
        let names = match list_dir_names(dir.as_raw_fd()) {
            Ok(n) => n,
            Err(_) => return RemoveOutcome::Skipped,
        };
        let mut all_removed = true;
        for child in &names {
            // 每删一个子项都为最外层预算让路；超限时保留剩余部分并跳过本轮。
            if *nodes >= max_nodes {
                all_removed = false;
                break;
            }
            if remove_tree_at(dir.as_raw_fd(), child, max_nodes, depth + 1, nodes)
                == RemoveOutcome::Skipped
            {
                all_removed = false;
            }
        }
        drop(dir);
        let r = unsafe { libc::unlinkat(parent, name.as_ptr(), libc::AT_REMOVEDIR) };
        if r == 0 {
            return if all_removed { RemoveOutcome::Done } else { RemoveOutcome::Skipped };
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            // 目录已被并发删除：目标已达成。
            Some(libc::ENOENT) => RemoveOutcome::Done,
            // 并发创建导致非空 / 有子项未删掉：本轮跳过，下轮再试。
            Some(libc::ENOTEMPTY) | Some(libc::EEXIST) => RemoveOutcome::Skipped,
            _ => RemoveOutcome::Skipped,
        }
    }

    pub struct TopEntry {
        pub name: CString,
        pub mtime: u64,
        pub bytes: u64,
        pub removable: bool,
    }

    pub fn clean(tmp: &Path, now_secs: u64, policy: &TmpPolicy) -> Result<TmpStats, String> {
        let cpath = cpath(tmp).map_err(|e| format!("读取 {} 失败: {e}", tmp.display()))?;
        let root = match open_dir_nofollow(&cpath) {
            Ok(fd) => fd,
            Err(e) => {
                if e.raw_os_error() == Some(libc::ELOOP) || e.raw_os_error() == Some(libc::ENOTDIR) {
                    if std::fs::symlink_metadata(tmp)
                        .map(|m| m.file_type().is_symlink())
                        .unwrap_or(false)
                    {
                        return Err(format!("{} 是软链，拒绝清理", tmp.display()));
                    }
                    if e.raw_os_error() == Some(libc::ENOTDIR) {
                        return Err(format!("{} 不是目录", tmp.display()));
                    }
                }
                return Err(format!("读取 {} 失败: {e}", tmp.display()));
            }
        };
        verify_owned_dir(&root, tmp)
            .map_err(|e| format!("校验 {} 失败: {e}", tmp.display()))?;
        let root_fd = root.as_raw_fd();

        let mut stats = TmpStats::default();
        let mut entries: Vec<TopEntry> = Vec::new();
        let names = list_dir_names(root_fd)
            .map_err(|e| format!("遍历 {} 失败: {e}", tmp.display()))?;
        for name in names {
            if stats.scanned >= policy.max_scan_entries {
                stats.truncated = true;
                break;
            }
            let st = match fstatat_nofollow(root_fd, &name) {
                Ok(st) => st,
                Err(e) if e.raw_os_error() == Some(libc::ENOENT) => continue,
                Err(_) => {
                    stats.skipped += 1;
                    continue;
                }
            };
            stats.scanned += 1;
            let is_dir_entry = is_dir(&st) && !is_lnk(&st);
            if is_dir_entry {
                let mut nodes = 0usize;
                match tree_metrics_at(root_fd, &name, policy.max_tree_nodes, 0, &mut nodes) {
                    Some((bytes, latest)) => entries.push(TopEntry {
                        name,
                        mtime: latest,
                        bytes,
                        removable: true,
                    }),
                    None => {
                        // 统计不了（超大树/过深/读失败）：跳过不删，记一笔。
                        stats.skipped += 1;
                        entries.push(TopEntry {
                            name,
                            mtime: st_mtime(&st),
                            bytes: 0,
                            removable: false,
                        });
                    }
                }
            } else {
                let bytes = if is_reg(&st) { st_size(&st) } else { 0 };
                entries.push(TopEntry {
                    name,
                    mtime: st_mtime(&st),
                    bytes,
                    removable: true,
                });
            }
        }

        let mut total_bytes: u64 = entries.iter().filter(|e| e.removable).map(|e| e.bytes).sum();
        let mut total_entries = entries.iter().filter(|e| e.removable).count();

        // 最旧优先。
        entries.sort_by_key(|e| e.mtime);

        let mut deleted = 0usize;
        for e in &entries {
            if deleted >= policy.max_delete_entries {
                stats.truncated = true;
                break;
            }
            if !e.removable {
                continue;
            }
            let age = now_secs.saturating_sub(e.mtime);
            let stale = age >= policy.max_age_secs;
            let over_cap = (policy.max_bytes > 0 && total_bytes > policy.max_bytes)
                || (policy.max_entries > 0 && total_entries > policy.max_entries);
            let evict = over_cap && age >= policy.protect_age_secs;
            if !stale && !evict {
                continue;
            }
            let mut nodes = 0usize;
            match remove_tree_at(root_fd, &e.name, policy.max_tree_nodes, 0, &mut nodes) {
                RemoveOutcome::Done => {
                    deleted += 1;
                    stats.deleted += 1;
                    stats.freed_bytes = stats.freed_bytes.saturating_add(e.bytes);
                    total_bytes = total_bytes.saturating_sub(e.bytes);
                    total_entries = total_entries.saturating_sub(1);
                }
                RemoveOutcome::Skipped => {
                    stats.skipped += 1;
                }
            }
        }
        stats.remaining_bytes = total_bytes;
        stats.remaining_entries = total_entries;
        Ok(stats)
    }
}

#[cfg(unix)]
fn verify_and_fchmod_1777(
    fd: &std::os::unix::io::OwnedFd,
    display: &Path,
) -> io::Result<bool> {
    unix_impl::verify_and_fchmod_1777(fd, display)
}

#[cfg(unix)]
fn open_dir_nofollow(path: &std::ffi::CStr) -> io::Result<std::os::unix::io::OwnedFd> {
    unix_impl::open_dir_nofollow(path)
}

// ===========================================================================
// 非 Unix：路径实现（仅用于本机 Windows 单测/编译；真机与 CI 走上面的目录句柄路径）
// ===========================================================================

#[cfg(not(unix))]
fn mtime_secs(md: &std::fs::Metadata) -> u64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(not(unix))]
struct TopEntryPath {
    path: PathBuf,
    mtime: u64,
    bytes: u64,
    removable: bool,
}

/// 统计树大小与最近活动时间（不跟随软链）；超过 `max_nodes` 返回 `None`。
#[cfg(not(unix))]
fn tree_metrics_path(path: &Path, max_nodes: usize) -> Option<(u64, u64)> {
    use std::fs;
    let md = fs::symlink_metadata(path).ok()?;
    let mut latest = mtime_secs(&md);
    if !md.is_dir() || md.file_type().is_symlink() {
        return Some((if md.is_file() { md.len() } else { 0 }, latest));
    }
    let mut bytes = 0u64;
    let mut nodes = 0usize;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => return None,
        };
        for entry in rd.flatten() {
            nodes += 1;
            if nodes > max_nodes {
                return None;
            }
            let p = entry.path();
            let md = match fs::symlink_metadata(&p) {
                Ok(md) => md,
                Err(_) => continue,
            };
            latest = latest.max(mtime_secs(&md));
            if md.file_type().is_symlink() {
                continue;
            }
            if md.is_dir() {
                stack.push(p);
            } else if md.is_file() {
                bytes = bytes.saturating_add(md.len());
            }
        }
    }
    Some((bytes, latest))
}

/// 删除一棵树，不跟随软链；最多访问 `max_nodes` 个节点，超限返回 `false`。
#[cfg(not(unix))]
fn remove_tree_bounded(path: &Path, max_nodes: usize) -> bool {
    use std::fs;
    let md = match fs::symlink_metadata(path) {
        Ok(md) => md,
        Err(_) => return true,
    };
    if !md.is_dir() || md.file_type().is_symlink() {
        return fs::remove_file(path)
            .or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            .is_ok();
    }
    let mut stack = vec![(path.to_path_buf(), false)];
    let mut nodes = 0usize;
    while let Some((p, expanded)) = stack.pop() {
        if expanded {
            match fs::remove_dir(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return false,
            }
            continue;
        }
        nodes += 1;
        if nodes > max_nodes {
            return false;
        }
        stack.push((p.clone(), true));
        let rd = match fs::read_dir(&p) {
            Ok(rd) => rd,
            Err(_) => return false,
        };
        for entry in rd.flatten() {
            let cp = entry.path();
            let cmd = match fs::symlink_metadata(&cp) {
                Ok(md) => md,
                Err(_) => continue,
            };
            if cmd.is_dir() && !cmd.file_type().is_symlink() {
                stack.push((cp, false));
            } else {
                match fs::remove_file(&cp) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => return false,
                }
            }
        }
    }
    true
}

#[cfg(not(unix))]
pub fn clean_tmp(tmp: &Path, now_secs: u64, policy: &TmpPolicy) -> Result<TmpStats, String> {
    use std::fs;
    let md = fs::symlink_metadata(tmp).map_err(|e| format!("读取 {} 失败: {e}", tmp.display()))?;
    if md.file_type().is_symlink() {
        return Err(format!("{} 是软链，拒绝清理", tmp.display()));
    }
    if !md.is_dir() {
        return Err(format!("{} 不是目录", tmp.display()));
    }

    let mut stats = TmpStats::default();
    let mut entries: Vec<TopEntryPath> = Vec::new();
    let rd = fs::read_dir(tmp).map_err(|e| format!("遍历 {} 失败: {e}", tmp.display()))?;
    for entry in rd {
        if stats.scanned >= policy.max_scan_entries {
            stats.truncated = true;
            break;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(_) => {
                stats.skipped += 1;
                continue;
            }
        };
        let path = entry.path();
        let md = match fs::symlink_metadata(&path) {
            Ok(md) => md,
            Err(_) => continue,
        };
        stats.scanned += 1;
        let is_dir = md.is_dir() && !md.file_type().is_symlink();
        let (bytes, mt) = if is_dir {
            match tree_metrics_path(&path, policy.max_tree_nodes) {
                Some((b, latest)) => (b, latest),
                None => {
                    stats.skipped += 1;
                    entries.push(TopEntryPath { path, mtime: mtime_secs(&md), bytes: 0, removable: false });
                    continue;
                }
            }
        } else if md.file_type().is_symlink() {
            (0, mtime_secs(&md))
        } else {
            (md.len(), mtime_secs(&md))
        };
        entries.push(TopEntryPath { path, mtime: mt, bytes, removable: true });
    }

    let mut total_bytes: u64 = entries.iter().filter(|e| e.removable).map(|e| e.bytes).sum();
    let mut total_entries = entries.iter().filter(|e| e.removable).count();
    entries.sort_by_key(|e| e.mtime);

    let mut deleted = 0usize;
    for e in &entries {
        if deleted >= policy.max_delete_entries {
            stats.truncated = true;
            break;
        }
        if !e.removable {
            continue;
        }
        let age = now_secs.saturating_sub(e.mtime);
        let stale = age >= policy.max_age_secs;
        let over_cap = (policy.max_bytes > 0 && total_bytes > policy.max_bytes)
            || (policy.max_entries > 0 && total_entries > policy.max_entries);
        let evict = over_cap && age >= policy.protect_age_secs;
        if !stale && !evict {
            continue;
        }
        if e.path.exists() || fs::symlink_metadata(&e.path).is_ok() {
            if !remove_tree_bounded(&e.path, policy.max_tree_nodes) {
                stats.skipped += 1;
                continue;
            }
        }
        deleted += 1;
        stats.deleted += 1;
        stats.freed_bytes = stats.freed_bytes.saturating_add(e.bytes);
        total_bytes = total_bytes.saturating_sub(e.bytes);
        total_entries = total_entries.saturating_sub(1);
    }
    stats.remaining_bytes = total_bytes;
    stats.remaining_entries = total_entries;
    Ok(stats)
}

#[cfg(unix)]
pub fn clean_tmp(tmp: &Path, now_secs: u64, policy: &TmpPolicy) -> Result<TmpStats, String> {
    unix_impl::clean(tmp, now_secs, policy)
}

/// 一站式：确保 `rootfs/tmp` 存在且 1777，然后按策略清理。返回（是否创建、是否改权限、清理统计）。
pub fn ensure_and_clean_rootfs_tmp(
    rootfs: &Path,
    now_secs: u64,
    policy: &TmpPolicy,
) -> Result<(bool, bool, TmpStats), String> {
    let (created, chmodded) = ensure_rootfs_tmp(rootfs)?;
    let mut stats = clean_tmp(&rootfs.join("tmp"), now_secs, policy)?;
    stats.created = created;
    stats.chmodded = chmodded;
    Ok((created, chmodded, stats))
}

/// guest 环境条目：显式 `TMPDIR=/tmp`（按需加进 proot env）。
pub fn tmp_env_entries() -> Vec<String> {
    vec!["TMPDIR=/tmp".to_string()]
}

/// 解析 op 输入：`now` 缺省取当前时间；策略参数 0 = 用默认值。
pub fn policy_from_args(max_age_secs: Option<u64>, max_bytes: Option<u64>) -> TmpPolicy {
    let mut p = TmpPolicy::default();
    if let Some(v) = max_age_secs {
        p.max_age_secs = v;
    }
    if let Some(v) = max_bytes {
        p.max_bytes = v;
    }
    p
}

/// 当前 Unix 秒（供调用方/单测参考；解析失败时回退到 0）。
pub fn current_time_secs() -> u64 {
    now_secs()
}

/// 可用磁盘空间（字节）：`statvfs` 的 `f_bavail * f_frsize`；失败返回 None。
/// 供安装前存储预检（`runtime.rootfs_install_local` / `runtime.rootfs_ensure_free_space`）使用；
/// 放在本模块以复用已登记的 syscall 薄封装边界，业务模块不直接写 unsafe。
#[cfg(unix)]
pub fn available_bytes(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs 只写入栈上临时结构体，随后先判返回码 0 才读取字段。
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c 在整个调用期间有效且 NUL 结尾，st 为可写的正确类型；失败只返回非 0。
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return None;
    }
    Some((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
}

// 测试注入钩子（仅单测编译）：在 fstatat 之后、openat 之前可插入动作。
#[cfg(all(test, unix))]
mod test_hook {
    use std::ffi::CStr;
    use std::sync::Mutex;

    type Hook = Box<dyn FnMut(&CStr) + Send>;
    static HOOK: Mutex<Option<Hook>> = Mutex::new(None);

    pub fn set(hook: Option<Hook>) {
        *HOOK.lock().unwrap_or_else(|p| p.into_inner()) = hook;
    }

    pub fn invoke(name: &CStr) {
        let mut guard = HOOK.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(f) = guard.as_mut() {
            f(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    fn cleanup_path(p: &Path) {
        // 本机 Windows 的 Rust 1.99 std 删除行为异常（DeleteFile 返回成功但条目滞留），
        // 单测清理改用系统命令；Linux/Android 目标不受影响。
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("cmd")
                .args(["/C", "rd", "/S", "/Q"])
                .arg(p)
                .status();
            return;
        }
        #[cfg(not(windows))]
        {
            let _ = std::fs::remove_dir_all(p);
            if p.exists() {
                let _ = remove_tree_bounded_for_test(p);
            }
        }
    }

    #[cfg(unix)]
    fn remove_tree_bounded_for_test(p: &Path) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let parent = p.parent().unwrap();
        let name = std::ffi::CString::new(p.file_name().unwrap().as_bytes()).unwrap();
        let parent_c = std::ffi::CString::new(parent.as_os_str().as_bytes()).unwrap();
        if let Ok(fd) = unix_impl::open_dir_nofollow(&parent_c) {
            let mut nodes = 0;
            return unix_impl::remove_tree_at(
                std::os::unix::io::AsRawFd::as_raw_fd(&fd),
                &name,
                usize::MAX,
                0,
                &mut nodes,
            ) == unix_impl::RemoveOutcome::Done;
        }
        false
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!(
            "zd_tmpmgr_{tag}_{}_{}",
            std::process::id(),
            n
        ));
        cleanup_path(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn ensure_rootfs_tmp_creates_and_sets_1777() {
        let root = temp_dir("ensure");
        let (created, chmodded) = ensure_rootfs_tmp(&root).unwrap();
        assert!(created);
        #[cfg(unix)]
        assert!(chmodded);
        #[cfg(not(unix))]
        let _ = chmodded;
        let md = std::fs::symlink_metadata(root.join("tmp")).unwrap();
        assert!(md.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(md.permissions().mode() & 0o7777, 0o1777);
        }
        // 第二轮不改动。
        let (created2, chmodded2) = ensure_rootfs_tmp(&root).unwrap();
        assert!(!created2);
        assert!(!chmodded2);
        cleanup_path(&root);
    }

    #[cfg(unix)]
    #[test]
    fn ensure_concurrent_creation_succeeds_for_both_threads() {
        use std::sync::{Arc, Barrier};
        let root = Arc::new(temp_dir("concurrent_ensure"));
        let barrier = Arc::new(Barrier::new(8));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let root = root.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                ensure_rootfs_tmp(&root).map(|_| ())
            }));
        }
        for h in handles {
            h.join().unwrap().unwrap();
        }
        let md = std::fs::symlink_metadata(root.join("tmp")).unwrap();
        assert!(md.is_dir());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(md.permissions().mode() & 0o7777, 0o1777);
        cleanup_path(&root);
    }

    #[test]
    fn ensure_rejects_symlink_tmp() {
        let root = temp_dir("symlink");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, root.join("tmp")).unwrap();
            let err = ensure_rootfs_tmp(&root).unwrap_err();
            assert!(err.contains("软链"), "err={err}");
        }
        cleanup_path(&root);
    }

    #[test]
    fn clean_removes_stale_and_keeps_fresh() {
        let tmp = temp_dir("stale");
        std::fs::write(tmp.join("old.txt"), b"12345").unwrap();
        std::fs::write(tmp.join("new.txt"), b"abc").unwrap();
        let now = current_time_secs();
        let policy = TmpPolicy { max_age_secs: 100, ..Default::default() };
        let now_plus = now + 1000;
        let stats = clean_tmp(&tmp, now_plus, &policy).unwrap();
        assert!(stats.deleted >= 1);
        cleanup_path(&tmp);

        let tmp = temp_dir("stale2");
        std::fs::write(tmp.join("old.txt"), b"12345").unwrap();
        std::fs::write(tmp.join("new.txt"), b"abc").unwrap();
        let now = current_time_secs();
        let policy_keep = TmpPolicy { max_age_secs: 3600, ..Default::default() };
        let stats_keep = clean_tmp(&tmp, now, &policy_keep).unwrap();
        assert_eq!(stats_keep.deleted, 0);
        assert_eq!(stats_keep.remaining_entries, 2);
        assert_eq!(stats_keep.remaining_bytes, 8);
        let policy_all = TmpPolicy { max_age_secs: 0, ..Default::default() };
        let stats_all = clean_tmp(&tmp, now, &policy_all).unwrap();
        assert_eq!(stats_all.deleted, 2);
        assert_eq!(stats_all.freed_bytes, 8);
        cleanup_path(&tmp);
    }

    #[test]
    fn clean_skips_oversized_tree_and_bounds_scan() {
        let tmp = temp_dir("bound");
        let deep = tmp.join("deep");
        std::fs::create_dir_all(deep.join("a/b")).unwrap();
        std::fs::write(deep.join("a/b/f"), b"zz").unwrap();
        let policy = TmpPolicy { max_age_secs: 0, max_tree_nodes: 1, ..Default::default() };
        let stats = clean_tmp(&tmp, current_time_secs(), &policy).unwrap();
        assert_eq!(stats.skipped, 1);
        assert_eq!(stats.deleted, 0);
        assert!(deep.exists());
        // 正常预算下能把整棵树删干净且不跟随软链（Windows 宿主标准库删除异常，仅在 Unix 断言实删）。
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&deep, tmp.join("link")).unwrap();
            let policy = TmpPolicy { max_age_secs: 0, ..Default::default() };
            let stats = clean_tmp(&tmp, current_time_secs(), &policy).unwrap();
            assert!(stats.deleted >= 1);
            assert!(!deep.exists());
        }
        cleanup_path(&tmp);
    }

    #[test]
    fn clean_capacity_evicts_oldest_and_respects_protect_age() {
        let tmp = temp_dir("cap");
        std::fs::write(tmp.join("a"), vec![0u8; 100]).unwrap();
        std::fs::write(tmp.join("b"), vec![0u8; 100]).unwrap();
        let now = current_time_secs();
        let protect = TmpPolicy {
            max_age_secs: 3600,
            protect_age_secs: 3600,
            max_bytes: 50,
            ..Default::default()
        };
        let stats = clean_tmp(&tmp, now, &protect).unwrap();
        assert_eq!(stats.deleted, 0);
        assert_eq!(stats.remaining_bytes, 200);
        let evict = TmpPolicy {
            max_age_secs: 3600,
            protect_age_secs: 0,
            max_bytes: 50,
            ..Default::default()
        };
        let stats = clean_tmp(&tmp, now, &evict).unwrap();
        assert_eq!(stats.deleted, 2);
        assert_eq!(stats.remaining_bytes, 0);
        cleanup_path(&tmp);
    }

    #[test]
    fn clean_rejects_symlink_tmp() {
        let root = temp_dir("symlink2");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, root.join("tmp")).unwrap();
            assert!(clean_tmp(&root.join("tmp"), 0, &TmpPolicy::default()).is_err());
        }
        cleanup_path(&root);
    }

    /// P2-03：顶层目录 mtime 很旧，但深层文件最近改过 → 不能误删。
    #[cfg(unix)]
    #[test]
    fn clean_uses_deepest_mtime_not_top_level_dir_mtime() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::PermissionsExt;

        fn set_mtime(path: &Path, secs: i64) {
            let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
            let times = [
                libc::timespec { tv_sec: secs, tv_nsec: 0 },
                libc::timespec { tv_sec: secs, tv_nsec: 0 },
            ];
            assert_eq!(
                unsafe { libc::utimensat(libc::AT_FDCWD, c.as_ptr(), times.as_ptr(), 0) },
                0,
                "utimensat {}",
                path.display()
            );
        }

        let tmp = temp_dir("deep_mtime");
        let ws = tmp.join("workspace");
        let cache = ws.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let file = cache.join("package.bin");
        std::fs::write(&file, b"fresh").unwrap();
        let now = current_time_secs();
        // 外层目录 mtime 做旧到 30 天前，深层文件保持当前时间。
        set_mtime(&ws, (now - 30 * 24 * 3600) as i64);
        set_mtime(&cache, (now - 30 * 24 * 3600) as i64);
        // 保证目录权限可遍历。
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700));

        let policy = TmpPolicy { max_age_secs: 7 * 24 * 3600, ..Default::default() };
        let stats = clean_tmp(&tmp, now, &policy).unwrap();
        assert_eq!(stats.deleted, 0, "深层文件仍新，不应按顶层旧 mtime 删除");
        assert!(file.exists());
        assert_eq!(stats.remaining_bytes, 5);

        // 把深层文件也做旧后，整棵树才应被判定陈旧并删除。
        set_mtime(&file, (now - 30 * 24 * 3600) as i64);
        let stats = clean_tmp(&tmp, now, &policy).unwrap();
        assert_eq!(stats.deleted, 1);
        assert!(!ws.exists());
        cleanup_path(&tmp);
    }

    /// P1-01：fstatat 之后、openat 之前目录被替换成软链，必须跳过且不删哨兵目录内容。
    #[cfg(unix)]
    #[test]
    fn concurrent_symlink_swap_is_skipped_and_sentinel_survives() {
        use std::os::unix::fs::symlink;

        let tmp = temp_dir("race_swap");
        let sentinel_dir = temp_dir("race_sentinel");
        let sentinel_file = sentinel_dir.join("keep.txt");
        std::fs::write(&sentinel_file, b"do-not-delete").unwrap();

        let victim = tmp.join("victim");
        std::fs::create_dir_all(&victim).unwrap();
        std::fs::write(victim.join("inside.txt"), b"x").unwrap();
        let backup = tmp.join("victim_moved");
        let victim_name = std::ffi::CString::new("victim").unwrap();
        let victim_path = victim.clone();
        let backup_path = backup.clone();
        let sentinel_target = sentinel_dir.clone();

        test_hook::set(Some(Box::new(move |name: &std::ffi::CStr| {
            if name == victim_name.as_c_str() {
                // 模拟 1777 共享目录里的并发替换：移走真目录，原路径换成指向哨兵目录的软链。
                let _ = std::fs::rename(&victim_path, &backup_path);
                let _ = symlink(&sentinel_target, &victim_path);
            }
        })));
        let policy = TmpPolicy { max_age_secs: 0, ..Default::default() };
        let stats = clean_tmp(&tmp, current_time_secs(), &policy).unwrap();
        test_hook::set(None);

        assert_eq!(stats.deleted, 0, "软链替换后本轮应跳过，不得计为删除");
        assert!(stats.skipped >= 1);
        assert_eq!(std::fs::read(&sentinel_file).unwrap(), b"do-not-delete");
        assert!(std::fs::symlink_metadata(tmp.join("victim")).unwrap().file_type().is_symlink());
        // victim 原目录已被移走，没被经由软链误删到哨兵。
        assert!(backup.exists());
        let _ = std::fs::remove_file(tmp.join("victim"));
        cleanup_path(&tmp);
        cleanup_path(&sentinel_dir);
    }

    /// P1-01：递归深度超限时保守跳过，不删除子树。
    #[cfg(unix)]
    #[test]
    fn clean_skips_tree_deeper_than_limit() {
        let tmp = temp_dir("deep_limit");
        let mut p = tmp.join("d0");
        std::fs::create_dir_all(&p).unwrap();
        for i in 1..=(MAX_TREE_DEPTH + 2) {
            p = p.join(format!("d{i}"));
            std::fs::create_dir_all(&p).unwrap();
        }
        let policy = TmpPolicy { max_age_secs: 0, ..Default::default() };
        let stats = clean_tmp(&tmp, current_time_secs(), &policy).unwrap();
        assert_eq!(stats.deleted, 0);
        assert!(stats.skipped >= 1);
        assert!(tmp.join("d0").exists());
        cleanup_path(&tmp);
    }

    #[test]
    fn stats_encoding_is_tab_separated() {
        let s = TmpStats { created: true, chmodded: false, scanned: 3, deleted: 2, freed_bytes: 10, remaining_bytes: 5, remaining_entries: 1, truncated: true, skipped: 0 };
        assert_eq!(encode_stats(&s), "1\t0\t3\t2\t10\t5\t1\t1\t0");
        assert_eq!(tmp_env_entries(), vec!["TMPDIR=/tmp"]);
    }
}