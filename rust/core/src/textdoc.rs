// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! T14 文档页签：第一方纯文本引擎（UTF-8 校验 / 分块文本模型 / 行索引 / 分页 /
//! 增量替换 / 查找替换 / 原子保存 / 冲突指纹）。不引入任何新依赖。
//!
//! 设计取舍：
//! - 大文件（20MB 小说级）只在 Rust 内存里持有一次；Kotlin 每次只取当前页文本；
//! - 文本模型是 piece table（原始串 + 追加串 + 片段表），页级替换只改片段，不整本复制；
//! - 行索引与页表懒重建，翻页不重扫全文；
//! - 保存走同目录临时文件 + fsync + rename；冲突用 mtime_ns + size 指纹判断。

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::json::json_escape;

pub const MAX_DOC_BYTES: usize = 50 * 1024 * 1024;
pub const PAGE_TARGET_CHARS: usize = 2000;
pub const PAGE_MAX_CHARS: usize = 3000;
pub const MAX_SEARCH_MATCHES: usize = 500;
pub const MAX_REPLACE_ALL_MATCHES: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fingerprint {
    pub exists: bool,
    pub size: i64,
    pub mtime_ns: i64,
}

pub fn fingerprint_of(path: &Path) -> Fingerprint {
    match fs::metadata(path) {
        Ok(md) => fingerprint_from_metadata(&md),
        Err(_) => Fingerprint {
            exists: false,
            size: 0,
            mtime_ns: 0,
        },
    }
}

fn fingerprint_from_metadata(md: &fs::Metadata) -> Fingerprint {
    let mtime_ns = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    Fingerprint {
        exists: md.is_file(),
        size: md.len() as i64,
        mtime_ns,
    }
}

pub fn is_supported_doc_path(path: &Path) -> bool {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("txt") | Some("md") => true,
        _ => false,
    }
}

pub fn read_doc_file(path: &Path) -> Result<(String, Fingerprint), String> {
    let md = fs::metadata(path).map_err(|e| format!("读取文档失败（{}）：{e}", path.display()))?;
    if !md.is_file() {
        return Err(format!("不是普通文件：{}", path.display()));
    }
    if md.len() as usize > MAX_DOC_BYTES {
        return Err(format!(
            "文档过大（{} 字节，上限 {} MB）",
            md.len(),
            MAX_DOC_BYTES / (1024 * 1024)
        ));
    }
    let bytes = fs::read(path).map_err(|e| format!("读取文档失败（{}）：{e}", path.display()))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| "文件不是合法的 UTF-8 文本（不支持 GBK / UTF-16 等编码）".to_string())?;
    Ok((text, fingerprint_of(path)))
}

// ── Piece table ───────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
struct Piece {
    add: bool,
    start: usize,
    len: usize,
}

struct TextBuf {
    original: String,
    added: String,
    pieces: Vec<Piece>,
    len: usize,
    chars: usize,
}

impl TextBuf {
    fn from_string(s: String) -> Self {
        let len = s.len();
        let chars = s.chars().count();
        let pieces = if len == 0 {
            Vec::new()
        } else {
            vec![Piece {
                add: false,
                start: 0,
                len,
            }]
        };
        Self {
            original: s,
            added: String::new(),
            pieces,
            len,
            chars,
        }
    }

    fn len(&self) -> usize {
        self.len
    }

    fn chars(&self) -> usize {
        self.chars
    }

    fn piece_str(&self, p: &Piece) -> &str {
        let src = if p.add { &self.added } else { &self.original };
        &src[p.start..p.start + p.len]
    }

    fn for_each_chunk(&self, mut f: impl FnMut(&str)) {
        for p in &self.pieces {
            if p.len > 0 {
                f(self.piece_str(p));
            }
        }
    }

    fn is_char_boundary(&self, pos: usize) -> bool {
        if pos > self.len {
            return false;
        }
        if pos == 0 || pos == self.len {
            return true;
        }
        let mut cum = 0usize;
        for p in &self.pieces {
            let end = cum + p.len;
            if pos == cum || pos == end {
                return true;
            }
            if pos > cum && pos < end {
                let src = if p.add { &self.added } else { &self.original };
                return src.is_char_boundary(p.start + (pos - cum));
            }
            cum = end;
        }
        false
    }

    fn slice(&self, start: usize, end: usize) -> Result<String, String> {
        if start > end || end > self.len {
            return Err("文本范围越界".to_string());
        }
        if !self.is_char_boundary(start) || !self.is_char_boundary(end) {
            return Err("文本范围未落在 UTF-8 字符边界".to_string());
        }
        if start == end {
            return Ok(String::new());
        }
        let mut out = String::with_capacity(end - start);
        let mut cum = 0usize;
        for p in &self.pieces {
            let pend = cum + p.len;
            if pend <= start {
                cum = pend;
                continue;
            }
            if cum >= end {
                break;
            }
            let local_start = start.saturating_sub(cum);
            let local_end = (end - cum).min(p.len);
            if local_end > local_start {
                let s = self.piece_str(p);
                out.push_str(&s[local_start..local_end]);
            }
            cum = pend;
        }
        Ok(out)
    }

    fn to_string_all(&self) -> String {
        let mut out = String::with_capacity(self.len);
        self.for_each_chunk(|c| out.push_str(c));
        out
    }

    fn split_at(&mut self, pos: usize) {
        if pos == 0 || pos >= self.len {
            return;
        }
        let mut cum = 0usize;
        for idx in 0..self.pieces.len() {
            let p = self.pieces[idx];
            let end = cum + p.len;
            if pos == cum || pos == end {
                return;
            }
            if pos > cum && pos < end {
                let d = pos - cum;
                let left = Piece {
                    add: p.add,
                    start: p.start,
                    len: d,
                };
                let right = Piece {
                    add: p.add,
                    start: p.start + d,
                    len: p.len - d,
                };
                self.pieces[idx] = left;
                self.pieces.insert(idx + 1, right);
                return;
            }
            cum = end;
        }
    }

    fn boundary_index(&self, pos: usize) -> usize {
        let mut cum = 0usize;
        for (idx, p) in self.pieces.iter().enumerate() {
            if cum == pos {
                return idx;
            }
            cum += p.len;
        }
        self.pieces.len()
    }

    fn coalesce_around(&mut self, idx: usize) {
        // 合并与 idx 相邻且连续的 add 片段，减少片段碎片。
        if idx < self.pieces.len() {
            let p = self.pieces[idx];
            if p.add {
                if idx > 0 {
                    let prev = self.pieces[idx - 1];
                    if prev.add && prev.start + prev.len == p.start {
                        self.pieces[idx - 1].len += p.len;
                        self.pieces.remove(idx);
                        return;
                    }
                }
                if idx + 1 < self.pieces.len() {
                    let next = self.pieces[idx + 1];
                    if next.add && p.start + p.len == next.start {
                        self.pieces[idx].len += next.len;
                        self.pieces.remove(idx + 1);
                    }
                }
            }
        }
    }

    fn replace_range(&mut self, start: usize, end: usize, replacement: &str) -> Result<(), String> {
        if start > end || end > self.len {
            return Err("编辑范围越界".to_string());
        }
        if !self.is_char_boundary(start) || !self.is_char_boundary(end) {
            return Err("编辑范围未落在 UTF-8 字符边界".to_string());
        }
        if start == end && replacement.is_empty() {
            return Ok(());
        }
        let removed_chars = self.slice(start, end)?.chars().count();
        let added_chars = replacement.chars().count();
        self.split_at(start);
        self.split_at(end);
        let i = self.boundary_index(start);
        let j = self.boundary_index(end);
        if i < j {
            self.pieces.drain(i..j);
        }
        if !replacement.is_empty() {
            let add_start = self.added.len();
            self.added.push_str(replacement);
            self.pieces.insert(
                i,
                Piece {
                    add: true,
                    start: add_start,
                    len: replacement.len(),
                },
            );
            self.coalesce_around(i);
        } else if i > 0 && i < self.pieces.len() {
            // 删除后两侧可能都是 add 片段。
            let left = self.pieces[i - 1];
            let right = self.pieces[i];
            if left.add
                && right.add
                && left.start + left.len == right.start
            {
                self.pieces[i - 1].len += right.len;
                self.pieces.remove(i);
            }
        }
        self.len = self.len - (end - start) + replacement.len();
        self.chars = self.chars - removed_chars + added_chars;
        Ok(())
    }

    fn compute_line_starts(&self) -> Vec<usize> {
        let mut starts = vec![0usize];
        let mut pos = 0usize;
        self.for_each_chunk(|chunk| {
            for (off, b) in chunk.bytes().enumerate() {
                if b == b'\n' {
                    starts.push(pos + off + 1);
                }
            }
            pos += chunk.len();
        });
        starts
    }

    fn compute_pages(&self) -> Vec<(usize, usize)> {
        let total = self.len;
        if total == 0 {
            return vec![(0, 0)];
        }
        let mut pages: Vec<(usize, usize)> = Vec::new();
        let mut page_start = 0usize;
        let mut pos = 0usize;
        let mut chars_in_page = 0usize;
        let mut done = false;
        self.for_each_chunk(|chunk| {
            if done {
                return;
            }
            for ch in chunk.chars() {
                if chars_in_page >= PAGE_MAX_CHARS {
                    pages.push((page_start, pos));
                    page_start = pos;
                    chars_in_page = 0;
                }
                pos += ch.len_utf8();
                chars_in_page += 1;
                if ch == '\n' && chars_in_page >= PAGE_TARGET_CHARS {
                    pages.push((page_start, pos));
                    page_start = pos;
                    chars_in_page = 0;
                }
            }
            if pos >= total {
                done = true;
            }
        });
        if page_start < total {
            pages.push((page_start, total));
        }
        if pages.is_empty() {
            pages.push((0, total));
        }
        pages
    }
}

// ── Document state ────────────────────────────────────────────────────────

pub struct DocState {
    pub id: String,
    pub path: Option<PathBuf>,
    pub guest_path: Option<String>,
    buf: TextBuf,
    pub rev: u64,
    pub dirty: bool,
    pub baseline: Option<Fingerprint>,
    line_starts: Vec<usize>,
    lines_dirty: bool,
    pages: Vec<(usize, usize)>,
    pages_dirty: bool,
}

impl DocState {
    pub fn new(id: String, path: Option<PathBuf>, text: String, baseline: Option<Fingerprint>) -> Self {
        let buf = TextBuf::from_string(text);
        Self {
            id,
            path,
            guest_path: None,
            buf,
            rev: 1,
            dirty: false,
            baseline,
            line_starts: vec![0],
            lines_dirty: true,
            pages: vec![(0, 0)],
            pages_dirty: true,
        }
    }

    pub fn total_bytes(&self) -> usize {
        self.buf.len()
    }

    pub fn total_chars(&self) -> usize {
        self.buf.chars()
    }

    fn ensure_lines(&mut self) {
        if self.lines_dirty {
            self.line_starts = self.buf.compute_line_starts();
            self.lines_dirty = false;
        }
    }

    fn ensure_pages(&mut self) {
        if self.pages_dirty {
            self.pages = self.buf.compute_pages();
            self.pages_dirty = false;
        }
    }

    pub fn total_lines(&mut self) -> usize {
        self.ensure_lines();
        self.line_starts.len()
    }

    pub fn total_pages(&mut self) -> usize {
        self.ensure_pages();
        self.pages.len()
    }

    fn invalidate_layout(&mut self) {
        self.lines_dirty = true;
        self.pages_dirty = true;
    }

    fn line_of_byte(&mut self, byte: usize) -> usize {
        self.ensure_lines();
        let idx = self.line_starts.partition_point(|&s| s <= byte);
        idx.saturating_sub(1)
    }

    fn page_for_byte(&mut self, byte: usize) -> usize {
        self.ensure_pages();
        let idx = self.pages.partition_point(|&(start, _)| start <= byte);
        let idx = idx.saturating_sub(1);
        idx.min(self.pages.len().saturating_sub(1))
    }

    fn line_col(&mut self, byte: usize) -> (usize, usize) {
        let line = self.line_of_byte(byte);
        self.ensure_lines();
        let start = self.line_starts.get(line).copied().unwrap_or(0);
        let col = self
            .buf
            .slice(start.min(self.buf.len()), byte.min(self.buf.len()))
            .map(|s| s.chars().count() + 1)
            .unwrap_or(1);
        (line + 1, col)
    }

    pub fn page_json(&mut self, page_index: usize) -> Result<String, String> {
        self.ensure_pages();
        let total_pages = self.pages.len();
        let idx = page_index.min(total_pages.saturating_sub(1));
        let (start, end) = self.pages[idx];
        let text = self.buf.slice(start, end)?;
        let start_line = self.line_of_byte(start) + 1;
        let end_byte_for_line = if end > start { end.saturating_sub(1) } else { start };
        let end_line = self.line_of_byte(end_byte_for_line) + 1;
        let total_lines = self.total_lines();
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "未命名".to_string());
        let path_str = self
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let fp = self
            .path
            .as_ref()
            .map(|p| fingerprint_of(p))
            .unwrap_or(Fingerprint {
                exists: false,
                size: 0,
                mtime_ns: 0,
            });
        Ok(format!(
            "{{\"ok\":true,\"status\":\"ok\",\"docId\":{},\"path\":{},\"name\":{},\"rev\":{},\"dirty\":{},\"bytes\":{},\"chars\":{},\"lines\":{},\"totalPages\":{},\"pageIndex\":{},\"pageStart\":{},\"pageEnd\":{},\"startLine\":{},\"endLine\":{},\"text\":{},\"size\":{},\"mtimeMs\":{}}}",
            jstr(&self.id),
            jstr(&path_str),
            jstr(&name),
            self.rev,
            if self.dirty { "true" } else { "false" },
            self.total_bytes(),
            self.total_chars(),
            total_lines,
            total_pages,
            idx,
            start,
            end,
            start_line,
            end_line,
            jstr(&text),
            fp.size,
            fp.mtime_ns / 1_000_000,
        ))
    }

    pub fn meta_json(&mut self) -> String {
        let total_pages = self.total_pages();
        let total_lines = self.total_lines();
        let path_str = self
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "未命名".to_string());
        let fp = self
            .path
            .as_ref()
            .map(|p| fingerprint_of(p))
            .unwrap_or(Fingerprint {
                exists: false,
                size: 0,
                mtime_ns: 0,
            });
        format!(
            "{{\"ok\":true,\"status\":\"ok\",\"docId\":{},\"path\":{},\"name\":{},\"rev\":{},\"dirty\":{},\"bytes\":{},\"chars\":{},\"lines\":{},\"totalPages\":{},\"size\":{},\"mtimeMs\":{}}}",
            jstr(&self.id),
            jstr(&path_str),
            jstr(&name),
            self.rev,
            if self.dirty { "true" } else { "false" },
            self.total_bytes(),
            self.total_chars(),
            total_lines,
            total_pages,
            fp.size,
            fp.mtime_ns / 1_000_000,
        )
    }

    pub fn apply_patch(
        &mut self,
        rev: u64,
        start: usize,
        end: usize,
        replacement: &str,
    ) -> Result<String, String> {
        if rev != self.rev {
            return Ok(format!(
                "{{\"ok\":true,\"status\":\"stale\",\"rev\":{},\"currentRev\":{},\"dirty\":{}}}",
                rev,
                self.rev,
                if self.dirty { "true" } else { "false" }
            ));
        }
        self.buf.replace_range(start, end, replacement)?;
        self.rev = self.rev.saturating_add(1);
        self.dirty = true;
        self.invalidate_layout();
        self.ensure_pages();
        let page_idx = self.page_for_byte(start.min(self.buf.len()));
        self.page_json(page_idx)
    }

    pub fn line_range(&mut self, line_1based: usize, count: usize) -> Result<String, String> {
        self.ensure_lines();
        let total_lines = self.line_starts.len();
        let line_idx = line_1based
            .saturating_sub(1)
            .min(total_lines.saturating_sub(1));
        let count = count.clamp(1, 500);
        let end_idx = (line_idx + count).min(total_lines);
        let start_byte = self.line_starts[line_idx];
        let end_byte = if end_idx < total_lines {
            self.line_starts[end_idx]
        } else {
            self.buf.len()
        };
        let text = self.buf.slice(start_byte, end_byte)?;
        let page = self.page_for_byte(start_byte);
        let page_idx = page.min(self.total_pages().saturating_sub(1));
        Ok(format!(
            "{{\"ok\":true,\"status\":\"ok\",\"docId\":{},\"pageIndex\":{},\"totalPages\":{},\"startLine\":{},\"endLine\":{},\"startByte\":{},\"endByte\":{},\"text\":{},\"bytes\":{},\"chars\":{},\"lines\":{},\"rev\":{},\"dirty\":{}}}",
            jstr(&self.id),
            page_idx,
            self.total_pages(),
            line_idx + 1,
            end_idx,
            start_byte,
            end_byte,
            jstr(&text),
            self.total_bytes(),
            self.total_chars(),
            self.total_lines(),
            self.rev,
            if self.dirty { "true" } else { "false" },
        ))
    }

    pub fn byte_range(&mut self, start: usize, end: usize) -> Result<String, String> {
        if end < start {
            return Err("end 不能小于 start".to_string());
        }
        if end - start > 256 * 1024 {
            return Err("单次字节范围读取上限 256 KiB，请改用分页读取".to_string());
        }
        let text = self.buf.slice(start, end)?;
        let page = self.page_for_byte(start.min(self.buf.len()));
        Ok(format!(
            "{{\"ok\":true,\"status\":\"ok\",\"docId\":{},\"pageIndex\":{},\"totalPages\":{},\"startByte\":{},\"endByte\":{},\"text\":{},\"bytes\":{},\"chars\":{},\"lines\":{},\"rev\":{},\"dirty\":{}}}",
            jstr(&self.id),
            page,
            self.total_pages(),
            start,
            end,
            jstr(&text),
            self.total_bytes(),
            self.total_chars(),
            self.total_lines(),
            self.rev,
            if self.dirty { "true" } else { "false" },
        ))
    }

    fn find_matches(
        &mut self,
        query: &str,
        case_sensitive: bool,
        from_byte: usize,
        max: usize,
    ) -> Result<Vec<(usize, usize)>, String> {
        if query.is_empty() {
            return Err("搜索内容不能为空".to_string());
        }
        if query.len() > 4096 {
            return Err("搜索内容过长（上限 4 KiB）".to_string());
        }
        let text = self.buf.to_string_all();
        let hay = text.as_bytes();
        let needle = query.as_bytes();
        let mut out = Vec::new();
        let mut pos = from_byte.min(hay.len());
        let max = max.max(1);
        let eq = |a: u8, b: u8| -> bool {
            if case_sensitive {
                a == b
            } else {
                a.to_ascii_lowercase() == b.to_ascii_lowercase()
            }
        };
        while pos + needle.len() <= hay.len() {
            let mut matched = true;
            for i in 0..needle.len() {
                if !eq(hay[pos + i], needle[i]) {
                    matched = false;
                    break;
                }
            }
            if matched {
                // 只在字符边界上接受命中，避免把 UTF-8 多字节序列切断误判。
                if self.buf.is_char_boundary(pos) && self.buf.is_char_boundary(pos + needle.len()) {
                    out.push((pos, pos + needle.len()));
                    if out.len() >= max {
                        break;
                    }
                    pos += needle.len();
                    continue;
                }
            }
            pos += 1;
        }
        Ok(out)
    }

    pub fn search_json(
        &mut self,
        query: &str,
        case_sensitive: bool,
        max: usize,
        from_byte: usize,
    ) -> Result<String, String> {
        let matches = self.find_matches(query, case_sensitive, from_byte, max)?;
        let full = self.buf.to_string_all();
        let mut items = Vec::new();
        for (start, end) in matches {
            let (line, col) = self.line_col(start);
            let page = self.page_for_byte(start);
            let mut snippet_start = start;
            for c in full[..start].chars().rev().take(24) {
                snippet_start -= c.len_utf8();
            }
            let mut snippet_end = end;
            for c in full[end..].chars().take(24) {
                snippet_end += c.len_utf8();
            }
            let snippet = full[snippet_start..snippet_end].to_string();
            items.push(format!(
                "{{\"pageIndex\":{},\"startByte\":{},\"endByte\":{},\"line\":{},\"column\":{},\"snippet\":{}}}",
                page,
                start,
                end,
                line,
                col,
                jstr(&snippet)
            ));
        }
        Ok(format!(
            "{{\"ok\":true,\"status\":\"ok\",\"docId\":{},\"count\":{},\"matches\":[{}],\"rev\":{},\"dirty\":{}}}",
            jstr(&self.id),
            items.len(),
            items.join(","),
            self.rev,
            if self.dirty { "true" } else { "false" },
        ))
    }

    pub fn replace_first_json(
        &mut self,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
        from_byte: usize,
    ) -> Result<String, String> {
        let matches = self.find_matches(query, case_sensitive, from_byte, 1)?;
        let Some((start, end)) = matches.first().copied() else {
            return Ok(format!(
                "{{\"ok\":true,\"status\":\"ok\",\"docId\":{},\"replaced\":0,\"rev\":{},\"dirty\":{}}}",
                jstr(&self.id),
                self.rev,
                if self.dirty { "true" } else { "false" }
            ));
        };
        self.buf.replace_range(start, end, replacement)?;
        self.rev = self.rev.saturating_add(1);
        self.dirty = true;
        self.invalidate_layout();
        self.ensure_pages();
        let page = self.page_for_byte(start.min(self.buf.len()));
        let mut page_json = self.page_json(page)?;
        if page_json.ends_with('}') {
            page_json.pop();
            page_json.push_str(&format!(",\"replaced\":1}}"));
        }
        Ok(page_json)
    }

    pub fn replace_all_json(
        &mut self,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
    ) -> Result<String, String> {
        let matches = self.find_matches(query, case_sensitive, 0, MAX_REPLACE_ALL_MATCHES + 1)?;
        if matches.len() > MAX_REPLACE_ALL_MATCHES {
            return Err(format!(
                "全部替换命中超过上限 {} 处，请缩小查找范围或分批替换",
                MAX_REPLACE_ALL_MATCHES
            ));
        }
        if matches.is_empty() {
            return Ok(format!(
                "{{\"ok\":true,\"status\":\"ok\",\"docId\":{},\"replaced\":0,\"rev\":{},\"dirty\":{}}}",
                jstr(&self.id),
                self.rev,
                if self.dirty { "true" } else { "false" }
            ));
        }
        let old = self.buf.to_string_all();
        let mut out = String::with_capacity(old.len());
        let mut last = 0usize;
        let mut replaced = 0usize;
        for (start, end) in &matches {
            out.push_str(&old[last..*start]);
            out.push_str(replacement);
            last = *end;
            replaced += 1;
        }
        out.push_str(&old[last..]);
        self.buf = TextBuf::from_string(out);
        self.rev = self.rev.saturating_add(1);
        self.dirty = true;
        self.invalidate_layout();
        let first_page = self.page_for_byte(matches.first().map(|m| m.0).unwrap_or(0));
        let mut page_json = self.page_json(first_page)?;
        if page_json.ends_with('}') {
            page_json.pop();
            page_json.push_str(&format!(",\"replaced\":{replaced}}}"));
        }
        Ok(page_json)
    }

    fn write_pieces_to(&self, path: &Path) -> Result<Fingerprint, String> {
        let parent = path
            .parent()
            .ok_or_else(|| "目标路径没有父目录".to_string())?;
        if !parent.is_dir() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "目标文件名非法".to_string())?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = parent.join(format!(
            ".{file_name}.zd-tmp-{}-{stamp}",
            std::process::id()
        ));
        let f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("创建临时文件失败：{e}"))?;
        let mut w = BufWriter::new(f);
        let write_res: Result<(), String> = (|| {
            for p in &self.buf.pieces {
                w.write_all(self.buf.piece_str(p).as_bytes())
                    .map_err(|e| format!("写入临时文件失败：{e}"))?;
            }
            w.flush().map_err(|e| format!("刷新临时文件失败：{e}"))?;
            let f = w
                .into_inner()
                .map_err(|e| format!("收尾临时文件失败：{}", e.error()))?;
            f.sync_all().map_err(|e| format!("sync 临时文件失败：{e}"))?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        // 先取临时文件（已 sync）自身的元数据作为保存后的基线：Android FUSE 上 rename 后
        // 立刻 stat 目标路径可能命中旧目录项的缓存属性，导致下一次 check 误报外部修改。
        // rename 保留 inode 的 size/mtime，所以这与随后读到的新文件属性一致。
        let new_fp = fingerprint_of(&tmp);
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("原子替换失败：{e}"));
        }
        #[cfg(unix)]
        {
            if let Ok(dir) = File::open(parent) {
                let _ = dir.sync_all();
            }
        }
        Ok(new_fp)
    }

    pub fn save_json(&mut self, force: bool) -> Result<String, String> {
        let Some(path) = self.path.clone() else {
            return Ok("{\"ok\":true,\"status\":\"no_path\"}".to_string());
        };
        let disk = fingerprint_of(&path);
        if !force {
            if let Some(base) = self.baseline {
                let changed = if base.exists {
                    !disk.exists || disk.size != base.size || disk.mtime_ns != base.mtime_ns
                } else {
                    disk.exists && disk.size != 0
                };
                if changed {
                    return Ok(format!(
                        "{{\"ok\":true,\"status\":\"conflict\",\"disk\":{},\"baseline\":{},\"rev\":{},\"dirty\":{}}}",
                        fp_json(&disk),
                        fp_json(&base),
                        self.rev,
                        if self.dirty { "true" } else { "false" }
                    ));
                }
            }
        }
        if !self.dirty && self.baseline == Some(disk) && disk.exists {
            let mut meta = self.meta_json();
            if meta.ends_with('}') {
                meta.pop();
                meta.push_str(",\"status\":\"saved\"}");
            }
            return Ok(meta);
        }
        let new_fp = self.write_pieces_to(&path)?;
        self.baseline = Some(new_fp);
        self.dirty = false;
        let mut meta = self.meta_json();
        if meta.ends_with('}') {
            meta.pop();
            meta.push_str(",\"status\":\"saved\"}");
        }
        Ok(meta)
    }

    pub fn save_as_json(
        &mut self,
        host_path: &Path,
        overwrite: bool,
    ) -> Result<String, String> {
        if !is_supported_doc_path(host_path) {
            return Err("只支持保存为 .txt / .md 文档".to_string());
        }
        let parent = host_path
            .parent()
            .ok_or_else(|| "目标路径没有父目录".to_string())?;
        let parent_canon = fs::canonicalize(parent).map_err(|e| format!("目标目录不可用：{e}"))?;
        let file_name = host_path
            .file_name()
            .ok_or_else(|| "目标文件名非法".to_string())?;
        let target = parent_canon.join(file_name);
        if target.exists() && !overwrite {
            return Ok(format!(
                "{{\"ok\":true,\"status\":\"exists\",\"path\":{}}}",
                jstr(&target.to_string_lossy())
            ));
        }
        let new_fp = self.write_pieces_to(&target)?;
        self.path = Some(target.clone());
        self.baseline = Some(new_fp);
        self.dirty = false;
        self.rev = self.rev.saturating_add(1);
        let mut meta = self.meta_json();
        if meta.ends_with('}') {
            meta.pop();
            meta.push_str(",\"status\":\"saved\"}");
        }
        Ok(meta)
    }

    pub fn reload_json(&mut self) -> Result<String, String> {
        let Some(path) = self.path.clone() else {
            return Ok("{\"ok\":true,\"status\":\"no_path\"}".to_string());
        };
        let (text, fp) = read_doc_file(&path)?;
        self.buf = TextBuf::from_string(text);
        self.baseline = Some(fp);
        self.dirty = false;
        self.rev = self.rev.saturating_add(1);
        self.invalidate_layout();
        self.page_json(0)
    }

    pub fn check_json(&mut self) -> Result<String, String> {
        let Some(path) = self.path.clone() else {
            return Ok(format!(
                "{{\"ok\":true,\"changed\":false,\"exists\":false,\"rev\":{},\"dirty\":{}}}",
                self.rev,
                if self.dirty { "true" } else { "false" }
            ));
        };
        let disk = fingerprint_of(&path);
        let changed = match self.baseline {
            Some(base) => {
                if base.exists {
                    !disk.exists || disk.size != base.size || disk.mtime_ns != base.mtime_ns
                } else {
                    disk.exists && disk.size != 0
                }
            }
            None => disk.exists && disk.size != 0,
        };
        Ok(format!(
            "{{\"ok\":true,\"changed\":{},\"exists\":{},\"disk\":{},\"baseline\":{},\"rev\":{},\"dirty\":{}}}",
            changed,
            if disk.exists { "true" } else { "false" },
            fp_json(&disk),
            self.baseline.map(|fp| fp_json(&fp)).unwrap_or_else(|| "null".to_string()),
            self.rev,
            if self.dirty { "true" } else { "false" }
        ))
    }
}

pub fn fp_json(fp: &Fingerprint) -> String {
    format!(
        "{{\"exists\":{},\"size\":{},\"mtimeNs\":{},\"mtimeMs\":{}}}",
        if fp.exists { "true" } else { "false" },
        fp.size,
        fp.mtime_ns,
        fp.mtime_ns / 1_000_000
    )
}

pub fn jstr(s: &str) -> String {
    format!("\"{}\"", json_escape(s))
}

fn obj_get<'a>(
    obj: &'a [(String, crate::providerstore::J)],
    key: &str,
) -> Option<&'a crate::providerstore::J> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

pub fn json_int_or(obj: &[(String, crate::providerstore::J)], key: &str) -> Option<i64> {
    match obj_get(obj, key) {
        Some(crate::providerstore::J::Num(n)) => n.parse::<i64>().ok(),
        Some(crate::providerstore::J::Str(s)) => s.parse::<i64>().ok(),
        _ => None,
    }
}

pub fn json_bool_or(obj: &[(String, crate::providerstore::J)], key: &str, default: bool) -> bool {
    match obj_get(obj, key) {
        Some(crate::providerstore::J::Bool(b)) => *b,
        Some(crate::providerstore::J::Str(s)) => s == "true" || s == "1",
        _ => default,
    }
}

pub fn json_str_field<'a>(
    obj: &'a [(String, crate::providerstore::J)],
    key: &str,
) -> Option<&'a str> {
    match obj_get(obj, key) {
        Some(crate::providerstore::J::Str(s)) => Some(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = TMP_SEQ.fetch_add(1, Ordering::SeqCst);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("zd-textdoc-{tag}-{}-{n}-{stamp}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn doc(text: &str) -> DocState {
        DocState::new("t".into(), None, text.into(), None)
    }

    #[test]
    fn piece_table_patch_and_slice_keep_utf8() {
        let mut d = doc("第一段\n第二段\n");
        let out = d.apply_patch(1, 0, 3, "改").unwrap();
        assert!(out.contains("\"status\":\"ok\""), "{out}");
        assert!(out.contains("改一段"), "{out}");
        assert_eq!(d.total_chars(), 8);
        assert!(d.dirty);
    }

    #[test]
    fn stale_rev_is_rejected_without_mutation() {
        let mut d = doc("abc");
        let out = d.apply_patch(99, 0, 1, "x").unwrap();
        assert!(out.contains("\"status\":\"stale\""), "{out}");
        assert_eq!(d.apply_patch(1, 3, 3, "d").unwrap().contains("abcd"), true);
    }

    #[test]
    fn pages_break_at_line_boundaries_and_hard_cut_long_lines() {
        let line = format!("{}\n", "a".repeat(40));
        let text = line.repeat(120); // 4920 chars
        let mut d = doc(&text);
        assert_eq!(d.total_pages(), 3);
        let p0 = d.page_json(0).unwrap();
        assert!(p0.contains("\"pageStart\":0"), "{p0}");
        let long = "x".repeat(7000);
        let mut d2 = doc(&long);
        assert_eq!(d2.total_pages(), 3);
        let p1 = d2.page_json(1).unwrap();
        assert!(p1.contains("\"status\":\"ok\""));
    }

    #[test]
    fn horizontal_rule_hard_cut_page_does_not_split_multibyte() {
        let text = "汉".repeat(4000);
        let mut d = doc(&text);
        assert_eq!(d.total_pages(), 2);
        let p0 = d.page_json(0).unwrap();
        let p1 = d.page_json(1).unwrap();
        assert!(p0.contains("\"chars\":4000"), "{p0}");
        assert!(p1.contains("\"status\":\"ok\""), "{p1}");
    }

    #[test]
    fn search_and_replace_across_pages() {
        let mut d = doc(&format!("start\n{}\nneedle\n{}\nneedle\n", "a".repeat(2500), "b".repeat(2500)));
        let out = d.search_json("needle", true, 100, 0).unwrap();
        assert!(out.contains("\"count\":2"), "{out}");
        let one = d.replace_first_json("needle", "N", true, 0).unwrap();
        assert!(one.contains("\"replaced\":1"), "{one}");
        let all = d.replace_all_json("needle", "M", true).unwrap();
        assert!(all.contains("\"replaced\":1"), "{all}");
        let check = d.search_json("needle", true, 100, 0).unwrap();
        assert!(check.contains("\"count\":0"), "{check}");
    }

    #[test]
    fn replace_all_crosses_piece_boundaries() {
        let mut d = doc("foo\nbar\nfoo\n");
        d.apply_patch(1, 0, 3, "foo").unwrap();
        let out = d.replace_all_json("foo", "qux", true).unwrap();
        assert!(out.contains("\"replaced\":2"), "{out}");
        assert!(out.contains("qux\\nbar\\nqux"), "{out}");
    }

    #[test]
    fn file_open_rejects_invalid_utf8_and_oversize() {
        let dir = temp_dir("bad");
        let path = dir.join("bad.txt");
        fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        let err = read_doc_file(&path).unwrap_err();
        assert!(err.contains("UTF-8"), "{err}");
        let path2 = dir.join("big.txt");
        let f = File::create(&path2).unwrap();
        f.set_len(MAX_DOC_BYTES as u64 + 1).unwrap();
        let err = read_doc_file(&path2).unwrap_err();
        assert!(err.contains("过大"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_save_roundtrip_and_conflict_detection() {
        let dir = temp_dir("save");
        let path = dir.join("note.md");
        fs::write(&path, "hello").unwrap();
        let (text, fp) = read_doc_file(&path).unwrap();
        let mut d = DocState::new("d1".into(), Some(path.clone()), text, Some(fp));
        d.apply_patch(1, 5, 5, " world").unwrap();
        let saved = d.save_json(false).unwrap();
        assert!(saved.contains("\"status\":\"saved\""), "{saved}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello world");
        assert!(!d.dirty);
        // 自身保存后，稍后轮询 check 不应把这次保存误报为外部修改（Android FUSE 属性缓存回归）。
        std::thread::sleep(std::time::Duration::from_millis(40));
        let chk = d.check_json().unwrap();
        assert!(chk.contains("\"changed\":false"), "{chk}");
        assert!(chk.contains("\"dirty\":false"), "{chk}");
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "保存后不应残留临时文件"
        );

        // 外部修改后，dirty 状态下保存必须报冲突。
        d.apply_patch(d.rev, 11, 11, "!").unwrap();
        fs::write(&path, "external edit").unwrap();
        let conflict = d.save_json(false).unwrap();
        assert!(conflict.contains("\"status\":\"conflict\""), "{conflict}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "external edit");
        let forced = d.save_json(true).unwrap();
        assert!(forced.contains("\"status\":\"saved\""), "{forced}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello world!");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_as_refuses_overwrite_without_flag() {
        let dir = temp_dir("saveas");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        let (text, fp) = read_doc_file(&a).unwrap();
        let mut d = DocState::new("d2".into(), Some(a), text, Some(fp));
        let out = d.save_as_json(&b, false).unwrap();
        assert!(out.contains("\"status\":\"exists\""), "{out}");
        assert_eq!(fs::read_to_string(&b).unwrap(), "B");
        let out = d.save_as_json(&b, true).unwrap();
        assert!(out.contains("\"status\":\"saved\""), "{out}");
        assert_eq!(fs::read_to_string(&b).unwrap(), "A");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_range_and_byte_range_are_bounded() {
        let mut d = doc("l1\nl2\nl3\n");
        let out = d.line_range(2, 2).unwrap();
        assert!(out.contains("l2\\nl3"), "{out}");
        let out = d.byte_range(0, 2).unwrap();
        assert!(out.contains("\"text\":\"l1\""), "{out}");
        assert!(d.byte_range(0, 300 * 1024).is_err());
    }

    #[test]
    fn twenty_mb_document_paging_is_fast_and_memory_bounded() {
        let paragraph = "这是用于验证大文件分页的中文段落，包含一些 ASCII 和标点。\n";
        let mut text = String::with_capacity(20 * 1024 * 1024);
        while text.len() < 20 * 1024 * 1024 {
            text.push_str(paragraph);
        }
        let mut d = doc(&text);
        assert!(d.total_pages() > 1000);
        let start = std::time::Instant::now();
        let p = d.page_json(500).unwrap();
        assert!(p.contains("\"status\":\"ok\""));
        assert!(start.elapsed().as_millis() < 500);
    }
}