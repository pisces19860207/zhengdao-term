// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! install 模块：rootfs 安装的落盘后端（2026-12 Rust 化）。
//!
//! 原 Kotlin `RootfsInstaller` 里所有碰文件系统的内核都搬到这一层：
//! - 完成标记渲染/写入（`.zhengdao-rootfs-ok`，行序与 `RootfsMarker.render` 逐字节一致）
//! - 原子替换 `rootfs.tmp → rootfs`（旧树让位 → 新树就位 → 回滚/保留旧树）
//! - 根外副本 `.zhengdao-last-archive-sha256` 写入
//! - 启动时残局清理（tmp / rootfs.old 复原或删除）
//! - 读 tar 首成员（增量补丁元数据 `.zhengdao-patch-info`；取代 commons-compress）
//!
//! Kotlin 侧只剩进程级锁、空间预检、进度/追踪日志与用户文案。
//! 旧的 Java tar 解包兜底（`extractArchiveJava` / `openTar` / commons-compress）已删除。

use crate::extract::{read_first_member_bytes, ExtractError};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const MARKER_NAME: &str = ".zhengdao-rootfs-ok";
pub const LAST_ARCHIVE_NAME: &str = ".zhengdao-last-archive-sha256";
pub const OLD_NAME: &str = "rootfs.old";
pub const TMP_NAME: &str = "rootfs.tmp";

#[derive(Debug)]
pub enum InstallError {
    Extract(ExtractError),
    Io(io::Error),
    Message(String),
}

impl From<ExtractError> for InstallError {
    fn from(e: ExtractError) -> Self {
        InstallError::Extract(e)
    }
}

impl From<io::Error> for InstallError {
    fn from(e: io::Error) -> Self {
        InstallError::Io(e)
    }
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::Extract(e) => write!(f, "{e}"),
            InstallError::Io(e) => write!(f, "IO: {e}"),
            InstallError::Message(m) => write!(f, "{m}"),
        }
    }
}

/// 换树结果（供上层记日志/派发旧树后台清理）。
#[derive(Debug, Default)]
pub struct SwapOutcome {
    /// defer=true 时交给调用方清理的旧树（`rootfs.old`）。
    pub old_tree: Option<PathBuf>,
    /// 上次替换中断、本次先把 `rootfs.old` 复原成 `rootfs` 了。
    pub restored_previous: bool,
    /// defer=false 时同步删旧树失败（不影响使用）。
    pub old_delete_failed: bool,
}

pub struct CleanupOutcome {
    pub tmp_existed: bool,
    pub restored_previous: bool,
    pub removed_backup: bool,
}

fn trimmed(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

/// 标记正文（LF 结尾）——与 Kotlin `RootfsMarker.render` 逐字节一致：
/// `distro=` / `env=` / `archive-sha256=`（非空才写）→ 固定 `installed-by=zhengdao` → `installed-at=`。
pub fn render_marker(
    distro: Option<&str>,
    env: Option<&str>,
    installed_at: Option<&str>,
    archive_sha256: Option<&str>,
) -> String {
    let mut s = String::new();
    if let Some(d) = trimmed(distro) {
        s.push_str("distro=");
        s.push_str(d);
        s.push('\n');
    }
    if let Some(e) = trimmed(env) {
        s.push_str("env=");
        s.push_str(e);
        s.push('\n');
    }
    if let Some(sha) = trimmed(archive_sha256) {
        s.push_str("archive-sha256=");
        s.push_str(sha);
        s.push('\n');
    }
    s.push_str("installed-by=zhengdao\n");
    if let Some(at) = trimmed(installed_at) {
        s.push_str("installed-at=");
        s.push_str(at);
        s.push('\n');
    }
    s
}

fn valid_sha64(v: Option<&str>) -> Option<String> {
    let s = trimmed(v)?.to_lowercase();
    if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s)
    } else {
        None
    }
}

fn write_marker(
    tmp_dir: &Path,
    distro: Option<&str>,
    env: Option<&str>,
    installed_at: Option<&str>,
    archive_sha256: Option<&str>,
) -> io::Result<()> {
    fs::create_dir_all(tmp_dir)?;
    let body = render_marker(distro, env, installed_at, archive_sha256);
    fs::write(tmp_dir.join(MARKER_NAME), body)
}

/// 写标记文件并返回写入的 `archive-sha256` 值（非空才写该行）。
pub fn write_marker_file(
    tmp_dir: &Path,
    distro: Option<&str>,
    env: Option<&str>,
    installed_at: Option<&str>,
    archive_sha256: Option<&str>,
) -> Result<Option<String>, InstallError> {
    let marker_sha = trimmed(archive_sha256).map(|s| s.to_string());
    write_marker(tmp_dir, distro, env, installed_at, marker_sha.as_deref()).map_err(|e| {
        InstallError::Message(format!(
            "写环境标记失败：{}（{}）",
            tmp_dir.join(MARKER_NAME).display(),
            e
        ))
    })?;
    Ok(marker_sha)
}

/// 写根外副本 `<dir>/.zhengdao-last-archive-sha256`。
///
/// 返回：
/// - `Ok(true)` 写入成功；
/// - `Ok(false)` sha 形态不合法或为 `None`（按约定什么都不写，不是 I/O 失败）；
/// - `Err(_)` 写盘失败——不再静默返回 false，调用方必须显式处理（该值是增量补丁的基线依据）。
pub fn write_last_archive_sha(dir: &Path, sha256: Option<&str>) -> Result<bool, InstallError> {
    let Some(v) = valid_sha64(sha256) else {
        return Ok(false);
    };
    fs::write(dir.join(LAST_ARCHIVE_NAME), format!("{v}\n")).map_err(|e| {
        InstallError::Message(format!(
            "写根外 sha256 副本失败：{}（{e}）",
            dir.join(LAST_ARCHIVE_NAME).display()
        ))
    })?;
    Ok(true)
}

/// 递归删除：目录走 `remove_dir_all`，文件/软链直接删；路径不存在视为成功。
fn remove_tree(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(md) => {
            if md.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            }
        }
    }
}

fn remove_tree_best_effort(path: &Path) {
    let _ = remove_tree(path);
}

/// 保留 mtime/atime（best-effort；失败不致命）。
fn apply_times(src_md: &fs::Metadata, dst: &Path) {
    let (Ok(modified), Ok(accessed)) = (src_md.modified(), src_md.accessed()) else {
        return;
    };
    let times = fs::FileTimes::new()
        .set_modified(modified)
        .set_accessed(accessed);
    if let Ok(f) = fs::File::open(dst) {
        let _ = f.set_times(times);
    }
}

#[cfg(unix)]
type HardLinks = std::collections::HashMap<(u64, u64), PathBuf>;
#[cfg(not(unix))]
#[derive(Default)]
struct HardLinks;

/// 复制整棵树（rename 失败时的退路；不跟随软链）。
/// 保留权限、mtime，并在 Unix 上按 (dev, ino) 还原硬链接关系（不再把硬链接拆成独立副本）。
fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    let mut links = HardLinks::default();
    copy_tree_inner(src, dst, &mut links)
}

fn copy_tree_inner(src: &Path, dst: &Path, links: &mut HardLinks) -> io::Result<()> {
    let md = fs::symlink_metadata(src)?;
    let ft = md.file_type();
    if ft.is_symlink() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        let _ = fs::remove_file(dst);
        #[cfg(unix)]
        {
            let target = fs::read_link(src)?;
            std::os::unix::fs::symlink(target, dst)?;
        }
        #[cfg(not(unix))]
        {
            fs::write(dst, b"")?;
        }
        Ok(())
    } else if ft.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_tree_inner(&entry.path(), &dst.join(entry.file_name()), links)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = md.permissions().mode();
            let _ = fs::set_permissions(dst, fs::Permissions::from_mode(mode));
        }
        apply_times(&md, dst);
        Ok(())
    } else if ft.is_file() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        let _ = fs::remove_file(dst);
        #[cfg(unix)]
        let mut hardlink_key: Option<(u64, u64)> = None;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if md.nlink() > 1 {
                let key = (md.dev(), md.ino());
                if let Some(first) = links.get(&key) {
                    // 同一 inode 的后续硬链接：直接链到已复制好的第一份，共享内容与 mtime。
                    fs::hard_link(first, dst)?;
                    return Ok(());
                }
                hardlink_key = Some(key);
            }
        }
        let _ = links;
        fs::copy(src, dst)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = md.permissions().mode();
            let _ = fs::set_permissions(dst, fs::Permissions::from_mode(mode));
        }
        apply_times(&md, dst);
        #[cfg(unix)]
        if let Some(key) = hardlink_key {
            links.insert(key, dst.to_path_buf());
        }
        Ok(())
    } else {
        // FIFO/设备节点：与解包一致，跳过
        Ok(())
    }
}

/// 原子替换内核（调用方必须已持有安装锁）。
///
/// 顺序：旧树让位 → 新树就位（rename，失败退整树复制）→ 删旧树或交给调用方。
/// 失败文案与旧 Kotlin 实现逐字一致（用户可见）。
pub fn swap_dirs(tmp_dir: &Path, rootfs_dir: &Path, defer_old: bool) -> Result<SwapOutcome, InstallError> {
    if !tmp_dir.is_dir() {
        return Err(InstallError::Message(format!(
            "临时环境不存在，已放弃替换：{}",
            tmp_dir.display()
        )));
    }
    let parent = rootfs_dir.parent().ok_or_else(|| {
        InstallError::Message(format!("环境目录没有父目录，已放弃替换：{}", rootfs_dir.display()))
    })?;
    let backup = parent.join(OLD_NAME);
    let mut outcome = SwapOutcome::default();

    // 上次替换被打断的两桩残局
    if !rootfs_dir.exists() && backup.exists() {
        if fs::rename(&backup, rootfs_dir).is_ok() {
            outcome.restored_previous = true;
        } else {
            return Err(InstallError::Message(format!(
                "上次替换中断，旧环境复原失败，已原样保留在 {}（重启 App 会自动重试复原；请不要手动删除该目录）",
                backup.display()
            )));
        }
    }
    if backup.exists() {
        let _ = remove_tree(&backup);
    }

    let had_old = rootfs_dir.exists();
    if had_old && fs::rename(rootfs_dir, &backup).is_err() {
        return Err(InstallError::Message(format!(
            "旧环境让位失败（未改动任何内容），请重启 App 后重试：{}",
            rootfs_dir.display()
        )));
    }
    let placed = fs::rename(tmp_dir, rootfs_dir).is_ok()
        || (copy_tree(tmp_dir, rootfs_dir).is_ok() && rootfs_dir.is_dir());
    if !placed {
        remove_tree_best_effort(rootfs_dir);
        let rolled_back = !had_old || fs::rename(&backup, rootfs_dir).is_ok();
        return Err(InstallError::Message(if !had_old {
            "环境替换失败（原本就没有已装环境，未留下中间态）".to_string()
        } else if rolled_back {
            format!("环境替换失败，已回滚到原环境：{}", rootfs_dir.display())
        } else {
            format!(
                "环境替换失败，旧环境已保留在 {}（重启 App 会自动复原）",
                backup.display()
            )
        }));
    }
    remove_tree_best_effort(tmp_dir);
    if had_old && backup.exists() {
        if defer_old {
            outcome.old_tree = Some(backup);
        } else if remove_tree(&backup).is_err() {
            outcome.old_delete_failed = true;
        }
    }
    Ok(outcome)
}

/// 启动时清理中断残局（tmp + rootfs.old；不碰现有 rootfs）。
///
/// **调用方必须已持有安装锁**（与 [`swap_dirs`] 同一契约；Kotlin `RootfsInstaller.cleanupPartial`
/// 用进程内 CAS 锁保证）。无锁并发调用会删掉正在写入的 `rootfs.tmp`。
pub fn cleanup_partial(files_dir: &Path) -> CleanupOutcome {
    let tmp = files_dir.join(TMP_NAME);
    let tmp_existed = tmp.exists();
    remove_tree_best_effort(&tmp);

    let rootfs = files_dir.join("rootfs");
    let backup = files_dir.join(OLD_NAME);
    let mut out = CleanupOutcome {
        tmp_existed,
        restored_previous: false,
        removed_backup: false,
    };
    if backup.exists() {
        if rootfs.exists() {
            if remove_tree_best_effort_ok(&backup) {
                out.removed_backup = true;
            }
        } else if fs::rename(&backup, &rootfs).is_ok() {
            out.restored_previous = true;
        }
    }
    out
}

fn remove_tree_best_effort_ok(path: &Path) -> bool {
    remove_tree(path).is_ok()
}

/// 从归档（tar / tar.gz / tar.zst）读第一个成员；名字不符或不是普通文件返回 None。
/// 取代旧 Kotlin `RootfsInstaller.openTar`（commons-compress 已移除）。
pub fn read_first_member_text(archive: &Path, wanted_name: &str, max_bytes: usize) -> Result<Option<String>, ExtractError> {
    let bytes = read_first_member_bytes(archive, wanted_name, max_bytes)?;
    Ok(bytes.map(|b| String::from_utf8_lossy(&b).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("zd-install-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn 标记正文行序与_kotlin_一致() {
        assert_eq!(
            render_marker(Some("debian-13.7"), Some("0123456789abcdef"), None, Some("aa")),
            "distro=debian-13.7\nenv=0123456789abcdef\narchive-sha256=aa\ninstalled-by=zhengdao\n"
        );
        assert_eq!(render_marker(Some(" "), None, None, None), "installed-by=zhengdao\n");
        assert_eq!(
            render_marker(None, None, Some("2026-12-17T00:00:00+08:00"), None),
            "installed-by=zhengdao\ninstalled-at=2026-12-17T00:00:00+08:00\n"
        );
    }

    #[test]
    fn 替换_旧树让位且可延期清理() {
        let root = scratch("swap");
        let rootfs = root.join("rootfs");
        let tmp = root.join("rootfs.tmp");
        fs::create_dir_all(rootfs.join("old")).unwrap();
        fs::write(rootfs.join("old/keep.txt"), b"old").unwrap();
        fs::create_dir_all(tmp.join("new")).unwrap();
        fs::write(tmp.join("new/a.txt"), b"new").unwrap();

        let out = swap_dirs(&tmp, &rootfs, true).unwrap();
        assert!(!tmp.exists());
        assert_eq!(fs::read(rootfs.join("new/a.txt")).unwrap(), b"new");
        assert!(!rootfs.join("old").exists());
        let old_tree = out.old_tree.expect("应返回旧树");
        assert_eq!(fs::read(old_tree.join("old/keep.txt")).unwrap(), b"old");
        let _ = remove_tree(&root);
    }

    #[test]
    fn 替换_上次中断的旧环境先复原() {
        let root = scratch("restore");
        let rootfs = root.join("rootfs");
        let backup = root.join(OLD_NAME);
        let tmp = root.join("rootfs.tmp");
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("x"), b"old-env").unwrap();
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("y"), b"new-env").unwrap();

        let out = swap_dirs(&tmp, &rootfs, true).unwrap();
        assert!(out.restored_previous);
        assert_eq!(fs::read(rootfs.join("y")).unwrap(), b"new-env");
        assert!(out.old_tree.is_some());
        let _ = remove_tree(&root);
    }

    #[test]
    fn 收尾_写标记换树并写根外副本() {
        let root = scratch("finalize");
        let rootfs = root.join("rootfs");
        let tmp = root.join(TMP_NAME);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("f"), b"payload").unwrap();
        let sha = "A".repeat(64);
        let wrote = write_marker_file(
            &tmp,
            Some("debian-13.7"),
            Some("0123456789abcdef"),
            None,
            Some(&sha),
        )
        .unwrap();
        assert_eq!(wrote.as_deref(), Some(sha.as_str()));
        let out = swap_dirs(&tmp, &rootfs, true).unwrap();
        assert!(out.old_tree.is_none(), "原本没有旧环境");
        assert!(write_last_archive_sha(&root, Some(&sha)).unwrap());
        assert_eq!(
            fs::read_to_string(rootfs.join(MARKER_NAME)).unwrap(),
            format!("distro=debian-13.7\nenv=0123456789abcdef\narchive-sha256={sha}\ninstalled-by=zhengdao\n")
        );
        assert_eq!(
            fs::read_to_string(root.join(LAST_ARCHIVE_NAME)).unwrap(),
            format!("{}\n", sha.to_lowercase())
        );
        let _ = remove_tree(&root);
    }

    #[test]
    fn 残局清理_有环境删备份_无环境复原备份() {
        let root = scratch("cleanup1");
        let rootfs = root.join("rootfs");
        let backup = root.join(OLD_NAME);
        fs::create_dir_all(&rootfs).unwrap();
        fs::create_dir_all(&backup).unwrap();
        fs::create_dir_all(root.join(TMP_NAME)).unwrap();
        let out = cleanup_partial(&root);
        assert!(out.tmp_existed);
        assert!(out.removed_backup);
        assert!(!backup.exists());
        assert!(rootfs.exists());
        let _ = remove_tree(&root);

        let root = scratch("cleanup2");
        let rootfs = root.join("rootfs");
        let backup = root.join(OLD_NAME);
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("z"), b"only-env").unwrap();
        let out = cleanup_partial(&root);
        assert!(out.restored_previous);
        assert_eq!(fs::read(rootfs.join("z")).unwrap(), b"only-env");
        let _ = remove_tree(&root);
    }

    #[test]
    fn 复制树保留mtime() {
        let root = scratch("copytime");
        let src = root.join("src");
        let dst = root.join("dst");
        fs::create_dir_all(&src).unwrap();
        let f = src.join("a.txt");
        fs::write(&f, b"hello").unwrap();
        let want = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        let times = fs::FileTimes::new().set_modified(want).set_accessed(want);
        fs::File::options().write(true).open(&f).unwrap().set_times(times).unwrap();
        copy_tree(&src, &dst).unwrap();
        let got = fs::metadata(dst.join("a.txt")).unwrap().modified().unwrap();
        assert_eq!(got, want);
        let _ = remove_tree(&root);
    }

    #[cfg(unix)]
    #[test]
    fn 复制树保留硬链接() {
        use std::os::unix::fs::MetadataExt;
        let root = scratch("copyhard");
        let src = root.join("src");
        let dst = root.join("dst");
        fs::create_dir_all(&src).unwrap();
        let a = src.join("a");
        let b = src.join("b");
        fs::write(&a, b"shared").unwrap();
        fs::hard_link(&a, &b).unwrap();
        copy_tree(&src, &dst).unwrap();
        let ma = fs::metadata(dst.join("a")).unwrap();
        let mb = fs::metadata(dst.join("b")).unwrap();
        assert_eq!((ma.dev(), ma.ino()), (mb.dev(), mb.ino()), "硬链接关系应保留");
        assert_eq!(fs::read(dst.join("b")).unwrap(), b"shared");
        let _ = remove_tree(&root);
    }

    #[test]
    fn 根外副本_形态不对不写() {
        let root = scratch("lastsha");
        assert!(!write_last_archive_sha(&root, Some("deadbeef")).unwrap());
        assert!(!write_last_archive_sha(&root, None).unwrap());
        assert!(!root.join(LAST_ARCHIVE_NAME).exists());
        // 写盘失败必须是 Err，不再静默 false
        let missing = root.join("no-such-dir");
        assert!(write_last_archive_sha(&missing, Some(&"a".repeat(64))).is_err());
        let _ = remove_tree(&root);
    }

    #[test]
    fn 读首成员_匹配名字才返回_名字不符或越界返回空() {
        let root = scratch("member");
        let tar_path = root.join("patch.tar");
        let mut b = tar::Builder::new(fs::File::create(&tar_path).unwrap());
        let body = b"zhengdao-patch v1\nbase=aaaa\nnew=bbbb\ndeletes=0\n";
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        b.append_data(&mut h, ".zhengdao-patch-info", &body[..]).unwrap();
        b.finish().unwrap();
        drop(b);
        assert_eq!(
            read_first_member_text(&tar_path, ".zhengdao-patch-info", 1024 * 1024).unwrap().as_deref(),
            Some("zhengdao-patch v1\nbase=aaaa\nnew=bbbb\ndeletes=0\n")
        );
        assert_eq!(read_first_member_text(&tar_path, "other", 1024).unwrap(), None);
        let missing = root.join("missing.tar");
        assert!(read_first_member_text(&missing, ".zhengdao-patch-info", 1024).is_err());
        let _ = remove_tree(&root);
    }
}