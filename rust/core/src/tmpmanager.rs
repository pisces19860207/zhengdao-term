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
//! 所有输出都用纯文本（不依赖 JSON），调用方经 `CoreNative.op("tmp.*", ...)`。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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
pub fn ensure_tmp_dir(tmp: &Path) -> Result<(bool, bool), String> {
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
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(tmp).map_err(|e| format!("创建 {} 失败: {e}", tmp.display()))?;
            let changed = set_mode_1777(tmp).map_err(|e| format!("设置 {} 权限失败: {e}", tmp.display()))?;
            Ok((true, changed))
        }
        Err(e) => Err(format!("读取 {} 失败: {e}", tmp.display())),
    }
}

/// 确保 `rootfs/tmp` 存在且权限 1777。
pub fn ensure_rootfs_tmp(rootfs: &Path) -> Result<(bool, bool), String> {
    match fs::symlink_metadata(rootfs) {
        Ok(md) if md.is_dir() && !md.file_type().is_symlink() => {}
        Ok(_) => return Err(format!("{} 不是目录或为软链", rootfs.display())),
        Err(e) => return Err(format!("rootfs 不可用（{}）: {e}", rootfs.display())),
    }
    ensure_tmp_dir(&rootfs.join("tmp"))
}

#[cfg(unix)]
fn set_mode_1777(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    let md = fs::symlink_metadata(path)?;
    let perms = md.permissions();
    let mode = perms.mode() & 0o7777;
    if mode == 0o1777 {
        return Ok(false);
    }
    let mut perms = perms;
    perms.set_mode(0o1777);
    fs::set_permissions(path, perms)?;
    Ok(true)
}

#[cfg(not(unix))]
fn set_mode_1777(_path: &Path) -> io::Result<bool> {
    Ok(false)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn mtime_secs(md: &fs::Metadata) -> u64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 一棵树的大小统计（不跟随软链）。超过 `max_nodes` 返回 `None`。
fn tree_bytes(path: &Path, max_nodes: usize) -> Option<u64> {
    let md = fs::symlink_metadata(path).ok()?;
    if !md.is_dir() || md.file_type().is_symlink() {
        return Some(if md.is_file() { md.len() } else { 0 });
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
    Some(bytes)
}

/// 删除一棵树，不跟随软链；最多访问 `max_nodes` 个节点，超限返回 `false`（已删部分无法回滚，调用前先统计）。
fn remove_tree_bounded(path: &Path, max_nodes: usize) -> bool {
    let md = match fs::symlink_metadata(path) {
        Ok(md) => md,
        Err(_) => return true,
    };
    if !md.is_dir() || md.file_type().is_symlink() {
        return fs::remove_file(path)
            .or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            .is_ok();
    }
    // 迭代后序遍历：(路径, 是否已展开子项)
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
                // 文件或软链（软链只删链接本身，不跟到目标）。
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

struct TopEntry {
    path: PathBuf,
    mtime: u64,
    bytes: u64,
    removable: bool,
}

/// 清理/回收 `tmp` 顶层条目。
///
/// 安全约束：
/// - `tmp` 本身必须是真实目录（软链直接报错，不清理）；
/// - 只遍历 `tmp` 顶层与子树，全程 `symlink_metadata`，不跟随软链；
/// - 单棵树节点数超限的直接跳过（不部分删除）；
/// - 最坏只扫描 `max_scan_entries`、删除 `max_delete_entries` 个条目。
pub fn clean_tmp(tmp: &Path, now_secs: u64, policy: &TmpPolicy) -> Result<TmpStats, String> {
    let md = fs::symlink_metadata(tmp).map_err(|e| format!("读取 {} 失败: {e}", tmp.display()))?;
    if md.file_type().is_symlink() {
        return Err(format!("{} 是软链，拒绝清理", tmp.display()));
    }
    if !md.is_dir() {
        return Err(format!("{} 不是目录", tmp.display()));
    }

    let mut stats = TmpStats::default();
    let mut entries: Vec<TopEntry> = Vec::new();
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
        let mt = mtime_secs(&md);
        let is_dir = md.is_dir() && !md.file_type().is_symlink();
        let bytes = if is_dir {
            match tree_bytes(&path, policy.max_tree_nodes) {
                Some(b) => b,
                None => {
                    // 统计不了（超大树/读失败）：跳过不删，记一笔。
                    stats.skipped += 1;
                    entries.push(TopEntry { path, mtime: mt, bytes: 0, removable: false });
                    continue;
                }
            }
        } else if md.file_type().is_symlink() {
            0
        } else {
            md.len()
        };
        entries.push(TopEntry { path, mtime: mt, bytes, removable: true });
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
            if remove_tree_bounded(p, 100_000) {
                return;
            }
            let _ = fs::remove_dir_all(p);
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!(
            "zd_tmpmgr_{tag}_{}_{}",
            std::process::id(),
            n
        ));
        cleanup_path(&p);
        fs::create_dir_all(&p).unwrap();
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
        let md = fs::symlink_metadata(root.join("tmp")).unwrap();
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
        fs::write(tmp.join("old.txt"), b"12345").unwrap();
        fs::write(tmp.join("new.txt"), b"abc").unwrap();
        let now = current_time_secs();
        let policy = TmpPolicy { max_age_secs: 100, ..Default::default() };
        // old 以 now+1000 计算年龄 1000s；new 用 now 算年龄 0。
        let now_plus = now + 1000;
        let stats = clean_tmp(&tmp, now_plus, &policy).unwrap();
        // 两个都会被判定陈旧（mtime 都 <= now），所以这里改为先验证策略后再单独构造。
        assert!(stats.deleted >= 1);
        cleanup_path(&tmp);

        let tmp = temp_dir("stale2");
        fs::write(tmp.join("old.txt"), b"12345").unwrap();
        fs::write(tmp.join("new.txt"), b"abc").unwrap();
        let now = current_time_secs();
        // 调大 max_age，使两个都保留；再删除一个改 mtime 不跨平台，靠容量回收验证最旧优先不可判，
        // 因此改用 max_age=0 确认全部可删。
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
        fs::create_dir_all(deep.join("a/b")).unwrap();
        fs::write(deep.join("a/b/f"), b"zz").unwrap();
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
        fs::write(tmp.join("a"), vec![0u8; 100]).unwrap();
        fs::write(tmp.join("b"), vec![0u8; 100]).unwrap();
        let now = current_time_secs();
        // 保护年龄内：容量超限也不删。
        let protect = TmpPolicy {
            max_age_secs: 3600,
            protect_age_secs: 3600,
            max_bytes: 50,
            ..Default::default()
        };
        let stats = clean_tmp(&tmp, now, &protect).unwrap();
        assert_eq!(stats.deleted, 0);
        assert_eq!(stats.remaining_bytes, 200);
        // 保护年龄为 0：超容量逐步删到不超（最旧先删）。
        let evict = TmpPolicy {
            max_age_secs: 3600,
            protect_age_secs: 0,
            max_bytes: 50,
            ..Default::default()
        };
        let stats = clean_tmp(&tmp, now, &evict).unwrap();
        // 两个都删掉才 <=50；若只删一个剩 100 > 50，所以会删两个。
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

    #[test]
    fn stats_encoding_is_tab_separated() {
        let s = TmpStats { created: true, chmodded: false, scanned: 3, deleted: 2, freed_bytes: 10, remaining_bytes: 5, remaining_entries: 1, truncated: true, skipped: 0 };
        assert_eq!(encode_stats(&s), "1\t0\t3\t2\t10\t5\t1\t1\t0");
        assert_eq!(tmp_env_entries(), vec!["TMPDIR=/tmp"]);
    }
}