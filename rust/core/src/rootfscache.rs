// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! `RootfsCache` 纯规则（2026-12 第四轮 Rust 化）：版本号提取、补丁命名、
//! 本地候选选择、sha256 期望值候选链。目录定位/文件枚举/删除仍由 Kotlin 编排。

use std::path::{Path, PathBuf};

pub const ARCHIVE_PREFIX: &str = "debian-";
pub const DELTA_PREFIX: &str = "rootfs-patch-";

fn is_delta_name(name: &str) -> bool {
    name.starts_with(DELTA_PREFIX)
}

pub fn is_ours(name: &str) -> bool {
    name.starts_with(ARCHIVE_PREFIX) && !is_delta_name(name)
}

pub fn is_archive_name(name: &str) -> bool {
    is_ours(name) && (name.ends_with(".tar.zst") || name.ends_with(".tar.gz"))
}

/// `debian-13.7-base-arm64.tar.zst` → `13.7`；找不到返回 None。
pub fn version_of(name: &str) -> Option<String> {
    let bytes = name.as_bytes();
    let needle = ARCHIVE_PREFIX.as_bytes();
    if needle.len() > bytes.len() {
        return None;
    }
    for i in 0..=(bytes.len() - needle.len()) {
        if &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
                j += 1;
            }
            if j > i + needle.len() && j < bytes.len() && bytes[j] == b'-' {
                return Some(name[i + needle.len()..j].to_string());
            }
        }
    }
    None
}

/// URL 末段 → 增量补丁缓存文件名；不合法时退回 `rootfs-patch-unknown.tar.zst`。
pub fn delta_name(url: &str) -> String {
    let last = url.rsplit('/').next().unwrap_or("");
    let name = last.split('?').next().unwrap_or("");
    if name.starts_with(DELTA_PREFIX) && name.len() > DELTA_PREFIX.len() {
        name.to_string()
    } else {
        "rootfs-patch-unknown.tar.zst".to_string()
    }
}

fn file_size(path: &str) -> Option<u64> {
    std::fs::metadata(path).ok().and_then(|m| {
        if m.is_file() {
            Some(m.len())
        } else {
            None
        }
    })
}

/// 先看按 URL 猜到的那个文件，再按字节数在缓存列表里找。返回选中的路径。
pub fn pick_local_candidate(preferred: &str, cached: &[String], size: i64) -> Option<String> {
    if size <= 0 {
        return None;
    }
    let want = size as u64;
    if file_size(preferred) == Some(want) {
        return Some(preferred.to_string());
    }
    cached
        .iter()
        .find(|p| file_size(p) == Some(want))
        .cloned()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaChoice {
    pub sha: Option<String>,
    pub source: String,
    pub stale_sidecar: bool,
    pub alternates: Vec<(String, String)>,
}

fn trim_nonempty(v: Option<&str>) -> Option<String> {
    v.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_string())
}

fn nonempty(s: &str) -> Option<&str> {
    if s.is_empty() { None } else { Some(s) }
}

pub fn pick_expected_sha(
    local_name: &str,
    local_size: i64,
    index_url: Option<&str>,
    index_size: i64,
    index_sha: Option<&str>,
    sidecar: Option<&str>,
    online_sha: Option<&str>,
    remembered_sha: Option<&str>,
) -> ShaChoice {
    let idx_sha = trim_nonempty(index_sha);
    let side = trim_nonempty(sidecar);
    let online = trim_nonempty(online_sha);
    let remembered = trim_nonempty(remembered_sha);
    let index_name = index_url.map(|u| {
        let after = u.rsplit('/').next().unwrap_or("");
        after.split('?').next().unwrap_or("").to_string()
    });
    let same_as_index = idx_sha.is_some()
        && index_name.as_deref() == Some(local_name)
        && (local_size <= 0 || index_size <= 0 || local_size == index_size);

    let mut ordered: Vec<(String, String)> = Vec::new();
    if same_as_index {
        ordered.push((idx_sha.clone().unwrap(), "索引".to_string()));
    }
    if let Some(s) = side.clone() {
        ordered.push((s, "本地 .sha256".to_string()));
    }
    if let Some(s) = online.clone() {
        ordered.push((s, "线上 .sha256".to_string()));
    }
    if let Some(s) = remembered.clone() {
        ordered.push((s, "上次装过的包".to_string()));
    }
    let mut seen: Vec<String> = Vec::new();
    ordered.retain(|(sha, _)| {
        let key = sha.to_ascii_lowercase();
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });

    let Some(primary) = ordered.first().cloned() else {
        return ShaChoice {
            sha: None,
            source: "无".to_string(),
            stale_sidecar: false,
            alternates: Vec::new(),
        };
    };
    let stale = same_as_index
        && side.is_some()
        && !side
            .as_deref()
            .zip(idx_sha.as_deref())
            .map(|(a, b)| a.eq_ignore_ascii_case(b))
            .unwrap_or(false);
    ShaChoice {
        sha: Some(primary.0),
        source: primary.1,
        stale_sidecar: stale,
        alternates: ordered.into_iter().skip(1).collect(),
    }
}

/// 目录中的可安装归档（`debian-*.tar.zst` / `.tar.gz`），按修改时间新→旧。
pub fn list_archives(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .map(is_archive_name)
                .unwrap_or(false)
        })
        .collect();
    out.sort_by(|a, b| {
        let ma = std::fs::metadata(a).and_then(|m| m.modified()).ok();
        let mb = std::fs::metadata(b).and_then(|m| m.modified()).ok();
        mb.cmp(&ma).then_with(|| {
            let na = a.file_name().and_then(|s| s.to_str());
            let nb = b.file_name().and_then(|s| s.to_str());
            nb.cmp(&na)
        })
    });
    out
}

fn paths_nl(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn find_local_archive(
    shared_dir: &str,
    cache_dir: &str,
    preferred_name: Option<&str>,
    min_bytes: i64,
) -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(name) = preferred_name.filter(|n| !n.is_empty() && !is_delta_name(n)) {
        cands.push(Path::new(shared_dir).join(name));
        if !cache_dir.is_empty() {
            cands.push(Path::new(cache_dir).join(name));
        }
    }
    cands.extend(list_archives(Path::new(cache_dir)));
    cands.into_iter().find(|p| {
        let ok_name = p
            .file_name()
            .and_then(|s| s.to_str())
            .map(is_archive_name)
            .unwrap_or(false);
        if !ok_name {
            return false;
        }
        let Ok(md) = std::fs::metadata(p) else { return false };
        md.is_file() && md.len() as i64 >= min_bytes
    })
}

pub fn cleanup_non_current(dir: &Path, current: Option<&str>) -> i32 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut deleted = 0;
    for e in rd.flatten() {
        let path = e.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
        let remove = if is_ours(name) && name.ends_with(".part") {
            true
        } else if is_archive_name(name) {
            match (current, version_of(name)) {
                (Some(cur), Some(ver)) => ver != cur,
                _ => false,
            }
        } else {
            false
        };
        if remove && std::fs::remove_file(&path).is_ok() {
            deleted += 1;
        }
    }
    deleted
}

pub fn rollback_candidates(dir: &Path, current: Option<&str>) -> Vec<PathBuf> {
    let Some(cur) = current.filter(|c| !c.is_empty()) else { return Vec::new() };
    list_archives(dir)
        .into_iter()
        .filter(|p| {
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else { return false };
            !is_delta_name(name) && version_of(name).as_deref() != Some(cur)
        })
        .collect()
}

pub fn prune_keep(dir: &Path, keep: i64) -> i32 {
    let keep = keep.max(0) as usize;
    let mut deleted = 0;
    for p in list_archives(dir).into_iter().skip(keep) {
        if std::fs::remove_file(&p).is_ok() {
            deleted += 1;
        }
    }
    deleted
}

pub fn cleanup_delta(cache_dir: &str, target: &str) -> Result<bool, String> {
    let target_path = Path::new(target);
    let name = target_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "目标文件名为空".to_string())?;
    if !name.starts_with(DELTA_PREFIX) {
        return Ok(false);
    }
    let cache_c = std::fs::canonicalize(cache_dir).unwrap_or_else(|_| PathBuf::from(cache_dir));
    let target_c = std::fs::canonicalize(target_path).unwrap_or_else(|_| {
        let parent = target_path.parent().unwrap_or_else(|| Path::new(""));
        let parent_c = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        parent_c.join(name)
    });
    if target_c == cache_c || !target_c.starts_with(&cache_c) {
        return Ok(false);
    }
    if let Err(e) = std::fs::remove_file(&target_c) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(format!("删除补丁失败: {e}"));
        }
    }
    let part = PathBuf::from(format!("{}.part", target_c.to_string_lossy()));
    let _ = std::fs::remove_file(part);
    Ok(true)
}

pub fn migrate_legacy(legacy_dir: &str, dst_dir: &str) -> Result<i32, String> {
    let legacy = Path::new(legacy_dir);
    if !legacy.is_dir() {
        return Ok(0);
    }
    let dst = Path::new(dst_dir);
    let mut moved = 0;
    let rd = std::fs::read_dir(legacy).map_err(|e| format!("读旧缓存目录失败: {e}"))?;
    for e in rd.flatten() {
        let path = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if !ft.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
        if !is_ours(name) {
            continue;
        }
        let target = dst.join(name);
        if target.exists() {
            continue;
        }
        if std::fs::rename(&path, &target).is_ok() {
            moved += 1;
            continue;
        }
        let copied = std::fs::copy(&path, &target).is_ok()
            && std::fs::remove_file(&path).is_ok();
        if copied {
            moved += 1;
        } else {
            // 中途失败留下半截目标时删掉，下一轮自愈（源仍在）。
            let _ = std::fs::remove_file(&target);
        }
    }
    if let Ok(mut it) = std::fs::read_dir(legacy) {
        if it.next().is_none() {
            let _ = std::fs::remove_dir(legacy);
        }
    }
    Ok(moved)
}

/// 从 `<rootfs>/etc/zhengdao-rootfs.info` 提取 `distro=debian-X.Y` 的 X.Y。
pub fn current_version(info_text: &str) -> Option<String> {
    let needle = "distro=debian-";
    let mut offset = 0usize;
    while let Some(idx) = info_text[offset..].find(needle) {
        let start = offset + idx + needle.len();
        let bytes = info_text.as_bytes();
        let mut end = start;
        while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
            end += 1;
        }
        if end > start {
            return Some(info_text[start..end].to_string());
        }
        offset = start;
    }
    None
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "rootfscache.version_of" => Ok(version_of(a.unwrap_or("")).unwrap_or_default()),
        "rootfscache.is_archive_name" => Ok(if is_archive_name(a.unwrap_or("")) { "1" } else { "0" }.to_string()),
        "rootfscache.delta_name" => Ok(delta_name(a.unwrap_or(""))),
        "rootfscache.pick_candidate" => (|| {
            let preferred = a.ok_or("preferred 为空")?;
            let cached: Vec<String> = b
                .unwrap_or("")
                .split('\n')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            let size: i64 = c.ok_or("size 为空")?.parse().map_err(|_| "size 非整数".to_string())?;
            Ok(pick_local_candidate(preferred, &cached, size).unwrap_or_default())
        })(),
        "rootfscache.pick_expected_sha" => (|| {
            let packed = a.ok_or("参数为空")?;
            let f: Vec<&str> = packed.split('\n').collect();
            if f.len() < 8 {
                return Err("字段数不足".to_string());
            }
            let local_size: i64 = f[1].parse().map_err(|_| "localSize 非整数".to_string())?;
            let index_size: i64 = f[3].parse().map_err(|_| "indexSize 非整数".to_string())?;
            let ch = pick_expected_sha(
                f[0],
                local_size,
                nonempty(f[2]),
                index_size,
                nonempty(f[4]),
                nonempty(f[5]),
                nonempty(f[6]),
                nonempty(f[7]),
            );
            let mut out = String::new();
            match &ch.sha {
                Some(sha) => {
                    out.push_str(sha);
                    out.push('\n');
                    out.push_str(&ch.source);
                    out.push('\n');
                    out.push_str(if ch.stale_sidecar { "1" } else { "0" });
                    out.push('\n');
                    out.push_str(&ch.alternates.len().to_string());
                    for (s, src) in &ch.alternates {
                        out.push('\n');
                        out.push_str(s);
                        out.push('\t');
                        out.push_str(src);
                    }
                }
                None => out.push_str("NONE\n无"),
            }
            // `d` unused: keep signature symmetry
            let _ = (c, d);
            Ok(out)
        })(),
        "rootfscache.current_version" => (|| {
            let path = a.ok_or("info 路径为空")?;
            let text = std::fs::read_to_string(path).unwrap_or_default();
            Ok(current_version(&text).unwrap_or_default())
        })(),
        "rootfscache.list_archives" => {
            let dir = a.unwrap_or("");
            Ok(paths_nl(&list_archives(Path::new(dir))))
        }
        "rootfscache.find_local_archive" => (|| {
            let shared = a.ok_or("sharedDir 为空")?;
            let cache = b.unwrap_or("");
            let preferred = c.filter(|s| !s.is_empty());
            let min_bytes: i64 = d
                .unwrap_or("0")
                .parse()
                .map_err(|_| "minBytes 非整数".to_string())?;
            Ok(find_local_archive(shared, cache, preferred, min_bytes)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default())
        })(),
        "rootfscache.cleanup_non_current" => {
            let dir = a.unwrap_or("");
            let cur = b.filter(|s| !s.is_empty());
            Ok(cleanup_non_current(Path::new(dir), cur).to_string())
        }
        "rootfscache.rollback_candidates" => {
            let dir = a.unwrap_or("");
            let cur = b.filter(|s| !s.is_empty());
            Ok(paths_nl(&rollback_candidates(Path::new(dir), cur)))
        }
        "rootfscache.prune_keep" => (|| {
            let dir = a.unwrap_or("");
            let keep: i64 = b
                .unwrap_or("2")
                .parse()
                .map_err(|_| "keep 非整数".to_string())?;
            Ok(prune_keep(Path::new(dir), keep).to_string())
        })(),
        "rootfscache.cleanup_delta" => (|| {
            let cache = a.ok_or("cacheDir 为空")?;
            let target = b.ok_or("target 为空")?;
            cleanup_delta(cache, target).map(|deleted| if deleted { "1" } else { "0" }.to_string())
        })(),
        "rootfscache.migrate_legacy" => (|| {
            let legacy = a.ok_or("legacyDir 为空")?;
            let dst = b.ok_or("dstDir 为空")?;
            migrate_legacy(legacy, dst).map(|n| n.to_string())
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_names() {
        assert_eq!(version_of("debian-13.7-base-arm64.tar.zst").as_deref(), Some("13.7"));
        assert_eq!(version_of("rootfs-patch-13.7-to-13.8.tar.zst"), None);
        assert!(is_archive_name("debian-13.7-base-arm64.tar.zst"));
        assert!(is_archive_name("debian-13.7-base-arm64.tar.gz"));
        assert!(!is_archive_name("debian-13.7-base-arm64.tar.zst.part"));
        assert!(!is_archive_name("rootfs-patch-13.7-to-13.8.tar.zst"));
        assert_eq!(delta_name("https://x/rootfs-patch-13.7-to-13.8.tar.zst?token=1"), "rootfs-patch-13.7-to-13.8.tar.zst");
        assert_eq!(delta_name("https://x/weird"), "rootfs-patch-unknown.tar.zst");
    }

    #[test]
    fn sha_chain_priorities_and_alternates() {
        let c = pick_expected_sha(
            "debian-13.8.tar.zst",
            100,
            Some("https://x/debian-13.8.tar.zst?x=1"),
            100,
            Some(" AA "),
            Some("bb"),
            Some("cc"),
            Some("BB"),
        );
        assert_eq!(c.sha.as_deref(), Some("AA"));
        assert_eq!(c.source, "索引");
        assert!(c.stale_sidecar);
        assert_eq!(c.alternates, vec![("bb".to_string(), "本地 .sha256".to_string()), ("cc".to_string(), "线上 .sha256".to_string())]);
    }

    #[test]
    fn sha_chain_stale_sidecar_and_name_mismatch() {
        let c = pick_expected_sha("debian-13.8.tar.zst", 100, Some("https://x/debian-13.8.tar.zst"), 100, Some("aa"), Some("bb"), None, None);
        assert_eq!(c.sha.as_deref(), Some("aa"));
        assert!(c.stale_sidecar);
        assert_eq!(c.alternates[0].0, "bb");

        let old = pick_expected_sha("debian-13.7.tar.zst", 100, Some("https://x/debian-13.8.tar.zst"), 100, Some("aa"), Some("bb"), None, None);
        assert_eq!(old.sha.as_deref(), Some("bb"));
        assert_eq!(old.source, "本地 .sha256");
        assert!(!old.stale_sidecar);
        let none = pick_expected_sha("x", 100, None, 0, None, None, None, Some("  "));
        assert_eq!(none.sha, None);
        assert_eq!(none.source, "无");
    }
}