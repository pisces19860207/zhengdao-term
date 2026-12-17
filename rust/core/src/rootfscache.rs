// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! `RootfsCache` 纯规则（2026-12 第四轮 Rust 化）：版本号提取、补丁命名、
//! 本地候选选择、sha256 期望值候选链。目录定位/文件枚举/删除仍由 Kotlin 编排。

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