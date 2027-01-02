// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! Debian 13 rootfs 适配层（T30 overlay P0）：
//! 只由 Rust 单一真源生成/校验的配置 overlay，不改 Debian 包或二进制。
//!
//! - `/etc/apt/apt.conf.d/99zhengdao`：沙箱用户 root、非交互、不装 recommends、弱网重试；
//! - `/usr/sbin/policy-rc.d`：guest 内没有 systemd/init，阻止维护者脚本拉起服务；
//! - `/etc/dpkg/dpkg.cfg.d/zz-zhengdao`：排除 doc/man/info，保留 copyright。
//!
//! 在 rootfs 安装/增量升级写完成标记前重放（[`crate::install::write_marker_file`]），
//! 也在每次 guest 环境准备时校验/自愈（[`crate::runtime_launch::guest_env_scripts_ensure`]）。

use crate::sha256::sha256_hex;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

pub const APPLICABLE_DISTRO_MAJOR: &str = "13";

#[derive(Debug, Clone, Copy)]
pub struct OverlayFile {
    pub guest_path: &'static str,
    pub mode: u32,
    pub sha256: &'static str,
    pub content: &'static str,
}

/// 清单唯一真源（路径、权限、SHA-256、正文）。修改任何正文必须同步 sha256，
/// 单测会校验摘要与库内清单一致。
pub const OVERLAY_FILES: &[OverlayFile] = &[
    OverlayFile {
        guest_path: "etc/apt/apt.conf.d/99zhengdao",
        mode: 0o644,
        sha256: "a8aa45d8c6c26293834ee6aa5c34413b69f0395c7a30765daa11083d155b89b5",
        content: "// zhengdao-terminal rootfs overlay (Debian 13): managed by Rust rootfs_overlay.\n\
APT::Sandbox::User \"root\";\n\
APT::Get::Assume-Yes \"true\";\n\
APT::Get::Install-Recommends \"false\";\n\
APT::Get::Install-Suggests \"false\";\n\
Acquire::Retries \"3\";\n\
Acquire::http::Timeout \"60\";\n\
Acquire::https::Timeout \"60\";\n\
Dpkg::Use-Pty \"0\";\n\
Dpkg::Options { \"--force-confdef\"; \"--force-confold\"; };\n",
    },
    OverlayFile {
        guest_path: "usr/sbin/policy-rc.d",
        mode: 0o755,
        sha256: "1c464f76cf9a0fd5395fd364aea4f33f6926bfff8da4d6adb2d6b7071aa163a3",
        content: "#!/bin/sh\n\
# zhengdao-terminal rootfs overlay (Debian 13): no systemd/init in guest.\n\
exit 101\n",
    },
    OverlayFile {
        guest_path: "etc/dpkg/dpkg.cfg.d/zz-zhengdao",
        mode: 0o644,
        sha256: "95ecd3976d5debbc808db69f9335f56196af3aae4544d440a8596c8b36317cde",
        content: "# zhengdao-terminal rootfs overlay (Debian 13): keep image small, keep copyright.\n\
path-exclude=/usr/share/doc/*\n\
path-include=/usr/share/doc/*/copyright\n\
path-exclude=/usr/share/man/*\n\
path-exclude=/usr/share/info/*\n",
    },
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyOutcome {
    /// 当前 rootfs 是否匹配本 overlay 的 Debian 主版本。
    pub applicable: bool,
    /// 本次实际写入/修复的 guest 路径。
    pub changed: Vec<String>,
    /// 校验通过、未改动的 guest 路径。
    pub verified: Vec<String>,
    /// 不适用时的原因（可读日志）。
    pub skipped_reason: Option<String>,
}

fn read_debian_version(rootfs: &Path) -> Option<String> {
    let text = fs::read_to_string(rootfs.join("etc/debian_version")).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || trimmed.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(trimmed.to_string())
}

pub fn distro_major(rootfs: &Path) -> Option<String> {
    let v = read_debian_version(rootfs)?;
    Some(v.split('.').next().unwrap_or("").to_string())
}

fn validate_manifest() -> Result<(), String> {
    for f in OVERLAY_FILES {
        if f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("overlay 清单 sha256 非法：{}", f.guest_path));
        }
        let actual = sha256_hex(f.content.as_bytes());
        if actual != f.sha256 {
            return Err(format!(
                "overlay 清单摘要不匹配：{}（期望 {}，实际 {}）",
                f.guest_path, f.sha256, actual
            ));
        }
    }
    Ok(())
}

fn validate_relative_path(guest_path: &str) -> Result<PathBuf, String> {
    if guest_path.is_empty() || guest_path.starts_with('/') || guest_path.contains('\0') {
        return Err(format!("overlay 路径非法：{guest_path}"));
    }
    let mut clean = PathBuf::new();
    for comp in Path::new(guest_path).components() {
        match comp {
            Component::Normal(s) => clean.push(s),
            _ => return Err(format!("overlay 路径含非法组件：{guest_path}")),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("overlay 路径为空：{guest_path}"));
    }
    Ok(clean)
}

/// 逐段创建/校验父目录：遇到 symlink 或非目录组件直接失败，避免被 guest 侧软链带到宿主路径。
fn ensure_real_parent(rootfs: &Path, rel_parent: &Path) -> Result<PathBuf, String> {
    let mut cur = rootfs.to_path_buf();
    match fs::symlink_metadata(&cur) {
        Ok(md) if md.is_dir() && !md.file_type().is_symlink() => {}
        Ok(_) => return Err(format!("rootfs 不是真实目录：{}", cur.display())),
        Err(e) => return Err(format!("rootfs 不可访问：{}（{e}）", cur.display())),
    }
    for comp in rel_parent.components() {
        match comp {
            Component::CurDir => continue,
            Component::Normal(s) => cur.push(s),
            _ => return Err("overlay 父目录含非法组件".to_string()),
        }
        match fs::symlink_metadata(&cur) {
            Ok(md) if md.file_type().is_symlink() => {
                return Err(format!("overlay 父目录是软链，拒绝跟随：{}", cur.display()));
            }
            Ok(md) if md.is_dir() => {}
            Ok(_) => {
                return Err(format!(
                    "overlay 父路径不是目录：{}",
                    cur.display()
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&cur)
                    .map_err(|e2| format!("创建 overlay 目录失败：{}（{e2}）", cur.display()))?;
            }
            Err(e) => return Err(format!("检查 overlay 目录失败：{}（{e}）", cur.display())),
        }
    }
    Ok(cur)
}

#[cfg(unix)]
fn mode_matches(md: &fs::Metadata, want: u32) -> bool {
    use std::os::unix::fs::PermissionsExt;
    (md.permissions().mode() & 0o7777) == want
}

#[cfg(not(unix))]
fn mode_matches(_md: &fs::Metadata, _want: u32) -> bool {
    true
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

fn write_bytes_atomic(dest: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let parent = dest
        .parent()
        .ok_or_else(|| format!("overlay 目标没有父目录：{}", dest.display()))?;
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("overlay 目标文件名非法：{}", dest.display()))?;
    let mut last_err = String::new();
    for attempt in 0..8u32 {
        let tmp = parent.join(format!(
            ".{name}.zd-overlay-{}-{attempt}",
            std::process::id()
        ));
        match fs::symlink_metadata(&tmp) {
            Ok(_) => {
                // 只在临时文件不是目录时清理陈旧临时文件/软链；仍由 create_new 兜底。
                if let Ok(md) = fs::symlink_metadata(&tmp) {
                    if md.is_dir() {
                        last_err = format!("临时路径是目录：{}", tmp.display());
                        continue;
                    }
                }
                let _ = fs::remove_file(&tmp);
            }
            Err(_) => {}
        }
        let mut f = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                last_err = format!("临时文件已存在：{}", tmp.display());
                continue;
            }
            Err(e) => return Err(format!("创建 overlay 临时文件失败：{}（{e}）", tmp.display())),
        };
        let write_res = f
            .write_all(bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("写入 overlay 临时文件失败：{}（{e}）", tmp.display()));
        drop(f);
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = set_mode(&tmp, mode) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("设置 overlay 权限失败：{}（{e}）", tmp.display()));
        }
        if let Err(e) = fs::rename(&tmp, dest) {
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "替换 overlay 文件失败：{}（{e}）",
                dest.display()
            ));
        }
        return Ok(());
    }
    Err(format!(
        "无法创建 overlay 临时文件：{}（{last_err}）",
        dest.display()
    ))
}

fn write_overlay_file(dest: &Path, file: &OverlayFile) -> Result<(), String> {
    write_bytes_atomic(dest, file.content.as_bytes(), file.mode)
}

/// 供其它受控模块（如 Agent apt 源）使用的安全写入：路径逐段拒绝软链/穿越，
/// 已是同内容同权限的真实文件时跳过；目标若为软链则原子替换而不是跟随。
/// 返回是否发生了写入。
pub(crate) fn write_managed_bytes(
    rootfs: &Path,
    guest_path: &str,
    bytes: &[u8],
    mode: u32,
) -> Result<bool, String> {
    let rel = validate_relative_path(guest_path)?;
    let parent_rel = rel
        .parent()
        .ok_or_else(|| format!("受控文件路径没有父目录：{guest_path}"))?;
    let parent = ensure_real_parent(rootfs, parent_rel)?;
    let dest = parent.join(
        rel.file_name()
            .ok_or_else(|| format!("受控文件路径没有文件名：{guest_path}"))?,
    );
    let clean = match fs::symlink_metadata(&dest) {
        Ok(md) if md.file_type().is_symlink() => false,
        Ok(md) if md.is_dir() => {
            return Err(format!("受控文件目标路径是目录：{}", dest.display()));
        }
        Ok(md) if md.is_file() => {
            mode_matches(&md, mode)
                && fs::read(&dest).map(|cur| cur == bytes).unwrap_or(false)
        }
        Ok(_) => false,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(format!("检查受控文件目标失败：{}（{e}）", dest.display())),
    };
    if clean {
        return Ok(false);
    }
    write_bytes_atomic(&dest, bytes, mode)?;
    Ok(true)
}

/// 校验并重放 overlay。非 Debian 13 的 rootfs 返回 `applicable=false` 且不改任何文件。
pub fn apply(rootfs: &Path) -> Result<ApplyOutcome, String> {
    validate_manifest()?;
    let Some(major) = distro_major(rootfs) else {
        return Ok(ApplyOutcome {
            applicable: false,
            skipped_reason: Some("缺少或无法读取 /etc/debian_version".to_string()),
            ..ApplyOutcome::default()
        });
    };
    if major != APPLICABLE_DISTRO_MAJOR {
        return Ok(ApplyOutcome {
            applicable: false,
            skipped_reason: Some(format!(
                "Debian 主版本 {major} 不适用（仅 {APPLICABLE_DISTRO_MAJOR}）"
            )),
            ..ApplyOutcome::default()
        });
    }

    let mut out = ApplyOutcome {
        applicable: true,
        ..ApplyOutcome::default()
    };
    for file in OVERLAY_FILES {
        let rel = validate_relative_path(file.guest_path)?;
        let parent_rel = rel
            .parent()
            .ok_or_else(|| format!("overlay 路径没有父目录：{}", file.guest_path))?;
        let parent = ensure_real_parent(rootfs, parent_rel)?;
        let dest = parent.join(rel.file_name().ok_or("overlay 路径没有文件名")?);
        let clean = match fs::symlink_metadata(&dest) {
            Ok(md) if md.file_type().is_symlink() => false,
            Ok(md) if md.is_dir() => {
                return Err(format!("overlay 目标路径是目录：{}", dest.display()));
            }
            Ok(md) if md.is_file() => {
                mode_matches(&md, file.mode)
                    && fs::read(&dest)
                        .map(|bytes| bytes == file.content.as_bytes())
                        .unwrap_or(false)
            }
            Ok(_) => false,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(format!("检查 overlay 目标失败：{}（{e}）", dest.display())),
        };
        if clean {
            out.verified.push(file.guest_path.to_string());
            continue;
        }
        write_overlay_file(&dest, file)?;
        out.changed.push(file.guest_path.to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_root(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "zd_rootfs_overlay_{tag}_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn manifest_hashes_match_content_and_paths_are_safe() {
        validate_manifest().unwrap();
        let mut paths = std::collections::BTreeSet::new();
        for f in OVERLAY_FILES {
            assert!(paths.insert(f.guest_path), "重复路径：{}", f.guest_path);
            let rel = validate_relative_path(f.guest_path).unwrap();
            assert!(rel.starts_with("etc") || rel.starts_with("usr"));
            assert_eq!(f.sha256, sha256_hex(f.content.as_bytes()));
        }
    }

    #[test]
    fn skips_missing_or_non_debian13_rootfs() {
        let root = tmp_root("skip");
        let out = apply(&root).unwrap();
        assert!(!out.applicable);
        assert!(out.changed.is_empty());
        assert!(!root.join("usr/sbin/policy-rc.d").exists());

        fs::create_dir_all(root.join("etc")).unwrap();
        fs::write(root.join("etc/debian_version"), "12.11\n").unwrap();
        let out = apply(&root).unwrap();
        assert!(!out.applicable);
        assert!(out.skipped_reason.unwrap().contains("12"));
        assert!(!root.join("etc/apt/apt.conf.d/99zhengdao").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn build_script_conflict_gate_lists_every_overlay_path() {
        // T30 构建门禁路径清单须与 Rust 单一真源一致，防止两处漂移后冲突漏检。
        let script = include_str!("../../../rootfs/build-rootfs.sh");
        for f in OVERLAY_FILES {
            let abs = format!("/{}", f.guest_path);
            assert!(script.contains(&abs), "build-rootfs.sh 缺少 T30 冲突门禁路径 {abs}");
        }
    }

    #[test]
    fn marker_write_replays_overlay_for_debian13_rootfs() {
        let root = tmp_root("marker");
        fs::create_dir_all(root.join("etc")).unwrap();
        fs::write(root.join("etc/debian_version"), "13.8\n").unwrap();
        let sha = crate::install::write_marker_file(&root, Some("debian-13.8"), Some("env"), None, None)
            .unwrap();
        assert!(sha.is_none());
        assert!(root.join(crate::install::MARKER_NAME).is_file());
        for f in OVERLAY_FILES {
            assert_eq!(fs::read_to_string(root.join(f.guest_path)).unwrap(), f.content);
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn applies_verifies_and_self_heals_debian13_files() {
        let root = tmp_root("apply");
        fs::create_dir_all(root.join("etc")).unwrap();
        fs::write(root.join("etc/debian_version"), "13.8\n").unwrap();

        let out = apply(&root).unwrap();
        assert!(out.applicable);
        assert_eq!(out.changed.len(), OVERLAY_FILES.len());
        assert!(out.verified.is_empty());
        for f in OVERLAY_FILES {
            let p = root.join(f.guest_path);
            assert_eq!(fs::read_to_string(&p).unwrap(), f.content);
            #[cfg(unix)]
            assert!(mode_matches(&fs::symlink_metadata(&p).unwrap(), f.mode));
        }

        let again = apply(&root).unwrap();
        assert!(again.applicable);
        assert!(again.changed.is_empty());
        assert_eq!(again.verified.len(), OVERLAY_FILES.len());

        // 篡改正文与权限后应重放修复
        let apt = root.join("etc/apt/apt.conf.d/99zhengdao");
        fs::write(&apt, "tampered\n").unwrap();
        set_mode(&apt, 0o600).unwrap();
        let repaired = apply(&root).unwrap();
        assert_eq!(repaired.changed, vec!["etc/apt/apt.conf.d/99zhengdao"]);
        assert_eq!(fs::read_to_string(&apt).unwrap(), OVERLAY_FILES[0].content);
        #[cfg(unix)]
        assert!(mode_matches(&fs::symlink_metadata(&apt).unwrap(), 0o644));

        // 目标被换成软链时不得跟随，应替换为真实文件且不动外部目标
        let outside = tmp_root("outside");
        let victim = outside.join("victim");
        fs::write(&victim, "sentinel\n").unwrap();
        fs::remove_file(&apt).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&victim, &apt).unwrap();
        let fixed = apply(&root).unwrap();
        assert!(fixed.changed.contains(&"etc/apt/apt.conf.d/99zhengdao".to_string()));
        assert!(!fs::symlink_metadata(&apt).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&victim).unwrap(), "sentinel\n");
        assert_eq!(fs::read_to_string(&apt).unwrap(), OVERLAY_FILES[0].content);

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn refuses_symlinked_parent_directory() {
        let root = tmp_root("symlink-parent");
        fs::create_dir_all(root.join("etc")).unwrap();
        fs::write(root.join("etc/debian_version"), "13.8\n").unwrap();
        let outside = tmp_root("symlink-outside");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("etc/apt")).unwrap();
        let err = apply(&root).unwrap_err();
        assert!(err.contains("软链"), "{err}");
        assert!(!outside.join("apt.conf.d").exists());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }
}
