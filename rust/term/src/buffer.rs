// 本文件移植自 Termux terminal-emulator 的 TerminalBuffer.java（Apache-2.0，v0.119.0-beta.3），
// 并保留证道补丁：OSC 8 链接登记（循环缓冲语义、跨度超限由调用方拦截）、选区列边界安全。
//! 环形行缓冲：可见屏幕 + 回滚历史（后进先出环形）、滚动区、块拷贝/填充、resize 重排、
//! 文本提取（整屏/选区/词/链接）。

use crate::row::Row;
use crate::style::{self, NORMAL};
use crate::wcwidth;

pub struct Buffer {
    pub(crate) lines: Vec<Option<Row>>,
    pub(crate) total_rows: usize,
    pub(crate) screen_rows: usize,
    pub(crate) columns: usize,
    active_transcript_rows: usize,
    screen_first_row: usize,
}

/// 一行的只读快照（渲染/选区桥给 Java 用的数据形状）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowSnapshot {
    /// 行文本（按字符顺序；宽字符 1 字符占 2 列，组合字符紧跟基字符）。
    pub text: String,
    /// 每显示列的样式（长度 = columns）。
    pub styles: Vec<u64>,
    /// OSC 8 链接区间：(起始列, 结束列不含, URI)。
    pub links: Vec<(usize, usize, String)>,
}

impl Buffer {
    /// 新建缓冲：`total_rows` 是含可见屏在内的环形容量（主屏 = 回滚设置值，副屏 = rows）。
    pub fn new(columns: usize, total_rows: usize, screen_rows: usize) -> Self {
        let mut buf = Buffer {
            lines: vec![None; total_rows],
            total_rows,
            screen_rows,
            columns,
            active_transcript_rows: 0,
            screen_first_row: 0,
        };
        buf.block_set(0, 0, columns, screen_rows, ' ' as u32, NORMAL);
        buf
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn screen_rows(&self) -> usize {
        self.screen_rows
    }

    pub fn total_rows(&self) -> usize {
        self.total_rows
    }

    pub fn active_transcript_rows(&self) -> usize {
        self.active_transcript_rows
    }

    pub fn active_rows(&self) -> usize {
        self.active_transcript_rows + self.screen_rows
    }

    /// 取某外部行（可为回滚区负数）的只读快照；越界/未分配行返回全空格 + 样式 0（与旧 Java 行为一致）。
    pub fn snapshot_row(&self, external_row: i32) -> RowSnapshot {
        let blank = || RowSnapshot {
            text: " ".repeat(self.columns),
            styles: vec![0u64; self.columns],
            links: Vec::new(),
        };
        if external_row < -(self.active_transcript_rows as i32)
            || external_row >= self.screen_rows as i32
        {
            return blank();
        }
        let internal = self.external_to_internal_row(external_row);
        match self.lines.get(internal).and_then(|o| o.as_ref()) {
            Some(row) => RowSnapshot {
                text: row.chars().iter().collect(),
                styles: row.styles.clone(),
                links: row
                    .links()
                    .iter()
                    .map(|l| (l.start, l.end, l.uri.clone()))
                    .collect(),
            },
            None => blank(),
        }
    }

    pub fn get_transcript_text(&self) -> String {
        self.selected_text(
            0,
            -(self.active_transcript_rows as i32),
            self.columns as i32,
            self.screen_rows as i32,
            true,
            false,
        )
        .trim()
        .to_string()
    }

    pub fn get_transcript_text_without_joined_lines(&self) -> String {
        self.selected_text(
            0,
            -(self.active_transcript_rows as i32),
            self.columns as i32,
            self.screen_rows as i32,
            false,
            false,
        )
        .trim()
        .to_string()
    }

    pub fn get_transcript_text_with_full_lines_joined(&self) -> String {
        self.selected_text(
            0,
            -(self.active_transcript_rows as i32),
            self.columns as i32,
            self.screen_rows as i32,
            true,
            true,
        )
        .trim()
        .to_string()
    }

    pub fn get_selected_text(
        &self,
        sel_x1: i32,
        sel_y1: i32,
        sel_x2: i32,
        sel_y2: i32,
    ) -> String {
        self.selected_text(sel_x1, sel_y1, sel_x2, sel_y2, true, false)
    }

    pub fn selected_text(
        &self,
        sel_x1: i32,
        mut sel_y1: i32,
        sel_x2: i32,
        mut sel_y2: i32,
        join_back_lines: bool,
        join_full_lines: bool,
    ) -> String {
        let columns = self.columns as i32;
        let active = self.active_transcript_rows as i32;
        let screen_rows = self.screen_rows as i32;
        if sel_y1 < -active {
            sel_y1 = -active;
        }
        if sel_y2 >= screen_rows {
            sel_y2 = screen_rows - 1;
        }
        let mut builder = String::new();
        if sel_y1 > sel_y2 {
            return builder;
        }
        for row in sel_y1..=sel_y2 {
            let x1 = if row == sel_y1 { sel_x1.max(0) } else { 0 };
            let mut x2 = if row == sel_y2 {
                (sel_x2 + 1).min(columns)
            } else {
                columns
            };
            if x2 < 0 {
                x2 = 0;
            }
            let internal = self.external_to_internal_row(row);
            let temp;
            let line = match self.lines.get(internal).and_then(|o| o.as_ref()) {
                Some(r) => r,
                None => {
                    temp = Row::blank(self.columns);
                    &temp
                }
            };
            let x1_index = line.find_start_of_column(x1 as usize);
            let mut x2_index = if (x2 as usize) < self.columns {
                line.find_start_of_column(x2 as usize)
            } else {
                line.space_used()
            };
            if x2_index == x1_index {
                // 选中了宽字符起点：补上该宽字符
                x2_index = line.find_start_of_column((x2 + 1) as usize);
            }
            let text = line.chars();
            let mut last_printing_char_index: i32 = -1;
            let row_line_wrap = self.get_line_wrap(row);
            if row_line_wrap && x2 == columns {
                // 折行且选到行尾：不丢尾部空格
                last_printing_char_index = x2_index as i32 - 1;
            } else {
                let mut i = x1_index;
                while i < x2_index && i < text.len() {
                    if text[i] != ' ' {
                        last_printing_char_index = i as i32;
                    }
                    i += 1;
                }
            }
            let len = last_printing_char_index - x1_index as i32 + 1;
            if last_printing_char_index != -1 && len > 0 {
                let end = (x1_index as i32 + len) as usize;
                let end = end.min(text.len());
                if x1_index < end {
                    builder.extend(&text[x1_index..end]);
                }
            }
            let line_fills_width =
                x2_index > 0 && last_printing_char_index == x2_index as i32 - 1;
            if (!join_back_lines || !row_line_wrap)
                && (!join_full_lines || !line_fills_width)
                && row < sel_y2
                && row < screen_rows - 1
            {
                builder.push('\n');
            }
        }
        builder
    }

    pub fn get_word_at_location(&self, x: i32, y: i32) -> String {
        let screen_rows = self.screen_rows as i32;
        let mut y1 = y;
        let mut y2 = y;
        while y1 > 0
            && !self
                .selected_text(0, y1 - 1, self.columns as i32, y, true, true)
                .contains('\n')
        {
            y1 -= 1;
        }
        while y2 < screen_rows
            && !self
                .selected_text(0, y, self.columns as i32, y2 + 1, true, true)
                .contains('\n')
        {
            y2 += 1;
        }
        let text = self.selected_text(0, y1, self.columns as i32, y2, true, true);
        let chars: Vec<char> = text.chars().collect();
        let text_offset = ((y - y1) * self.columns as i32 + x).max(0) as usize;
        if text_offset >= chars.len() {
            return String::new();
        }
        let mut x1: i32 = -1;
        for i in (0..=text_offset.min(chars.len() - 1)).rev() {
            if chars[i] == ' ' {
                x1 = i as i32;
                break;
            }
        }
        let mut x2: i32 = chars.len() as i32;
        for (i, c) in chars.iter().enumerate().skip(text_offset) {
            if *c == ' ' {
                x2 = i as i32;
                break;
            }
        }
        if x1 == x2 {
            return String::new();
        }
        let start = (x1 + 1).max(0) as usize;
        let end = x2.max(0) as usize;
        if start >= end || start >= chars.len() {
            return String::new();
        }
        chars[start..end.min(chars.len())].iter().collect()
    }

    /// 外部行号（-active_transcript_rows ..= screen_rows-1）→ 环形缓冲内部下标。
    pub fn external_to_internal_row(&self, external_row: i32) -> usize {
        assert!(
            external_row >= -(self.active_transcript_rows as i32)
                && external_row <= self.screen_rows as i32,
            "extRow={external_row}, mScreenRows={}, mActiveTranscriptRows={}",
            self.screen_rows,
            self.active_transcript_rows
        );
        let internal = self.screen_first_row as i32 + external_row;
        if internal < 0 {
            (self.total_rows as i32 + internal) as usize
        } else {
            (internal as usize) % self.total_rows
        }
    }

    pub fn set_line_wrap(&mut self, row: i32) {
        let internal = self.external_to_internal_row(row);
        if self.lines.get(internal).map_or(true, |o| o.is_none()) {
            if internal < self.lines.len() {
                self.lines[internal] = Some(Row::new(self.columns, NORMAL));
            }
        }
        if let Some(Some(line)) = self.lines.get_mut(internal) {
            line.line_wrap = true;
        }
    }

    pub fn get_line_wrap(&self, row: i32) -> bool {
        let internal = self.external_to_internal_row(row);
        self.lines
            .get(internal)
            .and_then(|o| o.as_ref())
            .map_or(false, |l| l.line_wrap)
    }

    pub fn clear_line_wrap(&mut self, row: i32) {
        let internal = self.external_to_internal_row(row);
        if let Some(Some(line)) = self.lines.get_mut(internal) {
            line.line_wrap = false;
        }
    }

    // ── OSC 8 超链接 ──

    /// 登记一条链接区间（内部行号；支持循环缓冲绕回，调用方保证跨度 < total_rows）。
    pub fn set_link(
        &mut self,
        start_internal_row: usize,
        start_column: usize,
        end_internal_row: usize,
        end_column: usize,
        uri: &str,
    ) {
        if uri.is_empty() {
            return;
        }
        let total = self.total_rows;
        let start = start_internal_row.min(total - 1);
        let end = end_internal_row.min(total - 1);
        let span = (end + total - start) % total;
        for i in 0..=span {
            let r = (start + i) % total;
            if let Some(Some(line)) = self.lines.get_mut(r) {
                let s = if i == 0 { start_column } else { 0 };
                let e = if i == span {
                    end_column
                } else {
                    self.columns
                };
                line.set_link(s, e, uri);
            }
        }
    }

    /// 查屏幕行 `screen_row`、列 `column` 的链接（无则 None）。
    pub fn get_link_at(&self, screen_row: i32, column: usize) -> Option<&str> {
        if screen_row < 0 || screen_row >= self.screen_rows as i32 {
            return None;
        }
        let internal = self.external_to_internal_row(screen_row);
        self.lines
            .get(internal)
            .and_then(|o| o.as_ref())
            .and_then(|l| l.get_link_at(column))
    }

    /// 调整屏幕尺寸（列数变化时重排回滚区；行数变化时按边距平移）。
    pub fn resize(
        &mut self,
        new_columns: usize,
        new_rows: usize,
        new_total_rows: usize,
        cursor: &mut [i32; 2],
        current_style: u64,
        alt_screen: bool,
    ) {
        if new_columns == self.columns && new_rows <= self.total_rows {
            // 快速路径：仅行数变化
            let mut shift_down = self.screen_rows as i32 - new_rows as i32;
            if shift_down > 0 && shift_down < self.screen_rows as i32 {
                // 收缩：先看光标下方是否有空白行可跳过
                let mut i = self.screen_rows as i32 - 1;
                while i > 0 {
                    if cursor[1] >= i {
                        break;
                    }
                    let r = self.external_to_internal_row(i);
                    let blank = self
                        .lines
                        .get(r)
                        .map_or(true, |o| o.as_ref().map_or(true, |row| row.is_blank()));
                    if blank {
                        shift_down -= 1;
                        if shift_down == 0 {
                            break;
                        }
                    }
                    i -= 1;
                }
            } else if shift_down < 0 {
                // 扩张：只有存在回滚可显示时才上移
                let actual_shift = shift_down.max(-(self.active_transcript_rows as i32));
                if shift_down != actual_shift {
                    let count = actual_shift - shift_down;
                    for i in 0..count {
                        let r = (self.screen_first_row + self.screen_rows + i as usize)
                            % self.total_rows;
                        self.allocate_full_line_if_necessary(r).clear(current_style);
                    }
                    shift_down = actual_shift;
                }
            }
            let sf = self.screen_first_row as i32 + shift_down;
            self.screen_first_row = if sf < 0 {
                (sf + self.total_rows as i32) as usize
            } else {
                (sf as usize) % self.total_rows
            };
            self.total_rows = new_total_rows;
            self.active_transcript_rows = if alt_screen {
                0
            } else {
                (self.active_transcript_rows as i32 + shift_down).max(0) as usize
            };
            cursor[1] -= shift_down;
            self.screen_rows = new_rows;
        } else {
            // 慢速路径：列数变化或扩容，逐字符重排
            let old_lines = std::mem::replace(
                &mut self.lines,
                (0..new_total_rows)
                    .map(|_| Some(Row::new(new_columns, current_style)))
                    .collect(),
            );
            let old_active = self.active_transcript_rows;
            let old_first = self.screen_first_row;
            let old_rows = self.screen_rows;
            let old_total = self.total_rows;

            self.total_rows = new_total_rows;
            self.screen_rows = new_rows;
            self.active_transcript_rows = 0;
            self.screen_first_row = 0;
            self.columns = new_columns;

            let mut new_cursor_row: i32 = -1;
            let mut new_cursor_col: i32 = -1;
            let old_cursor_row = cursor[1];
            let old_cursor_col = cursor[0];
            let mut new_cursor_placed = false;

            let mut current_output_row: i32 = 0;
            let mut current_output_col: i32 = 0;
            let mut skipped_blank_lines: i32 = 0;

            for external_old_row in -(old_active as i32)..(old_rows as i32) {
                let mut internal_old = old_first as i32 + external_old_row;
                if internal_old < 0 {
                    internal_old += old_total as i32;
                }
                let internal_old = (internal_old as usize) % old_total;
                let old_line = old_lines.get(internal_old).and_then(|o| o.as_ref());
                let cursor_at_this_row = external_old_row == old_cursor_row;
                let old_line = match old_line {
                    None => {
                        skipped_blank_lines += 1;
                        continue;
                    }
                    Some(l) => l,
                };
                if !(!new_cursor_placed && cursor_at_this_row) && old_line.is_blank() {
                    skipped_blank_lines += 1;
                    continue;
                }
                if skipped_blank_lines > 0 {
                    for _ in 0..skipped_blank_lines {
                        if current_output_row == self.screen_rows as i32 - 1 {
                            self.scroll_down_one_line(0, self.screen_rows, current_style);
                        } else {
                            current_output_row += 1;
                        }
                        current_output_col = 0;
                    }
                    skipped_blank_lines = 0;
                }

                let mut last_non_space_index = 0usize;
                let mut just_to_cursor = false;
                if cursor_at_this_row || old_line.line_wrap {
                    last_non_space_index = old_line.space_used();
                    if cursor_at_this_row {
                        just_to_cursor = true;
                    }
                } else {
                    for i in 0..old_line.space_used() {
                        if old_line.chars().get(i).copied().unwrap_or(' ') != ' ' {
                            last_non_space_index = i + 1;
                        }
                    }
                }

                let mut current_old_col: i32 = 0;
                let mut style_at_col: u64 = 0;
                let chars = old_line.chars();
                let mut i = 0usize;
                while i < last_non_space_index && i < chars.len() {
                    let c = chars[i];
                    i += 1;
                    let code_point = c as u32;
                    let display_width = wcwidth::width(code_point);
                    if display_width > 0 {
                        style_at_col =
                            old_line.get_style(current_old_col.max(0) as usize);
                    }
                    // 需要换行时先换行
                    if current_output_col + display_width > self.columns as i32 {
                        self.set_line_wrap(current_output_row);
                        if current_output_row == self.screen_rows as i32 - 1 {
                            if new_cursor_placed {
                                new_cursor_row -= 1;
                            }
                            self.scroll_down_one_line(0, self.screen_rows, current_style);
                        } else {
                            current_output_row += 1;
                        }
                        current_output_col = 0;
                    }
                    let offset_due_to_combining =
                        if display_width <= 0 && current_output_col > 0 {
                            1
                        } else {
                            0
                        };
                    let output_column = (current_output_col - offset_due_to_combining).max(0);
                    self.set_char(
                        output_column as usize,
                        current_output_row.max(0) as usize,
                        code_point,
                        style_at_col,
                    );

                    if display_width > 0 {
                        if old_cursor_row == external_old_row
                            && old_cursor_col == current_old_col
                        {
                            new_cursor_col = current_output_col;
                            new_cursor_row = current_output_row;
                            new_cursor_placed = true;
                        }
                        current_old_col += display_width;
                        current_output_col += display_width;
                        if just_to_cursor && new_cursor_placed {
                            break;
                        }
                    }
                }
                // 旧行复制完：若旧行未折行，补一次换行
                if external_old_row != old_rows as i32 - 1 && !old_line.line_wrap {
                    if current_output_row == self.screen_rows as i32 - 1 {
                        if new_cursor_placed {
                            new_cursor_row -= 1;
                        }
                        self.scroll_down_one_line(0, self.screen_rows, current_style);
                    } else {
                        current_output_row += 1;
                    }
                    current_output_col = 0;
                }
            }

            cursor[0] = new_cursor_col;
            cursor[1] = new_cursor_row;
        }

        // 光标滚出屏幕：归零
        if cursor[0] < 0 || cursor[1] < 0 {
            cursor[0] = 0;
            cursor[1] = 0;
        }
    }

    fn block_copy_lines_down(&mut self, src_internal: usize, len: usize) {
        if len == 0 {
            return;
        }
        let total = self.total_rows;
        let start = len - 1;
        let overwritten = self.lines[(src_internal + start + 1) % total].take();
        for i in (0..=start).rev() {
            let from = (src_internal + i) % total;
            let to = (src_internal + i + 1) % total;
            self.lines[to] = self.lines[from].take();
        }
        self.lines[src_internal % total] = overwritten;
    }

    /// 把 `[top_margin, bottom_margin)` 区域整体上滚一行（新行在底边露出，样式 style）。
    pub fn scroll_down_one_line(&mut self, top_margin: usize, bottom_margin: usize, style: u64) {
        assert!(
            !(top_margin > bottom_margin.saturating_sub(1)
                || top_margin >= self.screen_rows
                || bottom_margin > self.screen_rows),
            "topMargin={top_margin}, bottomMargin={bottom_margin}, mScreenRows={}",
            self.screen_rows
        );
        // 固定不滚动的顶部行整体下移一格保持原位
        self.block_copy_lines_down(self.screen_first_row, top_margin);
        // 固定不滚动的底部行整体下移一格保持原位
        let bottom_internal = self.external_to_internal_row(bottom_margin as i32);
        self.block_copy_lines_down(bottom_internal, self.screen_rows - bottom_margin);

        self.screen_first_row = (self.screen_first_row + 1) % self.total_rows;
        if self.active_transcript_rows < self.total_rows - self.screen_rows {
            self.active_transcript_rows += 1;
        }
        // 清空新露出的那一行
        let blank_row = self.external_to_internal_row(bottom_margin as i32 - 1);
        match self.lines.get_mut(blank_row).and_then(|o| o.as_mut()) {
            Some(row) => row.clear(style),
            None => {
                if blank_row < self.lines.len() {
                    self.lines[blank_row] = Some(Row::new(self.columns, style));
                }
            }
        }
    }

    /// 屏幕内块拷贝（源/目标可重叠，按方向规避覆盖）。
    pub fn block_copy(
        &mut self,
        sx: usize,
        sy: usize,
        w: usize,
        h: usize,
        dx: usize,
        dy: usize,
    ) {
        if w == 0 {
            return;
        }
        assert!(
            sx + w <= self.columns
                && sy + h <= self.screen_rows
                && dx + w <= self.columns
                && dy + h <= self.screen_rows,
            "blockCopy out of bounds: ({sx},{sy},{w},{h}) -> ({dx},{dy})"
        );
        let copying_up = sy > dy;
        for y in 0..h {
            let y2 = if copying_up { y } else { h - (y + 1) };
            let src_internal = self.external_to_internal_row((sy + y2) as i32);
            if self.lines.get(src_internal).map_or(true, |o| o.is_none()) {
                self.allocate_full_line_if_necessary(src_internal);
            }
            let source_snapshot = self.lines[src_internal].as_ref().unwrap().clone();
            let dst_internal = self.external_to_internal_row((dy + y2) as i32);
            let dest = self.allocate_full_line_if_necessary(dst_internal);
            dest.copy_interval(&source_snapshot, sx, sx + w, dx);
        }
    }

    /// 屏幕内块填充（通常 val=' ' 用于擦除）。
    pub fn block_set(
        &mut self,
        sx: usize,
        sy: usize,
        w: usize,
        h: usize,
        val: u32,
        style: u64,
    ) {
        assert!(
            sx + w <= self.columns && sy + h <= self.screen_rows,
            "blockSet out of bounds: ({sx},{sy},{w},{h})"
        );
        for y in 0..h {
            for x in 0..w {
                self.set_char(sx + x, sy + y, val, style);
            }
            if sx + w == self.columns && val == ' ' as u32 {
                self.clear_line_wrap((sy + y) as i32);
            }
        }
    }

    pub fn allocate_full_line_if_necessary(&mut self, row: usize) -> &mut Row {
        if self.lines.get(row).map_or(true, |o| o.is_none()) {
            self.lines[row] = Some(Row::new(self.columns, 0));
        }
        self.lines[row].as_mut().unwrap()
    }

    pub fn set_char(&mut self, column: usize, row: usize, code_point: u32, style: u64) {
        assert!(
            row < self.screen_rows && column < self.columns,
            "TerminalBuffer.setChar(): row={row}, column={column}, screenRows={}, columns={}",
            self.screen_rows,
            self.columns
        );
        let internal = self.external_to_internal_row(row as i32);
        self.allocate_full_line_if_necessary(internal)
            .set_char(column, code_point, style);
    }

    pub fn get_style_at(&mut self, external_row: i32, column: usize) -> u64 {
        let internal = self.external_to_internal_row(external_row);
        self.allocate_full_line_if_necessary(internal)
            .get_style(column)
    }

    /// 只读取样式（不分配行；空行返回 NORMAL）。
    pub fn style_at(&self, external_row: i32, column: usize) -> u64 {
        let internal = self.external_to_internal_row(external_row);
        self.lines
            .get(internal)
            .and_then(|o| o.as_ref())
            .map_or(NORMAL, |row| row.get_style(column))
    }

    /// DECCARA / DECRARA：矩形区域内设置/清除/反转效果位。
    #[allow(clippy::too_many_arguments)]
    pub fn set_or_clear_effect(
        &mut self,
        bits: i32,
        set_or_clear: bool,
        reverse: bool,
        rectangular: bool,
        left_margin: i32,
        right_margin: i32,
        top: i32,
        left: i32,
        bottom: i32,
        right: i32,
    ) {
        for y in top..bottom {
            if y < 0 || y >= self.screen_rows as i32 {
                continue;
            }
            let internal = self.external_to_internal_row(y);
            let line = match self.lines.get_mut(internal).and_then(|o| o.as_mut()) {
                Some(l) => l,
                None => continue,
            };
            let start_of_line = if rectangular || y == top { left } else { left_margin };
            let end_of_line = if rectangular || y + 1 == bottom {
                right
            } else {
                right_margin
            };
            let start = start_of_line.max(0) as usize;
            let end = end_of_line.min(self.columns as i32).max(0) as usize;
            for x in start..end {
                let current_style = line.get_style(x);
                let fore_color = style::decode_fore_color(current_style);
                let back_color = style::decode_back_color(current_style);
                let mut effect = style::decode_effect(current_style);
                if reverse {
                    effect = (effect & !bits) | (bits & !effect);
                } else if set_or_clear {
                    effect |= bits;
                } else {
                    effect &= !bits;
                }
                line.set_style_raw(x, style::encode(fore_color, back_color, effect));
            }
        }
    }

    pub fn clear_transcript(&mut self) {
        if self.screen_first_row < self.active_transcript_rows {
            let start = self.total_rows + self.screen_first_row - self.active_transcript_rows;
            for i in start..self.total_rows {
                self.lines[i] = None;
            }
            for i in 0..self.screen_first_row {
                self.lines[i] = None;
            }
        } else {
            let start = self.screen_first_row - self.active_transcript_rows;
            for i in start..self.screen_first_row {
                self.lines[i] = None;
            }
        }
        self.active_transcript_rows = 0;
    }
}
