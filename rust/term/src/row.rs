// 本文件移植自 Termux terminal-emulator 的 TerminalRow.java（Apache-2.0，v0.119.0-beta.3），
// 并保留证道补丁：clear() 同时清理换行标志与链接区间、findStartOfColumn 越界列号安全返回行尾、
// OSC 8 超链接区间存储（行内多条）。
//! 单行文本：按「显示列」由调用方寻址，内部用 `Vec<char>`（Unicode 标量）顺序存字符：
//! 普通字符 1 槽 1 列；宽字符 1 槽 2 列；组合字符作为额外槽跟在基字符后（宽度 0）。

use crate::style::NORMAL;
use crate::wcwidth;

const MAX_COMBINING_CHARACTERS_PER_COLUMN: usize = 15;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LinkRange {
    pub start: usize,
    pub end: usize,
    pub uri: String,
}

/// 终端一行（含固定列数的样式数组、换行标志、OSC 8 链接区间）。
#[derive(Clone, Debug)]
pub struct Row {
    columns: usize,
    /// 已使用的字符序列（长度 = space_used，冗余容量由 Vec 自行管理）。
    pub(crate) text: Vec<char>,
    /// 每列的样式（列数为 columns）。
    pub(crate) styles: Vec<u64>,
    pub(crate) line_wrap: bool,
    pub(crate) has_non_one_width: bool,
    links: Vec<LinkRange>,
}

impl Row {
    /// 新建空白行（全空格 + 指定样式）。
    pub fn new(columns: usize, style: u64) -> Self {
        let mut row = Row {
            columns,
            text: Vec::with_capacity(columns * 3 / 2),
            styles: vec![style; columns],
            line_wrap: false,
            has_non_one_width: false,
            links: Vec::new(),
        };
        row.clear(style);
        row
    }

    /// 以默认样式（NORMAL）新建空白行。
    pub fn blank(columns: usize) -> Self {
        Row::new(columns, NORMAL)
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn space_used(&self) -> usize {
        self.text.len()
    }

    pub fn is_line_wrapped(&self) -> bool {
        self.line_wrap
    }

    pub fn set_line_wrap_internal(&mut self, wrap: bool) {
        self.line_wrap = wrap;
    }

    /// 清空为全空格（指定样式），并复位换行标志、链接区间与宽字符标记。
    pub fn clear(&mut self, style: u64) {
        self.text.clear();
        self.text.resize(self.columns, ' ');
        if self.styles.len() != self.columns {
            self.styles.resize(self.columns, style);
        }
        self.styles.fill(style);
        self.has_non_one_width = false;
        self.links.clear();
        self.line_wrap = false;
    }

    pub fn get_style(&self, column: usize) -> u64 {
        self.styles[column]
    }

    pub(crate) fn set_style_raw(&mut self, column: usize, style: u64) {
        self.styles[column] = style;
    }

    pub(crate) fn chars(&self) -> &[char] {
        &self.text
    }

    pub fn is_blank(&self) -> bool {
        self.text.iter().all(|&c| c == ' ')
    }

    /// 取某字符槽的显示宽度。
    fn char_width(&self, index: usize) -> i32 {
        match self.text.get(index) {
            Some(&c) => wcwidth::width(c as u32),
            None => 0,
        }
    }

    /// 某显示列在字符序列里的起始槽位。列号 `>= columns` 时返回行尾（证道 🟡9 修复）。
    pub fn find_start_of_column(&self, column: usize) -> usize {
        if column >= self.columns {
            return self.text.len();
        }
        let mut current_column = 0usize;
        let mut i = 0usize;
        while i < self.text.len() {
            let start = i;
            let cp = self.text[i];
            i += 1;
            let w = wcwidth::width(cp as u32);
            if w > 0 {
                current_column += w as usize;
                if current_column == column {
                    // 跳过该基字符后的组合字符
                    while i < self.text.len() && wcwidth::width(self.text[i] as u32) <= 0 {
                        i += 1;
                    }
                    return i;
                } else if current_column > column {
                    // 宽字符跨到列号，返回该宽字符起点
                    return start;
                }
            }
        }
        i
    }

    /// 从 `column` 开始的是否为宽字符（宽度 2）。
    fn wide_display_character_starting_at(&self, column: usize) -> bool {
        let mut current_column = 0usize;
        let mut i = 0usize;
        while i < self.text.len() {
            let cp = self.text[i];
            i += 1;
            let w = wcwidth::width(cp as u32);
            if w > 0 {
                if current_column == column && w == 2 {
                    return true;
                }
                current_column += w as usize;
                if current_column > column {
                    return false;
                }
            }
        }
        false
    }

    /// 在指定显示列写一个码点（含样式）。与 Java 版语义一致：
    /// 组合字符追加到前一列；宽字符占两列并会把被覆盖位置拆开。
    pub fn set_char(&mut self, column_to_set: usize, code_point: u32, style: u64) {
        assert!(
            column_to_set < self.columns,
            "TerminalRow.setChar(): column_to_set={column_to_set}, code_point={code_point}, style={style}"
        );
        self.styles[column_to_set] = style;
        let cp = char::from_u32(code_point).unwrap_or('\u{FFFD}');
        let new_width = wcwidth::width(code_point);

        // 快速路径：整行没有宽/组合字符时，列号即字符槽位。
        if !self.has_non_one_width {
            if new_width != 1 {
                self.has_non_one_width = true;
            } else {
                if column_to_set < self.text.len() {
                    self.text[column_to_set] = cp;
                } else {
                    // 理论上不会发生（初始 len == columns）；兜底扩容。
                    self.text.resize(column_to_set + 1, ' ');
                    self.text[column_to_set] = cp;
                }
                return;
            }
        }

        let new_is_combining = new_width <= 0;
        let was_extra_col_for_wide =
            column_to_set > 0 && self.wide_display_character_starting_at(column_to_set - 1);
        let mut col = column_to_set;
        if new_is_combining {
            if was_extra_col_for_wide {
                col -= 1;
            }
        } else {
            if was_extra_col_for_wide {
                self.set_char(column_to_set - 1, ' ' as u32, style);
            }
            let overwriting_wide_in_next_column =
                new_width == 2 && self.wide_display_character_starting_at(column_to_set + 1);
            if overwriting_wide_in_next_column {
                self.set_char(column_to_set + 1, ' ' as u32, style);
            }
        }

        let old_start = self.find_start_of_column(col);
        let old_width = self.char_width(old_start);
        let old_chars_used = if col + (old_width.max(0) as usize) < self.columns {
            self.find_start_of_column(col + (old_width.max(0) as usize)) - old_start
        } else {
            self.text.len() - old_start
        };

        if new_is_combining {
            let end = (old_start + old_chars_used).min(self.text.len());
            let count = self.text[old_start..end]
                .iter()
                .filter(|c| wcwidth::width(**c as u32) <= 0)
                .count();
            if count >= MAX_COMBINING_CHARACTERS_PER_COLUMN {
                return;
            }
        }

        let new_chars_used = 1 + if new_is_combining { old_chars_used } else { 0 };
        let old_next = old_start + old_chars_used;
        let new_next = old_start + new_chars_used;

        if new_is_combining {
            let at = old_next.min(self.text.len());
            self.text.insert(at, cp);
        } else {
            let end = old_next.min(self.text.len());
            self.text.splice(old_start..end, std::iter::once(cp));
        }

        if old_width == 2 && new_width == 1 {
            // 宽字符被窄字符覆盖：释放第二列，补一个空格占位。
            let at = new_next.min(self.text.len());
            self.text.insert(at, ' ');
        } else if old_width == 1 && new_width == 2 {
            if col == self.columns - 1 {
                panic!("Cannot put wide character in last column");
            } else if col == self.columns - 2 {
                self.text.truncate(new_next);
            } else {
                // 覆盖下一列的基字符（组合字符留在原处随其后）
                if new_next < self.text.len() {
                    self.text.remove(new_next);
                }
            }
        }
    }

    /// 把源行的 [source_x1, source_x2) 列区间拷贝到本行的 `destination_x` 起。
    /// 源行与本行必须是不同对象（同对象拷贝由 [`crate::buffer::Buffer`] 先克隆再调）。
    pub fn copy_interval(
        &mut self,
        source: &Row,
        mut source_x1: usize,
        source_x2: usize,
        mut destination_x: usize,
    ) {
        self.has_non_one_width |= source.has_non_one_width;
        let x1 = source.find_start_of_column(source_x1);
        let x2 = source.find_start_of_column(source_x2);
        let mut starting_from_second_half =
            source_x1 > 0 && source.wide_display_character_starting_at(source_x1 - 1);
        let orig_source_x1 = source_x1;
        let orig_destination_x = destination_x;
        let mut latest_non_combining_width = 0usize;

        let mut i = x1;
        while i < x2 && i < source.text.len() {
            let mut cp = source.text[i];
            i += 1;
            if starting_from_second_half {
                cp = ' ';
                starting_from_second_half = false;
            }
            let w = wcwidth::width(cp as u32);
            if w > 0 {
                destination_x += latest_non_combining_width;
                source_x1 += latest_non_combining_width;
                latest_non_combining_width = w as usize;
            }
            let style = if source_x1 < source.columns {
                source.get_style(source_x1)
            } else {
                NORMAL
            };
            self.set_char(destination_x.min(self.columns - 1), cp as u32, style);
        }

        // 链接区间按列偏移平移（源行与本行不同才拷；由 buffer 保证）
        if !source.links.is_empty() && !std::ptr::eq(self as *const Row, source as *const Row) {
            let width = source_x2.saturating_sub(orig_source_x1);
            for link in &source.links {
                let ns = link.start.saturating_sub(orig_source_x1);
                let ne = link.end.saturating_sub(orig_source_x1).min(width);
                if ns < ne {
                    self.set_link(orig_destination_x + ns, orig_destination_x + ne, &link.uri);
                }
            }
        }
    }

    // ── OSC 8 超链接区间 ──

    pub fn set_link(&mut self, start_column: usize, end_column: usize, uri: &str) {
        if uri.is_empty() {
            return;
        }
        if end_column > self.columns {
            // 夹到列数
            let end = end_column.min(self.columns);
            if start_column < end {
                self.links.push(LinkRange {
                    start: start_column,
                    end,
                    uri: uri.to_string(),
                });
            }
            return;
        }
        if start_column < end_column {
            self.links.push(LinkRange {
                start: start_column,
                end: end_column,
                uri: uri.to_string(),
            });
        }
    }

    pub fn get_link_at(&self, column: usize) -> Option<&str> {
        if column >= self.columns {
            return None;
        }
        self.links
            .iter()
            .find(|l| column >= l.start && column < l.end)
            .map(|l| l.uri.as_str())
    }

    pub fn has_links(&self) -> bool {
        !self.links.is_empty()
    }

    pub(crate) fn links(&self) -> &[LinkRange] {
        &self.links
    }
}
