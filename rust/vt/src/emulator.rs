// 独立开发声明：本文件为本项目原创，按 ECMA-48、DEC VT100/VT220 手册与 xterm 控制序列文档
// （ctlseqs）独立实现，不含任何第三方源码的拷贝。
//! 终端仿真器：VT 状态机的语义处理（光标/擦除/滚动区/SGR/模式/字符集）、OSC 与 DCS 应答、
//! 鼠标上报、粘贴、选区文本与行快照。
//!
//! 对外接口与统一 JNI 桥（`rust/zdjni/src/term_api.rs`）的调用契约一致：
//! [`Emulator::new`] / `append` / `resize` / `row_snapshot` / [`Colors`] 等。

use crate::buffer::Buffer;
use crate::colors::{self, Colors};
use crate::parser::{csi_param, csi_raw, CsiParams, Parser, VtHandler};
use crate::row::Cell;
use crate::style;
use crate::termcap;
use crate::wcwidth;

/// 发往子进程的输出与宿主通知（由 JNI 桥实现）。
///
/// 要求 `Send`：仿真器实例存放在跨线程共享的句柄表中（JNI 句柄表为 `Arc<Mutex<..>>`）。
pub trait Output: Send {
    /// 向 PTY 写入字节（终端对子进程的查询应答等）。
    fn write(&mut self, data: &[u8]);
    /// 窗口标题变化（OSC 0 / 2）。
    fn title_changed(&mut self, old_title: Option<&str>, new_title: Option<&str>);
    /// 写入系统剪贴板（OSC 52）。
    fn copy_to_clipboard(&mut self, text: &str);
    /// 请求把剪贴板内容粘贴进终端（OSC 52 查询）。
    fn paste_from_clipboard(&mut self);
    /// 响铃（BEL）。
    fn bell(&mut self);
    /// 调色板发生变化（OSC 4 / 10 / 11 / 12 / 104 / 110 / 111 / 112）。
    fn colors_changed(&mut self);
    /// Shell Integration 语义标记（OSC 133）。默认空实现，保持既有测试替身兼容。
    fn semantic_mark(&mut self, _mark: SemanticMark, _exit_code: Option<i32>) {}
}

/// OSC 133 语义标记（FinalTerm / shell integration）。
///
/// 这些标记只描述 shell 的提示符/命令生命周期，不参与危险命令判定等安全边界；
/// 任意来宾程序都能打印它们，因此宿主只应把它当作提示与时间线信号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticMark {
    /// `133;A`：提示符开始。
    PromptStart,
    /// `133;B`：提示符结束，命令行输入开始。
    PromptEnd,
    /// `133;C`：命令已提交，输出开始。
    CommandStart,
    /// `133;D[;exit]`：命令结束，可能带退出码。
    CommandEnd,
}

/// 仿真器向会话层查询/通知的钩子（由 JNI 桥实现）。要求 `Send`，原因同 [`Output`]。
pub trait SessionClient: Send {
    /// 会话层偏好的光标形状（0 方块 / 1 下划线 / 2 竖线）；`None` 时用终端 DECSCUSR 设定。
    fn cursor_style(&self) -> Option<i32>;
    /// 光标可见性变化（DECTCEM / 复位）。
    fn cursor_state_changed(&mut self, state: bool);
    fn log_warn(&mut self, tag: &str, message: &str);
    fn log_error(&mut self, tag: &str, message: &str);
}

/// 一行只读快照（供视图层渲染/选区读取）。
pub struct RowSnapshot {
    /// 按列顺序的文本：宽字符一个码点占两列，组合字符紧随基字符；宽度之和恒等于列数。
    pub text: String,
    /// 每列一个 64 位样式编码，长度恒等于列数。
    pub styles: Vec<u64>,
    /// OSC 8 链接区间：`(起始列, 结束列不含, URI)`。
    pub links: Vec<(usize, usize, String)>,
}

/// 可回滚历史行数的默认值 / 合法范围。
const DEFAULT_TRANSCRIPT_ROWS: usize = 2000;
const MIN_TRANSCRIPT_ROWS: usize = 100;
const MAX_TRANSCRIPT_ROWS: usize = 50000;
/// 回滚缓冲单元格总预算（约 256Ki 格，含 Cell 基础开销约 10MiB 量级）。
/// 行数上限只是粗粒度旋钮；宽屏（如折叠屏/横屏 200+ 列）下仍按总格数收紧。
const MAX_TRANSCRIPT_CELLS: usize = 256 * 1024;
/// 单元格最多挂多少个附着码点（零宽组合、变体选择符、ZWJ emoji 簇成员；超出丢弃）。
const MAX_COMBINING: usize = 16;

/// 按列数把回滚行数收紧到单元格预算内，避免 `50000 行 × 宽屏` 的内存尖峰。
fn effective_transcript_rows(requested: usize, columns: usize) -> usize {
    let by_cells = (MAX_TRANSCRIPT_CELLS / columns.max(1)).max(1);
    requested.min(by_cells).max(1)
}

fn is_regional_indicator(cp: u32) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&cp)
}

fn is_emoji_modifier(cp: u32) -> bool {
    (0x1F3FB..=0x1F3FF).contains(&cp)
}

/// 可作为肤色修饰/ZWJ 后续基字符的普通 emoji（排除区域指示符与肤色修饰符本身，
/// 避免「国旗后接肤色」「连续肤色」被错误并入同一格）。
fn can_take_modifier(cp: u32) -> bool {
    is_emoji_like(cp) && !is_regional_indicator(cp) && !is_emoji_modifier(cp)
}

/// 同一 grapheme 簇里每个 emoji 基字符只接受一个肤色修饰；ZWJ 后换到新基字符可再带一个。
fn cell_accepts_modifier(cell: &Cell) -> bool {
    if !can_take_modifier(cell.ch) {
        return false;
    }
    let mut modifier_used = false;
    for &cp in &cell.combining {
        if can_take_modifier(cp) {
            modifier_used = false;
        } else if is_emoji_modifier(cp) {
            modifier_used = true;
        }
    }
    !modifier_used
}

/// 近似 Extended_Pictographic 常见区间：只用于判断 ZWJ 后的码点是否应并入前一格，
/// 避免把「孤立 ZWJ + ASCII」误并进同一单元格。
fn is_emoji_like(cp: u32) -> bool {
    matches!(
        cp,
        0x1F000..=0x1FAFF
            | 0x2600..=0x27BF
            | 0x2300..=0x23FF
            | 0x2B00..=0x2BFF
            | 0x2190..=0x21FF
            | 0x25A0..=0x25FF
            | 0x00A9
            | 0x00AE
            | 0x203C
            | 0x2049
            | 0x2122
            | 0x2139
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
    )
}
/// 单个 OSC 8 URI 的最大字节数（超长视为关闭链接）。
const MAX_LINK_URI_BYTES: usize = 2048;
/// OSC 52 解码后文本上限（字节）：超限整条丢弃。
const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
/// OSC 52 载荷（Base64 文本）上限（字节）。
const MAX_CLIPBOARD_B64_BYTES: usize = 96 * 1024;

const MOUSE_FLAG_NORMAL: u8 = 1 << 0;
const MOUSE_FLAG_DRAG: u8 = 1 << 1;
const MOUSE_FLAG_ANY: u8 = 1 << 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Charset {
    Ascii,
    Uk,
    DecGraphics,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MouseTracking {
    Off,
    Normal,
    Drag,
    Any,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MouseEncoding {
    Default,
    Utf8,
    Sgr,
    Urxvt,
}

#[derive(Clone)]
struct SavedCursor {
    row: usize,
    col: usize,
    pending_wrap: bool,
    pen_fg: i32,
    pen_bg: i32,
    effects: u16,
    origin_mode: bool,
    autowrap: bool,
    charsets: [Charset; 4],
    gl: u8,
}

pub struct Emulator {
    output: Box<dyn Output>,
    client: Option<Box<dyn SessionClient>>,
    parser: Option<Parser>,

    main: Buffer,
    alt: Buffer,
    use_alt: bool,

    columns: usize,
    rows: usize,
    cell_width_pixels: i32,
    cell_height_pixels: i32,

    colors: Colors,

    // 光标
    cursor_row: usize,
    cursor_col: usize,
    pending_wrap: bool,

    // 当前画笔
    pen_fg: i32,
    pen_bg: i32,
    effects: u16,

    // 模式
    autowrap: bool,
    origin_mode: bool,
    insert_mode: bool,
    newline_mode: bool,
    cursor_keys_app: bool,
    keypad_app: bool,
    cursor_visible: bool,
    reverse_video: bool,
    left_right_margin_mode: bool,
    bracketed_paste: bool,
    focus_reporting: bool,
    synchronized_output: bool,
    mouse_flags: u8,
    mouse_encoding: MouseEncoding,

    // 左右边距（列，0-based，含）
    lmargin: usize,
    rmargin: usize,

    // 字符集
    charsets: [Charset; 4],
    gl: u8,
    single_shift: Option<u8>,

    // 制表位
    tabs: Vec<bool>,

    // 标题与光标样式
    title: Option<String>,
    decscusr_style: i32,
    session_cursor_style: Option<i32>,

    // 保存的光标（主屏 / 备用屏各一份）
    saved_main: Option<SavedCursor>,
    saved_alt: Option<SavedCursor>,

    // 回滚视图
    top_row: i32,
    scroll_counter: i32,
    auto_scroll_disabled: bool,

    // 其它
    last_graphic: Option<u32>,
    active_link: Option<String>,
    /// 收到 ZWJ 后记住目标格并等待确认下一个码点是否 emoji（确认前不写入组合列表，
/// 也避免光标移动/孤立 ZWJ 污染快照）。
    pending_zwj: Option<(usize, usize)>,
    /// 刚写入一个完整区域指示符，等待第二个组成国旗 grapheme。
    regional_pending: bool,
}

impl Emulator {
    pub fn new(
        output: Box<dyn Output>,
        columns: i32,
        rows: i32,
        cell_width_pixels: i32,
        cell_height_pixels: i32,
        transcript_rows: Option<i32>,
        client: Option<Box<dyn SessionClient>>,
    ) -> Emulator {
        let columns = columns.max(1) as usize;
        let rows = rows.max(1) as usize;
        let transcript = effective_transcript_rows(
            match transcript_rows {
                Some(v) if (MIN_TRANSCRIPT_ROWS as i32..=MAX_TRANSCRIPT_ROWS as i32).contains(&v) => {
                    v as usize
                }
                _ => DEFAULT_TRANSCRIPT_ROWS,
            },
            columns,
        );
        let session_cursor_style = client.as_ref().and_then(|c| c.cursor_style());
        let normal = style::normal();
        Emulator {
            output,
            client,
            parser: Some(Parser::new()),
            main: Buffer::new(columns, rows, transcript, normal),
            alt: Buffer::new(columns, rows, 0, normal),
            use_alt: false,
            columns,
            rows,
            cell_width_pixels,
            cell_height_pixels,
            colors: Colors::new(),
            cursor_row: 0,
            cursor_col: 0,
            pending_wrap: false,
            pen_fg: style::COLOR_INDEX_FOREGROUND,
            pen_bg: style::COLOR_INDEX_BACKGROUND,
            effects: 0,
            autowrap: true,
            origin_mode: false,
            insert_mode: false,
            newline_mode: false,
            cursor_keys_app: false,
            keypad_app: false,
            cursor_visible: true,
            reverse_video: false,
            left_right_margin_mode: false,
            bracketed_paste: false,
            focus_reporting: false,
            synchronized_output: false,
            mouse_flags: 0,
            mouse_encoding: MouseEncoding::Default,
            lmargin: 0,
            rmargin: columns - 1,
            charsets: [Charset::Ascii; 4],
            gl: 0,
            single_shift: None,
            tabs: default_tabs(columns),
            title: None,
            decscusr_style: 0,
            session_cursor_style,
            saved_main: None,
            saved_alt: None,
            top_row: 0,
            scroll_counter: 0,
            auto_scroll_disabled: false,
            last_graphic: None,
            active_link: None,
            pending_zwj: None,
            regional_pending: false,
        }
    }

    // ── 对外查询 ───────────────────────────────────────────────────

    pub fn colors(&self) -> &Colors {
        &self.colors
    }

    pub fn colors_mut(&mut self) -> &mut Colors {
        &mut self.colors
    }

    pub fn apply_palette(&mut self, palette: &[i32; style::NUM_INDEXED_COLORS]) {
        self.colors.apply_palette(palette);
    }

    pub fn reset_color_index(&mut self, index: usize) {
        if self.colors.reset_index(index) {
            self.output.colors_changed();
        }
    }

    pub fn get_title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn get_cursor_row(&self) -> i32 {
        self.cursor_row as i32
    }

    pub fn get_cursor_col(&self) -> i32 {
        self.cursor_col as i32
    }

    pub fn get_cursor_style(&self) -> i32 {
        self.session_cursor_style.unwrap_or(self.decscusr_style)
    }

    pub fn set_cursor_style_value(&mut self, style: i32) {
        self.session_cursor_style = Some(style);
    }

    pub fn update_terminal_session_client(&mut self, client: Option<Box<dyn SessionClient>>) {
        self.session_cursor_style = client.as_ref().and_then(|c| c.cursor_style());
        self.client = client;
    }

    pub fn is_alternate_buffer_active(&self) -> bool {
        self.use_alt
    }

    pub fn is_reverse_video(&self) -> bool {
        self.reverse_video
    }

    pub fn is_cursor_enabled(&self) -> bool {
        self.cursor_visible
    }

    pub fn is_keypad_application_mode(&self) -> bool {
        self.keypad_app
    }

    pub fn is_cursor_keys_application_mode(&self) -> bool {
        self.cursor_keys_app
    }

    pub fn is_mouse_tracking_active(&self) -> bool {
        self.mouse_flags != 0
    }

    pub fn is_auto_scroll_disabled(&self) -> bool {
        self.auto_scroll_disabled
    }

    pub fn toggle_auto_scroll_disabled(&mut self) {
        self.auto_scroll_disabled = !self.auto_scroll_disabled;
    }

    pub fn get_scroll_counter(&self) -> i32 {
        self.scroll_counter
    }

    pub fn clear_scroll_counter(&mut self) {
        self.scroll_counter = 0;
    }

    pub fn get_top_row(&self) -> i32 {
        self.top_row
    }

    pub fn set_top_row(&mut self, top_row: i32) {
        let min = -(self.main.transcript_len() as i32);
        self.top_row = top_row.clamp(min, 0);
    }

    pub fn active_transcript_rows(&self) -> i32 {
        self.main.transcript_len() as i32
    }

    pub fn active_rows(&self) -> i32 {
        (self.main.transcript_len() + self.main.rows()) as i32
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn link_at(&self, screen_row: i32, column: usize) -> Option<&str> {
        self.buf().external_row(screen_row)?.link_at(column)
    }

    /// 取外部行号（负数 = 回滚历史）的只读行快照。
    #[cfg(test)]
    pub(crate) fn debug_row_cells(&self, external_row: i32) -> Option<Vec<(u32, u8, Vec<u32>)>> {
        self.buf()
            .external_row(external_row)
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| (c.ch, c.width, c.combining.clone()))
                    .collect()
            })
    }

    pub fn row_snapshot(&self, external_row: i32) -> RowSnapshot {
        match self.buf().external_row(external_row) {
            Some(row) => RowSnapshot {
                text: row.snapshot_text(),
                styles: row.cells.iter().map(|c| c.style).collect(),
                links: row
                    .links
                    .iter()
                    .map(|l| (l.start, l.end, l.uri.clone()))
                    .collect(),
            },
            None => RowSnapshot {
                text: " ".repeat(self.columns),
                styles: vec![style::normal(); self.columns],
                links: Vec::new(),
            },
        }
    }

    /// 可见屏文本（每行去尾部空白；调试与测试用）。
    pub fn screen_lines(&self) -> Vec<String> {
        (0..self.rows as i32)
            .map(|r| self.row_snapshot(r).text.trim_end().to_string())
            .collect()
    }

    /// 回滚历史文本（调试与测试用）。
    pub fn transcript_lines(&self) -> Vec<String> {
        let t = self.main.transcript_len() as i32;
        (-t..0)
            .map(|r| self.row_snapshot(r).text.trim_end().to_string())
            .collect()
    }

    // ── 输入 ───────────────────────────────────────────────────────

    /// 送入子进程输出字节流。
    pub fn append(&mut self, data: &[u8]) {
        let mut parser = self.parser.take().unwrap_or_else(Parser::new);
        parser.feed(data, self);
        self.parser = Some(parser);
    }

    /// 按当前终端模式准备粘贴载荷：换行统一为 CR；括号粘贴模式下外包 200~ / 201~。
    ///
    /// 供宿主分块写入线程先取载荷、再异步写回串口，避免把大段粘贴阻塞在 UI 线程，
    /// 同时与 `paste()` 共用同一份换行/括号粘贴语义（不把原始多选题/换行直接灌给 PTY）。
    pub fn paste_payload(&self, text: &str) -> String {
        let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.bracketed_paste {
            format!("\x1b[200~{}\x1b[201~", normalized)
        } else {
            normalized
        }
    }

    /// 把宿主粘贴的文本写入子进程（换行统一为 CR；括号粘贴模式下加 200~ / 201~ 包裹）。
    pub fn paste(&mut self, text: &str) {
        let payload = self.paste_payload(text);
        self.output.write(payload.as_bytes());
    }

    /// 向子进程上报鼠标事件。`mouse_button` 与视图层常量一致：
    /// 0 左键、32 拖动中的左键、64 滚轮上、65 滚轮下（其余按键值按 xterm 编码透传）。
    pub fn send_mouse_event(&mut self, mouse_button: i32, column: i32, row: i32, pressed: bool) {
        let mode = self.mouse_mode();
        let is_motion = mouse_button & 32 != 0;
        let is_wheel = mouse_button & 64 != 0;
        match mode {
            MouseTracking::Off => return,
            MouseTracking::Normal if is_motion => return,
            _ => {}
        }
        let col = column.clamp(0, self.columns as i32 - 1) as i32 + 1;
        let row = row.clamp(0, self.rows as i32 - 1) as i32 + 1;
        let button = mouse_button.max(0);
        match self.mouse_encoding {
            MouseEncoding::Default | MouseEncoding::Utf8 => {
                // 传统编码：按下 = 键号 + 32；松开 = 3 + 32；坐标各 + 32。
                let cb = if is_wheel {
                    button
                } else if pressed {
                    button
                } else {
                    3
                };
                let values = [cb + 32, col + 32, row + 32];
                let mut out = Vec::with_capacity(8);
                out.extend_from_slice(b"\x1b[M");
                for v in values {
                    if self.mouse_encoding == MouseEncoding::Utf8 {
                        push_utf8(&mut out, v as u32);
                    } else {
                        out.push(v.clamp(0, 255) as u8);
                    }
                }
                self.output.write(&out);
            }
            MouseEncoding::Sgr => {
                let cb = button;
                let final_byte = if pressed || is_wheel { 'M' } else { 'm' };
                let seq = format!("\x1b[<{};{};{}{}", cb, col, row, final_byte);
                self.output.write(seq.as_bytes());
            }
            MouseEncoding::Urxvt => {
                let cb = if is_wheel {
                    button
                } else if pressed {
                    button
                } else {
                    3
                };
                let seq = format!("\x1b[{};{};{}M", cb + 32, col, row);
                self.output.write(seq.as_bytes());
            }
        }
    }

    // ── 尺寸与复位 ─────────────────────────────────────────────────

    pub fn resize(
        &mut self,
        columns: i32,
        rows: i32,
        cell_width_pixels: i32,
        cell_height_pixels: i32,
    ) {
        self.cell_width_pixels = cell_width_pixels;
        self.cell_height_pixels = cell_height_pixels;
        let new_columns = columns.max(1) as usize;
        let new_rows = rows.max(1) as usize;
        if new_columns == self.columns && new_rows == self.rows {
            return;
        }
        let fill = style::normal();
        let cur = (
            self.cursor_row.min(self.rows - 1),
            if self.pending_wrap {
                self.columns
            } else {
                self.cursor_col.min(self.columns - 1)
            },
        );
        let outcome = if self.use_alt {
            let _ = self.main.resize(new_columns, new_rows, fill, (0, 0));
            self.alt.resize(new_columns, new_rows, fill, cur)
        } else {
            let out = self.main.resize(new_columns, new_rows, fill, cur);
            let _ = self.alt.resize(new_columns, new_rows, fill, (0, 0));
            out
        };
        self.columns = new_columns;
        self.rows = new_rows;
        self.cursor_row = outcome.row.min(new_rows - 1);
        self.cursor_col = outcome.col.min(new_columns - 1);
        self.pending_wrap = outcome.pending_wrap;
        self.lmargin = 0;
        self.rmargin = new_columns - 1;
        self.left_right_margin_mode = false;
        self.tabs = resize_tabs(&self.tabs, new_columns);
        let min_top = -(self.main.transcript_len() as i32);
        self.top_row = self.top_row.clamp(min_top, 0);
        let _ = &self.alt;
    }

    /// 完全复位（RIS / 会话重建）。
    pub fn reset(&mut self) {
        self.full_reset(true);
    }

    fn full_reset(&mut self, reset_colors: bool) {
        let normal = style::normal();
        let was_visible = self.cursor_visible;
        self.main.clear_all(normal);
        self.alt.clear_all(normal);
        self.use_alt = false;
        self.main.reset_scroll_region();
        self.alt.reset_scroll_region();
        self.lmargin = 0;
        self.rmargin = self.columns - 1;
        self.reset_modes_and_pen();
        self.tabs = default_tabs(self.columns);
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.pending_wrap = false;
        self.saved_main = None;
        self.saved_alt = None;
        self.decscusr_style = 0;
        self.single_shift = None;
        self.last_graphic = None;
        self.pending_zwj = None;
        self.regional_pending = false;
        self.active_link = None;
        self.scroll_counter = 0;
        self.top_row = 0;
        let old_title = self.title.take();
        if old_title.is_some() {
            self.output.title_changed(old_title.as_deref(), None);
        }
        if reset_colors && self.colors.reset_all() {
            self.output.colors_changed();
        }
        if let Some(p) = self.parser.as_mut() {
            p.soft_reset();
        }
        if !was_visible && self.cursor_visible {
            if let Some(c) = self.client.as_mut() {
                c.cursor_state_changed(true);
            }
        }
    }

    fn reset_modes_and_pen(&mut self) {
        self.pen_fg = style::COLOR_INDEX_FOREGROUND;
        self.pen_bg = style::COLOR_INDEX_BACKGROUND;
        self.effects = 0;
        self.autowrap = true;
        self.origin_mode = false;
        self.insert_mode = false;
        self.newline_mode = false;
        self.cursor_keys_app = false;
        self.keypad_app = false;
        self.reverse_video = false;
        self.left_right_margin_mode = false;
        self.bracketed_paste = false;
        self.focus_reporting = false;
        self.synchronized_output = false;
        self.mouse_flags = 0;
        self.mouse_encoding = MouseEncoding::Default;
        self.charsets = [Charset::Ascii; 4];
        self.gl = 0;
        self.single_shift = None;
        let was_visible = self.cursor_visible;
        self.cursor_visible = true;
        if !was_visible {
            if let Some(c) = self.client.as_mut() {
                c.cursor_state_changed(true);
            }
        }
    }

    // ── 内部辅助 ───────────────────────────────────────────────────

    fn buf(&self) -> &Buffer {
        if self.use_alt {
            &self.alt
        } else {
            &self.main
        }
    }

    fn buf_mut(&mut self) -> &mut Buffer {
        if self.use_alt {
            &mut self.alt
        } else {
            &mut self.main
        }
    }

    fn pen_style(&self) -> u64 {
        style::encode(self.pen_fg, self.pen_bg, self.effects)
    }

    /// 擦除/空白的填充样式：默认前景 + 当前背景（背景色擦除 BCE）。
    fn erase_style(&self) -> u64 {
        style::blank_with_background(self.pen_bg)
    }

    fn mouse_mode(&self) -> MouseTracking {
        if self.mouse_flags & MOUSE_FLAG_ANY != 0 {
            MouseTracking::Any
        } else if self.mouse_flags & MOUSE_FLAG_DRAG != 0 {
            MouseTracking::Drag
        } else if self.mouse_flags & MOUSE_FLAG_NORMAL != 0 {
            MouseTracking::Normal
        } else {
            MouseTracking::Off
        }
    }

    fn set_cursor_visible(&mut self, visible: bool) {
        if self.cursor_visible != visible {
            self.cursor_visible = visible;
            if let Some(c) = self.client.as_mut() {
                c.cursor_state_changed(visible);
            }
        }
    }

    /// 当前行可操作的右边界：光标在左右边距内时止于右边距，否则到屏幕最右列。
    fn right_edge(&self) -> usize {
        if self.cursor_col >= self.lmargin && self.cursor_col <= self.rmargin {
            self.rmargin
        } else {
            self.columns - 1
        }
    }

    fn up_limit(&self) -> usize {
        let b = self.buf();
        if self.cursor_row >= b.scroll_top && self.cursor_row <= b.scroll_bottom {
            b.scroll_top
        } else {
            0
        }
    }

    fn down_limit(&self) -> usize {
        let b = self.buf();
        if self.cursor_row >= b.scroll_top && self.cursor_row <= b.scroll_bottom {
            b.scroll_bottom
        } else {
            self.rows - 1
        }
    }

    fn left_limit(&self) -> usize {
        if self.cursor_col >= self.lmargin && self.cursor_col <= self.rmargin {
            self.lmargin
        } else {
            0
        }
    }

    fn right_limit(&self) -> usize {
        if self.cursor_col >= self.lmargin && self.cursor_col <= self.rmargin {
            self.rmargin
        } else {
            self.columns - 1
        }
    }

    fn cursor_home(&mut self) {
        if self.origin_mode {
            self.cursor_row = self.buf().scroll_top;
            self.cursor_col = self.lmargin;
        } else {
            self.cursor_row = 0;
            self.cursor_col = 0;
        }
        self.pending_wrap = false;
    }

    fn next_tab(&self, col: usize, n: usize) -> usize {
        let mut c = col.min(self.columns - 1);
        let right = self.rmargin.max(c);
        for _ in 0..n.max(1) {
            let mut found = None;
            for i in (c + 1)..self.columns {
                if self.tabs.get(i).copied().unwrap_or(false) {
                    found = Some(i);
                    break;
                }
            }
            c = found.unwrap_or(self.columns - 1);
        }
        c.min(right)
    }

    fn prev_tab(&self, col: usize, n: usize) -> usize {
        let mut c = col.min(self.columns - 1);
        for _ in 0..n.max(1) {
            let mut found = None;
            for i in (0..c).rev() {
                if self.tabs.get(i).copied().unwrap_or(false) {
                    found = Some(i);
                    break;
                }
            }
            c = found.unwrap_or(0);
        }
        c
    }

    fn line_feed(&mut self) {
        let bottom = self.buf().scroll_bottom;
        if self.cursor_row == bottom {
            self.scroll_up_active(1);
        } else if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        }
        self.pending_wrap = false;
    }

    fn reverse_index(&mut self) {
        let top = self.buf().scroll_top;
        if self.cursor_row == top {
            let fill = self.erase_style();
            self.buf_mut().scroll_down(1, fill);
        } else if self.cursor_row > 0 {
            self.cursor_row -= 1;
        }
        self.pending_wrap = false;
    }

    fn scroll_up_active(&mut self, n: usize) {
        let fill = self.erase_style();
        let full = self.buf().scroll_region_full();
        self.buf_mut().scroll_up(n, fill);
        if full {
            self.scroll_counter = self.scroll_counter.saturating_add(n as i32);
        }
    }

    // ── 打印 ───────────────────────────────────────────────────────

    /// 当前应附着组合码点的基字符格坐标 `(row, col)`；行首或空屏返回 `None`。
    fn combining_target(&self) -> Option<(usize, usize)> {
        let row = self.cursor_row;
        let col = if self.pending_wrap {
            self.cursor_col
        } else {
            if self.cursor_col <= self.lmargin {
                return None;
            }
            self.cursor_col - 1
        };
        let r = self.buf().screen_row(row);
        let target = if r.cells.get(col).map(|c| c.width == 0).unwrap_or(false) && col > 0 {
            col - 1
        } else {
            col
        };
        if target < r.cells.len() {
            Some((row, target))
        } else {
            None
        }
    }

    fn append_combining_at(&mut self, target: (usize, usize), cp: u32) -> bool {
        let (row, col) = target;
        let r = self.buf_mut().screen_row_mut(row);
        let Some(cell) = r.cells.get_mut(col) else {
            return false;
        };
        if cell.width == 0 {
            return false;
        }
        if cell.combining.len() >= MAX_COMBINING {
            return false;
        }
        cell.combining.push(cp);
        true
    }

    fn print_char(&mut self, cp: u32) {
        // ZWJ：先暂存，等确认下一码点属于 emoji 簇后再把 ZWJ + 下一码点一起并入前一格。
        if cp == 0x200D {
            self.pending_zwj = self.combining_target();
            self.regional_pending = false;
            return;
        }
        if let Some(target) = self.pending_zwj.take() {
            if can_take_modifier(cp) && self.append_combining_at(target, 0x200D) {
                self.append_combining_at(target, cp);
                self.regional_pending = false;
                return;
            }
        }
        // 国旗：第二个 Regional Indicator 并入前一格，不单独占两列。
        if is_regional_indicator(cp) && self.regional_pending {
            if let Some(target) = self.combining_target() {
                let base = self.buf().screen_row(target.0).cells[target.1].ch;
                if is_regional_indicator(base) && self.append_combining_at(target, cp) {
                    self.regional_pending = false;
                    return;
                }
            }
        }
        // 肤色修饰符只作为前一个 emoji 的附着码点；无法附着（行首/前一格不是 emoji/
    // 已带过肤色）时直接丢弃，绝不退化成独立基字符格，避免快照文本出现歧义簇。
        if is_emoji_modifier(cp) {
            if let Some(target) = self.combining_target() {
                let accepts = {
                    let cell = &self.buf().screen_row(target.0).cells[target.1];
                    cell_accepts_modifier(cell)
                };
                if accepts {
                    self.append_combining_at(target, cp);
                }
            }
            self.regional_pending = false;
            return;
        }

        // 区域指示符单码点宽度表是 1，但国旗簇（两个 RI）占两列；首枚 RI 直接按宽字符占两格。
        let w = if is_regional_indicator(cp) {
            2
        } else {
            wcwidth::width(cp)
        };
        if w == 0 {
            self.attach_combining(cp);
            return;
        }
        self.regional_pending = false;
        let w = w as usize;

        // 上一个字符顶到右边界时，在这里真正折行。
        if self.pending_wrap {
            self.pending_wrap = false;
            if self.autowrap {
                let row = self.cursor_row;
                self.buf_mut().screen_row_mut(row).wrapped = true;
                self.cursor_col = self.lmargin;
                self.line_feed();
            }
        }

        // 宽字符放不下当前行剩余空间。
        if w == 2 && self.cursor_col + 2 > self.rmargin + 1 {
            if self.columns < 2 {
                return;
            }
            if self.autowrap {
                let fill = self.erase_style();
                let row = self.cursor_row;
                let col = self.cursor_col;
                let link = self.active_link.clone();
                self.buf_mut().screen_row_mut(row).put_cell(
                    col,
                    ' ' as u32,
                    1,
                    fill,
                    Vec::new(),
                    link.as_deref(),
                );
                let row = self.cursor_row;
                self.buf_mut().screen_row_mut(row).wrapped = true;
                self.cursor_col = self.lmargin;
                self.line_feed();
            } else {
                // 关闭自动折行：只占位，不写入半个宽字符。
                let fill = self.erase_style();
                let row = self.cursor_row;
                let col = self.cursor_col;
                self.buf_mut()
                    .screen_row_mut(row)
                    .put_cell(col, ' ' as u32, 1, fill, Vec::new(), None);
                return;
            }
        }

        let row = self.cursor_row;
        let col = self.cursor_col;
        let st = self.pen_style();
        if self.insert_mode {
            let right = self.right_edge();
            let fill = self.erase_style();
            self.buf_mut()
                .screen_row_mut(row)
                .insert_blanks(col, w, right, fill);
        }
        let link = self.active_link.clone();
        self.buf_mut()
            .screen_row_mut(row)
            .put_cell(col, cp, w as u8, st, Vec::new(), link.as_deref());
        self.last_graphic = Some(cp);
        self.regional_pending = is_regional_indicator(cp);

        if col + w > self.rmargin {
            // 字符占满到右边距：光标停在最后占用的列，等待下一字符触发折行。
            self.cursor_col = col + w - 1;
            self.pending_wrap = self.autowrap;
        } else {
            self.cursor_col = col + w;
        }
    }

    fn attach_combining(&mut self, cp: u32) {
        if let Some(target) = self.combining_target() {
            self.append_combining_at(target, cp);
        }
    }

    // ── 擦除操作（BCE：用当前背景色填充） ─────────────────────────

    fn erase_display(&mut self, mode: u32) {
        let fill = self.erase_style();
        let (row, col, rows, cols) = (self.cursor_row, self.cursor_col, self.rows, self.columns);
        match mode {
            0 => {
                self.buf_mut()
                    .screen_row_mut(row)
                    .clear_range(col, cols, fill);
                for r in (row + 1)..rows {
                    self.buf_mut().screen_row_mut(r).clear(fill);
                }
            }
            1 => {
                for r in 0..row {
                    self.buf_mut().screen_row_mut(r).clear(fill);
                }
                let end = (col + 1).min(cols);
                self.buf_mut()
                    .screen_row_mut(row)
                    .clear_range(0, end, fill);
            }
            2 => {
                for r in 0..rows {
                    self.buf_mut().screen_row_mut(r).clear(fill);
                }
            }
            3 => {
                if !self.use_alt {
                    self.main.clear_transcript();
                }
            }
            _ => {}
        }
    }

    fn erase_line(&mut self, mode: u32) {
        let fill = self.erase_style();
        let (row, col, cols) = (self.cursor_row, self.cursor_col, self.columns);
        match mode {
            0 => {
                self.buf_mut()
                    .screen_row_mut(row)
                    .clear_range(col, cols, fill);
            }
            1 => {
                let end = (col + 1).min(cols);
                self.buf_mut()
                    .screen_row_mut(row)
                    .clear_range(0, end, fill);
            }
            2 => {
                self.buf_mut().screen_row_mut(row).clear(fill);
            }
            _ => {}
        }
    }

    fn decaln(&mut self) {
        let normal = style::normal();
        let e = Cell {
            ch: 'E' as u32,
            style: normal,
            width: 1,
            combining: Vec::new(),
        };
        for r in 0..self.rows {
            let row = self.buf_mut().screen_row_mut(r);
            for cell in row.cells.iter_mut() {
                *cell = e.clone();
            }
            row.wrapped = false;
            row.links.clear();
        }
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.pending_wrap = false;
        self.lmargin = 0;
        self.rmargin = self.columns - 1;
        self.origin_mode = false;
        self.left_right_margin_mode = false;
        self.buf_mut().reset_scroll_region();
    }

    // ── 备用屏与光标保存 ───────────────────────────────────────────

    fn save_cursor(&mut self) {
        let sc = SavedCursor {
            row: self.cursor_row,
            col: self.cursor_col,
            pending_wrap: self.pending_wrap,
            pen_fg: self.pen_fg,
            pen_bg: self.pen_bg,
            effects: self.effects,
            origin_mode: self.origin_mode,
            autowrap: self.autowrap,
            charsets: self.charsets,
            gl: self.gl,
        };
        if self.use_alt {
            self.saved_alt = Some(sc);
        } else {
            self.saved_main = Some(sc);
        }
    }

    fn restore_cursor(&mut self) {
        let saved = if self.use_alt {
            self.saved_alt.clone()
        } else {
            self.saved_main.clone()
        };
        match saved {
            Some(s) => {
                self.cursor_row = s.row.min(self.rows - 1);
                self.cursor_col = s.col.min(self.columns - 1);
                self.pending_wrap = s.pending_wrap;
                self.pen_fg = s.pen_fg;
                self.pen_bg = s.pen_bg;
                self.effects = s.effects;
                self.origin_mode = s.origin_mode;
                self.autowrap = s.autowrap;
                self.charsets = s.charsets;
                self.gl = s.gl;
                self.single_shift = None;
            }
            None => {
                self.cursor_row = 0;
                self.cursor_col = 0;
                self.pending_wrap = false;
                self.pen_fg = style::COLOR_INDEX_FOREGROUND;
                self.pen_bg = style::COLOR_INDEX_BACKGROUND;
                self.effects = 0;
                self.origin_mode = false;
                self.autowrap = true;
                self.charsets = [Charset::Ascii; 4];
                self.gl = 0;
                self.single_shift = None;
            }
        }
    }

    fn enter_alt(&mut self, clear: bool) {
        if self.use_alt {
            if clear {
                let fill = self.erase_style();
                self.alt.clear_screen(fill);
            }
            return;
        }
        self.use_alt = true;
        self.alt.reset_scroll_region();
        if clear {
            let fill = self.erase_style();
            self.alt.clear_screen(fill);
        }
        self.lmargin = 0;
        self.rmargin = self.columns - 1;
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.pending_wrap = false;
        self.pending_zwj = None;
        self.regional_pending = false;
    }

    fn leave_alt(&mut self, clear: bool) {
        if !self.use_alt {
            return;
        }
        if clear {
            let fill = self.erase_style();
            self.alt.clear_screen(fill);
        }
        self.use_alt = false;
        self.main.reset_scroll_region();
        self.lmargin = 0;
        self.rmargin = self.columns - 1;
        self.cursor_row = self.cursor_row.min(self.rows - 1);
        self.cursor_col = self.cursor_col.min(self.columns - 1);
        self.pending_wrap = false;
        self.pending_zwj = None;
        self.regional_pending = false;
    }

    // ── 选区与文本 ─────────────────────────────────────────────────

    pub fn get_selected_text(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Option<String> {
        // 与旧 zd_term / Kotlin 选区契约保持一致：默认合并自动折行（join_back = true）。
        self.selected_text_ex(x1, y1, x2, y2, true, false)
    }

    /// 选区文本：行、列均为闭区间 `(x1,y1)..=(x2,y2)`（`y` 为外部行号，`x` 可传列数表示行尾）。
    ///
    /// - 与旧 `zd_term` 行为一致：每行去掉尾部空白格；折行且选到行尾时保留尾部空格；
    /// - 单格/空行查询返回 `""`（Kotlin 选区扩展靠这个区分空白与文字）；
    /// - `join_back`：`row.wrapped` 为真的折行在拼接时不插入换行；
    /// - `join_full`：在 `join_back` 基础上，填满选区宽度的行也不插入换行；
    /// - 同一行内起止列倒置自动交换；跨行选区保留各自列位置（首行列 > 末行列是合法选区）。
    pub fn selected_text_ex(
        &self,
        mut x1: i32,
        mut y1: i32,
        mut x2: i32,
        mut y2: i32,
        join_back: bool,
        join_full: bool,
    ) -> Option<String> {
        let buf = self.buf();
        // 只在“结束点确实位于起点之前”时交换整个端点；不能单独交换列，
        // 否则跨行选区（如 (5,0)..(2,1)）会被错误改成 (2,0)..(5,1)。
        if y1 > y2 || (y1 == y2 && x1 > x2) {
            std::mem::swap(&mut x1, &mut x2);
            std::mem::swap(&mut y1, &mut y2);
        }
        let min_y = -(buf.transcript_len() as i64);
        let max_y = self.rows as i64 - 1;
        let mut lo = y1 as i64;
        let mut hi = y2 as i64;
        if hi < min_y || lo > max_y {
            return None;
        }
        lo = lo.max(min_y);
        hi = hi.min(max_y);
        let cols = self.columns as i64;
        let mut out = String::new();
        let mut y = lo;
        while y <= hi {
            let row = match buf.external_row(y as i32) {
                Some(r) => r,
                None => {
                    y += 1;
                    continue;
                }
            };
            // 列闭区间 [x1, x2] → 列半开区间 [from, to)
            let from = if y == lo {
                (x1 as i64).clamp(0, cols) as usize
            } else {
                0
            };
            let to = if y == hi {
                (x2 as i64 + 1).clamp(0, cols) as usize
            } else {
                self.columns
            };
            let preserve_trailing = row.wrapped && to == self.columns;
            let mut end_col = to;
            let mut last_nonblank_end = 0usize;
            if from < to {
                for col in from..to {
                    let cell = &row.cells[col];
                    if !cell.is_blank() {
                        let width = cell.width.max(1) as usize;
                        last_nonblank_end = (col + width).min(to);
                    }
                }
                if !preserve_trailing {
                    end_col = last_nonblank_end.max(from);
                }
            }
            if from < end_col {
                out.push_str(&row.text_range(from, end_col));
            }
            let line_fills_width =
                to > 0 && (preserve_trailing || last_nonblank_end == to);
            if y < hi {
                let join = (join_back && row.wrapped)
                    || (join_full && line_fills_width);
                if !join {
                    out.push('\n');
                }
            }
            y += 1;
        }
        Some(out)
    }

    /// 取外部行 `y`、列 `x` 所在的连续非空白词（可跨自动折行）；落在空白/越界返回 `None`。
    pub fn word_at_location(&self, x: i32, y: i32) -> Option<String> {
        let buf = self.buf();
        let min_y = -(buf.transcript_len() as i64);
        let max_y = self.rows as i64 - 1;
        if (y as i64) < min_y || (y as i64) > max_y || x < 0 || x as usize >= self.columns {
            return None;
        }
        let mut start_y = y as i64;
        while start_y > min_y {
            match buf.external_row((start_y - 1) as i32) {
                Some(prev) if prev.wrapped => start_y -= 1,
                _ => break,
            }
        }
        let mut end_y = y as i64;
        while end_y < max_y {
            match buf.external_row(end_y as i32) {
                Some(cur) if cur.wrapped => end_y += 1,
                _ => break,
            }
        }
        // (文本, 是否空白, 行号, 起始列, 结束列)
        let mut logical: Vec<(String, bool, i64, usize, usize)> = Vec::new();
        let mut target: Option<usize> = None;
        let mut row_y = start_y;
        while row_y <= end_y {
            let row = match buf.external_row(row_y as i32) {
                Some(r) => r,
                None => break,
            };
            let mut col = 0usize;
            while col < row.cells.len() {
                let cell = &row.cells[col];
                let width = cell.width.max(1) as usize;
                let end = (col + width).min(row.cells.len());
                let text = row.text_range(col, end);
                let blank = cell.width == 1 && cell.is_blank();
                if row_y == y as i64 && (x as usize) >= col && (x as usize) < end {
                    target = Some(logical.len());
                }
                logical.push((text, blank, row_y, col, end));
                col = end;
            }
            row_y += 1;
        }
        let idx = target?;
        if logical[idx].1 {
            return None;
        }
        let mut start = idx;
        while start > 0 && !logical[start - 1].1 {
            start -= 1;
        }
        let mut end = idx;
        while end + 1 < logical.len() && !logical[end + 1].1 {
            end += 1;
        }
        let mut out = String::new();
        for item in &logical[start..=end] {
            out.push_str(&item.0);
        }
        Some(out)
    }

    // ── C0 控制字符 ────────────────────────────────────────────────

    fn execute(&mut self, b: u8) {
        match b {
            0x07 => self.output.bell(),
            0x08 => {
                if self.pending_wrap {
                    self.pending_wrap = false;
                } else if self.cursor_col > self.lmargin {
                    self.cursor_col -= 1;
                }
            }
            0x09 => {
                self.cursor_col = self.next_tab(self.cursor_col, 1);
                self.pending_wrap = false;
            }
            0x0A | 0x0B | 0x0C => {
                self.line_feed();
                if self.newline_mode {
                    self.cursor_col = self.lmargin;
                }
            }
            0x0D => {
                self.cursor_col = self.lmargin;
                self.pending_wrap = false;
            }
            0x0E => self.gl = 1,
            0x0F => self.gl = 0,
            _ => {}
        }
    }

    // ── ESC 序列 ──────────────────────────────────────────────────

    fn handle_esc(&mut self, interm: &[u8], final_byte: u8) {
        match interm {
            [] => match final_byte {
                b'7' => self.save_cursor(),
                b'8' => self.restore_cursor(),
                b'D' => self.line_feed(),
                b'E' => {
                    self.cursor_col = self.lmargin;
                    self.line_feed();
                }
                b'H' => {
                    if self.cursor_col < self.tabs.len() {
                        self.tabs[self.cursor_col] = true;
                    }
                }
                b'M' => self.reverse_index(),
                b'N' => self.single_shift = Some(2),
                b'O' => self.single_shift = Some(3),
                b'Z' => self.output.write(b"\x1b[?1;2c"),
                b'=' => self.keypad_app = true,
                b'>' => self.keypad_app = false,
                b'c' => self.full_reset(true),
                _ => {}
            },
            [b'('] => self.charsets[0] = charset_from(final_byte),
            [b')'] => self.charsets[1] = charset_from(final_byte),
            [b'*'] => self.charsets[2] = charset_from(final_byte),
            [b'+'] => self.charsets[3] = charset_from(final_byte),
            [b'#'] if final_byte == b'8' => self.decaln(),
            [b'%'] => { /* 选择 UTF-8 / ISO 8859-1 字符集：本实现恒为 UTF-8 */ }
            _ => {}
        }
    }

    // ── CSI 序列 ──────────────────────────────────────────────────

    fn handle_csi(&mut self, private: u8, params: &CsiParams, interm: &[u8], final_byte: u8) {
        if !interm.is_empty() {
            match (interm, final_byte) {
                (b" ", b'q') => self.decscusr(csi_raw(params, 0)),
                (b"!", b'p') => self.soft_reset(),
                (b"$", b'p') => self.report_mode(private, csi_raw(params, 0)),
                (b"\"", b'q') => {
                    // DECSCA：保护属性（仅记录到画笔效果位）
                    if csi_raw(params, 0) == 1 {
                        self.effects |= style::CHARACTER_ATTRIBUTE_PROTECTED;
                    } else {
                        self.effects &= !style::CHARACTER_ATTRIBUTE_PROTECTED;
                    }
                }
                _ => {}
            }
            return;
        }
        match private {
            b'?' => self.handle_csi_private(params, final_byte),
            b'>' => {
                if final_byte == b'c' {
                    self.output.write(b"\x1b[>41;10;0c");
                }
            }
            _ => self.handle_csi_standard(params, final_byte),
        }
    }

    fn handle_csi_standard(&mut self, params: &CsiParams, final_byte: u8) {
        let p1 = csi_param(params, 0, 1) as usize;
        match final_byte {
            b'@' => {
                // ICH
                let n = p1.max(1);
                let right = self.right_edge();
                let fill = self.erase_style();
                let (row, col) = (self.cursor_row, self.cursor_col);
                self.buf_mut()
                    .screen_row_mut(row)
                    .insert_blanks(col, n, right, fill);
            }
            b'A' => {
                // CUU
                let limit = self.up_limit();
                self.cursor_row = self.cursor_row.saturating_sub(p1).max(limit);
                self.pending_wrap = false;
            }
            b'B' | b'e' => {
                // CUD / VPR
                let limit = self.down_limit();
                self.cursor_row = (self.cursor_row + p1).min(limit);
                self.pending_wrap = false;
            }
            b'C' | b'a' => {
                // CUF / HPR
                let limit = self.right_limit();
                self.cursor_col = (self.cursor_col + p1).min(limit);
                self.pending_wrap = false;
            }
            b'D' => {
                // CUB
                let limit = self.left_limit();
                self.cursor_col = self.cursor_col.saturating_sub(p1).max(limit);
                self.pending_wrap = false;
            }
            b'E' => {
                // CNL
                let limit = self.down_limit();
                self.cursor_row = (self.cursor_row + p1).min(limit);
                self.cursor_col = self.lmargin;
                self.pending_wrap = false;
            }
            b'F' => {
                // CPL
                let limit = self.up_limit();
                self.cursor_row = self.cursor_row.saturating_sub(p1).max(limit);
                self.cursor_col = self.lmargin;
                self.pending_wrap = false;
            }
            b'G' | b'`' => {
                // CHA / HPA
                let target = p1.saturating_sub(1);
                let (lo, hi) = if self.origin_mode {
                    (self.lmargin, self.rmargin)
                } else {
                    (0, self.columns - 1)
                };
                self.cursor_col = target.clamp(lo, hi);
                self.pending_wrap = false;
            }
            b'H' | b'f' => {
                // CUP / HVP
                let rp = csi_param(params, 0, 1) as usize - 1;
                let cp = csi_param(params, 1, 1) as usize - 1;
                if self.origin_mode {
                    let b = self.buf();
                    let (top, bottom) = (b.scroll_top, b.scroll_bottom);
                    self.cursor_row = (top + rp).clamp(top, bottom);
                    self.cursor_col = (self.lmargin + cp).clamp(self.lmargin, self.rmargin);
                } else {
                    self.cursor_row = rp.min(self.rows - 1);
                    self.cursor_col = cp.min(self.columns - 1);
                }
                self.pending_wrap = false;
            }
            b'I' => {
                // CHT
                self.cursor_col = self.next_tab(self.cursor_col, p1);
                self.pending_wrap = false;
            }
            b'J' => self.erase_display(csi_raw(params, 0)),
            b'K' => self.erase_line(csi_raw(params, 0)),
            b'L' => {
                // IL
                let at = self.cursor_row;
                let (top, bottom) = {
                    let b = self.buf();
                    (b.scroll_top, b.scroll_bottom)
                };
                if at >= top && at <= bottom {
                    let fill = self.erase_style();
                    self.buf_mut().insert_lines(at, p1, fill);
                }
            }
            b'M' => {
                // DL
                let at = self.cursor_row;
                let (top, bottom) = {
                    let b = self.buf();
                    (b.scroll_top, b.scroll_bottom)
                };
                if at >= top && at <= bottom {
                    let fill = self.erase_style();
                    self.buf_mut().delete_lines(at, p1, fill);
                }
            }
            b'P' => {
                // DCH
                let right = self.right_edge();
                let fill = self.erase_style();
                let (row, col) = (self.cursor_row, self.cursor_col);
                self.buf_mut()
                    .screen_row_mut(row)
                    .delete_cells(col, p1, right, fill);
            }
            b'X' => {
                // ECH
                let fill = self.erase_style();
                let (row, col) = (self.cursor_row, self.cursor_col);
                let end = (col + p1).min(self.columns);
                self.buf_mut()
                    .screen_row_mut(row)
                    .clear_range(col, end, fill);
            }
            b'S' => self.scroll_up_active(p1),
            b'T' => {
                let fill = self.erase_style();
                self.buf_mut().scroll_down(p1, fill);
            }
            b'Z' => {
                // CBT
                self.cursor_col = self.prev_tab(self.cursor_col, p1);
                self.pending_wrap = false;
            }
            b'b' => {
                // REP
                if let Some(cp) = self.last_graphic {
                    let n = p1.min(self.rows * self.columns).min(4096);
                    for _ in 0..n {
                        self.print_char(cp);
                    }
                    self.last_graphic = Some(cp);
                }
            }
            b'c' => {
                // DA1：VT220 + ANSI 颜色
                self.output.write(b"\x1b[?62;22c");
            }
            b'd' => {
                // VPA
                let target = p1.saturating_sub(1);
                if self.origin_mode {
                    let b = self.buf();
                    let (top, bottom) = (b.scroll_top, b.scroll_bottom);
                    self.cursor_row = (top + target).clamp(top, bottom);
                } else {
                    self.cursor_row = target.min(self.rows - 1);
                }
                self.pending_wrap = false;
            }
            b'm' => self.sgr(params),
            b'n' => {
                // DSR
                match csi_raw(params, 0) {
                    5 => self.output.write(b"\x1b[0n"),
                    6 => {
                        let seq = format!(
                            "\x1b[{};{}R",
                            self.cursor_row + 1,
                            self.cursor_col + 1
                        );
                        self.output.write(seq.as_bytes());
                    }
                    _ => {}
                }
            }
            b'r' => {
                // DECSTBM
                let top_p = csi_param(params, 0, 1) as usize;
                let bottom_raw = csi_raw(params, 1) as usize;
                let bottom_p = if bottom_raw == 0 {
                    self.rows
                } else {
                    bottom_raw
                };
                if top_p >= 1 && bottom_p <= self.rows && top_p < bottom_p {
                    let b = self.buf_mut();
                    b.scroll_top = top_p - 1;
                    b.scroll_bottom = bottom_p - 1;
                    self.cursor_home();
                }
            }
            b's' => {
                // DECSLRM（左右边距模式开启时）或 SCOSC（保存光标）
                if self.left_right_margin_mode {
                    let left_p = csi_param(params, 0, 1) as usize;
                    let right_raw = csi_raw(params, 1) as usize;
                    let right_p = if right_raw == 0 {
                        self.columns
                    } else {
                        right_raw
                    };
                    if left_p >= 1 && right_p <= self.columns && left_p < right_p {
                        self.lmargin = left_p - 1;
                        self.rmargin = right_p - 1;
                        self.cursor_home();
                    }
                } else {
                    self.save_cursor();
                }
            }
            b'u' => self.restore_cursor(),
            b't' => self.window_op(params),
            b'g' => {
                // TBC
                match csi_raw(params, 0) {
                    0 => {
                        if self.cursor_col < self.tabs.len() {
                            self.tabs[self.cursor_col] = false;
                        }
                    }
                    3 => {
                        for t in self.tabs.iter_mut() {
                            *t = false;
                        }
                    }
                    _ => {}
                }
            }
            b'h' => {
                for p in params {
                    let v = p.first().copied().unwrap_or(0);
                    match v {
                        4 => self.insert_mode = true,
                        20 => self.newline_mode = true,
                        _ => {}
                    }
                }
            }
            b'l' => {
                for p in params {
                    let v = p.first().copied().unwrap_or(0);
                    match v {
                        4 => self.insert_mode = false,
                        20 => self.newline_mode = false,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_csi_private(&mut self, params: &CsiParams, final_byte: u8) {
        match final_byte {
            b'h' => {
                for p in params {
                    self.set_private_mode(p.first().copied().unwrap_or(0), true);
                }
            }
            b'l' => {
                for p in params {
                    self.set_private_mode(p.first().copied().unwrap_or(0), false);
                }
            }
            b'n' => {
                // 私有 DSR：?6n 光标位置；?15n 打印机状态
                match csi_raw(params, 0) {
                    6 => {
                        let seq = format!(
                            "\x1b[?{};{}R",
                            self.cursor_row + 1,
                            self.cursor_col + 1
                        );
                        self.output.write(seq.as_bytes());
                    }
                    15 => self.output.write(b"\x1b[?15;0n"),
                    _ => {}
                }
            }
            b'J' | b'K' => {
                // 选择性擦除：按普通擦除处理
                self.handle_csi_standard(params, final_byte);
            }
            _ => {}
        }
    }

    fn set_private_mode(&mut self, mode: u32, enable: bool) {
        match mode {
            1 => self.cursor_keys_app = enable,
            5 => self.reverse_video = enable,
            6 => {
                self.origin_mode = enable;
                self.cursor_home();
            }
            7 => self.autowrap = enable,
            25 => self.set_cursor_visible(enable),
            47 => {
                if enable {
                    self.enter_alt(false);
                } else {
                    self.leave_alt(false);
                }
            }
            69 => {
                self.left_right_margin_mode = enable;
                if !enable {
                    self.lmargin = 0;
                    self.rmargin = self.columns - 1;
                }
            }
            1047 => {
                if enable {
                    self.enter_alt(true);
                } else {
                    self.leave_alt(true);
                }
            }
            1048 => {
                if enable {
                    self.save_cursor();
                } else {
                    self.restore_cursor();
                }
            }
            1049 => {
                if enable {
                    self.save_cursor();
                    self.enter_alt(true);
                } else {
                    self.leave_alt(true);
                    self.restore_cursor();
                }
            }
            1000 => self.set_mouse_flag(MOUSE_FLAG_NORMAL, enable),
            1002 => self.set_mouse_flag(MOUSE_FLAG_DRAG, enable),
            1003 => self.set_mouse_flag(MOUSE_FLAG_ANY, enable),
            1004 => self.focus_reporting = enable,
            1005 => self.set_mouse_encoding(MouseEncoding::Utf8, enable),
            1006 => self.set_mouse_encoding(MouseEncoding::Sgr, enable),
            1015 => self.set_mouse_encoding(MouseEncoding::Urxvt, enable),
            2004 => self.bracketed_paste = enable,
            2026 => self.synchronized_output = enable,
            _ => {}
        }
    }

    fn set_mouse_flag(&mut self, flag: u8, enable: bool) {
        if enable {
            self.mouse_flags |= flag;
        } else {
            self.mouse_flags &= !flag;
        }
    }

    fn set_mouse_encoding(&mut self, encoding: MouseEncoding, enable: bool) {
        if enable {
            self.mouse_encoding = encoding;
        } else if self.mouse_encoding == encoding {
            self.mouse_encoding = MouseEncoding::Default;
        }
    }

    fn decscusr(&mut self, ps: u32) {
        let shape = match ps {
            0 | 1 | 2 => 0,
            3 | 4 => 1,
            5 | 6 => 2,
            _ => return,
        };
        self.decscusr_style = shape;
    }

    fn report_mode(&mut self, private: u8, ps: u32) {
        let state = self.mode_state(private, ps);
        let value = match state {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        };
        let seq = if private == b'?' {
            format!("\x1b[?{};{}$y", ps, value)
        } else {
            format!("\x1b[{};{}$y", ps, value)
        };
        self.output.write(seq.as_bytes());
    }

    fn mode_state(&self, private: u8, ps: u32) -> Option<bool> {
        if private == b'?' {
            match ps {
                1 => Some(self.cursor_keys_app),
                5 => Some(self.reverse_video),
                6 => Some(self.origin_mode),
                7 => Some(self.autowrap),
                25 => Some(self.cursor_visible),
                47 | 1047 | 1049 => Some(self.use_alt),
                69 => Some(self.left_right_margin_mode),
                1000 => Some(self.mouse_flags & MOUSE_FLAG_NORMAL != 0),
                1002 => Some(self.mouse_flags & MOUSE_FLAG_DRAG != 0),
                1003 => Some(self.mouse_flags & MOUSE_FLAG_ANY != 0),
                1004 => Some(self.focus_reporting),
                1005 => Some(self.mouse_encoding == MouseEncoding::Utf8),
                1006 => Some(self.mouse_encoding == MouseEncoding::Sgr),
                1015 => Some(self.mouse_encoding == MouseEncoding::Urxvt),
                2004 => Some(self.bracketed_paste),
                2026 => Some(self.synchronized_output),
                _ => None,
            }
        } else {
            match ps {
                4 => Some(self.insert_mode),
                20 => Some(self.newline_mode),
                _ => None,
            }
        }
    }

    fn window_op(&mut self, params: &CsiParams) {
        match csi_raw(params, 0) {
            14 => {
                // 文本区像素尺寸
                let h = self.rows as i64 * self.cell_height_pixels as i64;
                let w = self.columns as i64 * self.cell_width_pixels as i64;
                let seq = format!("\x1b[4;{};{}t", h, w);
                self.output.write(seq.as_bytes());
            }
            18 => {
                // 文本区字符尺寸
                let seq = format!("\x1b[8;{};{}t", self.rows, self.columns);
                self.output.write(seq.as_bytes());
            }
            _ => {}
        }
    }

    // ── SGR ──────────────────────────────────────────────────────

    fn sgr(&mut self, params: &CsiParams) {
        if params.is_empty() {
            self.pen_fg = style::COLOR_INDEX_FOREGROUND;
            self.pen_bg = style::COLOR_INDEX_BACKGROUND;
            self.effects = 0;
            return;
        }
        let mut i = 0usize;
        while i < params.len() {
            let param = &params[i];
            let code = param.first().copied().unwrap_or(0);
            match code {
                0 => {
                    self.pen_fg = style::COLOR_INDEX_FOREGROUND;
                    self.pen_bg = style::COLOR_INDEX_BACKGROUND;
                    self.effects = 0;
                }
                1 => self.effects |= style::CHARACTER_ATTRIBUTE_BOLD,
                2 => self.effects |= style::CHARACTER_ATTRIBUTE_DIM,
                3 => self.effects |= style::CHARACTER_ATTRIBUTE_ITALIC,
                4 => {
                    let sub = param.get(1).copied().unwrap_or(1);
                    if sub == 0 {
                        self.effects &= !style::CHARACTER_ATTRIBUTE_UNDERLINE;
                    } else {
                        self.effects |= style::CHARACTER_ATTRIBUTE_UNDERLINE;
                    }
                }
                5 | 6 => self.effects |= style::CHARACTER_ATTRIBUTE_BLINK,
                7 => self.effects |= style::CHARACTER_ATTRIBUTE_INVERSE,
                8 => self.effects |= style::CHARACTER_ATTRIBUTE_INVISIBLE,
                9 => self.effects |= style::CHARACTER_ATTRIBUTE_STRIKETHROUGH,
                21 => self.effects |= style::CHARACTER_ATTRIBUTE_UNDERLINE,
                22 => {
                    self.effects &=
                        !(style::CHARACTER_ATTRIBUTE_BOLD | style::CHARACTER_ATTRIBUTE_DIM)
                }
                23 => self.effects &= !style::CHARACTER_ATTRIBUTE_ITALIC,
                24 => self.effects &= !style::CHARACTER_ATTRIBUTE_UNDERLINE,
                25 => self.effects &= !style::CHARACTER_ATTRIBUTE_BLINK,
                27 => self.effects &= !style::CHARACTER_ATTRIBUTE_INVERSE,
                28 => self.effects &= !style::CHARACTER_ATTRIBUTE_INVISIBLE,
                29 => self.effects &= !style::CHARACTER_ATTRIBUTE_STRIKETHROUGH,
                30..=37 => self.pen_fg = code as i32 - 30,
                38 => {
                    if let Some((color, extra)) = parse_extended_color(params, i) {
                        self.pen_fg = color;
                        i += extra;
                    }
                }
                39 => self.pen_fg = style::COLOR_INDEX_FOREGROUND,
                40..=47 => self.pen_bg = code as i32 - 40,
                48 => {
                    if let Some((color, extra)) = parse_extended_color(params, i) {
                        self.pen_bg = color;
                        i += extra;
                    }
                }
                49 => self.pen_bg = style::COLOR_INDEX_BACKGROUND,
                58 => {
                    // 下划线颜色：不建模，只吃掉参数
                    if let Some((_, extra)) = parse_extended_color(params, i) {
                        i += extra;
                    }
                }
                59 => {}
                90..=97 => self.pen_fg = code as i32 - 90 + 8,
                100..=107 => self.pen_bg = code as i32 - 100 + 8,
                _ => {}
            }
            i += 1;
        }
    }

    // ── OSC ──────────────────────────────────────────────────────

    fn handle_osc(&mut self, data: &[u8]) {
        let text = String::from_utf8_lossy(data);
        let (cmd, rest) = match text.split_once(';') {
            Some((c, r)) => (c, r),
            None => (text.as_ref(), ""),
        };
        match cmd {
            "0" | "2" => {
                let new_title = rest.to_string();
                if self.title.as_deref() != Some(new_title.as_str()) {
                    let old = self.title.replace(new_title);
                    self.output
                        .title_changed(old.as_deref(), self.title.as_deref());
                }
            }
            "1" => { /* 图标名：不跟踪 */ }
            "4" => self.osc_palette(rest),
            "10" | "11" | "12" => {
                let index = match cmd {
                    "10" => 256usize,
                    "11" => 257,
                    _ => 258,
                };
                if let Some(spec) = rest.split(';').next() {
                    if spec.trim() == "?" {
                        // OSC 10/11/12;? 查询：回当前前景/背景/光标色（xterm rgb:16bit 口径）。
                        let resp = self.osc_query_color_response(cmd, index);
                        self.output.write(&resp);
                    } else if let Some(color) = colors::parse_x_color(spec) {
                        if self.colors.set_index(index, color) {
                            self.output.colors_changed();
                        }
                    }
                }
            }
            "104" => {
                let changed = if rest.is_empty() {
                    self.colors.reset_all()
                } else {
                    let indices: Vec<usize> = rest
                        .split(';')
                        .filter_map(|t| t.trim().parse::<usize>().ok())
                        .collect();
                    self.colors.reset_indices(&indices)
                };
                if changed {
                    self.output.colors_changed();
                }
            }
            "110" | "111" | "112" => {
                let index = match cmd {
                    "110" => 256usize,
                    "111" => 257,
                    _ => 258,
                };
                if self.colors.reset_index(index) {
                    self.output.colors_changed();
                }
            }
            "8" => self.osc_hyperlink(rest),
            "52" => self.osc_clipboard(rest),
            "133" => self.osc_semantic(rest),
            _ => {}
        }
    }

    /// OSC 133（FinalTerm shell integration）：
    /// `A` 提示符开始、`B` 提示符结束、`C` 命令提交、`D[;exit]` 命令结束。
    /// 未知子标记忽略；不把控制序列写进屏幕，也不产生 PTY 应答。
    fn osc_semantic(&mut self, rest: &str) {
        let mut parts = rest.split(';');
        let kind = parts.next().unwrap_or("").trim();
        let mark = match kind {
            "A" => SemanticMark::PromptStart,
            "B" => SemanticMark::PromptEnd,
            "C" => SemanticMark::CommandStart,
            "D" => SemanticMark::CommandEnd,
            _ => return,
        };
        let exit_code = if matches!(mark, SemanticMark::CommandEnd) {
            parts
                .next()
                .and_then(|token| token.trim().parse::<i32>().ok())
        } else {
            None
        };
        self.output.semantic_mark(mark, exit_code);
    }

    fn osc_palette(&mut self, rest: &str) {
        let tokens: Vec<&str> = rest.split(';').collect();
        let mut changed = false;
        let mut i = 0usize;
        while i + 1 < tokens.len() {
            let idx = tokens[i].trim().parse::<usize>().ok();
            let spec = tokens[i + 1];
            i += 2;
            if let Some(idx) = idx {
                if idx < 256 {
                    if spec.trim() == "?" {
                        // OSC 4;<idx>;? 查询：回当前调色板色（xterm rgb:16bit 口径）。
                        let resp = self.osc_query_color_response(&format!("4;{idx}"), idx);
                        self.output.write(&resp);
                    } else if let Some(color) = colors::parse_x_color(spec) {
                        changed |= self.colors.set_index(idx, color);
                    }
                }
            }
        }
        if changed {
            self.output.colors_changed();
        }
    }

    /// OSC 颜色查询响应：`rgb:RRRR/GGGG/BBBB`（8bit → 16bit 按 xterm 口径 ×0x101），
    /// BEL 结尾；与 DA/DSR 一样经 `output.write` 写回 guest 侧输入。
    /// `label` 为响应前缀：OSC 4 传 `4;<idx>`，OSC 10/11/12 传命令号本身。
    fn osc_query_color_response(&self, label: &str, index: usize) -> Vec<u8> {
        let c = self.colors.current[index];
        let r = (((c >> 16) & 0xFF) as u16) * 0x101;
        let g = (((c >> 8) & 0xFF) as u16) * 0x101;
        let b = ((c & 0xFF) as u16) * 0x101;
        format!("\x1b]{label};rgb:{r:04x}/{g:04x}/{b:04x}\x07").into_bytes()
    }

    fn osc_hyperlink(&mut self, rest: &str) {
        // rest = params;uri
        let uri = match rest.split_once(';') {
            Some((_params, uri)) => uri,
            None => "",
        };
        if uri.is_empty() || uri.len() > MAX_LINK_URI_BYTES {
            self.active_link = None;
        } else {
            self.active_link = Some(uri.to_string());
        }
    }

    fn osc_clipboard(&mut self, rest: &str) {
        let mut parts = rest.splitn(2, ';');
        let _selection = parts.next().unwrap_or("");
        let payload = match parts.next() {
            Some(p) => p,
            None => return,
        };
        if payload == "?" {
            // 安全加固：禁止前台 guest 通过 OSC 52 `?` 主动读取宿主剪贴板。
            // 读剪贴板只能由用户显式交互（长按/菜单/快捷键）触发，guest 发来的请求直接忽略。
            return;
        }
        let bytes = payload.as_bytes();
        if bytes.len() > MAX_CLIPBOARD_B64_BYTES {
            return;
        }
        let decoded = match colors::base64_decode(bytes) {
            Some(d) => d,
            None => return,
        };
        if decoded.is_empty() || decoded.len() > MAX_CLIPBOARD_BYTES {
            return;
        }
        let text = String::from_utf8_lossy(&decoded).into_owned();
        self.output.copy_to_clipboard(&text);
    }

    /// DECSTR（CSI ! p）：软复位——光标/画笔/模式复位，屏幕内容与调色板保留。
    fn soft_reset(&mut self) {
        self.reset_modes_and_pen();
        self.pen_fg = style::COLOR_INDEX_FOREGROUND;
        self.pen_bg = style::COLOR_INDEX_BACKGROUND;
        self.effects = 0;
        self.decscusr_style = 0;
        self.saved_main = None;
        self.saved_alt = None;
        self.charsets = [Charset::Ascii; 4];
        self.gl = 0;
        self.left_right_margin_mode = false;
        self.lmargin = 0;
        self.rmargin = self.columns - 1;
        self.origin_mode = false;
        let b = self.buf_mut();
        b.reset_scroll_region();
        self.cursor_row = self.cursor_row.min(self.rows - 1);
        self.cursor_col = self.cursor_col.min(self.columns - 1);
        self.pending_wrap = false;
    }
}

// ── 解析器回调实现 ────────────────────────────────────────────────

impl VtHandler for Emulator {
    fn vt_print(&mut self, cp: u32) {
        let mapped = if let Some(shift) = self.single_shift.take() {
            let cs = self.charsets.get(shift as usize).copied().unwrap_or(Charset::Ascii);
            map_charset(cs, cp)
        } else {
            let cs = self.charsets.get(self.gl as usize).copied().unwrap_or(Charset::Ascii);
            map_charset(cs, cp)
        };
        self.print_char(mapped);
    }

    fn vt_execute(&mut self, byte: u8) {
        self.execute(byte);
    }

    fn vt_csi(&mut self, private: u8, params: &CsiParams, interm: &[u8], final_byte: u8) {
        self.handle_csi(private, params, interm, final_byte);
    }

    fn vt_esc(&mut self, interm: &[u8], final_byte: u8) {
        self.handle_esc(interm, final_byte);
    }

    fn vt_osc(&mut self, data: &[u8]) {
        self.handle_osc(data);
    }

    fn vt_dcs(&mut self, data: &[u8]) {
        if let Some(response) = termcap::handle_dcs(data, self.columns, self.rows) {
            self.output.write(&response);
        }
    }
}

// ── 辅助函数 ──────────────────────────────────────────────────────

fn default_tabs(columns: usize) -> Vec<bool> {
    (0..columns).map(|c| c % 8 == 0 && c != 0).collect()
}

fn resize_tabs(old: &[bool], columns: usize) -> Vec<bool> {
    let mut tabs = Vec::with_capacity(columns);
    for c in 0..columns {
        if c < old.len() {
            tabs.push(old[c]);
        } else {
            tabs.push(c % 8 == 0 && c != 0);
        }
    }
    tabs
}

fn charset_from(final_byte: u8) -> Charset {
    match final_byte {
        b'0' => Charset::DecGraphics,
        b'A' => Charset::Uk,
        _ => Charset::Ascii,
    }
}

/// 字符集映射（仅对 ASCII 可打印区 0x20..=0x7E 生效）。
fn map_charset(cs: Charset, cp: u32) -> u32 {
    if !(0x20..=0x7E).contains(&cp) {
        return cp;
    }
    match cs {
        Charset::Ascii => cp,
        Charset::Uk => {
            if cp == b'#' as u32 {
                0x00A3
            } else {
                cp
            }
        }
        Charset::DecGraphics => decode_special_graphics(cp),
    }
}

/// DEC Special Graphics 字符集（0x60..=0x7E 的线框/符号映射表，取自 VT100 手册）。
fn decode_special_graphics(cp: u32) -> u32 {
    match cp {
        0x5F => 0x0020, // 空白
        0x60 => 0x25C6, // ◆
        0x61 => 0x2592, // ▒
        0x62 => 0x2409, // ␉
        0x63 => 0x240C, // ␌
        0x64 => 0x240D, // ␍
        0x65 => 0x240A, // ␊
        0x66 => 0x00B0, // °
        0x67 => 0x00B1, // ±
        0x68 => 0x2424, // ␤
        0x69 => 0x240B, // ␋
        0x6A => 0x2518, // ┘
        0x6B => 0x2510, // ┐
        0x6C => 0x250C, // ┌
        0x6D => 0x2514, // └
        0x6E => 0x253C, // ┼
        0x6F => 0x23BA, // ⎺
        0x70 => 0x23BB, // ⎻
        0x71 => 0x2500, // ─
        0x72 => 0x23BC, // ⎼
        0x73 => 0x23BD, // ⎽
        0x74 => 0x251C, // ├
        0x75 => 0x2524, // ┤
        0x76 => 0x2534, // ┴
        0x77 => 0x252C, // ┬
        0x78 => 0x2502, // │
        0x79 => 0x2264, // ≤
        0x7A => 0x2265, // ≥
        0x7B => 0x03C0, // π
        0x7C => 0x2260, // ≠
        0x7D => 0x00A3, // £
        0x7E => 0x00B7, // ·
        _ => cp,
    }
}

/// 解析 SGR 38/48/58 的扩展颜色参数。返回 `(颜色值, 额外消耗的参数个数)`。
///
/// 支持冒号子参数形式（`38:5:n`、`38:2:r:g:b`、`38:2::r:g:b`）与分号形式
/// （`38;5;n`、`38;2;r;g;b`）。
fn parse_extended_color(params: &CsiParams, i: usize) -> Option<(i32, usize)> {
    let param = params.get(i)?;
    if param.len() > 1 {
        let sub = &param[1..];
        match sub[0] {
            5 => {
                let idx = sub.get(1).copied().unwrap_or(0) & 0xFF;
                Some((idx as i32, 0))
            }
            2 => {
                let (r, g, b) = if sub.len() >= 5 {
                    (sub[2], sub[3], sub[4])
                } else if sub.len() >= 4 {
                    (sub[1], sub[2], sub[3])
                } else {
                    return None;
                };
                Some((truecolor(r, g, b), 0))
            }
            _ => None,
        }
    } else {
        let kind = params.get(i + 1)?.first().copied().unwrap_or(0);
        match kind {
            5 => {
                let idx = params.get(i + 2)?.first().copied().unwrap_or(0) & 0xFF;
                Some((idx as i32, 2))
            }
            2 => {
                let r = params.get(i + 2)?.first().copied().unwrap_or(0);
                let g = params.get(i + 3)?.first().copied().unwrap_or(0);
                let b = params.get(i + 4)?.first().copied().unwrap_or(0);
                Some((truecolor(r, g, b), 4))
            }
            _ => None,
        }
    }
}

fn truecolor(r: u32, g: u32, b: u32) -> i32 {
    (0xFF00_0000u32 | ((r & 0xFF) << 16) | ((g & 0xFF) << 8) | (b & 0xFF)) as i32
}

/// 把数值按 UTF-8 追加到字节缓冲（鼠标 UTF-8 坐标编码用）。
fn push_utf8(out: &mut Vec<u8>, v: u32) {
    if let Some(ch) = char::from_u32(v) {
        let mut buf = [0u8; 4];
        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
    }
}