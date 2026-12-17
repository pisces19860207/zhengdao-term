// 独立开发声明：本测试文件为证道项目原创；被测行为契约来自现有 Kotlin 单测
// （TerminalEmulatorTest / TerminalWrapFlagTest / TerminalDcsOverflowTest /
//  TerminalEmulatorOsc8Test / TerminalOsc52Test / TerminalRowColumnBoundTest）。

use crate::buffer::Buffer;
use crate::colors::Colors;
use crate::emulator::{Emulator, Output};
use crate::row::Row;
use crate::style::{self, NORMAL};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Shared {
    written: Vec<u8>,
    clipboard: Option<String>,
    bells: usize,
    colors_changed: usize,
    title_changes: Vec<(Option<String>, Option<String>)>,
}

struct RecordingOutput {
    shared: Arc<Mutex<Shared>>,
}

impl Output for RecordingOutput {
    fn write(&mut self, data: &[u8]) {
        self.shared.lock().unwrap().written.extend_from_slice(data);
    }
    fn title_changed(&mut self, old_title: Option<&str>, new_title: Option<&str>) {
        self.shared.lock().unwrap().title_changes.push((
            old_title.map(|s| s.to_string()),
            new_title.map(|s| s.to_string()),
        ));
    }
    fn copy_to_clipboard(&mut self, text: &str) {
        self.shared.lock().unwrap().clipboard = Some(text.to_string());
    }
    fn paste_from_clipboard(&mut self) {
        self.shared.lock().unwrap().clipboard = None;
    }
    fn bell(&mut self) {
        self.shared.lock().unwrap().bells += 1;
    }
    fn colors_changed(&mut self) {
        self.shared.lock().unwrap().colors_changed += 1;
    }
}

fn emulator_with_output(
    columns: i32,
    rows: i32,
    transcript_rows: i32,
) -> (Emulator, Arc<Mutex<Shared>>) {
    let shared = Arc::new(Mutex::new(Shared::default()));
    let em = Emulator::new(
        Box::new(RecordingOutput {
            shared: shared.clone(),
        }),
        columns,
        rows,
        8,
        16,
        Some(transcript_rows),
        None,
    );
    (em, shared)
}

fn emulator(columns: i32, rows: i32) -> Emulator {
    emulator_with_output(columns, rows, 1000).0
}

fn written_string(shared: &Arc<Mutex<Shared>>) -> String {
    String::from_utf8_lossy(&shared.lock().unwrap().written).into_owned()
}

// ───────────────────────────── 光标/边距（TerminalEmulatorTest） ─────────────────────────────

#[test]
fn decslrm_then_backspace_then_ich_does_not_panic() {
    let mut em = emulator(80, 24);
    em.append_str("\x1b[?69h\x1b[10;70s\x08\x1b[@");
    assert_eq!(em.get_cursor_col(), 0);
    assert_eq!(em.get_cursor_row(), 0);
}

#[test]
fn backspace_does_not_go_left_of_left_margin() {
    let mut em = emulator(80, 24);
    em.append_str("\x1b[?69h\x1b[10;70s\r");
    assert_eq!(em.get_cursor_col(), 9);
    em.append_str(&"\u{8}".repeat(20));
    assert_eq!(em.get_cursor_col(), 9);
    assert_eq!(em.get_cursor_row(), 0);
}

#[test]
fn backspace_without_horizontal_margin_stops_at_column_zero() {
    let mut em = emulator(80, 24);
    em.append_str("abc");
    assert_eq!(em.get_cursor_col(), 3);
    em.append_str(&"\u{8}".repeat(10));
    assert_eq!(em.get_cursor_col(), 0);
}

#[test]
fn cursor_column_always_within_buffer_bounds() {
    let columns = 40;
    let mut em = emulator(columns, 10);
    em.append_str("\x1b[?69h\x1b[5;30s");
    let sequences = [
        "\u{8}",
        "\x1b[0G",
        "\x1b[999G",
        "\x1b[5D",
        "\x1b[1;1H",
        "\x1b[?6h\x1b[1;1H",
        "\x1b[?6l\r",
        "\u{8}\x1b[@",
    ];
    for seq in sequences {
        em.append_str(seq);
        let col = em.get_cursor_col();
        assert!(
            (0..columns).contains(&col),
            "列越界：{col}（序列 {}）",
            seq.escape_debug()
        );
    }
}

// ───────────────────────────── 换行标志（TerminalWrapFlagTest） ─────────────────────────────

#[test]
fn row_clear_resets_line_wrap_flag() {
    let mut row = Row::new(10, NORMAL);
    row.set_line_wrap_internal(true);
    row.clear(NORMAL);
    assert!(!row.is_line_wrapped());
}

#[test]
fn scrolling_preserves_wrap_flag_of_wrapped_row() {
    let mut em = emulator(5, 2);
    em.append_str("AAAAA");
    em.append_str("BBBBB");
    assert!(em.screen().get_line_wrap(0));
    em.append_str("C");
    assert!(em.screen().get_line_wrap(0));
}

#[test]
fn il_clears_about_to_autowrap_flag() {
    let mut em = emulator(10, 3);
    em.append_str("0123456789");
    assert_eq!(em.get_cursor_col(), 9);
    assert_eq!(em.get_cursor_row(), 0);
    em.append_str("\x1b[2L");
    em.append_str("x");
    assert_eq!(em.get_cursor_row(), 0);
    assert_eq!(em.get_cursor_col(), 9);

    // 反向用例：没有 IL 时，打满一行再敲字符仍折行
    let mut em2 = emulator(10, 3);
    em2.append_str("0123456789");
    em2.append_str("x");
    assert_eq!(em2.get_cursor_row(), 1);
}

// ───────────────────────────── DCS 超限（TerminalDcsOverflowTest） ─────────────────────────────

#[test]
fn dcs_overflow_does_not_leak_to_screen() {
    let mut em = emulator(80, 24);
    let mut seq = String::from("\x1bP");
    seq.push_str(&"A".repeat(9000));
    seq.push_str("LEAK\x1b\\");
    em.append_str(&seq);
    em.append_str("AFTER");
    let text = em.screen().get_transcript_text();
    assert!(!text.contains("LEAK"));
    assert!(!text.contains("AAAA"));
    assert!(text.contains("AFTER"));
}

#[test]
fn short_dcs_does_not_leak() {
    let mut em = emulator(80, 24);
    em.append_str("\x1bP");
    em.append_str(&"A".repeat(100));
    em.append_str("LEAK\x1b\\");
    em.append_str("AFTER");
    let text = em.screen().get_transcript_text();
    assert!(!text.contains("LEAK"));
    assert!(!text.contains("AAAA"));
}

#[test]
fn normal_dcs_decrqss_still_responds() {
    let (mut em, shared) = emulator_with_output(80, 24, 1000);
    em.append_str("\x1bP$q\"p\x1b\\");
    em.append_str("OK");
    assert!(em.screen().get_transcript_text().contains("OK"));
    assert!(written_string(&shared).contains("\x1bP1$r64;1\"p\x1b\\"));
}

// ───────────────────────────── OSC 8 超链接（TerminalEmulatorOsc8Test） ─────────────────────────────

fn link_at(em: &Emulator, row: i32, col: usize) -> Option<String> {
    em.screen().get_link_at(row, col).map(|s| s.to_string())
}

#[test]
fn osc8_with_params_and_bel() {
    let mut em = emulator(80, 24);
    em.append_str("\x1b]8;id=x;https://example.com/a\x07");
    em.append_str("LINK");
    em.append_str("\x1b]8;;\x07");
    assert_eq!(link_at(&em, 0, 0).as_deref(), Some("https://example.com/a"));
    assert_eq!(link_at(&em, 0, 3).as_deref(), Some("https://example.com/a"));
    assert_eq!(link_at(&em, 0, 4), None);
    assert_eq!(link_at(&em, 1, 0), None);
}

#[test]
fn osc8_without_params_and_st_terminator() {
    let mut em = emulator(80, 24);
    em.append_str("\x1b]8;;https://example.com/b\x1b\\");
    em.append_str("GO");
    em.append_str("\x1b]8;;\x1b\\");
    assert_eq!(link_at(&em, 0, 0).as_deref(), Some("https://example.com/b"));
    assert_eq!(link_at(&em, 0, 1).as_deref(), Some("https://example.com/b"));
    assert_eq!(link_at(&em, 0, 2), None);
}

#[test]
fn osc8_interval_boundaries_exact() {
    let mut em = emulator(80, 24);
    em.append_str("PRE");
    em.append_str("\x1b]8;;https://example.com/c\x1b\\");
    em.append_str("ABCD");
    em.append_str("\x1b]8;;\x1b\\");
    assert_eq!(link_at(&em, 0, 2), None);
    assert_eq!(link_at(&em, 0, 3).as_deref(), Some("https://example.com/c"));
    assert_eq!(link_at(&em, 0, 6).as_deref(), Some("https://example.com/c"));
    assert_eq!(link_at(&em, 0, 7), None);
}

#[test]
fn osc8_wrapped_long_uri_spans_rows() {
    let mut em = emulator(20, 5);
    em.append_str("\x1b]8;;https://example.com/very/long/path/that/wraps\x1b\\");
    em.append_str(&"X".repeat(35));
    em.append_str("\x1b]8;;\x1b\\");
    let uri = "https://example.com/very/long/path/that/wraps";
    assert_eq!(link_at(&em, 0, 0).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 0, 19).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 1, 0).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 1, 14).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 1, 15), None);
}

#[test]
fn osc8_invalid_sequences_no_link() {
    let mut em = emulator(80, 24);
    em.append_str("\x1b]8;;\x1b\\");
    assert_eq!(link_at(&em, 0, 0), None);
    em.append_str("\x1b]8;\x1b\\");
    assert_eq!(link_at(&em, 0, 0), None);
    em.append_str("\x1b]8;;https://example.com/d\x1b\\");
    em.append_str("AB");
    em.append_str("\x1b]8;;https://example.com/e\x1b\\");
    em.append_str("CD");
    em.append_str("\x1b]8;;\x1b\\");
    assert_eq!(link_at(&em, 0, 0), None);
    assert_eq!(link_at(&em, 0, 1), None);
    assert_eq!(link_at(&em, 0, 2).as_deref(), Some("https://example.com/e"));
    assert_eq!(link_at(&em, 0, 3).as_deref(), Some("https://example.com/e"));
    assert_eq!(link_at(&em, 0, 4), None);
}

#[test]
fn osc8_unclosed_produces_no_links() {
    let mut em = emulator(80, 24);
    em.append_str("\x1b]8;;https://example.com/unclosed\x1b\\");
    em.append_str("LINK\r\nMORE TEXT AFTER THE LINK");
    for row in 0..em.rows() {
        for col in 0..em.columns() as usize {
            assert_eq!(link_at(&em, row, col), None, "({row},{col}) 不该有链接");
        }
    }
}

#[test]
fn osc8_forgot_to_close_then_new_link_discards_old() {
    let mut em = emulator(80, 24);
    em.append_str("\x1b]8;;https://example.com/forgot-to-close\x1b\\");
    em.append_str("first line of text");
    em.append_str("\r\nsecond line\r\nthird line\r\n");
    em.append_str("\x1b]8;;https://example.com/properly-closed\x1b\\");
    em.append_str("OK");
    em.append_str("\x1b]8;;\x1b\\");
    for row in 0..em.rows() {
        for col in 0..em.columns() as usize {
            if let Some(hit) = link_at(&em, row, col) {
                assert_eq!(hit, "https://example.com/properly-closed");
            }
        }
    }
    assert_eq!(
        link_at(&em, 3, 0).as_deref(),
        Some("https://example.com/properly-closed")
    );
    assert_eq!(
        link_at(&em, 3, 1).as_deref(),
        Some("https://example.com/properly-closed")
    );
    assert_eq!(link_at(&em, 3, 2), None);
}

#[test]
fn osc8_span_exceeding_transcript_capacity_is_dropped() {
    // transcript 100 行（构造下限）
    let mut em = emulator_with_output(20, 5, 100).0;
    em.append_str("\x1b]8;;https://example.com/way-too-long\x1b\\");
    em.append_str(&"\n".repeat(110));
    em.append_str("\x1b]8;;\x1b\\");
    for row in 0..em.rows() {
        for col in 0..em.columns() as usize {
            assert_eq!(link_at(&em, row, col), None);
        }
    }
}

#[test]
fn osc8_wrapped_ring_indices_still_register() {
    let mut em = emulator_with_output(20, 5, 100).0;
    em.append_str(&"\n".repeat(99));
    em.append_str("\x1b]8;;https://example.com/wrapped\x1b\\");
    em.append_str("AB");
    em.append_str(&"\n".repeat(7));
    em.append_str("\x1b]8;;\x1b\\");
    let uri = "https://example.com/wrapped";
    assert_eq!(link_at(&em, 0, 0).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 0, 19).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 3, 10).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 4, 0).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 4, 1).as_deref(), Some(uri));
    assert_eq!(link_at(&em, 4, 2), None);
    assert_eq!(link_at(&em, 4, 19), None);
}

#[test]
fn reset_clears_open_osc8_link() {
    let mut em = emulator(80, 24);
    em.append_str("\x1b]8;;https://example.com/f\x1b\\");
    em.reset();
    em.append_str("XY");
    em.append_str("\x1b]8;;\x1b\\");
    assert_eq!(link_at(&em, 0, 0), None);
    assert_eq!(link_at(&em, 0, 1), None);
}

// ───────────────────────────── OSC 52（TerminalOsc52Test） ─────────────────────────────

#[test]
fn osc52_oversized_dropped_before_clipboard() {
    let (mut em, shared) = emulator_with_output(80, 24, 1000);
    let big_payload = "A".repeat(150 * 1024);
    em.append_str(&format!("\x1b]52;c;{big_payload}\x1b\\"));
    assert_eq!(shared.lock().unwrap().clipboard, None);
}

#[test]
fn osc52_valid_payload_goes_to_clipboard() {
    let (mut em, shared) = emulator_with_output(80, 24, 1000);
    em.append_str("\x1b]52;c;aGVsbG8=\x1b\\");
    assert_eq!(shared.lock().unwrap().clipboard.as_deref(), Some("hello"));
}

// ───────────────────────────── 行边界（TerminalRowColumnBoundTest） ─────────────────────────────

#[test]
fn row_find_start_of_column_out_of_range_returns_end() {
    let row = Row::new(10, NORMAL);
    assert_eq!(row.space_used(), row.find_start_of_column(10));
    assert_eq!(row.space_used(), row.find_start_of_column(11));
    assert_eq!(row.space_used(), row.find_start_of_column(50));
}

#[test]
fn row_find_start_of_column_normal() {
    let mut row = Row::new(10, NORMAL);
    row.set_char(0, 'a' as u32, NORMAL);
    row.set_char(1, 'b' as u32, NORMAL);
    assert_eq!(row.find_start_of_column(0), 0);
    assert_eq!(row.find_start_of_column(1), 1);
}

// ───────────────────────────── 基础渲染/样式/颜色/标题/粘贴/resize ─────────────────────────────

#[test]
fn basic_text_and_transcript() {
    let mut em = emulator(20, 4);
    em.append_str("hello\r\nworld");
    let text = em.screen().get_transcript_text();
    assert!(text.contains("hello"));
    assert!(text.contains("world"));
    assert_eq!(em.get_cursor_row(), 1);
    assert_eq!(em.get_cursor_col(), 5);
}

#[test]
fn title_osc_updates_and_notifies() {
    let (mut em, shared) = emulator_with_output(80, 24, 1000);
    em.append_str("\x1b]0;my-title\x07");
    assert_eq!(em.get_title(), Some("my-title"));
    let changes = &shared.lock().unwrap().title_changes;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, None);
    assert_eq!(changes[0].1.as_deref(), Some("my-title"));
}

#[test]
fn sgr_colors_and_effects_encoded() {
    let mut em = emulator(10, 2);
    em.append_str("\x1b[1;31;44mX");
    let st = em.screen().style_at(0, 0);
    assert_eq!(style::decode_effect(st) & style::CHARACTER_ATTRIBUTE_BOLD, 1);
    assert_eq!(style::decode_fore_color(st), 1);
    assert_eq!(style::decode_back_color(st), 4);

    em.append_str("\x1b[0m\x1b[38;2;1;2;3mY");
    let st = em.screen().style_at(0, 1);
    assert_eq!(style::decode_fore_color(st), 0xff010203u32 as i32);
}

#[test]
fn osc4_color_change_and_osc104_reset() {
    let (mut em, _shared) = emulator_with_output(80, 24, 1000);
    em.append_str("\x1b]4;1;rgb:ff/00/00\x1b\\");
    assert_eq!(em.colors().current[1], 0xffff0000u32 as i32);
    em.append_str("\x1b]104;1\x1b\\");
    assert_eq!(em.colors().current[1], 0xffcd0000u32 as i32);
    em.append_str("\x1b]104\x1b\\");
    assert_eq!(em.colors().current[1], 0xffcd0000u32 as i32);
}

#[test]
fn bracketed_paste_wraps_and_normalizes() {
    let (mut em, shared) = emulator_with_output(80, 24, 1000);
    em.append_str("\x1b[?2004h");
    em.paste("a\nb\x1b[31mc");
    let out = written_string(&shared);
    assert_eq!(out, "\x1b[200~a\rb[31mc\x1b[201~");
}

#[test]
fn utf8_multibyte_and_wide_char_width() {
    let mut em = emulator(10, 2);
    em.append_str("你");
    assert_eq!(em.get_cursor_col(), 2);
    assert!(em.screen().get_transcript_text().contains("你"));
}

#[test]
fn wide_char_row_operations() {
    let mut row = Row::new(5, NORMAL);
    row.set_char(0, '中' as u32, NORMAL);
    assert_eq!(row.find_start_of_column(0), 0);
    assert_eq!(row.find_start_of_column(1), 0);
    assert_eq!(row.find_start_of_column(2), 1);
    row.set_char(1, 'x' as u32, NORMAL);
    assert_eq!(row.find_start_of_column(0), 0);
    assert_eq!(row.find_start_of_column(1), 1);
    assert_eq!(row.find_start_of_column(2), 2);
}

#[test]
fn combining_char_appends_to_previous_column() {
    let mut row = Row::new(5, NORMAL);
    row.set_char(0, 'a' as u32, NORMAL);
    row.set_char(0, 0x0301, NORMAL);
    assert_eq!(row.find_start_of_column(1), 2);
    assert_eq!(row.chars()[0], 'a');
    assert_eq!(row.chars()[1], '\u{0301}');
}

#[test]
fn resize_reflows_wrapped_text() {
    let mut em = emulator(10, 5);
    em.append_str("0123456789ABCDEF");
    assert_eq!(em.get_cursor_row(), 1);
    em.resize(5, 5, 8, 16);
    // 折行文本在窄屏下内容仍可读（transcript 拼接）
    let text = em.screen().get_transcript_text();
    let compact: String = text.chars().filter(|c| *c != '\n').collect();
    assert_eq!(compact.trim(), "0123456789ABCDEF");
}

#[test]
fn alternate_screen_switches_and_clears() {
    let mut em = emulator(20, 3);
    em.append_str("main");
    em.append_str("\x1b[?1049h");
    assert!(em.is_alternate_buffer_active());
    em.append_str("ALT");
    assert!(em.screen().get_transcript_text().contains("ALT"));
    assert!(!em.screen().get_transcript_text().contains("main"));
    em.append_str("\x1b[?1049l");
    assert!(!em.is_alternate_buffer_active());
    assert!(em.screen().get_transcript_text().contains("main"));
}

#[test]
fn dcs_termcap_query_responses() {
    let (mut em, shared) = emulator_with_output(80, 24, 1000);
    // kl -> 左方向键 ESC[D
    em.append_str("\x1bP+q6b6c\x1b\\");
    assert!(written_string(&shared).contains("\x1bP1+r6b6c=1B5B44\x1b\\"));
    // Co -> 256 色
    em.append_str("\x1bP+q436f\x1b\\");
    assert!(written_string(&shared).contains("\x1bP1+r436f=323536\x1b\\"));
}

#[test]
fn scrollback_history_and_clear_transcript() {
    let mut em = emulator(10, 3);
    for i in 0..6 {
        em.append_str(&format!("line{i}\r\n"));
    }
    assert!(em.screen().active_transcript_rows() > 0);
    assert!(em.screen().get_transcript_text().contains("line0"));
    em.append_str("\x1b[3J");
    assert_eq!(em.screen().active_transcript_rows(), 0);
}

#[test]
fn osc_overflow_discards_instead_of_printing() {
    let mut em = emulator_with_output(80, 24, 100).0;
    em.append_str("\x1b]0;");
    em.append_str(&"A".repeat(20_000));
    em.append_str("\x07");
    let screen = em.screen().get_selected_text(0, 0, 79, 23);
    assert!(!screen.contains('A'), "超长 OSC 余下载荷不该上屏，屏幕={screen}");
    assert!(em.osc_buffer_length() <= 8192, "缓冲应停在 8192 内，实际 {}", em.osc_buffer_length());

    em.append_str("hello");
    assert!(em.screen().get_selected_text(0, 0, 79, 23).contains("hello"));
}

#[test]
fn osc_overflow_without_terminator_gives_up_after_absolute_limit() {
    let mut em = emulator_with_output(80, 24, 100).0;
    em.append_str("\x1b]0;");
    em.append_str(&"A".repeat(9_000));
    em.append_str(&"B".repeat(1024 * 1024 + 16));
    em.append_str("after");
    assert!(
        em.screen().get_selected_text(0, 0, 79, 23).contains("after"),
        "超过绝对上限放弃后，正文应照常显示"
    );
}

#[test]
fn osc52_accumulates_past_default_8k_limit() {
    let mut em = emulator_with_output(80, 24, 100).0;
    let payload = "A".repeat(20_000);
    let mut seq = String::from("\x1b]52;c;");
    seq.push_str(&payload);
    em.append_str(&seq);
    assert_eq!(em.osc_buffer_length(), "52;c;".len() + payload.len());
}

#[test]
fn other_osc_numbers_keep_default_8k_limit() {
    let mut em = emulator_with_output(80, 24, 100).0;
    em.append_str("\x1b]0;");
    em.append_str(&"A".repeat(20_000));
    assert!(em.osc_buffer_length() <= 8192, "实际 {}", em.osc_buffer_length());
}

#[test]
fn normal_osc_sets_title() {
    let mut em = emulator_with_output(80, 24, 100).0;
    em.append_str("\x1b]0;标题\x07");
    assert_eq!(em.get_title(), Some("标题"));
}

#[test]
fn row_snapshot_reflects_text_styles_and_links() {
    let mut em = emulator_with_output(10, 3, 100).0;
    em.append_str("\x1b[1mAB\x1b[0m");
    let snap = em.row_snapshot(0);
    assert!(snap.text.starts_with("AB  "));
    assert_eq!(style::decode_effect(snap.styles[0]) & style::CHARACTER_ATTRIBUTE_BOLD, 1);
    assert_eq!(style::decode_effect(snap.styles[2]), 0);
    assert_eq!(snap.text.chars().count(), 10);

    em.append_str("\x1b]8;;https://example.com/x\x1b\\CD\x1b]8;;\x1b\\");
    let snap = em.row_snapshot(0);
    assert_eq!(snap.links.len(), 1);
    assert_eq!(snap.links[0].0, 2);
    assert_eq!(snap.links[0].1, 4);
    assert_eq!(snap.links[0].2, "https://example.com/x");
}

#[test]
fn palette_override_and_reset_index() {
    let mut em = emulator_with_output(10, 2, 100).0;
    let mut palette = em.colors().defaults;
    palette[1] = 0xFF11_2233u32 as i32;
    palette[256] = 0xFFAA_BBCCu32 as i32;
    palette[257] = 0xFF00_0000u32 as i32;
    em.apply_palette(&palette);
    assert_eq!(em.colors().current[1], 0xFF11_2233u32 as i32);
    em.append_str("\x1b]4;1;rgb:ff/00/00\x1b\\");
    assert_eq!(em.colors().current[1], 0xFFFF_0000u32 as i32);
    em.reset_color_index(1);
    assert_eq!(em.colors().current[1], 0xFF11_2233u32 as i32);
    em.append_str("\x1b]104\x1b\\");
    assert_eq!(em.colors().current[1], 0xFF11_2233u32 as i32);
}

#[test]
fn buffer_selected_text_wide_and_links() {
    let mut buf = Buffer::new(10, 20, 4);
    buf.set_char(0, 0, 'a' as u32, NORMAL);
    buf.set_char(1, 0, 'b' as u32, NORMAL);
    assert_eq!(buf.get_selected_text(0, 0, 1, 0), "ab");

    // 颜色解析边界
    assert_eq!(Colors::parse("#f00"), 0xffff0000u32 as i32);
    assert_eq!(Colors::parse("#000000"), 0xff000000u32 as i32);
    assert_eq!(Colors::parse("rgb:f/0/0"), 0xffff0000u32 as i32);
    assert_eq!(Colors::parse("bad"), 0);
}
