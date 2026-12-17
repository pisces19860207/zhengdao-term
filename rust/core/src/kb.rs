// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! 资料库 / 知识库（KnowledgeBase）机械层 Rust 实现（2026-12 第三轮 Rust 化）。
//!
//! 覆盖：原始文件扫描与清单生成（原子写 + 旧摘要搬迁）、另一份资料库复制、
//! “提问时资料库线索”本地检索与格式化、摘要解析/合并纯函数。
//! Android Context / SharedPreferences / 线程调度仍由 Kotlin 负责。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_SCAN: usize = 2000;
const MAX_FILES: usize = 800;
const MAX_FILE_CHARS: usize = 2 * 1024 * 1024;
const MAX_TOTAL_CHARS: usize = 16 * 1024 * 1024;
const MAX_TOTAL_MS: u64 = 1500;
const MAX_HITS: usize = 6;
const MAX_KEYWORDS: usize = 2;
const MAX_HITS_PER_FILE: usize = 3;
const MAX_HIT_LINE_CHARS: usize = 60;
const MAX_REL_CHARS: usize = 40;
const MAX_BLOCK_CHARS: usize = 400;
const MAX_SUMMARY_CHARS: usize = 200;

const MARK: &str = "【证道自动附上·资料库线索（非本人输入，可在设置里关）】";
const SUMMARY_HEADING: &str = "## 文件摘要";
const HINT_HEADING: &str = "## 给 AI 的提示（重要）";
const SUMMARY_NOTE: &str = "> 由证道自动生成 · 仅供快速定位，**细节请读原文件**。";

const SKIP_EXT: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "zip", "rar", "7z", "gz", "tar", "apk",
    "jar", "jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "ico", "mp3", "mp4", "mov", "avi",
    "mkv", "wav", "flac", "db", "sqlite", "so", "bin", "ttf", "otf", "woff", "woff2",
];

/// `ops.rs` 入口：命中 kb.* 返回 Some，否则 None 交回通用分发。
pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "kb.count_raw" => (|| {
            let dir = a.ok_or("dir 为空")?;
            Ok(count_raw(Path::new(dir)).to_string())
        })(),
        "kb.list_raw" => (|| {
            let dir = a.ok_or("dir 为空")?;
            let (items, _) = scan_raw(Path::new(dir));
            Ok(items
                .iter()
                .map(|i| format!("{}\t{}", i.rel, i.size))
                .collect::<Vec<_>>()
                .join("\n"))
        })(),
        "kb.rebuild_index" => (|| {
            let raw = a.ok_or("rawDir 为空")?;
            let idx = b.ok_or("indexPath 为空")?;
            let workspace = c.ok_or("workspace 为空")?;
            let meta = d.ok_or("meta 为空")?;
            let mut it = meta.split('\n');
            let ts = it.next().ok_or("timestamp 为空")?;
            let prev_sig = it.next().unwrap_or("");
            let idx_exists = it.next().unwrap_or("0") == "1";
            rebuild_index(Path::new(raw), Path::new(idx), workspace, ts, prev_sig, idx_exists)
        })(),
        "kb.copy_raw_into" => (|| {
            let src = a.ok_or("srcRaw 为空")?;
            let dst = b.ok_or("dstRaw 为空")?;
            let (copied, failed, first) = copy_raw_into(Path::new(src), Path::new(dst));
            Ok(format!("{copied}\t{failed}\t{}", first.unwrap_or_default()))
        })(),
        "kb.hints_search" => (|| {
            let raw = a.ok_or("rawDir 为空")?;
            let cands = b.unwrap_or("");
            let max_ms: u64 = c.unwrap_or("1500").parse().unwrap_or(MAX_TOTAL_MS);
            Ok(hints_search(Path::new(raw), cands, max_ms).unwrap_or_default())
        })(),
        "kb.summary_parse" => (|| {
            let text = a.unwrap_or("");
            let known: HashSet<String> = b
                .unwrap_or("")
                .split('\n')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            let out = parse_summaries(text, &known);
            Ok(out
                .into_iter()
                .map(|(k, v)| format!("{}\t{}", hex_encode(&k), hex_encode(&v)))
                .collect::<Vec<_>>()
                .join("\n"))
        })(),
        "kb.summary_render" => (|| {
            let body = a.unwrap_or("");
            let encoded = b.unwrap_or("");
            let mut pairs = Vec::new();
            for line in encoded.split('\n') {
                if line.is_empty() {
                    continue;
                }
                let Some((kn, sv)) = line.split_once('\t') else { continue };
                let (Some(k), Some(v)) = (hex_decode(kn), hex_decode(sv)) else { continue };
                if !v.trim().is_empty() {
                    pairs.push((k, v));
                }
            }
            Ok(render_into(body, &pairs).unwrap_or_default())
        })(),
        "kb.summary_carry_over" => (|| {
            let old = a.unwrap_or("");
            let fresh = b.unwrap_or("");
            Ok(carry_over_summary(old, fresh))
        })(),
        _ => return None,
    })
}

// ═══════════════════════════ 扫描 / 计数 ═══════════════════════════

struct Item {
    rel: String,
    size: u64,
    mtime: i64,
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn mtime_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn count_raw(base: &Path) -> usize {
    if !base.is_dir() {
        return 0;
    }
    let mut n = 0usize;
    let mut stack = vec![base.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if n >= MAX_SCAN {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            if n >= MAX_SCAN {
                break;
            }
            let p = entry.path();
            if is_symlink(&p) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&p) else { continue };
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() {
                n += 1;
            }
        }
    }
    n
}

fn scan_raw(base: &Path) -> (Vec<Item>, bool) {
    let mut out = Vec::new();
    if !base.is_dir() {
        return (out, false);
    }
    let mut stack = vec![base.to_path_buf()];
    let mut truncated = false;
    while let Some(dir) = stack.pop() {
        if out.len() >= MAX_SCAN {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            if out.len() >= MAX_SCAN {
                break;
            }
            let p = entry.path();
            if is_symlink(&p) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&p) else { continue };
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() {
                let rel = p
                    .strip_prefix(base)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| {
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    });
                out.push(Item {
                    rel,
                    size: meta.len(),
                    mtime: mtime_ms(&meta),
                });
                if out.len() >= MAX_SCAN {
                    truncated = true;
                    break;
                }
            }
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    (out, truncated)
}

// ═══════════════════════════ 清单生成 / 原子写 ═══════════════════════════

fn human_size(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / 1024.0 / 1024.0)
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

fn index_text(items: &[Item], truncated: bool, ts: &str) -> String {
    let mut sb = String::new();
    sb.push_str("# 资料库目录\n\n");
    sb.push_str("> 由证道自动生成 · 更新于 ");
    sb.push_str(ts);
    sb.push_str("  \n");
    sb.push_str("> 原始文件在 `原始/` 里（**只读**）。本文件只是索引。\n\n");
    if items.is_empty() {
        sb.push_str("_（还没有文件。把资料放进 `原始/`，就会出现在这里。）_\n");
    } else {
        sb.push_str(&format!("共 **{}** 个文件：\n\n", items.len()));
        if truncated {
            sb.push_str("> ⚠️ **已达单次扫描上限 ");
            sb.push_str(&MAX_SCAN.to_string());
            sb.push_str(" 个 —— 这里只列出了前 ");
            sb.push_str(&MAX_SCAN.to_string());
            sb.push_str(" 个；`原始/` 里可能还有文件**未**列出来。**\n\n");
        }
        for it in items {
            sb.push_str(&format!("- `{}` — {}\n", it.rel, human_size(it.size)));
        }
    }
    sb.push_str("\n---\n\n");
    sb.push_str("## 给 AI 的提示（重要）\n\n");
    sb.push_str("- 上面这些文件在 `原始/` 里，**只读** —— 不要修改、改名或删除它们\n");
    sb.push_str("- 用户要求「帮我改这个文件」时：读原件，把**完整改版**写进 `改版/`，并在回复里说明「原件没动」\n");
    sb.push_str("- 本文件（`00-目录.md`）由证道维护 —— **不要往里写东西**，否则会和 App 的写入互相覆盖\n");
    sb.push_str("- 需要细节时直接读 `原始/` 里的原文件\n");
    sb
}

fn java_string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for u in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(u as i32);
    }
    h
}

fn atomic_write(target: &Path, text: &str) {
    if let Some(parent) = target.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = target.with_file_name(format!(
        "{}.tmp",
        target.file_name().map(|s| s.to_string_lossy()).unwrap_or_default()
    ));
    if fs::write(&tmp, text).is_ok() && fs::rename(&tmp, target).is_ok() {
        return;
    }
    let _ = fs::write(target, text);
    let _ = fs::remove_file(&tmp);
}

fn atomic_write_checked(target: &Path, text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let old = if target.is_file() {
        fs::read_to_string(target).ok()
    } else {
        None
    };
    if old.as_deref() == Some(text) {
        return true;
    }
    if let Some(ref o) = old {
        let bak = target.with_file_name(format!(
            "{}.bak",
            target.file_name().map(|s| s.to_string_lossy()).unwrap_or_default()
        ));
        let _ = fs::write(bak, o);
    }
    atomic_write(target, text);
    true
}

fn rebuild_index(
    raw: &Path,
    idx: &Path,
    workspace: &str,
    timestamp: &str,
    prev_sig: &str,
    idx_exists: bool,
) -> Result<String, String> {
    if !raw.is_dir() {
        return Ok("SKIP\n".to_string());
    }
    let (items, truncated) = scan_raw(raw);
    let mut sb = String::from(workspace);
    for it in &items {
        sb.push('|');
        sb.push_str(&it.rel);
        sb.push(':');
        sb.push_str(&it.size.to_string());
        sb.push(':');
        sb.push_str(&it.mtime.to_string());
    }
    let sig = java_string_hash(&sb).to_string();
    if prev_sig == sig && idx_exists {
        return Ok(format!("SKIP\n{sig}"));
    }
    let text = index_text(&items, truncated, timestamp);
    let old = fs::read_to_string(idx).ok();
    let carried = carry_over_summary(old.as_deref().unwrap_or(""), &text);
    if !atomic_write_checked(idx, &carried) {
        return Err("清单写入失败".to_string());
    }
    Ok(format!("WRITE\n{sig}"))
}

// ═══════════════════════════ 复制另一份资料库 ═══════════════════════════

fn copy_raw_into(src: &Path, dst: &Path) -> (usize, usize, Option<String>) {
    let src_abs = src.to_string_lossy().replace('\\', "/");
    let src_abs = src_abs.trim_end_matches('/').to_string();
    let dst_abs = dst.to_string_lossy().replace('\\', "/");
    let dst_abs = dst_abs.trim_end_matches('/').to_string();
    if src_abs == dst_abs || dst_abs.starts_with(&format!("{src_abs}/")) {
        return (0, 0, None);
    }
    let mut files = Vec::new();
    let mut stack = vec![src.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if files.len() >= MAX_SCAN {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            if files.len() >= MAX_SCAN {
                break;
            }
            let p = entry.path();
            if is_symlink(&p) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&p) else { continue };
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() {
                files.push(p);
            }
        }
    }
    files.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    let mut copied = 0usize;
    let mut failed = 0usize;
    let mut first_fail: Option<String> = None;
    for src_file in files {
        let rel = src_file
            .strip_prefix(src)
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|_| PathBuf::from(src_file.file_name().unwrap_or_default()));
        let dst_file = dst.join(&rel);
        if dst_file.exists() {
            continue;
        }
        let ok = (|| -> std::io::Result<()> {
            if let Some(p) = dst_file.parent() {
                fs::create_dir_all(p)?;
            }
            let mut src_f = fs::File::open(&src_file)?;
            let mut dst_f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dst_file)?;
            std::io::copy(&mut src_f, &mut dst_f)?;
            Ok(())
        })()
        .is_ok();
        if ok {
            copied += 1;
        } else {
            failed += 1;
            if first_fail.is_none() {
                first_fail = Some(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    (copied, failed, first_fail)
}

// ═══════════════════════════ 摘要纯函数 ═══════════════════════════

fn hex_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn hex_decode(s: &str) -> Option<String> {
    if s.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(s.len() / 2);
    let b = s.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        let hi = (b[i] as char).to_digit(16)?;
        let lo = (b[i + 1] as char).to_digit(16)?;
        bytes.push((hi * 16 + lo) as u8);
        i += 2;
    }
    String::from_utf8(bytes).ok()
}

fn strip_list_marker(line: &str) -> String {
    let s = line;
    for m in ["- ", "* ", "• "] {
        if let Some(rest) = s.strip_prefix(m) {
            return rest.trim_start().to_string();
        }
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && i < 3 && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 {
        let mut j = i;
        while j < bytes.len() && (bytes[j] as char).is_whitespace() {
            j += 1;
        }
        if j < bytes.len() && matches!(bytes[j], b'.' | b')') {
            return s[j + 1..].trim_start().to_string();
        }
        // 全角 、 ．（UTF-8 多字节）
        let rest = &s[i..];
        let trimmed = rest.trim_start();
        for sep in ["、", "．"] {
            if let Some(after) = trimmed.strip_prefix(sep) {
                return after.trim_start().to_string();
            }
        }
    }
    s.trim_start().to_string()
}

fn split_line(line: &str) -> Option<(String, String)> {
    if let Some(tab) = line.find('\t') {
        if tab > 0 {
            let a = &line[..tab];
            let b = &line[tab + 1..];
            if !b.trim().is_empty() {
                return Some((a.to_string(), b.to_string()));
            }
        }
    }
    for sep in ['：', ':', '|'] {
        if let Some(i) = line.find(sep) {
            if i >= 2 {
                let a = &line[..i];
                let b = &line[i + sep.len_utf8()..];
                if !b.trim().is_empty() {
                    return Some((a.to_string(), b.to_string()));
                }
            }
        }
    }
    None
}

fn parse_summaries(text: &str, known: &HashSet<String>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut idx: HashMap<String, usize> = HashMap::new();
    for raw in text.split('\n') {
        let line = strip_list_marker(raw.trim());
        if line.is_empty() {
            continue;
        }
        let Some((name, summary)) = split_line(&line) else { continue };
        let clean_name = name
            .trim()
            .trim_matches(&['`', '"', '\'', '「', '」', '“', '”'][..])
            .to_string();
        if !known.contains(&clean_name) {
            continue;
        }
        let clean_summary = summary
            .trim()
            .trim_matches(&['"', '”', '“'][..])
            .to_string();
        if clean_summary.is_empty() {
            continue;
        }
        let taken: String = clean_summary.chars().take(MAX_SUMMARY_CHARS).collect();
        if let Some(&at) = idx.get(&clean_name) {
            out[at].1 = taken;
        } else {
            idx.insert(clean_name.clone(), out.len());
            out.push((clean_name, taken));
        }
    }
    out
}

fn render_into(index_body: &str, summaries: &[(String, String)]) -> Option<String> {
    let effective: Vec<&(String, String)> = summaries
        .iter()
        .filter(|(_, s)| !s.trim().is_empty())
        .collect();
    if effective.is_empty() {
        return None;
    }
    let mut sb = String::new();
    sb.push_str(SUMMARY_HEADING);
    sb.push_str("\n\n");
    sb.push_str(SUMMARY_NOTE);
    sb.push_str("\n\n");
    for (name, summary) in &effective {
        sb.push_str(&format!("- **{name}** — {summary}\n"));
    }
    let block = sb.trim_end().to_string();

    if let Some(existing) = index_body.find(SUMMARY_HEADING) {
        let head = &index_body[..existing];
        let after_marker = index_body[existing + SUMMARY_HEADING.len()..]
            .find("\n## ")
            .map(|off| existing + SUMMARY_HEADING.len() + off);
        let tail = match after_marker {
            Some(i) => &index_body[i + 1..],
            None => "",
        };
        return Some(format!("{head}{block}\n\n{tail}"));
    }
    if let Some(hint_at) = index_body.find(HINT_HEADING) {
        let head = index_body[..hint_at].trim_end();
        let tail = &index_body[hint_at..];
        return Some(format!("{head}\n\n{block}\n\n{tail}"));
    }
    Some(format!("{}\n\n{block}\n", index_body.trim_end()))
}

fn summary_line_name(line: &str) -> Option<String> {
    let t = line.trim();
    let rest = t.strip_prefix("- **")?;
    let end = rest.find("** — ")?;
    if end == 0 {
        return None;
    }
    Some(rest[..end].to_string())
}

fn carry_over_summary(old: &str, fresh: &str) -> String {
    if old.trim().is_empty() {
        return fresh.to_string();
    }
    let Some(start) = old.find(SUMMARY_HEADING) else {
        return fresh.to_string();
    };
    let hint_at = old[start..]
        .find(HINT_HEADING)
        .map(|off| start + off)
        .unwrap_or(old.len());
    let block = &old[start..hint_at];
    let kept: Vec<&str> = block
        .split('\n')
        .filter(|line| match summary_line_name(line) {
            Some(name) => fresh.contains(&format!("`{name}`")),
            None => true,
        })
        .collect();
    if !kept.iter().any(|l| summary_line_name(l).is_some()) {
        return fresh.to_string();
    }
    let carried = format!("{}\n\n", kept.join("\n").trim());
    match fresh.find(HINT_HEADING) {
        Some(at) => format!("{}\n\n{}{}", fresh[..at].trim_end(), carried, &fresh[at..]),
        None => format!("{}\n\n{carried}", fresh.trim_end()),
    }
}

// ═══════════════════════════ 提问资料库线索检索 ═══════════════════════════

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// 按 **UTF-16 字符数**截断（对齐 Kotlin `String.length` / `substring` 口径）。
fn clip(s: &str, max: usize) -> String {
    if utf16_len(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut n = 0usize;
    for ch in s.chars() {
        let w = ch.len_utf16();
        if n + w > max {
            break;
        }
        out.push(ch);
        n += w;
    }
    out.push('…');
    out
}

struct Hit {
    rel: String,
    line: usize,
    text: String,
}

fn collect_sources(base: &Path, deadline: Instant) -> Vec<(String, String)> {
    if !base.is_dir() {
        return Vec::new();
    }
    let mut out: Vec<(String, String)> = Vec::new();
    let mut stack = vec![base.to_path_buf()];
    let mut total_chars = 0usize;
    while let Some(dir) = stack.pop() {
        if out.len() >= MAX_FILES || total_chars >= MAX_TOTAL_CHARS || Instant::now() > deadline {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            if out.len() >= MAX_FILES || total_chars >= MAX_TOTAL_CHARS || Instant::now() > deadline {
                break;
            }
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else { continue };
            if meta.is_dir() {
                if !meta.file_type().is_symlink() {
                    stack.push(p);
                }
                continue;
            }
            if !meta.is_file() || meta.file_type().is_symlink() {
                continue;
            }
            let len = meta.len();
            if len == 0 || len > MAX_FILE_CHARS as u64 {
                continue;
            }
            let ext = p
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if SKIP_EXT.contains(&ext.as_str()) {
                continue;
            }
            let Ok(bytes) = fs::read(&p) else { continue };
            let text = String::from_utf8_lossy(&bytes).to_string();
            let rel = p
                .strip_prefix(base)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            total_chars += utf16_len(&text);
            out.push((rel, text));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn hints_search(base: &Path, candidates_raw: &str, max_ms: u64) -> Option<String> {
    let candidates: Vec<String> = candidates_raw
        .split('\n')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(max_ms);
    let sources = collect_sources(base, deadline);
    if sources.is_empty() {
        return None;
    }
    let mut counts: Vec<usize> = vec![0; candidates.len()];
    let mut per_keyword: Vec<Vec<Hit>> = (0..candidates.len()).map(|_| Vec::new()).collect();
    let mut collected = 0usize;
    let lower_cands: Vec<String> = candidates.iter().map(|c| c.to_lowercase()).collect();
    'outer: for (rel, text) in &sources {
        for (idx, raw) in text.split('\n').enumerate() {
            if collected >= MAX_HITS * 4 || Instant::now() > deadline {
                break 'outer;
            }
            let low = raw.to_lowercase();
            for (ci, c) in lower_cands.iter().enumerate() {
                if low.contains(c) {
                    counts[ci] += 1;
                    per_keyword[ci].push(Hit {
                        rel: rel.clone(),
                        line: idx + 1,
                        text: clip(raw.trim(), MAX_HIT_LINE_CHARS),
                    });
                    collected += 1;
                    break;
                }
            }
        }
    }
    // 稳定排序：命中数降序，同数保持候选优先级
    let mut order: Vec<usize> = (0..candidates.len())
        .filter(|&i| counts[i] > 0)
        .collect();
    order.sort_by(|&a, &b| counts[b].cmp(&counts[a]));
    let picked: Vec<usize> = order.into_iter().take(MAX_KEYWORDS).collect();
    if picked.is_empty() {
        return None;
    }
    let keywords: Vec<String> = picked.iter().map(|&i| candidates[i].clone()).collect();
    let mut merged: Vec<Hit> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for &ci in &picked {
        for h in &per_keyword[ci] {
            let key = format!("{}:{}", h.rel, h.line);
            if seen.insert(key) {
                merged.push(Hit {
                    rel: h.rel.clone(),
                    line: h.line,
                    text: h.text.clone(),
                });
            }
        }
    }
    merged.sort_by(|a, b| a.rel.cmp(&b.rel).then(a.line.cmp(&b.line)));
    let mut per_file: HashMap<String, usize> = HashMap::new();
    let mut hits = Vec::new();
    for h in merged {
        let c = per_file.entry(h.rel.clone()).or_insert(0);
        *c += 1;
        if *c <= MAX_HITS_PER_FILE {
            hits.push(h);
            if hits.len() >= MAX_HITS {
                break;
            }
        }
    }
    format_block(&keywords, &hits)
}

fn format_block(keywords: &[String], hits: &[Hit]) -> Option<String> {
    if hits.is_empty() || keywords.is_empty() {
        return None;
    }
    let head = format!("{MARK}检索词={}", keywords.join("、"));
    let tail = "；以上只是线索，需要正文时请自行读该文件。";
    let head_len = utf16_len(&head);
    let tail_len = utf16_len(tail);
    let budget = MAX_BLOCK_CHARS.saturating_sub(head_len + tail_len + 24);
    let mut list = String::new();
    let mut shown = 0usize;
    for h in hits {
        let piece = format!(
            "{}{}:{}",
            if shown > 0 { " / " } else { "" },
            clip(&h.rel, MAX_REL_CHARS),
            h.line
        );
        if utf16_len(&list) + utf16_len(&piece) > budget {
            break;
        }
        list.push_str(&piece);
        shown += 1;
    }
    if shown == 0 {
        return None;
    }
    let more = if shown < hits.len() {
        format!(" 等 {} 处", hits.len())
    } else {
        String::new()
    };
    Some(format!(
        "{head}；命中 {} 处：{list}{more}{tail}",
        hits.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zd_kb_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn count_scan_and_index_roundtrip() {
        let d = tmp_dir("scan");
        let raw = d.join("raw");
        let done = d.join("done");
        fs::create_dir_all(raw.join("sub")).unwrap();
        fs::write(raw.join("a.txt"), b"alpha\nkeyword line\n").unwrap();
        fs::write(raw.join("sub/b.md"), b"# beta").unwrap();
        assert_eq!(count_raw(&raw), 2);
        let (items, trunc) = scan_raw(&raw);
        assert!(!trunc);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].rel, "a.txt");
        assert_eq!(items[1].rel, "sub/b.md");
        let idx = done.join("00-目录.md");
        let out = rebuild_index(&raw, &idx, "/workspace", "2026-12-17 12:00", "", false).unwrap();
        assert!(out.starts_with("WRITE\n"));
        let text = fs::read_to_string(&idx).unwrap();
        assert!(text.contains("- `a.txt` — 19 B"));
        assert!(text.contains("## 给 AI 的提示（重要）"));
        // 已写盘 + 签名一致 ⇒ SKIP
        let sig = out.lines().nth(1).unwrap();
        let out2 = rebuild_index(&raw, &idx, "/workspace", "2026-12-17 12:01", sig, true).unwrap();
        assert!(out2.starts_with("SKIP\n"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn copy_raw_skips_existing_and_symlink() {
        let d = tmp_dir("copy");
        let src = d.join("src");
        let dst = d.join("dst");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("a.txt"), b"new").unwrap();
        fs::write(src.join("sub/b.txt"), b"b").unwrap();
        fs::write(dst.join("a.txt"), b"keep").unwrap();
        assert_eq!(copy_raw_into(&src, &dst).0, 1);
        assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "keep");
        assert_eq!(fs::read_to_string(dst.join("sub/b.txt")).unwrap(), "b");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn summary_parse_render_carry() {
        let mut known = HashSet::new();
        known.insert("a.txt".to_string());
        known.insert("b.txt".to_string());
        let parsed = parse_summaries(
            "1. a.txt\t讲 alpha\n- b.txt|讲 beta\nfake.txt\tabc\n",
            &known,
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], ("a.txt".into(), "讲 alpha".into()));
        assert_eq!(parsed[1], ("b.txt".into(), "讲 beta".into()));
        let body = "# 目录\n\n## 给 AI 的提示（重要）\n- x\n";
        let rendered = render_into(body, &parsed).unwrap();
        assert!(rendered.find("## 文件摘要").unwrap() < rendered.find(HINT_HEADING).unwrap());
        let fresh = "# 新目录\n\n- `a.txt`\n\n## 给 AI 的提示（重要）\n";
        let carried = carry_over_summary(&rendered, fresh);
        assert!(carried.contains("a.txt"));
        assert!(!carried.contains("b.txt"));
        // 幂等：再次 render 不叠加
        let twice = render_into(&rendered, &parsed).unwrap();
        assert_eq!(twice.matches(SUMMARY_HEADING).count(), 1);
    }

    #[test]
    fn hints_search_finds_and_formats() {
        let d = tmp_dir("hints");
        fs::write(d.join("a.txt"), "第一行\n这里讲母猪养殖\n").unwrap();
        fs::write(d.join("b.bin"), "母猪").unwrap();
        let block = hints_search(&d, "母猪\n养殖", 1500).unwrap();
        assert!(block.starts_with(MARK));
        assert!(block.contains("a.txt:1") || block.contains("a.txt:2"));
        assert!(block.contains("命中 1 处"));
        assert!(hints_search(&d, "不存在的词", 1500).is_none());
        let _ = fs::remove_dir_all(&d);
    }
}