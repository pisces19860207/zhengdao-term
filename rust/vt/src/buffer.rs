// 独立开发声明：本文件为本项目原创，按 VT 屏幕/回滚语义独立设计，不含任何第三方源码的拷贝。
//! 屏幕缓冲区：可见屏 + 回滚历史（环形上限）、滚动区、行插入/删除、含自动折行的 resize 重排。
//!
//! 外部行号约定（与视图层一致）：
//! - `y >= 0`：可见屏第 `y` 行（0 为屏幕顶行）；
//! - `y < 0`：回滚历史，`-1` 为紧邻屏幕顶行上方的那一行。

use std::collections::VecDeque;

use crate::row::{Cell, Row};
use crate::style;

/// resize 后光标的新位置（屏幕坐标）与是否应处于「待折行」状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorAfterResize {
    pub row: usize,
    pub col: usize,
    pub pending_wrap: bool,
}

pub struct Buffer {
    /// 回滚历史（仅主屏，队尾最靠近屏幕）。
    transcript: VecDeque<Row>,
    /// 可见屏。
    screen: VecDeque<Row>,
    /// 可见屏行数。
    rows: usize,
    /// 列数。
    columns: usize,
    /// 滚动区上边界（含，屏幕坐标）。
    pub scroll_top: usize,
    /// 滚动区下边界（含，屏幕坐标）。
    pub scroll_bottom: usize,
    /// 回滚历史上限；0 表示不留回滚（备用屏）。
    pub transcript_cap: usize,
}

impl Buffer {
    pub fn new(columns: usize, rows: usize, transcript_cap: usize, fill: u64) -> Buffer {
        let columns = columns.max(1);
        let rows = rows.max(1);
        let mut screen = VecDeque::with_capacity(rows);
        for _ in 0..rows {
            screen.push_back(Row::new(columns, fill));
        }
        Buffer {
            transcript: VecDeque::new(),
            screen,
            rows,
            columns,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            transcript_cap,
        }
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn transcript_len(&self) -> usize {
        self.transcript.len()
    }

    /// 可滚动内容总行数 = 回滚行数 + 可见屏行数。
    pub fn active_rows(&self) -> usize {
        self.transcript.len() + self.rows
    }

    pub fn scroll_region_full(&self) -> bool {
        self.scroll_top == 0 && self.scroll_bottom + 1 == self.rows
    }

    pub fn reset_scroll_region(&mut self) {
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
    }

    pub fn clear_transcript(&mut self) {
        self.transcript.clear();
    }

    /// 读可见屏第 `row` 行。
    pub fn screen_row(&self, row: usize) -> &Row {
        &self.screen[row]
    }

    /// 写可见屏第 `row` 行。
    pub fn screen_row_mut(&mut self, row: usize) -> &mut Row {
        &mut self.screen[row]
    }

    /// 按外部行号取行。
    pub fn external_row(&self, external: i32) -> Option<&Row> {
        if external >= 0 {
            self.screen.get(external as usize)
        } else {
            let back: usize = (-(external as i64)).try_into().ok()?;
            let len = self.transcript.len();
            if back == 0 || back > len {
                None
            } else {
                Some(&self.transcript[len - back])
            }
        }
    }

    /// 按外部行号取可变行引用。
    pub fn external_row_mut(&mut self, external: i32) -> Option<&mut Row> {
        if external >= 0 {
            self.screen.get_mut(external as usize)
        } else {
            let back: usize = (-(external as i64)).try_into().ok()?;
            let len = self.transcript.len();
            if back == 0 || back > len {
                None
            } else {
                self.transcript.get_mut(len - back)
            }
        }
    }

    /// 把可见屏内容整体清空为空白（不动回滚历史），恢复滚动区。
    pub fn clear_screen(&mut self, fill: u64) {
        for row in self.screen.iter_mut() {
            row.clear(fill);
        }
        self.reset_scroll_region();
    }

    /// 主屏回滚历史 + 可见屏全部清空为空行。
    pub fn clear_all(&mut self, fill: u64) {
        self.transcript.clear();
        self.clear_screen(fill);
    }

    /// 当前滚动区高度。
    pub fn region_height(&self) -> usize {
        self.scroll_bottom + 1 - self.scroll_top
    }

    /// 屏幕向上滚动（内容上移，顶部行离开滚动区）`n` 行。
    ///
    /// 满屏滚动且允许回滚（主屏）时，顶行进入回滚历史；局部滚动区不留历史。
    pub fn scroll_up(&mut self, n: usize, fill: u64) {
        if self.region_height() == 0 {
            return;
        }
        let n = n.min(self.region_height());
        let top = self.scroll_top;
        let bottom = self.scroll_bottom;
        let full = top == 0 && bottom + 1 == self.rows;
        for _ in 0..n {
            if full {
                if let Some(removed) = self.screen.pop_front() {
                    if self.transcript_cap > 0 {
                        self.transcript.push_back(removed);
                        while self.transcript.len() > self.transcript_cap {
                            self.transcript.pop_front();
                        }
                    }
                }
                self.screen.push_back(Row::new(self.columns, fill));
            } else {
                self.screen.remove(top);
                self.screen.insert(bottom, Row::new(self.columns, fill));
            }
        }
    }

    /// 屏幕向下滚动（内容下移，顶部空出）`n` 行。
    pub fn scroll_down(&mut self, n: usize, fill: u64) {
        if self.region_height() == 0 {
            return;
        }
        let n = n.min(self.region_height());
        let top = self.scroll_top;
        let bottom = self.scroll_bottom;
        for _ in 0..n {
            self.screen.insert(top, Row::new(self.columns, fill));
            self.screen.remove(bottom + 1);
        }
    }

    /// 在 `at` 行插入 `n` 条空白行（滚动区内下移），用于 IL。
    pub fn insert_lines(&mut self, at: usize, n: usize, fill: u64) {
        if at < self.scroll_top || at > self.scroll_bottom {
            return;
        }
        let bottom = self.scroll_bottom;
        let n = n.min(bottom - at + 1);
        for _ in 0..n {
            self.screen.remove(bottom);
            self.screen.insert(at, Row::new(self.columns, fill));
        }
    }

    /// 从 `at` 行起删除 `n` 行（滚动区内上移），用于 DL。
    pub fn delete_lines(&mut self, at: usize, n: usize, fill: u64) {
        if at < self.scroll_top || at > self.scroll_bottom {
            return;
        }
        let bottom = self.scroll_bottom;
        let n = n.min(bottom - at + 1);
        for _ in 0..n {
            self.screen.remove(at);
            self.screen.insert(bottom, Row::new(self.columns, fill));
        }
    }

    // ── resize ────────────────────────────────────────────────────

    /// 调整尺寸。
    ///
    /// - 主屏（`transcript_cap > 0`）：保留逻辑行并在新列宽下重排（reflow），
    ///   回滚历史参与重排；超出行数上限的内容从最旧处丢弃；
    /// - 备用屏（`transcript_cap == 0`）：不重排，逐行截断/补空白，行数截断/在底部补空行。
    ///
    /// `cursor` 为旧屏幕坐标（行, 列）。返回新光标位置。
    pub fn resize(
        &mut self,
        new_columns: usize,
        new_rows: usize,
        fill: u64,
        cursor: (usize, usize),
    ) -> CursorAfterResize {
        let new_columns = new_columns.max(1);
        let new_rows = new_rows.max(1);
        if new_columns == self.columns && new_rows == self.rows {
            return CursorAfterResize {
                row: cursor.0.min(new_rows - 1),
                col: cursor.1.min(new_columns - 1),
                pending_wrap: false,
            };
        }
        if self.transcript_cap == 0 {
            self.resize_simple(new_columns, new_rows, fill, cursor)
        } else if new_columns == self.columns {
            // 键盘弹出/收起只改行数：保持屏幕与回滚区的边界，收缩时顶部行进回滚，
            // 增高时底部补空行；不能把回滚区重新并回屏幕，否则反复 resize 会把旧 prompt 复制回来。
            self.resize_height(new_rows, fill, cursor)
        } else {
            self.reflow(new_columns, new_rows, fill, cursor)
        }
    }

    fn resize_height(
        &mut self,
        new_rows: usize,
        fill: u64,
        cursor: (usize, usize),
    ) -> CursorAfterResize {
        let (row, col, pending_wrap) = if cursor.1 >= self.columns {
            (cursor.0.min(self.rows - 1), self.columns - 1, true)
        } else {
            (cursor.0.min(self.rows - 1), cursor.1.min(self.columns - 1), false)
        };
        let new_cursor_row = if new_rows < self.rows {
            // 只把为了容纳光标/内容而必须离开顶部的行推入回滚。
            // 提示符在顶行、下方全是空白时，键盘弹出应只裁掉底部空行；
            // 若盲目把顶部整批行进回滚，反复开关键盘会把同一个提示符反复写入回滚历史。
            let last_nonblank = self
                .screen
                .iter()
                .rposition(|r| r.cells.iter().any(|c| !c.is_blank()));
            let used_rows = last_nonblank
                .map(|i| i + 1)
                .unwrap_or(0)
                .max(row + 1);
            let drop = used_rows.saturating_sub(new_rows);
            for _ in 0..drop {
                if let Some(r) = self.screen.pop_front() {
                    self.transcript.push_back(r);
                    while self.transcript.len() > self.transcript_cap {
                        self.transcript.pop_front();
                    }
                }
            }
            row.saturating_sub(drop).min(new_rows - 1)
        } else {
            for _ in self.rows..new_rows {
                self.screen.push_back(Row::new(self.columns, fill));
            }
            row.min(new_rows - 1)
        };
        while self.screen.len() < new_rows {
            self.screen.push_back(Row::new(self.columns, fill));
        }
        while self.screen.len() > new_rows {
            self.screen.pop_back();
        }
        self.rows = new_rows;
        self.reset_scroll_region();
        CursorAfterResize {
            row: new_cursor_row,
            col,
            pending_wrap,
        }
    }

    fn resize_simple(
        &mut self,
        new_columns: usize,
        new_rows: usize,
        fill: u64,
        cursor: (usize, usize),
    ) -> CursorAfterResize {
        for row in self.screen.iter_mut() {
            row.resize(new_columns, fill);
        }
        while self.screen.len() > new_rows {
            self.screen.pop_back();
        }
        while self.screen.len() < new_rows {
            self.screen.push_back(Row::new(new_columns, fill));
        }
        self.columns = new_columns;
        self.rows = new_rows;
        self.reset_scroll_region();
        CursorAfterResize {
            row: cursor.0.min(new_rows - 1),
            col: cursor.1.min(new_columns - 1),
            pending_wrap: false,
        }
    }

    fn reflow(
        &mut self,
        new_columns: usize,
        new_rows: usize,
        fill: u64,
        cursor: (usize, usize),
    ) -> CursorAfterResize {
        let old_transcript = self.transcript.len();
        let normal = style::normal();
        let cursor_abs = old_transcript + cursor.0.min(self.rows - 1);
        let cursor_old_col = cursor.1.min(self.columns);

        // 全部行（回滚 + 屏幕）按逻辑行分组。
        let all: Vec<Row> = self
            .transcript
            .iter()
            .cloned()
            .chain(self.screen.iter().cloned())
            .collect();

        let mut out_rows: Vec<Row> = Vec::new();
        let mut cursor_new: Option<(usize, usize, bool)> = None;

        let mut i = 0usize;
        while i < all.len() {
            // 归组：连续 wrapped 行属于同一逻辑行。
            let start = i;
            let mut end = i;
            while all[end].wrapped && end + 1 < all.len() {
                end += 1;
            }
            // 逻辑行的单元格序列（去续格）。
            let mut cells: Vec<Cell> = Vec::new();
            let mut cursor_cell_idx: Option<usize> = None;
            for r in start..=end {
                let row = &all[r];
                if r == cursor_abs {
                    // 光标所在行之前（含）的单元格数
                    let mut before = 0usize;
                    for c in 0..cursor_old_col.min(row.cells.len()) {
                        if row.cells[c].width != 0 {
                            before += 1;
                        }
                    }
                    cursor_cell_idx = Some(cells.len() + before);
                }
                for cell in row.cells.iter() {
                    if cell.width != 0 {
                        cells.push(cell.clone());
                    }
                }
            }
            // 逻辑行末尾的默认空白格不参与重排。
            while let Some(last) = cells.last() {
                if last.is_blank() && last.style == normal {
                    cells.pop();
                } else {
                    break;
                }
            }
            let is_cursor_line = cursor_abs >= start && cursor_abs <= end;
            if let Some(idx) = cursor_cell_idx {
                if idx > cells.len() {
                    cursor_cell_idx = Some(cells.len());
                }
            }

            // 按新列宽铺设。
            let mut cur = Row::new(new_columns, fill);
            let mut cur_fill = 0usize;
            for (idx, cell) in cells.iter().enumerate() {
                if is_cursor_line && cursor_cell_idx == Some(idx) && cursor_new.is_none() {
                    cursor_new = Some((out_rows.len(), cur_fill, false));
                }
                let w = cell.width as usize;
                if cur_fill + w > new_columns {
                    cur.wrapped = true;
                    out_rows.push(cur);
                    cur = Row::new(new_columns, fill);
                    cur_fill = 0;
                }
                cur.cells[cur_fill] = cell.clone();
                if w == 2 && cur_fill + 1 < new_columns {
                    cur.cells[cur_fill + 1] = Cell::continuation(cell.style);
                }
                cur_fill += w;
            }
            if is_cursor_line && cursor_cell_idx == Some(cells.len()) && cursor_new.is_none() {
                let row_idx = out_rows.len();
                if cur_fill >= new_columns {
                    // 恰好顶到行尾：光标停在末列且处于「待折行」状态。
                    cursor_new = Some((row_idx, new_columns - 1, true));
                } else {
                    cursor_new = Some((row_idx, cur_fill, false));
                }
            }
            out_rows.push(cur);
            i = end + 1;
        }

        let (mut c_row, c_col, c_pending) = cursor_new.unwrap_or((0, 0, false));

        // 只保留最后 new_rows 行作为屏幕，其余进入回滚（不超过上限）。
        let total = out_rows.len();
        let drop_front = if total > new_rows {
            let want_transcript = total - new_rows;
            let keep_transcript = want_transcript.min(self.transcript_cap);
            total - keep_transcript - new_rows
        } else {
            0
        };
        let remaining: Vec<Row> = out_rows.into_iter().skip(drop_front).collect();
        let transcript_len = remaining.len().saturating_sub(new_rows).min(self.transcript_cap);
        let mut it = remaining.into_iter();
        let mut new_transcript: VecDeque<Row> = VecDeque::with_capacity(transcript_len);
        for _ in 0..transcript_len {
            if let Some(r) = it.next() {
                new_transcript.push_back(r);
            }
        }
        let mut new_screen: VecDeque<Row> = it.collect();
        while new_screen.len() < new_rows {
            new_screen.push_back(Row::new(new_columns, fill));
        }
        while new_screen.len() > new_rows {
            new_screen.pop_back();
        }
        // 光标行换算到新屏幕坐标。
        if drop_front > 0 {
            c_row = c_row.saturating_sub(drop_front);
        }
        let new_cursor_row = c_row.saturating_sub(transcript_len).min(new_rows - 1);
        let new_cursor_col = if c_pending {
            new_columns - 1
        } else {
            c_col.min(new_columns - 1)
        };

        self.transcript = new_transcript;
        self.screen = new_screen;
        self.columns = new_columns;
        self.rows = new_rows;
        self.reset_scroll_region();
        CursorAfterResize {
            row: new_cursor_row,
            col: new_cursor_col,
            pending_wrap: c_pending,
        }
    }

    /// 在当前屏幕坐标 `(row, col)` 处取行快照文本（仅测试辅助）。
    #[cfg(test)]
    pub fn screen_text(&self) -> Vec<String> {
        self.screen
            .iter()
            .map(|r| r.snapshot_text().trim_end().to_string())
            .collect()
    }

    /// 回滚历史文本（仅测试辅助）。
    #[cfg(test)]
    pub fn transcript_text(&self) -> Vec<String> {
        self.transcript
            .iter()
            .map(|r| r.snapshot_text().trim_end().to_string())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_str(row: &mut Row, col: usize, s: &str, st: u64) -> usize {
        let mut c = col;
        for ch in s.chars() {
            let w = crate::wcwidth::width(ch as u32) as u8;
            if w == 0 {
                row.append_combining(c.saturating_sub(1), ch as u32);
                continue;
            }
            row.put_cell(c, ch as u32, w, st, vec![], None);
            c += w as usize;
        }
        c
    }

    #[test]
    fn scroll_up_full_screen_pushes_transcript_with_cap() {
        let mut b = Buffer::new(4, 3, 2, style::normal());
        for i in 0..3 {
            let r = b.screen_row_mut(i);
            write_str(r, 0, &format!("L{i}"), style::normal());
        }
        b.scroll_up(2, style::normal());
        assert_eq!(b.screen_text(), vec!["L2", "", ""]);
        assert_eq!(b.transcript_text(), vec!["L0", "L1"]);
        b.scroll_up(1, style::normal());
        assert_eq!(b.transcript_len(), 2);
        assert_eq!(b.transcript_text(), vec!["L1", "L2"]);
        assert_eq!(b.external_row(-1).unwrap().snapshot_text().trim_end(), "L2");
        assert_eq!(b.external_row(0).unwrap().snapshot_text().trim_end(), "");
        assert_eq!(b.screen_text(), vec!["", "", ""]);
    }

    #[test]
    fn partial_region_scroll_keeps_outside_and_no_transcript() {
        let mut b = Buffer::new(4, 4, 10, style::normal());
        for i in 0..4 {
            let r = b.screen_row_mut(i);
            write_str(r, 0, &format!("R{i}"), style::normal());
        }
        b.scroll_top = 1;
        b.scroll_bottom = 2;
        b.scroll_up(1, style::normal());
        assert_eq!(b.screen_text(), vec!["R0", "R2", "", "R3"]);
        assert_eq!(b.transcript_len(), 0);
        b.scroll_down(1, style::normal());
        assert_eq!(b.screen_text(), vec!["R0", "", "R2", "R3"]);
    }

    #[test]
    fn insert_and_delete_lines_in_region() {
        let mut b = Buffer::new(4, 4, 10, style::normal());
        for i in 0..4 {
            let r = b.screen_row_mut(i);
            write_str(r, 0, &format!("R{i}"), style::normal());
        }
        b.scroll_top = 1;
        b.scroll_bottom = 3;
        b.insert_lines(1, 1, style::normal());
        assert_eq!(b.screen_text(), vec!["R0", "", "R1", "R2"]);
        b.delete_lines(1, 2, style::normal());
        assert_eq!(b.screen_text(), vec!["R0", "R2", "", ""]);
    }

    #[test]
    fn reflow_when_columns_shrink_and_grow() {
        // 5 列，一行 "abcdefgh" 折成两行： "abcde"(wrapped) + "fgh"
        let mut b = Buffer::new(5, 4, 10, style::normal());
        {
            let r = b.screen_row_mut(0);
            write_str(r, 0, "abcde", style::normal());
            r.wrapped = true;
        }
        {
            let r = b.screen_row_mut(1);
            write_str(r, 0, "fgh", style::normal());
        }
        // 光标在 "fgh" 之后（第 1 行第 3 列）
        let c = b.resize(3, 6, style::normal(), (1, 3));
        // 逻辑行 "abcdefgh" 在 3 列下：abc / def / gh
        assert_eq!(b.screen_text(), vec!["abc", "def", "gh", "", "", ""]);
        assert_eq!(c, CursorAfterResize { row: 2, col: 2, pending_wrap: false });
        assert!(b.screen_row(0).wrapped);
        assert!(b.screen_row(1).wrapped);
        assert!(!b.screen_row(2).wrapped);
        // 再扩到 10 列：并回一行
        let c = b.resize(10, 6, style::normal(), (c.row, c.col));
        assert_eq!(b.screen_text(), vec!["abcdefgh", "", "", "", "", ""]);
        assert_eq!(c, CursorAfterResize { row: 0, col: 8, pending_wrap: false });
    }

    #[test]
    fn reflow_moves_excess_lines_into_transcript() {
        // 6 列 2 行里写入逻辑行 "abcdefgh"：占 6 列 + 折到第 2 行 "gh"。
        let mut b = Buffer::new(6, 2, 10, style::normal());
        {
            let r = b.screen_row_mut(0);
            write_str(r, 0, "abcdef", style::normal());
            r.wrapped = true;
        }
        write_str(b.screen_row_mut(1), 0, "gh", style::normal());
        // 缩到 4 列 2 行：8 格在 4 列下恰占 2 行：abcd / efgh（无回滚）。
        // 光标在旧第 2 行第 2 列（"gh" 之后、第 1 行末尾）：即内容末尾。
        let c = b.resize(4, 2, style::normal(), (1, 2));
        assert_eq!(b.screen_text(), vec!["abcd", "efgh"]);
        assert_eq!(b.transcript_len(), 0);
        assert_eq!(
            c,
            CursorAfterResize {
                row: 1,
                col: 3,
                pending_wrap: true
            }
        );
        // 再缩到 2 列 2 行：4 行内容，前两行进回滚、后两行留在屏幕。
        let c = b.resize(2, 2, style::normal(), (c.row, 4));
        assert_eq!(b.screen_text(), vec!["ef", "gh"]);
        assert_eq!(b.transcript_text(), vec!["ab", "cd"]);
        assert!(b.transcript_len() <= 10);
        assert_eq!(
            c,
            CursorAfterResize {
                row: 1,
                col: 1,
                pending_wrap: true
            }
        );
    }

    #[test]
    fn reflow_wide_char_at_boundary_wraps_to_next_row() {
        // 列宽 3：宽字符宽 2，第二个宽字符放不下则整体换行
        let mut b = Buffer::new(4, 3, 10, style::normal());
        {
            let r = b.screen_row_mut(0);
            write_str(r, 0, "a中b", style::normal());
        }
        let c = b.resize(3, 4, style::normal(), (0, 4));
        assert_eq!(b.screen_text(), vec!["a中", "b", "", ""]);
        assert_eq!(c, CursorAfterResize { row: 1, col: 1, pending_wrap: false });
    }

    #[test]
    fn height_only_resize_keeps_scrollback_boundary_and_does_not_duplicate_prompt() {
        let mut b = Buffer::new(5, 4, 10, style::normal());
        write_str(b.screen_row_mut(0), 0, "root#", style::normal());
        // 键盘弹出：顶行是当前提示符、下方全是空行；只裁底部空行，不能把提示符推进回滚。
        let c = b.resize(5, 2, style::normal(), (0, 5));
        assert_eq!(b.screen_text(), vec!["root#", ""]);
        assert_eq!(b.transcript_text(), Vec::<String>::new());
        assert_eq!(
            c,
            CursorAfterResize {
                row: 0,
                col: 4,
                pending_wrap: true
            }
        );
        // shell 收到 SIGWINCH 后在当前光标行重画同一提示符，再反复开关键盘。
        for _ in 0..5 {
            write_str(b.screen_row_mut(0), 0, "root#", style::normal());
            let c = b.resize(5, 4, style::normal(), (0, 5));
            assert_eq!(b.screen_text(), vec!["root#", "", "", ""]);
            assert_eq!(b.transcript_text(), Vec::<String>::new());
            assert_eq!(c.row, 0);
            let c = b.resize(5, 2, style::normal(), (0, 5));
            assert_eq!(b.screen_text(), vec!["root#", ""]);
            assert_eq!(b.transcript_text(), Vec::<String>::new());
            assert_eq!(c.row, 0);
        }
    }

    #[test]
    fn height_only_shrink_drops_top_only_to_keep_cursor_visible() {
        // 内容占到第 6 行，光标在第 3 行；缩到 4 行时只把顶部 2 行推进回滚，
        // 光标下方仍在可见区内的内容不能因盲目裁顶而丢失。
        let mut b = Buffer::new(4, 8, 10, style::normal());
        for i in 0..6 {
            write_str(b.screen_row_mut(i), 0, &format!("R{i}"), style::normal());
        }
        let c = b.resize(4, 4, style::normal(), (2, 2));
        assert_eq!(b.transcript_text(), vec!["R0", "R1"]);
        assert_eq!(b.screen_text(), vec!["R2", "R3", "R4", "R5"]);
        assert_eq!(c, CursorAfterResize { row: 0, col: 2, pending_wrap: false });
    }

    #[test]
    fn height_only_shrink_keeps_bottom_lines_and_grow_adds_blank_rows() {
        let mut b = Buffer::new(4, 4, 10, style::normal());
        for i in 0..4 {
            write_str(b.screen_row_mut(i), 0, &format!("R{i}"), style::normal());
        }
        let c = b.resize(4, 2, style::normal(), (3, 2));
        assert_eq!(b.screen_text(), vec!["R2", "R3"]);
        assert_eq!(b.transcript_text(), vec!["R0", "R1"]);
        assert_eq!(c, CursorAfterResize { row: 1, col: 2, pending_wrap: false });
        let c = b.resize(4, 4, style::normal(), (c.row, c.col));
        assert_eq!(b.screen_text(), vec!["R2", "R3", "", ""]);
        assert_eq!(b.transcript_text(), vec!["R0", "R1"]);
        assert_eq!(c, CursorAfterResize { row: 1, col: 2, pending_wrap: false });
    }

    #[test]
    fn alt_screen_resize_is_simple_no_reflow() {
        let mut b = Buffer::new(5, 3, 0, style::normal());
        write_str(b.screen_row_mut(0), 0, "abcde", style::normal());
        b.screen_row_mut(0).wrapped = true;
        write_str(b.screen_row_mut(1), 0, "fgh", style::normal());
        let c = b.resize(8, 2, style::normal(), (1, 2));
        assert_eq!(b.screen_text(), vec!["abcde", "fgh"]);
        assert_eq!(b.transcript_len(), 0);
        assert_eq!(c, CursorAfterResize { row: 1, col: 2, pending_wrap: false });
    }
}