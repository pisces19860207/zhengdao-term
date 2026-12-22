// 独立开发声明：本文件为本项目原创，按 VT 屏幕模型独立设计，不含任何第三方源码的拷贝。
//! 单行屏幕数据模型：单元格（宽字符 / 组合字符 / 样式）、自动折行标志、OSC 8 链接区间。
//!
//! 行的列宽恒等于缓冲区列数：宽字符占两格（首格 `width = 2`，续格 `width = 0`），
//! 组合字符与 emoji grapheme 簇成员挂在基字符的 `combining` 列表上，不单独占列。

use crate::style;
use crate::wcwidth;

/// 一个显示单元格。
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// 基字符码点；续格（`width == 0`）为 0。
    pub ch: u32,
    /// 64 位样式编码（见 [`crate::style`]）。
    pub style: u64,
    /// 1 = 普通单列字符；2 = 宽字符首格；0 = 宽字符续格。
    pub width: u8,
    /// 紧跟基字符的附着码点（零宽组合、变体选择符、ZWJ emoji/国旗/肤色 grapheme 簇成员），
    /// 按写入顺序排列；宽度不计入列宽。
    pub combining: Vec<u32>,
}

impl Cell {
    /// 指定样式的空白格（半角空格）。
    pub fn blank(style: u64) -> Cell {
        Cell {
            ch: ' ' as u32,
            style,
            width: 1,
            combining: Vec::new(),
        }
    }

    /// 宽字符的第二格。
    pub fn continuation(style: u64) -> Cell {
        Cell {
            ch: 0,
            style,
            width: 0,
            combining: Vec::new(),
        }
    }

    /// 是否是纯空白格（空格、无组合字符；不看样式）。
    pub fn is_blank(&self) -> bool {
        self.width == 1 && self.ch == ' ' as u32 && self.combining.is_empty()
    }
}

/// 一行内的一段 OSC 8 超链接，列区间 `[start, end)`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpan {
    pub start: usize,
    pub end: usize,
    pub uri: String,
}

/// 一行屏幕内容。
#[derive(Clone, Debug)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// 本行在右边界因自动折行结束 ⇒ 下一行是同一逻辑行的延续。
    pub wrapped: bool,
    /// OSC 8 超链接区间，按 `start` 升序、互不重叠。
    pub links: Vec<LinkSpan>,
}

impl Row {
    pub fn new(columns: usize, style: u64) -> Row {
        Row {
            cells: vec![Cell::blank(style); columns],
            wrapped: false,
            links: Vec::new(),
        }
    }

    pub fn columns(&self) -> usize {
        self.cells.len()
    }

    /// 整行擦除为空白；清折行标志与链接（行被复用时不得残留上一行的折行/链接）。
    pub fn clear(&mut self, style: u64) {
        for cell in self.cells.iter_mut() {
            *cell = Cell::blank(style);
        }
        self.wrapped = false;
        self.links.clear();
    }

    /// 调整列数（不做重排）：截断或补空白。用于备用屏与重排后的定长铺设。
    pub fn resize(&mut self, columns: usize, fill_style: u64) {
        if columns < self.cells.len() {
            self.cells.truncate(columns);
            self.clamp_links();
            // 截断后若末尾是宽字符首格，补一个空白续位。
            if let Some(last) = self.cells.last() {
                if last.width == 2 {
                    if let Some(cell) = self.cells.last_mut() {
                        *cell = Cell::blank(fill_style);
                    }
                }
            }
        } else {
            self.cells
                .resize(columns, Cell::blank(fill_style));
        }
    }

    fn clamp_links(&mut self) {
        let cols = self.cells.len();
        self.links.retain(|span| span.start < cols);
        for span in self.links.iter_mut() {
            if span.end > cols {
                span.end = cols;
            }
        }
        self.links.retain(|span| span.end > span.start);
    }

    /// 把 `[from, to)` 擦为空白（背景色擦除使用传入样式）。
    pub fn clear_range(&mut self, from: usize, to: usize, style: u64) {
        let cols = self.cells.len();
        let from = from.min(cols);
        let to = to.min(cols);
        if from >= to {
            return;
        }
        // 若擦除起点落在宽字符的续格上，连同其首格一起擦。
        let mut start = from;
        if start > 0 && self.cells[start].width == 0 && self.cells[start - 1].width == 2 {
            start -= 1;
        }
        // 若擦除终点切断宽字符，连同其续格一起擦。
        let mut end = to;
        if end < cols && self.cells[end].width == 0 && self.cells[end - 1].width == 2 {
            end += 1;
        }
        for cell in &mut self.cells[start..end] {
            *cell = Cell::blank(style);
        }
        self.clear_link_range(start, end);
        if start == 0 && end >= cols {
            self.wrapped = false;
        }
    }

    /// 打断 `col` 处的宽字符（若存在），把另一半换成空白。
    fn break_wide_at(&mut self, col: usize, style: u64) {
        let cols = self.cells.len();
        if col >= cols {
            return;
        }
        match self.cells[col].width {
            0 => {
                if col > 0 && self.cells[col - 1].width == 2 {
                    let st = self.cells[col - 1].style;
                    self.cells[col - 1] = Cell::blank(st);
                    self.cells[col] = Cell::blank(style);
                }
            }
            2 => {
                self.cells[col] = Cell::blank(style);
                if col + 1 < cols && self.cells[col + 1].width == 0 {
                    let st = self.cells[col + 1].style;
                    self.cells[col + 1] = Cell::blank(st);
                }
            }
            _ => {}
        }
    }

    /// 写入一个字符（`width` 为 1 或 2），自动修复被切断的宽字符邻格并更新链接区间。
    ///
    /// `link` 为 `None` 表示该格不属于任何链接（会把覆盖区间从既有链接中点掉）。
    pub fn put_cell(
        &mut self,
        col: usize,
        ch: u32,
        width: u8,
        style: u64,
        combining: Vec<u32>,
        link: Option<&str>,
    ) {
        let cols = self.cells.len();
        if col >= cols {
            return;
        }
        let span = if width == 2 { 2 } else { 1 };
        let end = (col + span).min(cols);
        for c in col..end {
            self.break_wide_at(c, style);
        }
        self.cells[col] = Cell {
            ch,
            style,
            width: if width == 2 && col + 1 < cols { 2 } else { 1 },
            combining,
        };
        if width == 2 && col + 1 < cols {
            self.cells[col + 1] = Cell::continuation(style);
        }
        match link {
            Some(uri) => self.set_link_range(col, end, uri),
            None => self.clear_link_range(col, end),
        }
    }

    /// 把组合码点附加到 `col` 处（列落在续格时归到首格）的基字符上。
    pub fn append_combining(&mut self, col: usize, cp: u32) -> bool {
        let cols = self.cells.len();
        if col >= cols {
            return false;
        }
        let target = if self.cells[col].width == 0 && col > 0 {
            col - 1
        } else {
            col
        };
        if self.cells[target].width == 0 {
            return false;
        }
        self.cells[target].combining.push(cp);
        true
    }

    /// 在 `[col, right]` 内插入 `n` 个空白，右侧内容右移并截断。
    pub fn insert_blanks(&mut self, col: usize, n: usize, right: usize, style: u64) {
        let cols = self.cells.len();
        let right = right.min(cols.saturating_sub(1));
        if col > right || n == 0 {
            return;
        }
        // 插入点落在宽字符续格上：把该宽字符首格也擦掉。
        self.break_wide_at(col, style);
        let n = n.min(right + 1 - col);
        for i in (col + n..=right).rev() {
            self.cells[i] = self.cells[i - n].clone();
        }
        for cell in &mut self.cells[col..col + n] {
            *cell = Cell::blank(style);
        }
        // 右边界截断可能留下孤立的宽字符首格
        if self.cells[right].width == 2 {
            let st = self.cells[right].style;
            self.cells[right] = Cell::blank(st);
        }
        self.shift_links_right(col, n, right);
    }

    /// 删除 `[col, right]` 内 `n` 个单元格，右侧内容左移并补空白。
    pub fn delete_cells(&mut self, col: usize, n: usize, right: usize, style: u64) {
        let cols = self.cells.len();
        let right = right.min(cols.saturating_sub(1));
        if col > right || n == 0 {
            return;
        }
        self.break_wide_at(col, style);
        let n = n.min(right + 1 - col);
        let move_count = right + 1 - col - n;
        for i in 0..move_count {
            self.cells[col + i] = self.cells[col + i + n].clone();
        }
        for cell in &mut self.cells[(col + move_count)..=right] {
            *cell = Cell::blank(style);
        }
        // 左移后若右边界前出现孤立续格，补回首格为空白
        self.fix_orphan_wide();
        self.shift_links_left(col, n, right);
    }

    fn fix_orphan_wide(&mut self) {
        let cols = self.cells.len();
        for i in 0..cols {
            if self.cells[i].width == 0 && (i == 0 || self.cells[i - 1].width != 2) {
                // 续格前不是宽字符首格：把续格换成空格
                let st = self.cells[i].style;
                self.cells[i] = Cell::blank(st);
            }
            if self.cells[i].width == 2 && (i + 1 >= cols || self.cells[i + 1].width != 0) {
                let st = self.cells[i].style;
                self.cells[i] = Cell::blank(st);
            }
        }
    }

    /// 去掉行内所有空白尾格后的“有效长度”（不含样式判定）。
    pub fn content_len(&self) -> usize {
        let mut len = self.cells.len();
        while len > 0 && self.cells[len - 1].is_blank() {
            len -= 1;
        }
        len
    }

    // ── OSC 8 链接区间 ─────────────────────────────────────────────

    fn set_link_range(&mut self, from: usize, to: usize, uri: &str) {
        if from >= to {
            return;
        }
        self.clear_link_range(from, to);
        self.links.push(LinkSpan {
            start: from,
            end: to,
            uri: uri.to_string(),
        });
        self.links.sort_by_key(|s| s.start);
        self.merge_links();
    }

    pub fn clear_link_range(&mut self, from: usize, to: usize) {
        if from >= to {
            return;
        }
        let mut out: Vec<LinkSpan> = Vec::with_capacity(self.links.len() + 1);
        for span in self.links.drain(..) {
            if span.end <= from || span.start >= to {
                out.push(span);
                continue;
            }
            if span.start < from {
                out.push(LinkSpan {
                    start: span.start,
                    end: from,
                    uri: span.uri.clone(),
                });
            }
            if span.end > to {
                out.push(LinkSpan {
                    start: to,
                    end: span.end,
                    uri: span.uri,
                });
            }
        }
        self.links = out;
    }

    fn merge_links(&mut self) {
        let mut merged: Vec<LinkSpan> = Vec::with_capacity(self.links.len());
        for span in self.links.drain(..) {
            if let Some(last) = merged.last_mut() {
                if last.end == span.start && last.uri == span.uri {
                    last.end = span.end;
                    continue;
                }
            }
            merged.push(span);
        }
        self.links = merged;
    }

    fn shift_links_right(&mut self, col: usize, n: usize, right: usize) {
        let mut out: Vec<LinkSpan> = Vec::new();
        for span in self.links.drain(..) {
            let s = span.start.min(right + 1);
            let e = span.end.min(right + 1);
            if e <= col {
                out.push(LinkSpan {
                    start: s,
                    end: e,
                    uri: span.uri,
                });
            } else if s >= col {
                let ns = (s + n).min(right + 1);
                let ne = (e + n).min(right + 1);
                if ne > ns {
                    out.push(LinkSpan {
                        start: ns,
                        end: ne,
                        uri: span.uri,
                    });
                }
            } else {
                // 插入点把链接切断：左半段保留，右半段右移
                if col > s {
                    out.push(LinkSpan {
                        start: s,
                        end: col,
                        uri: span.uri.clone(),
                    });
                }
                let ns = (col + n).min(right + 1);
                let ne = (e + n).min(right + 1);
                if ne > ns {
                    out.push(LinkSpan {
                        start: ns,
                        end: ne,
                        uri: span.uri,
                    });
                }
            }
        }
        out.sort_by_key(|s| s.start);
        self.links = out;
        self.merge_links();
    }

    fn shift_links_left(&mut self, col: usize, n: usize, right: usize) {
        let mut out: Vec<LinkSpan> = Vec::new();
        for span in self.links.drain(..) {
            let s = span.start;
            let e = span.end;
            if e <= col {
                out.push(LinkSpan {
                    start: s,
                    end: e,
                    uri: span.uri,
                });
            } else if s >= col {
                let ns = s.saturating_sub(n).max(col);
                let ne = if e > right + 1 - n {
                    right + 1
                } else {
                    e - n
                };
                let ne = ne.min(right + 1);
                if ne > ns {
                    out.push(LinkSpan {
                        start: ns,
                        end: ne,
                        uri: span.uri,
                    });
                }
            } else {
                // 删除区间横跨链接左端：保留左侧 [s, col) 与右移后的右半段
                if col > s {
                    out.push(LinkSpan {
                        start: s,
                        end: col,
                        uri: span.uri.clone(),
                    });
                }
                let ns = col;
                let ne = if e > right + 1 - n {
                    right + 1
                } else {
                    e - n
                };
                if ne > ns {
                    out.push(LinkSpan {
                        start: ns,
                        end: ne,
                        uri: span.uri,
                    });
                }
            }
        }
        out.sort_by_key(|s| s.start);
        self.links = out;
        self.merge_links();
    }

    /// 查 `col` 列命中的链接 URI。
    pub fn link_at(&self, col: usize) -> Option<&str> {
        for span in &self.links {
            if col >= span.start && col < span.end {
                return Some(span.uri.as_str());
            }
        }
        None
    }

    // ── 文本提取 ───────────────────────────────────────────────────

    /// 生成整行快照文本：按列顺序输出基字符（宽字符一个码点占两列）及其附着码点；
    /// 空白格输出空格。按 grapheme 簇分组后的视觉宽度之和恒等于列数。
    pub fn snapshot_text(&self) -> String {
        let mut out = String::with_capacity(self.cells.len() + 8);
        for cell in &self.cells {
            self.push_cell_text(&mut out, cell);
        }
        out
    }

    fn push_cell_text(&self, out: &mut String, cell: &Cell) {
        if cell.width == 0 {
            return;
        }
        let ch = char::from_u32(cell.ch).unwrap_or('\u{FFFD}');
        out.push(ch);
        for &cp in &cell.combining {
            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
        }
    }

    /// 提取列区间 `[from, to)` 的文本（列落在宽字符续格时包含该宽字符）。
    pub fn text_range(&self, from: usize, to: usize) -> String {
        let cols = self.cells.len();
        let to = to.min(cols);
        if from >= to {
            return String::new();
        }
        let mut start = from;
        if start > 0 && self.cells[start].width == 0 && self.cells[start - 1].width == 2 {
            start -= 1;
        }
        let mut out = String::new();
        for col in start..to {
            let cell = &self.cells[col];
            if cell.width == 0 {
                continue;
            }
            self.push_cell_text(&mut out, cell);
        }
        out
    }

    /// 返回 `col` 所在逻辑字符（宽字符续格归到其首格）的基字符与组合字符。
    pub fn char_at(&self, col: usize) -> Option<(u32, &[u32], u64, usize)> {
        let cols = self.cells.len();
        if col >= cols {
            return None;
        }
        let base = if self.cells[col].width == 0 && col > 0 {
            col - 1
        } else {
            col
        };
        let cell = &self.cells[base];
        Some((cell.ch, &cell.combining, cell.style, base))
    }

    /// 去掉宽字符续格后的单元格序列（重排用）。
    pub fn logical_cells(&self) -> Vec<Cell> {
        self.cells
            .iter()
            .filter(|c| c.width != 0)
            .cloned()
            .collect()
    }
}

/// 逐码点计算一行文本的显示宽度之和（仅测试/自检用）。
pub fn display_width_of(text: &str) -> usize {
    text.chars().map(|c| wcwidth::width(c as u32) as usize).sum()
}

/// 一行空白快照（用于越界行查询）。
pub fn blank_row_snapshot(columns: usize) -> (String, Vec<u64>) {
    (
        " ".repeat(columns),
        vec![style::normal(); columns],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_and_snapshot_roundtrip() {
        let mut row = Row::new(6, style::normal());
        row.put_cell(0, 'a' as u32, 1, style::normal(), vec![], None);
        row.put_cell(1, 0x4E2D, 2, style::normal(), vec![], None);
        row.put_cell(4, 'b' as u32, 1, style::normal(), vec![0x0301], None);
        let text = row.snapshot_text();
        assert_eq!(text, "a中 b\u{0301} ");
        assert_eq!(display_width_of(&text), 6);
        assert_eq!(row.cells[2].width, 0);
    }

    #[test]
    fn overwriting_half_of_wide_char_clears_partner() {
        let mut row = Row::new(4, style::normal());
        row.put_cell(0, 0x4E2D, 2, style::normal(), vec![], None);
        row.put_cell(1, 'x' as u32, 1, style::normal(), vec![], None);
        assert_eq!(row.snapshot_text(), " x  ");
        assert_eq!(row.cells[0].width, 1);
        assert_eq!(row.cells[1].ch, 'x' as u32);

        row.put_cell(0, 'y' as u32, 1, style::normal(), vec![], None);
        assert_eq!(row.snapshot_text(), "yx  ");

        let mut row2 = Row::new(4, style::normal());
        row2.put_cell(1, 0x4E2D, 2, style::normal(), vec![], None);
        row2.put_cell(1, 'z' as u32, 1, style::normal(), vec![], None);
        assert_eq!(row2.snapshot_text(), " z  ");
        assert_eq!(row2.cells[2].width, 1);
    }

    #[test]
    fn link_range_merge_split_and_clear() {
        let mut row = Row::new(8, style::normal());
        for c in 0..3 {
            row.put_cell(c, 'a' as u32, 1, style::normal(), vec![], Some("http://x"));
        }
        assert_eq!(row.links.len(), 1);
        assert_eq!(row.link_at(2), Some("http://x"));
        row.put_cell(1, 'b' as u32, 1, style::normal(), vec![], None);
        assert_eq!(row.link_at(0), Some("http://x"));
        assert_eq!(row.link_at(1), None);
        assert_eq!(row.link_at(2), Some("http://x"));
        row.clear_link_range(0, 8);
        assert!(row.links.is_empty());
    }

    #[test]
    fn insert_and_delete_shift_cells_and_links() {
        let mut row = Row::new(6, style::normal());
        for i in 0..4 {
            row.put_cell(i, b'a' as u32 + i as u32, 1, style::normal(), vec![], Some("u"));
        }
        row.insert_blanks(1, 2, 5, style::normal());
        assert_eq!(row.text_range(0, 6), "a  bcd");
        row.delete_cells(1, 2, 5, style::normal());
        assert_eq!(row.text_range(0, 6), "abcd  ");
    }

    #[test]
    fn clear_range_clears_wrap_flag_only_for_full_row() {
        let mut row = Row::new(4, style::normal());
        row.wrapped = true;
        row.clear_range(0, 2, style::normal());
        assert!(row.wrapped);
        row.clear_range(0, 4, style::normal());
        assert!(!row.wrapped);
    }
}