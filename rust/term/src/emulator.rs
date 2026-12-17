// 本文件移植自 Termux terminal-emulator 的 TerminalEmulator.java（Apache-2.0，v0.119.0-beta.3），
// 并保留证道补丁：DECSLRM+BS 光标钳制、行复用清换行/链接标志、IL 清自动换行标志、DCS/OSC 超限整条丢弃、
// OSC 8 超链接（仅显式闭合登记、跨度超限丢弃、绕回登记）、OSC 52 长度上限、标题栈等。
//! VT 终端仿真状态机：UTF-8 解码 → 控制字符 → ESC/CSI/OSC/DCS/APC → 屏幕缓冲与回调。

use crate::buffer::Buffer;
use crate::colors::Colors;
use crate::style::{
    self, CHARACTER_ATTRIBUTE_BLINK, CHARACTER_ATTRIBUTE_BOLD, CHARACTER_ATTRIBUTE_DIM,
    CHARACTER_ATTRIBUTE_INVERSE, CHARACTER_ATTRIBUTE_INVISIBLE, CHARACTER_ATTRIBUTE_ITALIC,
    CHARACTER_ATTRIBUTE_PROTECTED, CHARACTER_ATTRIBUTE_STRIKETHROUGH,
    CHARACTER_ATTRIBUTE_UNDERLINE, COLOR_INDEX_BACKGROUND, COLOR_INDEX_CURSOR,
    COLOR_INDEX_FOREGROUND, NUM_INDEXED_COLORS,
};
use crate::termcap;
use crate::wcwidth;

pub const MOUSE_LEFT_BUTTON: i32 = 0;
pub const MOUSE_LEFT_BUTTON_MOVED: i32 = 32;
pub const MOUSE_WHEELUP_BUTTON: i32 = 64;
pub const MOUSE_WHEELDOWN_BUTTON: i32 = 65;

pub const UNICODE_REPLACEMENT_CHAR: i32 = 0xFFFD;

pub const TERMINAL_TRANSCRIPT_ROWS_MIN: i32 = 100;
pub const TERMINAL_TRANSCRIPT_ROWS_MAX: i32 = 50000;
pub const DEFAULT_TERMINAL_TRANSCRIPT_ROWS: i32 = 2000;

pub const TERMINAL_CURSOR_STYLE_BLOCK: i32 = 0;
pub const TERMINAL_CURSOR_STYLE_UNDERLINE: i32 = 1;
pub const TERMINAL_CURSOR_STYLE_BAR: i32 = 2;
pub const DEFAULT_TERMINAL_CURSOR_STYLE: i32 = TERMINAL_CURSOR_STYLE_BLOCK;

const MAX_ESCAPE_PARAMETERS: usize = 32;
const MAX_OSC_STRING_LENGTH: usize = 8192;
const MAX_OSC52_STRING_LENGTH: usize = 100 * 1024 + 10;
const MAX_OSC_DISCARD_LENGTH: usize = 1024 * 1024;

// Escape states
const ESC_NONE: i32 = 0;
const ESC: i32 = 1;
const ESC_POUND: i32 = 2;
const ESC_SELECT_LEFT_PAREN: i32 = 3;
const ESC_SELECT_RIGHT_PAREN: i32 = 4;
const ESC_CSI: i32 = 6;
const ESC_CSI_QUESTIONMARK: i32 = 7;
const ESC_CSI_DOLLAR: i32 = 8;
const ESC_PERCENT: i32 = 9;
const ESC_OSC: i32 = 10;
const ESC_OSC_ESC: i32 = 11;
const ESC_CSI_BIGGERTHAN: i32 = 12;
const ESC_P: i32 = 13;
const ESC_CSI_QUESTIONMARK_ARG_DOLLAR: i32 = 14;
const ESC_CSI_ARGS_SPACE: i32 = 15;
const ESC_CSI_ARGS_ASTERIX: i32 = 16;
const ESC_CSI_DOUBLE_QUOTE: i32 = 17;
const ESC_CSI_SINGLE_QUOTE: i32 = 18;
const ESC_CSI_EXCLAMATION: i32 = 19;
const ESC_APC: i32 = 20;
const ESC_APC_ESCAPE: i32 = 21;
const ESC_CSI_UNSUPPORTED_PARAMETER_BYTE: i32 = 22;
const ESC_CSI_UNSUPPORTED_INTERMEDIATE_BYTE: i32 = 23;

// DECSET 位（与 Java 常量同值）
const DECSET_BIT_APPLICATION_CURSOR_KEYS: i32 = 1;
const DECSET_BIT_REVERSE_VIDEO: i32 = 1 << 1;
const DECSET_BIT_ORIGIN_MODE: i32 = 1 << 2;
const DECSET_BIT_AUTOWRAP: i32 = 1 << 3;
const DECSET_BIT_CURSOR_ENABLED: i32 = 1 << 4;
const DECSET_BIT_APPLICATION_KEYPAD: i32 = 1 << 5;
const DECSET_BIT_MOUSE_TRACKING_PRESS_RELEASE: i32 = 1 << 6;
const DECSET_BIT_MOUSE_TRACKING_BUTTON_EVENT: i32 = 1 << 7;
const DECSET_BIT_SEND_FOCUS_EVENTS: i32 = 1 << 8;
const DECSET_BIT_MOUSE_PROTOCOL_SGR: i32 = 1 << 9;
const DECSET_BIT_BRACKETED_PASTE_MODE: i32 = 1 << 10;
const DECSET_BIT_LEFTRIGHT_MARGIN_MODE: i32 = 1 << 11;
const DECSET_BIT_RECTANGULAR_CHANGEATTRIBUTE: i32 = 1 << 12;

/// 终端输出回调（对应 Java `TerminalOutput`）。
/// 必须 Send：终端句柄由统一桥跨线程安全持有（JNI 回调由桥层在对象锁外派发）。
pub trait Output: Send {
    /// 写回终端客户端（键盘/鼠标应答、标题改写、粘贴内容等）。
    fn write(&mut self, data: &[u8]);
    fn title_changed(&mut self, old_title: Option<&str>, new_title: Option<&str>);
    fn copy_to_clipboard(&mut self, text: &str);
    fn paste_from_clipboard(&mut self);
    fn bell(&mut self);
    fn colors_changed(&mut self);
}

/// 会话客户端回调（对应 Java `TerminalSessionClient` 中仿真器会调用的部分）。
pub trait SessionClient: Send {
    fn cursor_style(&self) -> Option<i32> {
        None
    }
    fn cursor_state_changed(&mut self, _state: bool) {}
    fn log_warn(&mut self, _tag: &str, _message: &str) {}
    fn log_error(&mut self, _tag: &str, _message: &str) {}
}

/// 空输出（测试/占位）。
pub struct NullOutput;
impl Output for NullOutput {
    fn write(&mut self, _data: &[u8]) {}
    fn title_changed(&mut self, _old: Option<&str>, _new: Option<&str>) {}
    fn copy_to_clipboard(&mut self, _text: &str) {}
    fn paste_from_clipboard(&mut self) {}
    fn bell(&mut self) {}
    fn colors_changed(&mut self) {}
}

pub struct NullClient;
impl SessionClient for NullClient {}

#[derive(Clone, Debug)]
struct SavedScreenState {
    saved_cursor_row: i32,
    saved_cursor_col: i32,
    saved_effect: i32,
    saved_fore_color: i32,
    saved_back_color: i32,
    saved_dec_flags: i32,
    use_line_drawing_g0: bool,
    use_line_drawing_g1: bool,
    use_line_drawing_uses_g0: bool,
}

impl Default for SavedScreenState {
    fn default() -> Self {
        SavedScreenState {
            saved_cursor_row: 0,
            saved_cursor_col: 0,
            saved_effect: 0,
            saved_fore_color: 0,
            saved_back_color: 0,
            saved_dec_flags: 0,
            use_line_drawing_g0: false,
            use_line_drawing_g1: false,
            use_line_drawing_uses_g0: true,
        }
    }
}

pub struct Emulator {
    output: Box<dyn Output>,
    client: Option<Box<dyn SessionClient>>,
    title: Option<String>,
    title_stack: Vec<Option<String>>,
    cursor_row: i32,
    cursor_col: i32,
    rows: i32,
    columns: i32,
    cell_width_pixels: i32,
    cell_height_pixels: i32,
    cursor_style: i32,
    main_buffer: Buffer,
    alt_buffer: Buffer,
    alt_active: bool,
    open_link_uri: Option<String>,
    link_start_row: i32,
    link_start_col: i32,
    link_start_abs_row: i64,
    lines_scrolled: i64,
    arg_index: i32,
    args: [i32; MAX_ESCAPE_PARAMETERS],
    args_sub_params_bit_set: u32,
    osc_or_device_control_args: String,
    osc_args_utf16_len: usize,
    osc_args_dropped: bool,
    osc_args_discarded: usize,
    dcs_args_dropped: bool,
    continue_sequence: bool,
    escape_state: i32,
    saved_state_main: SavedScreenState,
    saved_state_alt: SavedScreenState,
    use_line_drawing_g0: bool,
    use_line_drawing_g1: bool,
    use_line_drawing_uses_g0: bool,
    current_decset_flags: i32,
    saved_decset_flags: i32,
    insert_mode: bool,
    tab_stop: Vec<bool>,
    top_margin: i32,
    bottom_margin: i32,
    left_margin: i32,
    right_margin: i32,
    about_to_auto_wrap: bool,
    cursor_blinking_enabled: bool,
    cursor_blink_state: bool,
    fore_color: i32,
    back_color: i32,
    underline_color: i32,
    effect: i32,
    scroll_counter: i32,
    top_row: i32,
    auto_scroll_disabled: bool,
    utf8_to_follow: u8,
    utf8_index: u8,
    utf8_input_buffer: [u8; 4],
    last_emitted_code_point: i32,
    colors: Colors,
}

fn get_terminal_transcript_rows(transcript_rows: Option<i32>) -> usize {
    match transcript_rows {
        Some(v) if (TERMINAL_TRANSCRIPT_ROWS_MIN..=TERMINAL_TRANSCRIPT_ROWS_MAX).contains(&v) => {
            v as usize
        }
        _ => DEFAULT_TERMINAL_TRANSCRIPT_ROWS as usize,
    }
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
    ) -> Self {
        let total = get_terminal_transcript_rows(transcript_rows);
        let main_buffer = Buffer::new(columns as usize, total, rows as usize);
        let alt_buffer = Buffer::new(columns as usize, rows as usize, rows as usize);
        let mut em = Emulator {
            output,
            client,
            title: None,
            title_stack: Vec::new(),
            cursor_row: 0,
            cursor_col: 0,
            rows,
            columns,
            cell_width_pixels,
            cell_height_pixels,
            cursor_style: DEFAULT_TERMINAL_CURSOR_STYLE,
            main_buffer,
            alt_buffer,
            alt_active: false,
            open_link_uri: None,
            link_start_row: -1,
            link_start_col: -1,
            link_start_abs_row: -1,
            lines_scrolled: 0,
            arg_index: 0,
            args: [-1; MAX_ESCAPE_PARAMETERS],
            args_sub_params_bit_set: 0,
            osc_or_device_control_args: String::new(),
            osc_args_utf16_len: 0,
            osc_args_dropped: false,
            osc_args_discarded: 0,
            dcs_args_dropped: false,
            continue_sequence: false,
            escape_state: ESC_NONE,
            saved_state_main: SavedScreenState::default(),
            saved_state_alt: SavedScreenState::default(),
            use_line_drawing_g0: false,
            use_line_drawing_g1: false,
            use_line_drawing_uses_g0: true,
            current_decset_flags: 0,
            saved_decset_flags: 0,
            insert_mode: false,
            tab_stop: vec![false; columns.max(0) as usize],
            top_margin: 0,
            bottom_margin: rows,
            left_margin: 0,
            right_margin: columns,
            about_to_auto_wrap: false,
            cursor_blinking_enabled: false,
            cursor_blink_state: false,
            fore_color: COLOR_INDEX_FOREGROUND,
            back_color: COLOR_INDEX_BACKGROUND,
            underline_color: COLOR_INDEX_FOREGROUND,
            effect: 0,
            scroll_counter: 0,
            top_row: 0,
            auto_scroll_disabled: false,
            utf8_to_follow: 0,
            utf8_index: 0,
            utf8_input_buffer: [0; 4],
            last_emitted_code_point: -1,
            colors: Colors::new(),
        };
        em.reset();
        em
    }

    pub fn update_terminal_session_client(&mut self, client: Option<Box<dyn SessionClient>>) {
        self.client = client;
        self.set_cursor_style();
        self.set_cursor_blink_state(true);
    }

    pub fn screen(&self) -> &Buffer {
        if self.alt_active {
            &self.alt_buffer
        } else {
            &self.main_buffer
        }
    }

    fn screen_mut(&mut self) -> &mut Buffer {
        if self.alt_active {
            &mut self.alt_buffer
        } else {
            &mut self.main_buffer
        }
    }

    pub fn is_alternate_buffer_active(&self) -> bool {
        self.alt_active
    }

    pub fn rows(&self) -> i32 {
        self.rows
    }

    pub fn columns(&self) -> i32 {
        self.columns
    }

    pub fn colors(&self) -> &Colors {
        &self.colors
    }

    pub fn colors_mut(&mut self) -> &mut Colors {
        &mut self.colors
    }

    pub fn get_title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// 主题调色板下发：同时替换默认色表与当前色表（不触发 colorsChanged 回调，
    /// 对应 Java `TerminalColors.reset()` 的语义）。
    pub fn apply_palette(&mut self, palette: &[i32]) {
        self.colors.set_default_palette_and_reset(palette);
    }

    /// 恢复单个颜色索引到默认色（不触发回调，对应 Java `TerminalColors.reset(int)`）。
    pub fn reset_color_index(&mut self, index: usize) {
        self.colors.reset_at(index);
    }

    /// 外部设定光标样式（Java 侧客户端的样式偏好）；非法值回落默认块状。
    pub fn set_cursor_style_value(&mut self, style: i32) {
        self.cursor_style = if style == TERMINAL_CURSOR_STYLE_BLOCK
            || style == TERMINAL_CURSOR_STYLE_UNDERLINE
            || style == TERMINAL_CURSOR_STYLE_BAR
        {
            style
        } else {
            DEFAULT_TERMINAL_CURSOR_STYLE
        };
    }

    /// 当前屏某外部行的只读快照（渲染/Activity 链接扫描用）。
    pub fn row_snapshot(&self, external_row: i32) -> crate::buffer::RowSnapshot {
        self.screen().snapshot_row(external_row)
    }

    /// 选区文本（带 join 开关，对应 Java TerminalBuffer 的三个重载）。
    #[allow(clippy::too_many_arguments)]
    pub fn selected_text_ex(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        join_back_lines: bool,
        join_full_lines: bool,
    ) -> String {
        self.screen()
            .selected_text(x1, y1, x2, y2, join_back_lines, join_full_lines)
    }

    pub fn word_at_location(&self, x: i32, y: i32) -> String {
        self.screen().get_word_at_location(x, y)
    }

    pub fn link_at(&self, screen_row: i32, column: usize) -> Option<&str> {
        self.screen().get_link_at(screen_row, column)
    }

    pub fn active_transcript_rows(&self) -> usize {
        self.screen().active_transcript_rows()
    }

    pub fn active_rows(&self) -> usize {
        self.screen().active_rows()
    }

    /// 当前 OSC/DCS 累积缓冲长度（UTF-16 单位；测试/诊断用）。
    pub fn osc_buffer_length(&self) -> usize {
        self.osc_args_utf16_len
    }

    pub fn get_cursor_row(&self) -> i32 {
        self.cursor_row
    }

    pub fn get_cursor_col(&self) -> i32 {
        self.cursor_col
    }

    pub fn get_cursor_style(&self) -> i32 {
        self.cursor_style
    }

    pub fn set_cursor_style(&mut self) {
        let style = self.client.as_ref().and_then(|c| c.cursor_style());
        self.cursor_style = match style {
            Some(v)
                if v == TERMINAL_CURSOR_STYLE_BLOCK
                    || v == TERMINAL_CURSOR_STYLE_UNDERLINE
                    || v == TERMINAL_CURSOR_STYLE_BAR =>
            {
                v
            }
            _ => DEFAULT_TERMINAL_CURSOR_STYLE,
        };
    }

    pub fn is_reverse_video(&self) -> bool {
        self.is_decset_internal_bit_set(DECSET_BIT_REVERSE_VIDEO)
    }

    pub fn is_cursor_enabled(&self) -> bool {
        self.is_decset_internal_bit_set(DECSET_BIT_CURSOR_ENABLED)
    }

    pub fn should_cursor_be_visible(&self) -> bool {
        if !self.is_cursor_enabled() {
            false
        } else if self.cursor_blinking_enabled {
            self.cursor_blink_state
        } else {
            true
        }
    }

    pub fn set_cursor_blinking_enabled(&mut self, enabled: bool) {
        self.cursor_blinking_enabled = enabled;
    }

    pub fn set_cursor_blink_state(&mut self, state: bool) {
        self.cursor_blink_state = state;
    }

    pub fn is_keypad_application_mode(&self) -> bool {
        self.is_decset_internal_bit_set(DECSET_BIT_APPLICATION_KEYPAD)
    }

    pub fn is_cursor_keys_application_mode(&self) -> bool {
        self.is_decset_internal_bit_set(DECSET_BIT_APPLICATION_CURSOR_KEYS)
    }

    pub fn is_mouse_tracking_active(&self) -> bool {
        self.is_decset_internal_bit_set(DECSET_BIT_MOUSE_TRACKING_PRESS_RELEASE)
            || self.is_decset_internal_bit_set(DECSET_BIT_MOUSE_TRACKING_BUTTON_EVENT)
    }

    pub fn get_scroll_counter(&self) -> i32 {
        self.scroll_counter
    }

    pub fn clear_scroll_counter(&mut self) {
        self.scroll_counter = 0;
    }

    pub fn is_auto_scroll_disabled(&self) -> bool {
        self.auto_scroll_disabled
    }

    pub fn toggle_auto_scroll_disabled(&mut self) {
        self.auto_scroll_disabled = !self.auto_scroll_disabled;
    }

    pub fn get_top_row(&self) -> i32 {
        self.top_row
    }

    pub fn set_top_row(&mut self, top_row: i32) {
        self.top_row = top_row;
    }

    fn is_decset_internal_bit_set(&self, bit: i32) -> bool {
        (self.current_decset_flags & bit) != 0
    }

    fn set_decset_internal_bit(&mut self, internal_bit: i32, set: bool) {
        if set {
            if internal_bit == DECSET_BIT_MOUSE_TRACKING_PRESS_RELEASE {
                self.set_decset_internal_bit(DECSET_BIT_MOUSE_TRACKING_BUTTON_EVENT, false);
            } else if internal_bit == DECSET_BIT_MOUSE_TRACKING_BUTTON_EVENT {
                self.set_decset_internal_bit(DECSET_BIT_MOUSE_TRACKING_PRESS_RELEASE, false);
            }
        }
        if set {
            self.current_decset_flags |= internal_bit;
        } else {
            self.current_decset_flags &= !internal_bit;
        }
    }

    fn map_dec_set_bit_to_internal_bit(decset_bit: i32) -> i32 {
        match decset_bit {
            1 => DECSET_BIT_APPLICATION_CURSOR_KEYS,
            5 => DECSET_BIT_REVERSE_VIDEO,
            6 => DECSET_BIT_ORIGIN_MODE,
            7 => DECSET_BIT_AUTOWRAP,
            25 => DECSET_BIT_CURSOR_ENABLED,
            66 => DECSET_BIT_APPLICATION_KEYPAD,
            69 => DECSET_BIT_LEFTRIGHT_MARGIN_MODE,
            1000 => DECSET_BIT_MOUSE_TRACKING_PRESS_RELEASE,
            1002 => DECSET_BIT_MOUSE_TRACKING_BUTTON_EVENT,
            1004 => DECSET_BIT_SEND_FOCUS_EVENTS,
            1006 => DECSET_BIT_MOUSE_PROTOCOL_SGR,
            2004 => DECSET_BIT_BRACKETED_PASTE_MODE,
            _ => -1,
        }
    }

    pub fn send_mouse_event(&mut self, mut mouse_button: i32, mut column: i32, mut row: i32, pressed: bool) {
        if column < 1 {
            column = 1;
        }
        if column > self.columns {
            column = self.columns;
        }
        if row < 1 {
            row = 1;
        }
        if row > self.rows {
            row = self.rows;
        }
        if mouse_button == MOUSE_LEFT_BUTTON_MOVED
            && !self.is_decset_internal_bit_set(DECSET_BIT_MOUSE_TRACKING_BUTTON_EVENT)
        {
            // 不发送
        } else if self.is_decset_internal_bit_set(DECSET_BIT_MOUSE_PROTOCOL_SGR) {
            let s = format!(
                "\x1b[<{};{};{}{}",
                mouse_button,
                column,
                row,
                if pressed { 'M' } else { 'm' }
            );
            self.output.write(s.as_bytes());
        } else {
            mouse_button = if pressed { mouse_button } else { 3 };
            let out_of_bounds = column > 255 - 32 || row > 255 - 32;
            if !out_of_bounds {
                let data = [
                    27u8,
                    b'[' as u8,
                    b'M' as u8,
                    (32 + mouse_button) as u8,
                    (32 + column) as u8,
                    (32 + row) as u8,
                ];
                self.output.write(&data);
            }
        }
    }

    pub fn resize(&mut self, columns: i32, rows: i32, cell_width_pixels: i32, cell_height_pixels: i32) {
        self.cell_width_pixels = cell_width_pixels;
        self.cell_height_pixels = cell_height_pixels;
        if self.rows == rows && self.columns == columns {
            return;
        } else if columns < 2 || rows < 2 {
            panic!("rows={rows}, columns={columns}");
        }
        if self.rows != rows {
            self.rows = rows;
            self.top_margin = 0;
            self.bottom_margin = self.rows;
        }
        if self.columns != columns {
            let old_columns = self.columns;
            self.columns = columns;
            let old_tab_stop = std::mem::take(&mut self.tab_stop);
            self.tab_stop = vec![false; self.columns.max(0) as usize];
            self.set_default_tab_stops();
            let to_transfer = old_columns.min(columns).max(0) as usize;
            for i in 0..to_transfer.min(old_tab_stop.len()).min(self.tab_stop.len()) {
                self.tab_stop[i] = old_tab_stop[i];
            }
            self.left_margin = 0;
            self.right_margin = self.columns;
        }
        self.resize_screen();
    }

    fn resize_screen(&mut self) {
        let mut cursor = [self.cursor_col, self.cursor_row];
        let new_total_rows = if self.alt_active {
            self.rows as usize
        } else {
            self.main_buffer.total_rows()
        };
        let style = self.get_style();
        let alt = self.alt_active;
        let columns = self.columns as usize;
        let rows = self.rows as usize;
        self.screen_mut()
            .resize(columns, rows, new_total_rows, &mut cursor, style, alt);
        self.cursor_col = cursor[0];
        self.cursor_row = cursor[1];
    }

    fn set_default_tab_stops(&mut self) {
        for i in 0..self.columns.max(0) as usize {
            if i < self.tab_stop.len() {
                self.tab_stop[i] = (i & 7) == 0 && i != 0;
            }
        }
    }

    /// 喂入字节流（PTY 读出的原始字节）。
    pub fn append(&mut self, buffer: &[u8]) {
        for &b in buffer {
            self.process_byte(b);
        }
    }

    /// 喂入字符串（测试/调试方便；内部按 UTF-8 字节流处理）。
    pub fn append_str(&mut self, s: &str) {
        self.append(s.as_bytes());
    }

    fn process_byte(&mut self, byte_to_process: u8) {
        if self.utf8_to_follow > 0 {
            if (byte_to_process & 0b1100_0000) == 0b1000_0000 {
                self.utf8_input_buffer[self.utf8_index as usize] = byte_to_process;
                self.utf8_index += 1;
                self.utf8_to_follow -= 1;
                if self.utf8_to_follow == 0 {
                    let first_byte_mask: u8 = if self.utf8_index == 2 {
                        0b0001_1111
                    } else if self.utf8_index == 3 {
                        0b0000_1111
                    } else {
                        0b0000_0111
                    };
                    let mut code_point =
                        (self.utf8_input_buffer[0] & first_byte_mask) as i32;
                    for i in 1..self.utf8_index as usize {
                        code_point = (code_point << 6)
                            | (self.utf8_input_buffer[i] & 0b0011_1111) as i32;
                    }
                    if (code_point <= 0b111_1111 && self.utf8_index > 1)
                        || (code_point < 0b111_1111_1111 && self.utf8_index > 2)
                        || (code_point < 0b1111_1111_1111_1111 && self.utf8_index > 3)
                    {
                        code_point = UNICODE_REPLACEMENT_CHAR;
                    }
                    self.utf8_index = 0;
                    self.utf8_to_follow = 0;
                    if (0x80..=0x9F).contains(&code_point) {
                        // C1 控制字符：忽略
                    } else {
                        // 未分配码点/代理项 → 替换字符
                        if char::from_u32(code_point as u32).is_none() {
                            code_point = UNICODE_REPLACEMENT_CHAR;
                        }
                        self.process_code_point(code_point);
                    }
                }
            } else {
                self.utf8_index = 0;
                self.utf8_to_follow = 0;
                self.emit_code_point(UNICODE_REPLACEMENT_CHAR);
                self.process_byte(byte_to_process);
            }
        } else {
            if (byte_to_process & 0b1000_0000) == 0 {
                self.process_code_point(byte_to_process as i32);
                return;
            } else if (byte_to_process & 0b1110_0000) == 0b1100_0000 {
                self.utf8_to_follow = 1;
            } else if (byte_to_process & 0b1111_0000) == 0b1110_0000 {
                self.utf8_to_follow = 2;
            } else if (byte_to_process & 0b1111_1000) == 0b1111_0000 {
                self.utf8_to_follow = 3;
            } else {
                self.process_code_point(UNICODE_REPLACEMENT_CHAR);
                return;
            }
            self.utf8_input_buffer[self.utf8_index as usize] = byte_to_process;
            self.utf8_index += 1;
        }
    }

    pub fn process_code_point(&mut self, b: i32) {
        if self.escape_state == ESC_APC {
            self.do_apc(b);
            return;
        } else if self.escape_state == ESC_APC_ESCAPE {
            self.do_apc_escape(b);
            return;
        }
        match b {
            0 => {}
            7 => {
                if self.escape_state == ESC_OSC {
                    self.do_osc(b);
                } else {
                    self.output.bell();
                }
            }
            8 => {
                if self.cursor_col <= self.left_margin {
                    let previous_row = self.cursor_row - 1;
                    if previous_row >= 0 && self.screen().get_line_wrap(previous_row) {
                        self.screen_mut().clear_line_wrap(previous_row);
                        let rm = self.right_margin;
                        self.set_cursor_row_col(previous_row, rm - 1);
                    }
                } else {
                    let c = self.cursor_col - 1;
                    self.set_cursor_col(c);
                }
            }
            9 => {
                self.cursor_col = self.next_tab_stop(1);
            }
            10 | 11 | 12 => {
                self.do_linefeed();
            }
            13 => {
                let lm = self.left_margin;
                self.set_cursor_col(lm);
            }
            14 => {
                self.use_line_drawing_uses_g0 = false;
            }
            15 => {
                self.use_line_drawing_uses_g0 = true;
            }
            24 | 26 => {
                if self.escape_state != ESC_NONE {
                    self.escape_state = ESC_NONE;
                    self.emit_code_point(127);
                }
            }
            27 => {
                if self.escape_state == ESC_P {
                    return;
                } else if self.escape_state != ESC_OSC {
                    self.start_escape_sequence();
                } else {
                    self.do_osc(b);
                }
            }
            _ => {
                self.continue_sequence = false;
                match self.escape_state {
                    ESC_NONE => {
                        if b >= 32 {
                            self.emit_code_point(b);
                        }
                    }
                    ESC => self.do_esc(b),
                    ESC_POUND => self.do_esc_pound(b),
                    ESC_SELECT_LEFT_PAREN => {
                        self.use_line_drawing_g0 = b == '0' as i32;
                    }
                    ESC_SELECT_RIGHT_PAREN => {
                        self.use_line_drawing_g1 = b == '0' as i32;
                    }
                    ESC_CSI => self.do_csi(b),
                    ESC_CSI_UNSUPPORTED_PARAMETER_BYTE
                    | ESC_CSI_UNSUPPORTED_INTERMEDIATE_BYTE => {
                        self.do_csi_unsupported_parameter_or_intermediate_byte(b)
                    }
                    ESC_CSI_EXCLAMATION => {
                        if b == 'p' as i32 {
                            self.reset();
                        } else {
                            self.unknown_sequence(b);
                        }
                    }
                    ESC_CSI_QUESTIONMARK => self.do_csi_question_mark(b),
                    ESC_CSI_BIGGERTHAN => self.do_csi_bigger_than(b),
                    ESC_CSI_DOLLAR => self.do_csi_dollar(b),
                    ESC_CSI_DOUBLE_QUOTE => {
                        if b == 'q' as i32 {
                            let arg = self.get_arg0(0);
                            if arg == 0 || arg == 2 {
                                self.effect &= !CHARACTER_ATTRIBUTE_PROTECTED;
                            } else if arg == 1 {
                                self.effect |= CHARACTER_ATTRIBUTE_PROTECTED;
                            } else {
                                self.unknown_sequence(b);
                            }
                        } else {
                            self.unknown_sequence(b);
                        }
                    }
                    ESC_CSI_SINGLE_QUOTE => {
                        if b == '}' as i32 {
                            let columns_after_cursor = self.right_margin - self.cursor_col;
                            let columns_to_insert =
                                self.get_arg0(1).min(columns_after_cursor);
                            let columns_to_move = columns_after_cursor - columns_to_insert;
                            let rows = self.rows;
                            let col = self.cursor_col;
                            self.screen_mut().block_copy(
                                col as usize,
                                0,
                                columns_to_move as usize,
                                rows as usize,
                                (col + columns_to_insert) as usize,
                                0,
                            );
                            self.block_clear(col, 0, columns_to_insert, rows);
                        } else if b == '~' as i32 {
                            let columns_after_cursor = self.right_margin - self.cursor_col;
                            let columns_to_delete =
                                self.get_arg0(1).min(columns_after_cursor);
                            let columns_to_move = columns_after_cursor - columns_to_delete;
                            let rows = self.rows;
                            let col = self.cursor_col;
                            self.screen_mut().block_copy(
                                (col + columns_to_delete) as usize,
                                0,
                                columns_to_move as usize,
                                rows as usize,
                                col as usize,
                                0,
                            );
                        } else {
                            self.unknown_sequence(b);
                        }
                    }
                    ESC_PERCENT => {}
                    ESC_OSC => self.do_osc(b),
                    ESC_OSC_ESC => self.do_osc_esc(b),
                    ESC_P => self.do_device_control(b),
                    ESC_CSI_QUESTIONMARK_ARG_DOLLAR => {
                        if b == 'p' as i32 {
                            let mode = self.get_arg0(0);
                            let value;
                            if mode == 47 || mode == 1047 || mode == 1049 {
                                value = if self.alt_active { 1 } else { 2 };
                            } else {
                                let internal_bit = Self::map_dec_set_bit_to_internal_bit(mode);
                                if internal_bit != -1 {
                                    value = if self.is_decset_internal_bit_set(internal_bit) {
                                        1
                                    } else {
                                        2
                                    };
                                } else {
                                    self.log_error(&format!(
                                        "Got DECRQM for unrecognized private DEC mode={mode}"
                                    ));
                                    value = 0;
                                }
                            }
                            let s = format!("\x1b[?{mode};{value}$y");
                            self.output.write(s.as_bytes());
                        } else {
                            self.unknown_sequence(b);
                        }
                    }
                    ESC_CSI_ARGS_SPACE => {
                        let arg = self.get_arg0(0);
                        match b {
                            c if c == 'q' as i32 => match arg {
                                0 | 1 | 2 => self.cursor_style = TERMINAL_CURSOR_STYLE_BLOCK,
                                3 | 4 => self.cursor_style = TERMINAL_CURSOR_STYLE_UNDERLINE,
                                5 | 6 => self.cursor_style = TERMINAL_CURSOR_STYLE_BAR,
                                _ => {}
                            },
                            c if c == 't' as i32 || c == 'u' as i32 => {}
                            _ => self.unknown_sequence(b),
                        }
                    }
                    ESC_CSI_ARGS_ASTERIX => {
                        let attribute_change_extent = self.get_arg0(0);
                        if b == 'x' as i32
                            && (0..=2).contains(&attribute_change_extent)
                        {
                            self.set_decset_internal_bit(
                                DECSET_BIT_RECTANGULAR_CHANGEATTRIBUTE,
                                attribute_change_extent == 2,
                            );
                        } else {
                            self.unknown_sequence(b);
                        }
                    }
                    _ => self.unknown_sequence(b),
                }
                if !self.continue_sequence {
                    self.escape_state = ESC_NONE;
                }
            }
        }
    }

    fn do_csi_dollar(&mut self, b: i32) {
        let origin_mode = self.is_decset_internal_bit_set(DECSET_BIT_ORIGIN_MODE);
        let effective_top_margin = if origin_mode { self.top_margin } else { 0 };
        let effective_bottom_margin = if origin_mode { self.bottom_margin } else { self.rows };
        let effective_left_margin = if origin_mode { self.left_margin } else { 0 };
        let effective_right_margin = if origin_mode { self.right_margin } else { self.columns };
        match b {
            c if c == 'v' as i32 => {
                // DECCRA 拷贝矩形区域
                let top_source =
                    (self.get_arg(0, 1, true) - 1 + effective_top_margin).min(self.rows);
                let left_source =
                    (self.get_arg(1, 1, true) - 1 + effective_left_margin).min(self.columns);
                let bottom_source = self
                    .get_arg(2, self.rows, true)
                    .saturating_add(effective_top_margin)
                    .max(top_source)
                    .min(self.rows);
                let right_source = self
                    .get_arg(3, self.columns, true)
                    .saturating_add(effective_left_margin)
                    .max(left_source)
                    .min(self.columns);
                let dest_top =
                    (self.get_arg(5, 1, true) - 1 + effective_top_margin).min(self.rows);
                let dest_left =
                    (self.get_arg(6, 1, true) - 1 + effective_left_margin).min(self.columns);
                let height_to_copy = (self.rows - dest_top).min(bottom_source - top_source);
                let width_to_copy = (self.columns - dest_left).min(right_source - left_source);
                if height_to_copy > 0 && width_to_copy > 0 {
                    self.screen_mut().block_copy(
                        left_source as usize,
                        top_source as usize,
                        width_to_copy as usize,
                        height_to_copy as usize,
                        dest_left as usize,
                        dest_top as usize,
                    );
                }
            }
            c if c == '{' as i32 || c == 'x' as i32 || c == 'z' as i32 => {
                let erase = c != 'x' as i32;
                let selective = c == '{' as i32;
                let keep_visual_attributes = erase && selective;
                let mut arg_index = 0i32;
                let fill_char = if erase {
                    ' ' as i32
                } else {
                    let v = self.get_arg(arg_index, -1, true);
                    arg_index += 1;
                    v
                };
                if (32..=126).contains(&fill_char) || (160..=255).contains(&fill_char) {
                    let top = (self.get_arg(arg_index, 1, true) + effective_top_margin)
                        .min(effective_bottom_margin + 1);
                    arg_index += 1;
                    let left = (self.get_arg(arg_index, 1, true) + effective_left_margin)
                        .min(effective_right_margin + 1);
                    arg_index += 1;
                    let bottom = (self.get_arg(arg_index, self.rows, true)
                        + effective_top_margin)
                        .min(effective_bottom_margin);
                    arg_index += 1;
                    let right = (self.get_arg(arg_index, self.columns, true)
                        + effective_left_margin)
                        .min(effective_right_margin);
                    let style = self.get_style();
                    for row in (top - 1)..bottom {
                        for col in (left - 1)..right {
                            if row < 0 || col < 0 {
                                continue;
                            }
                            let keep = if selective {
                                let existing = self.screen_mut().get_style_at(row, col as usize);
                                (style::decode_effect(existing) & CHARACTER_ATTRIBUTE_PROTECTED)
                                    == 0
                            } else {
                                true
                            };
                            if keep {
                                let cell_style = if keep_visual_attributes {
                                    self.screen_mut().get_style_at(row, col as usize)
                                } else {
                                    style
                                };
                                self.screen_mut().set_char(
                                    col as usize,
                                    row as usize,
                                    fill_char as u32,
                                    cell_style,
                                );
                            }
                        }
                    }
                }
            }
            c if c == 'r' as i32 || c == 't' as i32 => {
                let reverse = c == 't' as i32;
                let top = (self.get_arg(0, 1, true) - 1).min(effective_bottom_margin)
                    + effective_top_margin;
                let left = (self.get_arg(1, 1, true) - 1).min(effective_right_margin)
                    + effective_left_margin;
                let bottom = (self.get_arg(2, self.rows, true) + 1)
                    .min(effective_bottom_margin - 1)
                    + effective_top_margin;
                let right = (self.get_arg(3, self.columns, true) + 1)
                    .min(effective_right_margin - 1)
                    + effective_left_margin;
                if self.arg_index >= 4 {
                    let mut i = 4;
                    let max_i = self.arg_index.min(MAX_ESCAPE_PARAMETERS as i32 - 1);
                    while i <= max_i {
                        let mut bits = 0i32;
                        let mut set_or_clear = true;
                        match self.get_arg(i, 0, false) {
                            0 => {
                                bits = CHARACTER_ATTRIBUTE_BOLD
                                    | CHARACTER_ATTRIBUTE_UNDERLINE
                                    | CHARACTER_ATTRIBUTE_BLINK
                                    | CHARACTER_ATTRIBUTE_INVERSE;
                                if !reverse {
                                    set_or_clear = false;
                                }
                            }
                            1 => bits = CHARACTER_ATTRIBUTE_BOLD,
                            4 => bits = CHARACTER_ATTRIBUTE_UNDERLINE,
                            5 => bits = CHARACTER_ATTRIBUTE_BLINK,
                            7 => bits = CHARACTER_ATTRIBUTE_INVERSE,
                            22 => {
                                bits = CHARACTER_ATTRIBUTE_BOLD;
                                set_or_clear = false;
                            }
                            24 => {
                                bits = CHARACTER_ATTRIBUTE_UNDERLINE;
                                set_or_clear = false;
                            }
                            25 => {
                                bits = CHARACTER_ATTRIBUTE_BLINK;
                                set_or_clear = false;
                            }
                            27 => {
                                bits = CHARACTER_ATTRIBUTE_INVERSE;
                                set_or_clear = false;
                            }
                            _ => {}
                        }
                        if !(reverse && !set_or_clear) {
                            let rectangular = self
                                .is_decset_internal_bit_set(DECSET_BIT_RECTANGULAR_CHANGEATTRIBUTE);
                            self.screen_mut().set_or_clear_effect(
                                bits,
                                set_or_clear,
                                reverse,
                                rectangular,
                                effective_left_margin,
                                effective_right_margin,
                                top,
                                left,
                                bottom,
                                right,
                            );
                        }
                        i += 1;
                    }
                }
            }
            _ => self.unknown_sequence(b),
        }
    }

    /// DCS 设备控制串。
    fn do_device_control(&mut self, b: i32) {
        match b {
            c if c == '\\' as i32 => {
                if self.dcs_args_dropped {
                    self.dcs_args_dropped = false;
                    self.osc_args_discarded = 0;
                    self.finish_sequence();
                    return;
                }
                let dcs = self.osc_or_device_control_args.clone();
                if let Some(rest) = dcs.strip_prefix("$q") {
                    if rest == "\"p" {
                        self.output.write(b"\x1bP1$r64;1\"p\x1b\\");
                    } else {
                        self.finish_sequence_and_log_error(&format!(
                            "Unrecognized DECRQSS string: '{dcs}'"
                        ));
                        return;
                    }
                } else if let Some(rest) = dcs.strip_prefix("+q") {
                    let mut parts: Vec<&str> = rest.split(';').collect();
                    while parts.last() == Some(&"") {
                        parts.pop();
                    }
                    for part in parts {
                        if part.len() % 2 == 0 {
                            let mut trans = String::new();
                            let bytes = part.as_bytes();
                            let mut idx = 0usize;
                            let mut ok = true;
                            while idx + 1 < bytes.len() {
                                let hex = &part[idx..idx + 2];
                                match u8::from_str_radix(hex, 16) {
                                    Ok(v) => trans.push(v as char),
                                    Err(_) => {
                                        self.log_warn(&format!(
                                            "Invalid device termcap/terminfo encoded name \"{part}\""
                                        ));
                                        ok = false;
                                        idx += 2;
                                        continue;
                                    }
                                }
                                idx += 2;
                            }
                            if !ok {
                                // Java 对逐对解码失败的项只是跳过该字节，仍继续
                            }
                            let response_value: Option<String> = match trans.as_str() {
                                "Co" | "colors" => Some("256".to_string()),
                                "TN" | "name" => Some("xterm".to_string()),
                                _ => termcap::get_code_from_termcap(
                                    &trans,
                                    self.is_decset_internal_bit_set(
                                        DECSET_BIT_APPLICATION_CURSOR_KEYS,
                                    ),
                                    self.is_decset_internal_bit_set(
                                        DECSET_BIT_APPLICATION_KEYPAD,
                                    ),
                                ),
                            };
                            match response_value {
                                None => {
                                    if trans != "%1" && trans != "&8" {
                                        self.log_warn(&format!(
                                            "Unhandled termcap/terminfo name: '{trans}'"
                                        ));
                                    }
                                    let s = format!("\x1bP0+r{part}\x1b\\");
                                    self.output.write(s.as_bytes());
                                }
                                Some(value) => {
                                    let mut hex_encoded = String::new();
                                    for ch in value.chars() {
                                        hex_encoded.push_str(&format!("{:02X}", ch as u32));
                                    }
                                    let s = format!("\x1bP1+r{part}={hex_encoded}\x1b\\");
                                    self.output.write(s.as_bytes());
                                }
                            }
                        } else {
                            self.log_error(&format!(
                                "Invalid device termcap/terminfo name of odd length: {part}"
                            ));
                        }
                    }
                }
                self.finish_sequence();
            }
            _ => {
                if self.osc_args_utf16_len > MAX_OSC_STRING_LENGTH {
                    self.dcs_args_dropped = true;
                    self.osc_args_discarded += 1;
                    if self.osc_args_discarded > MAX_OSC_DISCARD_LENGTH {
                        self.log_error("DCS string exceeded limits, giving up");
                        self.osc_or_device_control_args.clear();
                        self.osc_args_utf16_len = 0;
                        self.finish_sequence();
                    } else {
                        self.continue_sequence(self.escape_state);
                    }
                } else {
                    let ch = char::from_u32(b as u32).unwrap_or('\u{FFFD}');
                    self.osc_or_device_control_args.push(ch);
                    self.osc_args_utf16_len += ch.len_utf16();
                    self.continue_sequence(self.escape_state);
                }
            }
        }
    }

    fn do_apc(&mut self, b: i32) {
        if b == 27 {
            self.continue_sequence(ESC_APC_ESCAPE);
        }
        // 其余静默丢弃
    }

    fn do_apc_escape(&mut self, b: i32) {
        if b == '\\' as i32 {
            self.finish_sequence();
        } else {
            self.continue_sequence(ESC_APC);
        }
    }

    fn next_tab_stop(&self, mut num_tabs: i32) -> i32 {
        let mut i = self.cursor_col + 1;
        while i < self.columns {
            if let Some(true) = self.tab_stop.get(i as usize) {
                num_tabs -= 1;
                if num_tabs == 0 {
                    return i.min(self.right_margin);
                }
            }
            i += 1;
        }
        self.right_margin - 1
    }

    fn do_csi_unsupported_parameter_or_intermediate_byte(&mut self, b: i32) {
        if self.escape_state == ESC_CSI_UNSUPPORTED_PARAMETER_BYTE
            && (0x30..=0x3F).contains(&b)
        {
            self.continue_sequence(ESC_CSI_UNSUPPORTED_PARAMETER_BYTE);
        } else if (0x20..=0x2F).contains(&b) {
            self.continue_sequence(ESC_CSI_UNSUPPORTED_INTERMEDIATE_BYTE);
        } else if (0x40..=0x7E).contains(&b) {
            self.finish_sequence();
        } else {
            self.unknown_sequence(b);
        }
    }

    fn do_csi_question_mark(&mut self, b: i32) {
        match b {
            c if c == 'J' as i32 || c == 'K' as i32 => {
                self.about_to_auto_wrap = false;
                let fill_char = ' ' as i32;
                let just_row = c == 'K' as i32;
                let (start_col, start_row, end_col, end_row) = match self.get_arg0(0) {
                    0 => (
                        self.cursor_col,
                        self.cursor_row,
                        self.columns,
                        if just_row {
                            self.cursor_row + 1
                        } else {
                            self.rows
                        },
                    ),
                    1 => (
                        0,
                        if just_row { self.cursor_row } else { 0 },
                        self.cursor_col + 1,
                        self.cursor_row + 1,
                    ),
                    2 => (
                        0,
                        if just_row { self.cursor_row } else { 0 },
                        self.columns,
                        if just_row {
                            self.cursor_row + 1
                        } else {
                            self.rows
                        },
                    ),
                    _ => {
                        self.unknown_sequence(b);
                        return;
                    }
                };
                let style = self.get_style();
                for row in start_row..end_row {
                    for col in start_col..end_col {
                        if row < 0 || col < 0 {
                            continue;
                        }
                        let existing = self.screen_mut().get_style_at(row, col as usize);
                        if (style::decode_effect(existing) & CHARACTER_ATTRIBUTE_PROTECTED) == 0 {
                            self.screen_mut()
                                .set_char(col as usize, row as usize, fill_char as u32, style);
                        }
                    }
                }
            }
            c if c == 'h' as i32 || c == 'l' as i32 => {
                if self.arg_index >= MAX_ESCAPE_PARAMETERS as i32 {
                    self.arg_index = MAX_ESCAPE_PARAMETERS as i32 - 1;
                }
                let setting = c == 'h' as i32;
                for i in 0..=self.arg_index.max(-1) {
                    let arg = self.args[i as usize];
                    self.do_dec_set_or_reset(setting, arg);
                }
            }
            c if c == 'n' as i32 => match self.get_arg0(-1) {
                6 => {
                    let s = format!(
                        "\x1b[?{};{};1R",
                        self.cursor_row + 1,
                        self.cursor_col + 1
                    );
                    self.output.write(s.as_bytes());
                }
                _ => {
                    self.finish_sequence();
                    return;
                }
            },
            c if c == 'r' as i32 || c == 's' as i32 => {
                if self.arg_index >= MAX_ESCAPE_PARAMETERS as i32 {
                    self.arg_index = MAX_ESCAPE_PARAMETERS as i32 - 1;
                }
                for i in 0..=self.arg_index.max(-1) {
                    let external_bit = self.args[i as usize];
                    let internal_bit = Self::map_dec_set_bit_to_internal_bit(external_bit);
                    if internal_bit == -1 {
                        self.log_warn(&format!(
                            "Ignoring request to save/recall decset bit={external_bit}"
                        ));
                    } else if c == 's' as i32 {
                        self.saved_decset_flags |= internal_bit;
                    } else {
                        let setting = (self.saved_decset_flags & internal_bit) != 0;
                        self.do_dec_set_or_reset(setting, external_bit);
                    }
                }
            }
            c if c == '$' as i32 => {
                self.continue_sequence(ESC_CSI_QUESTIONMARK_ARG_DOLLAR);
            }
            _ => self.parse_arg(b),
        }
    }

    pub fn do_dec_set_or_reset(&mut self, setting: bool, external_bit: i32) {
        let internal_bit = Self::map_dec_set_bit_to_internal_bit(external_bit);
        if internal_bit != -1 {
            self.set_decset_internal_bit(internal_bit, setting);
        }
        match external_bit {
            1 => {}
            3 => {
                self.left_margin = 0;
                self.top_margin = 0;
                self.bottom_margin = self.rows;
                self.right_margin = self.columns;
                self.set_decset_internal_bit(DECSET_BIT_LEFTRIGHT_MARGIN_MODE, false);
                let (cols, rows) = (self.columns, self.rows);
                self.block_clear(0, 0, cols, rows);
                self.set_cursor_row_col(0, 0);
            }
            4 => {}
            5 => {}
            6 => {
                if setting {
                    self.set_cursor_position(0, 0);
                }
            }
            7 | 8 | 9 | 12 | 25 => {
                if external_bit == 25 {
                    if let Some(client) = self.client.as_mut() {
                        client.cursor_state_changed(setting);
                    }
                }
            }
            40 | 45 | 66 => {}
            69 => {
                if !setting {
                    self.left_margin = 0;
                    self.right_margin = self.columns;
                }
            }
            1000 | 1001 | 1002 | 1003 | 1004 | 1005 | 1006 | 1015 | 1034 => {}
            1048 => {
                if setting {
                    self.save_cursor();
                } else {
                    self.restore_cursor();
                }
            }
            47 | 1047 | 1049 => {
                let going_alt = setting;
                if going_alt != self.alt_active {
                    let resized = if going_alt {
                        !(self.alt_buffer.columns() == self.columns as usize
                            && self.alt_buffer.screen_rows() == self.rows as usize)
                    } else {
                        !(self.main_buffer.columns() == self.columns as usize
                            && self.main_buffer.screen_rows() == self.rows as usize)
                    };
                    if setting {
                        self.save_cursor();
                    }
                    self.alt_active = going_alt;
                    if !setting {
                        let col = self.saved_state_main.saved_cursor_col;
                        let row = self.saved_state_main.saved_cursor_row;
                        self.restore_cursor();
                        if resized {
                            self.cursor_col = col;
                            self.cursor_row = row;
                        }
                    }
                    if resized {
                        self.resize_screen();
                    }
                    if going_alt {
                        let style = self.get_style();
                        let (cols, rows) = (self.columns as usize, self.rows as usize);
                        self.screen_mut().block_set(0, 0, cols, rows, ' ' as u32, style);
                    }
                }
            }
            2004 => {}
            _ => self.unknown_parameter(external_bit),
        }
    }

    fn do_csi_bigger_than(&mut self, b: i32) {
        match b {
            c if c == 'c' as i32 => {
                self.output.write(b"\x1b[>41;320;0c");
            }
            c if c == 'm' as i32 => {
                let a0 = self.get_arg0(-1);
                let a1 = self.get_arg1(-1);
                self.log_error(&format!(
                    "(ignored) CSI > MODIFY RESOURCE: {a0} to {a1}"
                ));
            }
            _ => self.parse_arg(b),
        }
    }

    fn start_escape_sequence(&mut self) {
        self.escape_state = ESC;
        self.arg_index = 0;
        self.args.fill(-1);
        self.args_sub_params_bit_set = 0;
    }

    fn do_linefeed(&mut self) {
        let below_scrolling_region = self.cursor_row >= self.bottom_margin;
        let new_cursor_row = self.cursor_row + 1;
        if below_scrolling_region {
            if self.cursor_row != self.rows - 1 {
                self.set_cursor_row(new_cursor_row);
            }
        } else {
            let mut new_row = new_cursor_row;
            if new_row == self.bottom_margin {
                self.scroll_down_one_line();
                new_row = self.bottom_margin - 1;
            }
            self.set_cursor_row(new_row);
        }
    }

    fn continue_sequence(&mut self, state: i32) {
        self.escape_state = state;
        self.continue_sequence = true;
    }

    fn do_esc_pound(&mut self, b: i32) {
        match b {
            c if c == '8' as i32 => {
                let style = self.get_style();
                let (cols, rows) = (self.columns as usize, self.rows as usize);
                self.screen_mut()
                    .block_set(0, 0, cols, rows, 'E' as u32, style);
            }
            _ => self.unknown_sequence(b),
        }
    }

    fn do_esc(&mut self, b: i32) {
        match b {
            c if c == '#' as i32 => self.continue_sequence(ESC_POUND),
            c if c == '(' as i32 => self.continue_sequence(ESC_SELECT_LEFT_PAREN),
            c if c == ')' as i32 => self.continue_sequence(ESC_SELECT_RIGHT_PAREN),
            c if c == '6' as i32 => {
                if self.cursor_col > self.left_margin {
                    self.cursor_col -= 1;
                } else {
                    let rows = self.bottom_margin - self.top_margin;
                    let w = self.right_margin - self.left_margin - 1;
                    let (lm, tm) = (self.left_margin, self.top_margin);
                    if w > 0 && rows > 0 {
                        self.screen_mut().block_copy(
                            lm as usize,
                            tm as usize,
                            w as usize,
                            rows as usize,
                            (lm + 1) as usize,
                            tm as usize,
                        );
                    }
                    let style = style::encode(self.fore_color, self.back_color, 0);
                    if rows > 0 {
                        self.screen_mut().block_set(
                            lm as usize,
                            tm as usize,
                            1,
                            rows as usize,
                            ' ' as u32,
                            style,
                        );
                    }
                }
            }
            c if c == '7' as i32 => self.save_cursor(),
            c if c == '8' as i32 => self.restore_cursor(),
            c if c == '9' as i32 => {
                if self.cursor_col < self.right_margin - 1 {
                    self.cursor_col += 1;
                } else {
                    let rows = self.bottom_margin - self.top_margin;
                    let w = self.right_margin - self.left_margin - 1;
                    let (lm, tm) = (self.left_margin, self.top_margin);
                    if w > 0 && rows > 0 {
                        self.screen_mut().block_copy(
                            (lm + 1) as usize,
                            tm as usize,
                            w as usize,
                            rows as usize,
                            lm as usize,
                            tm as usize,
                        );
                    }
                    let style = style::encode(self.fore_color, self.back_color, 0);
                    let last_col = (self.right_margin - 1) as usize;
                    if rows > 0 {
                        self.screen_mut().block_set(
                            last_col,
                            tm as usize,
                            1,
                            rows as usize,
                            ' ' as u32,
                            style,
                        );
                    }
                }
            }
            c if c == 'c' as i32 => {
                self.reset();
                self.main_buffer.clear_transcript();
                let (cols, rows) = (self.columns, self.rows);
                self.block_clear(0, 0, cols, rows);
                self.set_cursor_position(0, 0);
            }
            c if c == 'D' as i32 => self.do_linefeed(),
            c if c == 'E' as i32 => {
                let col = if self.is_decset_internal_bit_set(DECSET_BIT_ORIGIN_MODE) {
                    self.left_margin
                } else {
                    0
                };
                self.set_cursor_col(col);
                self.do_linefeed();
            }
            c if c == 'F' as i32 => {
                let bm = self.bottom_margin - 1;
                self.set_cursor_row_col(bm, 0);
            }
            c if c == 'H' as i32 => {
                if (self.cursor_col as usize) < self.tab_stop.len() {
                    self.tab_stop[self.cursor_col as usize] = true;
                }
            }
            c if c == 'M' as i32 => {
                if self.cursor_row <= self.top_margin {
                    let h = self.bottom_margin - (self.top_margin + 1);
                    let w = self.right_margin - self.left_margin;
                    let (lm, tm) = (self.left_margin, self.top_margin);
                    if w > 0 && h > 0 {
                        self.screen_mut().block_copy(
                            lm as usize,
                            tm as usize,
                            w as usize,
                            h as usize,
                            lm as usize,
                            (tm + 1) as usize,
                        );
                    }
                    self.block_clear(lm, tm, w, 1);
                } else {
                    self.cursor_row -= 1;
                }
            }
            c if c == 'N' as i32 || c == '0' as i32 => {}
            c if c == 'P' as i32 => {
                self.osc_or_device_control_args.clear();
                self.osc_args_utf16_len = 0;
                self.osc_args_dropped = false;
                self.osc_args_discarded = 0;
                self.continue_sequence(ESC_P);
            }
            c if c == '[' as i32 => self.continue_sequence(ESC_CSI),
            c if c == '=' as i32 => {
                self.set_decset_internal_bit(DECSET_BIT_APPLICATION_KEYPAD, true);
            }
            c if c == ']' as i32 => {
                self.osc_or_device_control_args.clear();
                self.osc_args_utf16_len = 0;
                self.osc_args_dropped = false;
                self.osc_args_discarded = 0;
                self.continue_sequence(ESC_OSC);
            }
            c if c == '>' as i32 => {
                self.set_decset_internal_bit(DECSET_BIT_APPLICATION_KEYPAD, false);
            }
            c if c == '_' as i32 => self.continue_sequence(ESC_APC),
            _ => self.unknown_sequence(b),
        }
    }

    fn save_cursor(&mut self) {
        let mut state = if self.alt_active {
            self.saved_state_alt.clone()
        } else {
            self.saved_state_main.clone()
        };
        state.saved_cursor_row = self.cursor_row;
        state.saved_cursor_col = self.cursor_col;
        state.saved_effect = self.effect;
        state.saved_fore_color = self.fore_color;
        state.saved_back_color = self.back_color;
        state.saved_dec_flags = self.current_decset_flags;
        state.use_line_drawing_g0 = self.use_line_drawing_g0;
        state.use_line_drawing_g1 = self.use_line_drawing_g1;
        state.use_line_drawing_uses_g0 = self.use_line_drawing_uses_g0;
        if self.alt_active {
            self.saved_state_alt = state;
        } else {
            self.saved_state_main = state;
        }
    }

    fn restore_cursor(&mut self) {
        let state = if self.alt_active {
            self.saved_state_alt.clone()
        } else {
            self.saved_state_main.clone()
        };
        self.set_cursor_row_col(state.saved_cursor_row, state.saved_cursor_col);
        self.effect = state.saved_effect;
        self.fore_color = state.saved_fore_color;
        self.back_color = state.saved_back_color;
        let mask = DECSET_BIT_AUTOWRAP | DECSET_BIT_ORIGIN_MODE;
        self.current_decset_flags =
            (self.current_decset_flags & !mask) | (state.saved_dec_flags & mask);
        self.use_line_drawing_g0 = state.use_line_drawing_g0;
        self.use_line_drawing_g1 = state.use_line_drawing_g1;
        self.use_line_drawing_uses_g0 = state.use_line_drawing_uses_g0;
    }

    fn do_csi(&mut self, b: i32) {
        match b {
            c if c == '!' as i32 => self.continue_sequence(ESC_CSI_EXCLAMATION),
            c if c == '"' as i32 => self.continue_sequence(ESC_CSI_DOUBLE_QUOTE),
            c if c == '\'' as i32 => self.continue_sequence(ESC_CSI_SINGLE_QUOTE),
            c if c == '$' as i32 => self.continue_sequence(ESC_CSI_DOLLAR),
            c if c == '*' as i32 => self.continue_sequence(ESC_CSI_ARGS_ASTERIX),
            c if c == '@' as i32 => {
                // ICH
                self.about_to_auto_wrap = false;
                let columns_after_cursor = self.columns - self.cursor_col;
                let spaces_to_insert = self.get_arg0(1).min(columns_after_cursor);
                let chars_to_move = columns_after_cursor - spaces_to_insert;
                let (col, row) = (self.cursor_col, self.cursor_row);
                if chars_to_move > 0 {
                    self.screen_mut().block_copy(
                        col as usize,
                        row as usize,
                        chars_to_move as usize,
                        1,
                        (col + spaces_to_insert) as usize,
                        row as usize,
                    );
                }
                self.block_clear(col, row, spaces_to_insert, 1);
            }
            c if c == 'A' as i32 => {
                let nr = (self.cursor_row - self.get_arg0(1)).max(0);
                self.set_cursor_row(nr);
            }
            c if c == 'B' as i32 => {
                let nr = (self.cursor_row + self.get_arg0(1)).min(self.rows - 1);
                self.set_cursor_row(nr);
            }
            c if c == 'C' as i32 || c == 'a' as i32 => {
                let nc = (self.cursor_col + self.get_arg0(1)).min(self.right_margin - 1);
                self.set_cursor_col(nc);
            }
            c if c == 'D' as i32 => {
                let nc = (self.cursor_col - self.get_arg0(1)).max(self.left_margin);
                self.set_cursor_col(nc);
            }
            c if c == 'E' as i32 => {
                let nr = self.cursor_row + self.get_arg0(1);
                self.set_cursor_position(0, nr);
            }
            c if c == 'F' as i32 => {
                let nr = self.cursor_row - self.get_arg0(1);
                self.set_cursor_position(0, nr);
            }
            c if c == 'G' as i32 => {
                let col = self.get_arg0(1).max(1).min(self.columns) - 1;
                self.set_cursor_col(col);
            }
            c if c == 'H' as i32 || c == 'f' as i32 => {
                let row = self.get_arg1(1) - 1;
                let col = self.get_arg0(1) - 1;
                self.set_cursor_position(col, row);
            }
            c if c == 'I' as i32 => {
                let nc = self.next_tab_stop(self.get_arg0(1));
                self.set_cursor_col(nc);
            }
            c if c == 'J' as i32 => {
                match self.get_arg0(0) {
                    0 => {
                        let (cols, rows, col, row) =
                            (self.columns, self.rows, self.cursor_col, self.cursor_row);
                        self.block_clear(col, row, cols - col, 1);
                        self.block_clear(0, row + 1, cols, rows - (row + 1));
                    }
                    1 => {
                        let (cols, col, row) = (self.columns, self.cursor_col, self.cursor_row);
                        self.block_clear(0, 0, cols, row);
                        self.block_clear(0, row, col + 1, 1);
                    }
                    2 => {
                        let (cols, rows) = (self.columns, self.rows);
                        self.block_clear(0, 0, cols, rows);
                    }
                    3 => self.main_buffer.clear_transcript(),
                    _ => {
                        self.unknown_sequence(b);
                        return;
                    }
                }
                self.about_to_auto_wrap = false;
            }
            c if c == 'K' as i32 => {
                match self.get_arg0(0) {
                    0 => {
                        let (cols, col, row) = (self.columns, self.cursor_col, self.cursor_row);
                        self.block_clear(col, row, cols - col, 1);
                    }
                    1 => {
                        let (col, row) = (self.cursor_col, self.cursor_row);
                        self.block_clear(0, row, col + 1, 1);
                    }
                    2 => {
                        let (cols, row) = (self.columns, self.cursor_row);
                        self.block_clear(0, row, cols, 1);
                    }
                    _ => {
                        self.unknown_sequence(b);
                        return;
                    }
                }
                self.about_to_auto_wrap = false;
            }
            c if c == 'L' as i32 => {
                self.about_to_auto_wrap = false;
                let lines_after_cursor = self.bottom_margin - self.cursor_row;
                let lines_to_insert = self.get_arg0(1).min(lines_after_cursor);
                let lines_to_move = lines_after_cursor - lines_to_insert;
                let (cols, row) = (self.columns, self.cursor_row);
                if lines_to_move > 0 && cols > 0 {
                    self.screen_mut().block_copy(
                        0,
                        row as usize,
                        cols as usize,
                        lines_to_move as usize,
                        0,
                        (row + lines_to_insert) as usize,
                    );
                }
                self.block_clear(0, row, cols, lines_to_insert);
            }
            c if c == 'M' as i32 => {
                self.about_to_auto_wrap = false;
                let lines_after_cursor = self.bottom_margin - self.cursor_row;
                let lines_to_delete = self.get_arg0(1).min(lines_after_cursor);
                let lines_to_move = lines_after_cursor - lines_to_delete;
                let (cols, row) = (self.columns, self.cursor_row);
                if lines_to_move > 0 && cols > 0 {
                    self.screen_mut().block_copy(
                        0,
                        (row + lines_to_delete) as usize,
                        cols as usize,
                        lines_to_move as usize,
                        0,
                        row as usize,
                    );
                }
                self.block_clear(0, row + lines_to_move, cols, lines_to_delete);
            }
            c if c == 'P' as i32 => {
                self.about_to_auto_wrap = false;
                let cells_after_cursor = self.columns - self.cursor_col;
                let cells_to_delete = self.get_arg0(1).min(cells_after_cursor);
                let cells_to_move = cells_after_cursor - cells_to_delete;
                let (col, row) = (self.cursor_col, self.cursor_row);
                if cells_to_move > 0 {
                    self.screen_mut().block_copy(
                        (col + cells_to_delete) as usize,
                        row as usize,
                        cells_to_move as usize,
                        1,
                        col as usize,
                        row as usize,
                    );
                }
                self.block_clear(col + cells_to_move, row, cells_to_delete, 1);
            }
            c if c == 'S' as i32 => {
                let lines_to_scroll = self.get_arg0(1);
                for _ in 0..lines_to_scroll {
                    self.scroll_down_one_line();
                }
            }
            c if c == 'T' as i32 => {
                if self.arg_index == 0 {
                    let lines_to_scroll_arg = self.get_arg0(1);
                    let lines_between =
                        self.bottom_margin - self.top_margin;
                    let lines_to_scroll = lines_between.min(lines_to_scroll_arg);
                    let w = self.right_margin - self.left_margin;
                    let h = lines_between - lines_to_scroll;
                    let (lm, tm) = (self.left_margin, self.top_margin);
                    if w > 0 && h > 0 {
                        self.screen_mut().block_copy(
                            lm as usize,
                            tm as usize,
                            w as usize,
                            h as usize,
                            lm as usize,
                            (tm + lines_to_scroll) as usize,
                        );
                    }
                    self.block_clear(lm, tm, w, lines_to_scroll);
                } else {
                    self.unimplemented_sequence(b);
                }
            }
            c if c == 'X' as i32 => {
                self.about_to_auto_wrap = false;
                let count = self.get_arg0(1).min(self.columns - self.cursor_col);
                let style = self.get_style();
                let (col, row) = (self.cursor_col, self.cursor_row);
                if count > 0 {
                    self.screen_mut().block_set(
                        col as usize,
                        row as usize,
                        count as usize,
                        1,
                        ' ' as u32,
                        style,
                    );
                }
            }
            c if c == 'Z' as i32 => {
                let mut number_of_tabs = self.get_arg0(1);
                let mut new_col = self.left_margin;
                let mut i = self.cursor_col - 1;
                while i >= 0 {
                    if let Some(true) = self.tab_stop.get(i as usize) {
                        number_of_tabs -= 1;
                        if number_of_tabs == 0 {
                            new_col = i.max(self.left_margin);
                            break;
                        }
                    }
                    i -= 1;
                }
                self.cursor_col = new_col;
            }
            c if c == '?' as i32 => self.continue_sequence(ESC_CSI_QUESTIONMARK),
            c if c == '>' as i32 => self.continue_sequence(ESC_CSI_BIGGERTHAN),
            c if c == '<' as i32 || c == '=' as i32 => {
                self.continue_sequence(ESC_CSI_UNSUPPORTED_PARAMETER_BYTE)
            }
            c if c == '`' as i32 => {
                let col = self.get_arg0(1) - 1;
                self.set_cursor_col_respecting_origin_mode(col);
            }
            c if c == 'b' as i32 => {
                if self.last_emitted_code_point == -1 {
                    return;
                }
                let num_repeat = self.get_arg0(1);
                for _ in 0..num_repeat {
                    let cp = self.last_emitted_code_point;
                    self.emit_code_point(cp);
                }
            }
            c if c == 'c' as i32 => {
                if self.get_arg0(0) == 0 {
                    self.output.write(b"\x1b[?64;1;2;6;9;15;18;21;22c");
                }
            }
            c if c == 'd' as i32 => {
                let nr = self.get_arg0(1).max(1).min(self.rows) - 1;
                self.set_cursor_row(nr);
            }
            c if c == 'e' as i32 => {
                let nr = self.cursor_row + self.get_arg0(1);
                let col = self.cursor_col;
                self.set_cursor_position(col, nr);
            }
            c if c == 'g' as i32 => match self.get_arg0(0) {
                0 => {
                    if (self.cursor_col as usize) < self.tab_stop.len() {
                        self.tab_stop[self.cursor_col as usize] = false;
                    }
                }
                3 => {
                    for t in self.tab_stop.iter_mut() {
                        *t = false;
                    }
                }
                _ => {}
            },
            c if c == 'h' as i32 => self.do_set_mode(true),
            c if c == 'l' as i32 => self.do_set_mode(false),
            c if c == 'm' as i32 => self.select_graphic_rendition(),
            c if c == 'n' as i32 => match self.get_arg0(0) {
                5 => self.output.write(&[27, b'[' as u8, b'0' as u8, b'n' as u8]),
                6 => {
                    let s = format!(
                        "\x1b[{};{}R",
                        self.cursor_row + 1,
                        self.cursor_col + 1
                    );
                    self.output.write(s.as_bytes());
                }
                _ => {}
            },
            c if c == 'r' as i32 => {
                self.top_margin = (self.get_arg0(1) - 1).max(0).min(self.rows - 2);
                self.bottom_margin = (self.top_margin + 2).max(self.get_arg1(self.rows).min(self.rows));
                self.set_cursor_position(0, 0);
            }
            c if c == 's' as i32 => {
                if self.is_decset_internal_bit_set(DECSET_BIT_LEFTRIGHT_MARGIN_MODE) {
                    self.left_margin =
                        (self.get_arg0(1) - 1).min(self.columns - 2);
                    self.right_margin = (self.left_margin + 1)
                        .max(self.get_arg1(self.columns).min(self.columns));
                    self.set_cursor_position(0, 0);
                } else {
                    self.save_cursor();
                }
            }
            c if c == 't' as i32 => match self.get_arg0(0) {
                11 => self.output.write(b"\x1b[1t"),
                13 => self.output.write(b"\x1b[3;0;0t"),
                14 => {
                    let s = format!(
                        "\x1b[4;{};{}t",
                        self.rows * self.cell_height_pixels,
                        self.columns * self.cell_width_pixels
                    );
                    self.output.write(s.as_bytes());
                }
                16 => {
                    let s = format!(
                        "\x1b[6;{};{}t",
                        self.cell_height_pixels,
                        self.cell_width_pixels
                    );
                    self.output.write(s.as_bytes());
                }
                18 => {
                    let s = format!("\x1b[8;{};{}t", self.rows, self.columns);
                    self.output.write(s.as_bytes());
                }
                19 => {
                    let s = format!("\x1b[9;{};{}t", self.rows, self.columns);
                    self.output.write(s.as_bytes());
                }
                20 => self.output.write(b"\x1b]LIconLabel\x1b\\"),
                21 => self.output.write(b"\x1b]l\x1b\\"),
                22 => {
                    self.title_stack.push(self.title.clone());
                    if self.title_stack.len() > 20 {
                        self.title_stack.remove(0);
                    }
                }
                23 => {
                    if let Some(t) = self.title_stack.pop() {
                        self.set_title(t);
                    }
                }
                _ => {}
            },
            c if c == 'u' as i32 => self.restore_cursor(),
            c if c == ' ' as i32 => self.continue_sequence(ESC_CSI_ARGS_SPACE),
            _ => self.parse_arg(b),
        }
    }

    fn select_graphic_rendition(&mut self) {
        if self.arg_index >= MAX_ESCAPE_PARAMETERS as i32 {
            self.arg_index = MAX_ESCAPE_PARAMETERS as i32 - 1;
        }
        let mut i: i32 = 0;
        while i <= self.arg_index {
            if (self.args_sub_params_bit_set & (1u32 << (i as u32))) != 0 {
                i += 1;
                continue;
            }
            let mut code = self.get_arg(i, 0, false);
            if code < 0 {
                if self.arg_index > 0 {
                    i += 1;
                    continue;
                } else {
                    code = 0;
                }
            }
            if code == 0 {
                self.fore_color = COLOR_INDEX_FOREGROUND;
                self.back_color = COLOR_INDEX_BACKGROUND;
                self.effect = 0;
            } else if code == 1 {
                self.effect |= CHARACTER_ATTRIBUTE_BOLD;
            } else if code == 2 {
                self.effect |= CHARACTER_ATTRIBUTE_DIM;
            } else if code == 3 {
                self.effect |= CHARACTER_ATTRIBUTE_ITALIC;
            } else if code == 4 {
                if i + 1 <= self.arg_index
                    && (self.args_sub_params_bit_set & (1u32 << ((i + 1) as u32))) != 0
                {
                    i += 1;
                    if self.args[i as usize] == 0 {
                        self.effect &= !CHARACTER_ATTRIBUTE_UNDERLINE;
                    } else {
                        self.effect |= CHARACTER_ATTRIBUTE_UNDERLINE;
                    }
                } else {
                    self.effect |= CHARACTER_ATTRIBUTE_UNDERLINE;
                }
            } else if code == 5 {
                self.effect |= CHARACTER_ATTRIBUTE_BLINK;
            } else if code == 7 {
                self.effect |= CHARACTER_ATTRIBUTE_INVERSE;
            } else if code == 8 {
                self.effect |= CHARACTER_ATTRIBUTE_INVISIBLE;
            } else if code == 9 {
                self.effect |= CHARACTER_ATTRIBUTE_STRIKETHROUGH;
            } else if code == 10 || code == 11 {
                // ignore
            } else if code == 22 {
                self.effect &= !(CHARACTER_ATTRIBUTE_BOLD | CHARACTER_ATTRIBUTE_DIM);
            } else if code == 23 {
                self.effect &= !CHARACTER_ATTRIBUTE_ITALIC;
            } else if code == 24 {
                self.effect &= !CHARACTER_ATTRIBUTE_UNDERLINE;
            } else if code == 25 {
                self.effect &= !CHARACTER_ATTRIBUTE_BLINK;
            } else if code == 27 {
                self.effect &= !CHARACTER_ATTRIBUTE_INVERSE;
            } else if code == 28 {
                self.effect &= !CHARACTER_ATTRIBUTE_INVISIBLE;
            } else if code == 29 {
                self.effect &= !CHARACTER_ATTRIBUTE_STRIKETHROUGH;
            } else if (30..=37).contains(&code) {
                self.fore_color = code - 30;
            } else if code == 38 || code == 48 || code == 58 {
                if i + 2 > self.arg_index {
                    i += 1;
                    continue;
                }
                let first_arg = self.args[(i + 1) as usize];
                if first_arg == 2 {
                    if i + 4 > self.arg_index {
                        self.log_warn(&format!("Too few CSI{code};2 RGB arguments"));
                    } else {
                        let red = self.get_arg(i + 2, 0, false);
                        let green = self.get_arg(i + 3, 0, false);
                        let blue = self.get_arg(i + 4, 0, false);
                        if red < 0
                            || green < 0
                            || blue < 0
                            || red > 255
                            || green > 255
                            || blue > 255
                        {
                            self.finish_sequence_and_log_error(&format!(
                                "Invalid RGB: {red},{green},{blue}"
                            ));
                        } else {
                            let argb_color =
                                0xff00_0000u32 as i32 | (red << 16) | (green << 8) | blue;
                            match code {
                                38 => self.fore_color = argb_color,
                                48 => self.back_color = argb_color,
                                _ => self.underline_color = argb_color,
                            }
                        }
                        i += 4;
                    }
                } else if first_arg == 5 {
                    let color = self.get_arg(i + 2, 0, false);
                    i += 2;
                    if color >= 0 && (color as usize) < NUM_INDEXED_COLORS {
                        match code {
                            38 => self.fore_color = color,
                            48 => self.back_color = color,
                            _ => self.underline_color = color,
                        }
                    }
                } else {
                    self.finish_sequence_and_log_error(&format!(
                        "Invalid ISO-8613-3 SGR first argument: {first_arg}"
                    ));
                }
            } else if code == 39 {
                self.fore_color = COLOR_INDEX_FOREGROUND;
            } else if (40..=47).contains(&code) {
                self.back_color = code - 40;
            } else if code == 49 {
                self.back_color = COLOR_INDEX_BACKGROUND;
            } else if code == 59 {
                self.underline_color = COLOR_INDEX_FOREGROUND;
            } else if (90..=97).contains(&code) {
                self.fore_color = code - 90 + 8;
            } else if (100..=107).contains(&code) {
                self.back_color = code - 100 + 8;
            }
            i += 1;
        }
    }

    fn do_osc(&mut self, b: i32) {
        match b {
            7 => self.do_osc_set_text_parameters("\x07"),
            27 => self.continue_sequence(ESC_OSC_ESC),
            _ => self.collect_osc_args(b),
        }
    }

    fn do_osc_esc(&mut self, b: i32) {
        if b == '\\' as i32 {
            self.do_osc_set_text_parameters("\x1b\\");
        } else {
            self.collect_osc_args(27);
            self.collect_osc_args(b);
            self.continue_sequence(ESC_OSC);
        }
    }

    fn handle_osc8_hyperlink(&mut self, text_parameter: &str) {
        let uri = match text_parameter.find(';') {
            Some(sep) => &text_parameter[sep + 1..],
            None => "",
        };
        if !uri.is_empty() {
            self.open_link_uri = Some(uri.to_string());
            self.link_start_row = self
                .screen()
                .external_to_internal_row(self.cursor_row) as i32;
            self.link_start_col = self.cursor_col;
            self.link_start_abs_row = self.lines_scrolled + self.cursor_row as i64;
            return;
        }
        if self.open_link_uri.is_none() {
            return;
        }
        let span = (self.lines_scrolled + self.cursor_row as i64) - self.link_start_abs_row;
        if span >= 0 && (span as usize) < self.screen().total_rows() {
            let start_row = self.link_start_row as usize;
            let start_col = self.link_start_col.max(0) as usize;
            let end_row = self
                .screen()
                .external_to_internal_row(self.cursor_row);
            let end_col = self.cursor_col.max(0) as usize;
            let uri_owned = self.open_link_uri.take().unwrap();
            self.screen_mut()
                .set_link(start_row, start_col, end_row, end_col, &uri_owned);
        } else {
            self.open_link_uri = None;
        }
        self.link_start_row = -1;
        self.link_start_col = -1;
        self.link_start_abs_row = -1;
    }

    fn do_osc_set_text_parameters(&mut self, bell_or_string_terminator: &str) {
        if self.osc_args_dropped {
            self.osc_args_dropped = false;
            self.osc_args_discarded = 0;
            self.finish_sequence();
            return;
        }
        let args: Vec<char> = self.osc_or_device_control_args.chars().collect();
        let mut value: i32 = -1;
        let mut text_parameter = String::new();
        let mut idx = 0usize;
        while idx < args.len() {
            let b = args[idx];
            if b == ';' {
                text_parameter = args[idx + 1..].iter().collect();
                break;
            } else if b.is_ascii_digit() {
                value = (if value < 0 { 0 } else { value * 10 }) + (b as i32 - '0' as i32);
            } else {
                self.unknown_sequence(b as i32);
                return;
            }
            idx += 1;
        }

        match value {
            8 => self.handle_osc8_hyperlink(&text_parameter),
            0 | 1 | 2 => self.set_title(Some(text_parameter)),
            4 => {
                let chars: Vec<char> = text_parameter.chars().collect();
                let mut color_index: i32 = -1;
                let mut parsing_pair_start: i32 = -1;
                let mut i = 0usize;
                loop {
                    let end_of_input = i == chars.len();
                    let b = if end_of_input { ';' } else { chars[i] };
                    if b == ';' {
                        if parsing_pair_start < 0 {
                            parsing_pair_start = (i + 1) as i32;
                        } else if color_index < 0 || color_index > 255 {
                            self.unknown_sequence(b as i32);
                            return;
                        } else {
                            let spec: String = chars
                                [parsing_pair_start as usize..i]
                                .iter()
                                .collect();
                            self.colors
                                .try_parse_color(color_index as usize, &spec);
                            self.output.colors_changed();
                            color_index = -1;
                            parsing_pair_start = -1;
                        }
                    } else if parsing_pair_start >= 0 {
                        // 正在读颜色规格
                    } else if b.is_ascii_digit() {
                        color_index =
                            (if color_index < 0 { 0 } else { color_index * 10 })
                                + (b as i32 - '0' as i32);
                    } else {
                        self.unknown_sequence(b as i32);
                        return;
                    }
                    if end_of_input {
                        break;
                    }
                    i += 1;
                }
            }
            10 | 11 | 12 => {
                let mut special_index = COLOR_INDEX_FOREGROUND + (value - 10);
                let specs: Vec<&str> = text_parameter.split(';').collect();
                for spec in specs {
                    if special_index > COLOR_INDEX_CURSOR {
                        break;
                    }
                    if spec == "?" {
                        let rgb = self.colors.current[special_index as usize] as u32;
                        let r = (65535 * ((rgb & 0x00ff_0000) >> 16)) / 255;
                        let g = (65535 * ((rgb & 0x0000_ff00) >> 8)) / 255;
                        let b = 65535 * (rgb & 0x0000_00ff) / 255;
                        let s = format!(
                            "\x1b]{};rgb:{:04x}/{:04x}/{:04x}{}",
                            value, r, g, b, bell_or_string_terminator
                        );
                        self.output.write(s.as_bytes());
                    } else {
                        self.colors.try_parse_color(special_index as usize, spec);
                        self.output.colors_changed();
                    }
                    special_index += 1;
                }
            }
            52 => {
                let start_index = text_parameter.find(';').map(|i| i + 1).unwrap_or(0);
                match base64_decode(&text_parameter[start_index..]) {
                    Some(bytes) => {
                        let clipboard_text = String::from_utf8_lossy(&bytes).into_owned();
                        self.output.copy_to_clipboard(&clipboard_text);
                    }
                    None => {
                        self.log_error(&format!(
                            "OSC Manipulate selection, invalid string '{text_parameter}'"
                        ));
                    }
                }
            }
            104 => {
                if text_parameter.is_empty() {
                    self.colors.reset();
                    self.output.colors_changed();
                } else {
                    for part in text_parameter.split(';') {
                        match part.parse::<i32>() {
                            Ok(color_to_reset) if (0..NUM_INDEXED_COLORS as i32).contains(&color_to_reset) => {
                                self.colors.reset_at(color_to_reset as usize);
                                self.output.colors_changed();
                            }
                            _ => {}
                        }
                    }
                }
            }
            110 | 111 | 112 => {
                let index = COLOR_INDEX_FOREGROUND + (value - 110);
                if (0..NUM_INDEXED_COLORS as i32).contains(&index) {
                    self.colors.reset_at(index as usize);
                }
                self.output.colors_changed();
            }
            119 => {}
            _ => self.unknown_parameter(value),
        }
        self.finish_sequence();
    }

    fn block_clear(&mut self, sx: i32, sy: i32, w: i32, h: i32) {
        if sx < 0 || sy < 0 || w <= 0 || h <= 0 {
            return;
        }
        if sx >= self.columns || sy >= self.rows {
            return;
        }
        let w = w.min(self.columns - sx);
        let h = h.min(self.rows - sy);
        let style = self.get_style();
        self.screen_mut().block_set(
            sx as usize,
            sy as usize,
            w as usize,
            h as usize,
            ' ' as u32,
            style,
        );
    }

    fn get_style(&self) -> u64 {
        style::encode(self.fore_color, self.back_color, self.effect)
    }

    fn do_set_mode(&mut self, new_value: bool) {
        let mode_bit = self.get_arg0(0);
        match mode_bit {
            4 => self.insert_mode = new_value,
            20 => self.unknown_parameter(mode_bit),
            34 => {}
            _ => self.unknown_parameter(mode_bit),
        }
    }

    fn set_cursor_position(&mut self, x: i32, y: i32) {
        let origin_mode = self.is_decset_internal_bit_set(DECSET_BIT_ORIGIN_MODE);
        let effective_top_margin = if origin_mode { self.top_margin } else { 0 };
        let effective_bottom_margin = if origin_mode { self.bottom_margin } else { self.rows };
        let effective_left_margin = if origin_mode { self.left_margin } else { 0 };
        let effective_right_margin = if origin_mode { self.right_margin } else { self.columns };
        let new_row = (effective_top_margin + y)
            .max(effective_top_margin)
            .min(effective_bottom_margin - 1);
        let new_col = (effective_left_margin + x)
            .max(effective_left_margin)
            .min(effective_right_margin - 1);
        self.set_cursor_row_col(new_row, new_col);
    }

    fn scroll_down_one_line(&mut self) {
        self.scroll_counter += 1;
        let current_style = self.get_style();
        if self.left_margin != 0 || self.right_margin != self.columns {
            let w = self.right_margin - self.left_margin;
            let h = self.bottom_margin - self.top_margin - 1;
            let (lm, tm, bm) = (self.left_margin, self.top_margin, self.bottom_margin);
            if w > 0 && h > 0 {
                self.screen_mut().block_copy(
                    lm as usize,
                    (tm + 1) as usize,
                    w as usize,
                    h as usize,
                    lm as usize,
                    tm as usize,
                );
            }
            if w > 0 {
                self.screen_mut().block_set(
                    lm as usize,
                    (bm - 1) as usize,
                    w as usize,
                    1,
                    ' ' as u32,
                    current_style,
                );
            }
        } else {
            self.lines_scrolled += 1;
            let (tm, bm) = (self.top_margin, self.bottom_margin);
            self.screen_mut()
                .scroll_down_one_line(tm as usize, bm as usize, current_style);
        }
    }

    fn parse_arg(&mut self, b: i32) {
        if (b'0' as i32..=b'9' as i32).contains(&b) {
            if self.arg_index < MAX_ESCAPE_PARAMETERS as i32 {
                let old_value = self.args[self.arg_index as usize];
                let this_digit = b - '0' as i32;
                let value = if old_value >= 0 {
                    old_value * 10 + this_digit
                } else {
                    this_digit
                };
                self.args[self.arg_index as usize] = value.min(9999);
            }
            self.continue_sequence(self.escape_state);
        } else if b == ';' as i32 || b == ':' as i32 {
            if self.arg_index + 1 < MAX_ESCAPE_PARAMETERS as i32 {
                self.arg_index += 1;
                if b == ':' as i32 {
                    self.args_sub_params_bit_set |= 1 << (self.arg_index as u32);
                }
            } else {
                let es = self.escape_state;
                self.log_error(&format!(
                    "Too many parameters when in state: {es}"
                ));
            }
            self.continue_sequence(self.escape_state);
        } else {
            self.unknown_sequence(b);
        }
    }

    fn get_arg0(&self, default_value: i32) -> i32 {
        self.get_arg(0, default_value, true)
    }

    fn get_arg1(&self, default_value: i32) -> i32 {
        self.get_arg(1, default_value, true)
    }

    fn get_arg(&self, index: i32, default_value: i32, treat_zero_as_default: bool) -> i32 {
        let mut result = self
            .args
            .get(index.max(0) as usize)
            .copied()
            .unwrap_or(-1);
        if result < 0 || (result == 0 && treat_zero_as_default) {
            result = default_value;
        }
        result
    }

    fn osc_args_max_length(&self) -> usize {
        for (i, c) in self.osc_or_device_control_args.chars().enumerate() {
            if c == ';' {
                return if i == 2 && self.osc_or_device_control_args.starts_with("52;") {
                    MAX_OSC52_STRING_LENGTH
                } else {
                    MAX_OSC_STRING_LENGTH
                };
            }
            if !c.is_ascii_digit() {
                break;
            }
        }
        MAX_OSC_STRING_LENGTH
    }

    fn collect_osc_args(&mut self, b: i32) {
        if self.osc_args_dropped {
            self.osc_args_discarded += 1;
            if self.osc_args_discarded > MAX_OSC_DISCARD_LENGTH {
                let max = self.osc_args_max_length();
                self.log_error(&format!(
                    "OSC string exceeded {max} chars and then {MAX_OSC_DISCARD_LENGTH} discarded chars without a terminator, giving up"
                ));
                self.osc_args_dropped = false;
                self.osc_args_discarded = 0;
                self.finish_sequence();
                return;
            }
        } else if self.osc_args_utf16_len < self.osc_args_max_length() {
            let ch = char::from_u32(b as u32).unwrap_or('\u{FFFD}');
            self.osc_or_device_control_args.push(ch);
            self.osc_args_utf16_len += ch.len_utf16();
        } else {
            let max = self.osc_args_max_length();
            self.osc_args_dropped = true;
            self.osc_args_discarded = 0;
            self.log_error(&format!(
                "OSC string longer than {max} chars, dropping the sequence"
            ));
        }
        self.continue_sequence(self.escape_state);
    }

    fn unimplemented_sequence(&mut self, b: i32) {
        self.log_error(&format!(
            "Unimplemented sequence char '{}' (U+{:04x})",
            char::from_u32(b as u32).unwrap_or('?'),
            b
        ));
        self.finish_sequence();
    }

    fn unknown_sequence(&mut self, b: i32) {
        self.log_error(&format!(
            "Unknown sequence char '{}' (numeric value={})",
            char::from_u32(b as u32).unwrap_or('?'),
            b
        ));
        self.finish_sequence();
    }

    fn unknown_parameter(&mut self, parameter: i32) {
        self.log_error(&format!("Unknown parameter: {parameter}"));
        self.finish_sequence();
    }

    fn log_error(&mut self, _error_type: &str) {
        // LOG_ESCAPE_SEQUENCES = false：与上游一致不打印（保持状态机路径一致）
    }

    fn log_warn(&mut self, message: &str) {
        if let Some(client) = self.client.as_mut() {
            client.log_warn("TerminalEmulator", message);
        }
    }

    fn finish_sequence_and_log_error(&mut self, error: &str) {
        self.log_warn(error);
        self.finish_sequence();
    }

    fn finish_sequence(&mut self) {
        self.escape_state = ESC_NONE;
    }

    fn emit_code_point(&mut self, mut code_point: i32) {
        self.last_emitted_code_point = code_point;
        if if self.use_line_drawing_uses_g0 {
            self.use_line_drawing_g0
        } else {
            self.use_line_drawing_g1
        } {
            code_point = match char::from_u32(code_point as u32) {
                Some('_') => ' ' as i32,
                Some('`') => '◆' as i32,
                Some('0') => '█' as i32,
                Some('a') => '▒' as i32,
                Some('b') => '␉' as i32,
                Some('c') => '␌' as i32,
                Some('d') => '\r' as i32,
                Some('e') => '␊' as i32,
                Some('f') => '°' as i32,
                Some('g') => '±' as i32,
                Some('h') => '\n' as i32,
                Some('i') => '␋' as i32,
                Some('j') => '┘' as i32,
                Some('k') => '┐' as i32,
                Some('l') => '┌' as i32,
                Some('m') => '└' as i32,
                Some('n') => '┼' as i32,
                Some('o') => '⎺' as i32,
                Some('p') => '⎻' as i32,
                Some('q') => '─' as i32,
                Some('r') => '⎼' as i32,
                Some('s') => '⎽' as i32,
                Some('t') => '├' as i32,
                Some('u') => '┤' as i32,
                Some('v') => '┴' as i32,
                Some('w') => '┬' as i32,
                Some('x') => '│' as i32,
                Some('y') => '≤' as i32,
                Some('z') => '≥' as i32,
                Some('{') => 'π' as i32,
                Some('|') => '≠' as i32,
                Some('}') => '£' as i32,
                Some('~') => '·' as i32,
                _ => code_point,
            };
        }

        let auto_wrap = self.is_decset_internal_bit_set(DECSET_BIT_AUTOWRAP);
        let display_width = wcwidth::width(code_point as u32);
        let cursor_in_last_column = self.cursor_col == self.right_margin - 1;

        if auto_wrap {
            if cursor_in_last_column
                && ((self.about_to_auto_wrap && display_width == 1) || display_width == 2)
            {
                let row = self.cursor_row;
                self.screen_mut().set_line_wrap(row);
                self.cursor_col = self.left_margin;
                if self.cursor_row + 1 < self.bottom_margin {
                    self.cursor_row += 1;
                } else {
                    self.scroll_down_one_line();
                }
            }
        } else if cursor_in_last_column && display_width == 2 {
            return;
        }

        if self.insert_mode && display_width > 0 {
            let dest_col = self.cursor_col + display_width;
            if dest_col < self.right_margin {
                let w = (self.right_margin - dest_col) as usize;
                let (col, row) = (self.cursor_col as usize, self.cursor_row as usize);
                self.screen_mut().block_copy(
                    col,
                    row,
                    w,
                    1,
                    dest_col as usize,
                    row,
                );
            }
        }

        let offset_due_to_combining = if display_width <= 0
            && self.cursor_col > 0
            && !self.about_to_auto_wrap
        {
            1
        } else {
            0
        };
        let mut column = self.cursor_col - offset_due_to_combining;
        if column < 0 {
            column = 0;
        }
        let style = self.get_style();
        let row = self.cursor_row as usize;
        self.screen_mut()
            .set_char(column as usize, row, code_point as u32, style);

        if auto_wrap && display_width > 0 {
            self.about_to_auto_wrap = self.cursor_col == self.right_margin - display_width;
        }
        self.cursor_col = (self.cursor_col + display_width).min(self.right_margin - 1);
    }

    fn set_cursor_row(&mut self, row: i32) {
        self.cursor_row = row;
        self.about_to_auto_wrap = false;
    }

    fn set_cursor_col(&mut self, col: i32) {
        self.cursor_col = col.max(0).min(self.columns - 1);
        self.about_to_auto_wrap = false;
    }

    fn set_cursor_col_respecting_origin_mode(&mut self, col: i32) {
        let row = self.cursor_row;
        self.set_cursor_position(col, row);
    }

    fn set_cursor_row_col(&mut self, row: i32, col: i32) {
        self.cursor_row = row.max(0).min(self.rows - 1);
        self.cursor_col = col.max(0).min(self.columns - 1);
        self.about_to_auto_wrap = false;
    }

    /// 复位终端状态（RIS / DECSTR / 初始化）。
    pub fn reset(&mut self) {
        self.set_cursor_style();
        self.arg_index = 0;
        self.continue_sequence = false;
        self.escape_state = ESC_NONE;
        self.insert_mode = false;
        self.top_margin = 0;
        self.left_margin = 0;
        self.bottom_margin = self.rows;
        self.right_margin = self.columns;
        self.about_to_auto_wrap = false;
        self.open_link_uri = None;
        self.link_start_row = -1;
        self.link_start_col = -1;
        self.link_start_abs_row = -1;
        self.fore_color = COLOR_INDEX_FOREGROUND;
        self.back_color = COLOR_INDEX_BACKGROUND;
        self.saved_state_main.saved_fore_color = COLOR_INDEX_FOREGROUND;
        self.saved_state_alt.saved_fore_color = COLOR_INDEX_FOREGROUND;
        self.saved_state_main.saved_back_color = COLOR_INDEX_BACKGROUND;
        self.saved_state_alt.saved_back_color = COLOR_INDEX_BACKGROUND;
        self.set_default_tab_stops();
        self.use_line_drawing_g0 = false;
        self.use_line_drawing_g1 = false;
        self.use_line_drawing_uses_g0 = true;
        self.saved_state_main.saved_cursor_row = 0;
        self.saved_state_main.saved_cursor_col = 0;
        self.saved_state_main.saved_effect = 0;
        self.saved_state_main.saved_dec_flags = 0;
        self.saved_state_alt.saved_cursor_row = 0;
        self.saved_state_alt.saved_cursor_col = 0;
        self.saved_state_alt.saved_effect = 0;
        self.saved_state_alt.saved_dec_flags = 0;
        self.current_decset_flags = 0;
        self.set_decset_internal_bit(DECSET_BIT_AUTOWRAP, true);
        self.set_decset_internal_bit(DECSET_BIT_CURSOR_ENABLED, true);
        self.saved_decset_flags = self.current_decset_flags;
        self.saved_state_main.saved_dec_flags = self.current_decset_flags;
        self.saved_state_alt.saved_dec_flags = self.current_decset_flags;
        self.utf8_index = 0;
        self.utf8_to_follow = 0;
        self.colors.reset();
        self.output.colors_changed();
    }

    pub fn get_selected_text(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> String {
        self.screen().get_selected_text(x1, y1, x2, y2)
    }

    fn set_title(&mut self, new_title: Option<String>) {
        let old_title = self.title.clone();
        let changed = old_title != new_title;
        self.title = new_title;
        if changed {
            let new_clone = self.title.clone();
            self.output
                .title_changed(old_title.as_deref(), new_clone.as_deref());
        }
    }

    /// 粘贴文本：去除 ESC/C1、统一换行为 CR，按 bracketed paste 模式加包裹。
    pub fn paste(&mut self, text: &str) {
        let mut cleaned = String::with_capacity(text.len());
        for ch in text.chars() {
            if ch == '\x1b' || ('\u{80}'..='\u{9f}').contains(&ch) {
                continue;
            }
            cleaned.push(ch);
        }
        // 替换 \r?\n 为 \r
        let mut normalized = String::with_capacity(cleaned.len());
        let chars: Vec<char> = cleaned.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] == '\r' && i + 1 < chars.len() && chars[i + 1] == '\n' {
                normalized.push('\r');
                i += 2;
            } else if chars[i] == '\n' {
                normalized.push('\r');
                i += 1;
            } else {
                normalized.push(chars[i]);
                i += 1;
            }
        }
        let bracketed = self.is_decset_internal_bit_set(DECSET_BIT_BRACKETED_PASTE_MODE);
        if bracketed {
            self.output.write(b"\x1b[200~");
        }
        self.output.write(normalized.as_bytes());
        if bracketed {
            self.output.write(b"\x1b[201~");
        }
    }
}

/// 标准 Base64 解码（忽略空白，接受/忽略 `=` 填充）；非法返回 None。
fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    let mut chars = 0usize;
    let mut seen_pad = false;
    for &b in s.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            seen_pad = true;
            continue;
        }
        if seen_pad {
            return None;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | v as u32;
        bits += 6;
        chars += 1;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    if chars % 4 == 1 {
        return None;
    }
    Some(out)
}
