// 独立开发声明：本文件为本项目原创的规格驱动测试，按 VT 控制序列语义与对外接口契约编写。

use std::sync::{Arc, Mutex};

use crate::emulator::{Emulator, Output, SemanticMark, SessionClient};
use crate::style;

// ── 测试替身 ──────────────────────────────────────────────────────

#[derive(Default)]
struct Capture {
    written: Vec<u8>,
    titles: Vec<(Option<String>, Option<String>)>,
    clipboard: Vec<String>,
    paste_requests: u32,
    bells: u32,
    colors_changed: u32,
    cursor_states: Vec<bool>,
    preferred_style: Option<i32>,
    semantic_marks: Vec<(SemanticMark, Option<i32>)>,
}

struct TestOutput(Arc<Mutex<Capture>>);

impl Output for TestOutput {
    fn write(&mut self, data: &[u8]) {
        self.0.lock().unwrap().written.extend_from_slice(data);
    }
    fn title_changed(&mut self, old_title: Option<&str>, new_title: Option<&str>) {
        self.0.lock().unwrap().titles.push((
            old_title.map(|s| s.to_string()),
            new_title.map(|s| s.to_string()),
        ));
    }
    fn copy_to_clipboard(&mut self, text: &str) {
        self.0.lock().unwrap().clipboard.push(text.to_string());
    }
    fn paste_from_clipboard(&mut self) {
        self.0.lock().unwrap().paste_requests += 1;
    }
    fn bell(&mut self) {
        self.0.lock().unwrap().bells += 1;
    }
    fn colors_changed(&mut self) {
        self.0.lock().unwrap().colors_changed += 1;
    }
    fn semantic_mark(&mut self, mark: SemanticMark, exit_code: Option<i32>) {
        self.0.lock().unwrap().semantic_marks.push((mark, exit_code));
    }
}

struct TestClient(Arc<Mutex<Capture>>);

impl SessionClient for TestClient {
    fn cursor_style(&self) -> Option<i32> {
        self.0.lock().unwrap().preferred_style
    }
    fn cursor_state_changed(&mut self, state: bool) {
        self.0.lock().unwrap().cursor_states.push(state);
    }
    fn log_warn(&mut self, _tag: &str, _message: &str) {}
    fn log_error(&mut self, _tag: &str, _message: &str) {}
}

struct Harness {
    emu: Emulator,
    cap: Arc<Mutex<Capture>>,
}

impl Harness {
    fn new(cols: usize, rows: usize) -> Harness {
        Self::with(cols, rows, Some(100), true)
    }

    fn with(cols: usize, rows: usize, transcript: Option<i32>, with_client: bool) -> Harness {
        let cap = Arc::new(Mutex::new(Capture::default()));
        let client = if with_client {
            Some(Box::new(TestClient(cap.clone())) as Box<dyn SessionClient>)
        } else {
            None
        };
        let emu = Emulator::new(
            Box::new(TestOutput(cap.clone())),
            cols as i32,
            rows as i32,
            10,
            20,
            transcript,
            client,
        );
        Harness { emu, cap }
    }

    fn feed(&mut self, s: &str) {
        self.emu.append(s.as_bytes());
    }

    fn feed_bytes_helper(&mut self, bytes: &[u8]) {
        self.emu.append(bytes);
    }

    fn lines(&self) -> Vec<String> {
        self.emu.screen_lines()
    }

    fn transcript(&self) -> Vec<String> {
        self.emu.transcript_lines()
    }

    fn row(&self, y: i32) -> String {
        self.emu.row_snapshot(y).text.trim_end().to_string()
    }

    fn take_written(&self) -> Vec<u8> {
        std::mem::take(&mut self.cap.lock().unwrap().written)
    }

    fn take_written_str(&self) -> String {
        String::from_utf8_lossy(&self.take_written()).into_owned()
    }

    fn cursor(&self) -> (i32, i32) {
        (self.emu.get_cursor_row(), self.emu.get_cursor_col())
    }

    /// 渲染层硬约定：每行快照的 styles 长度恒等于列数，每列宽度之和恒等于列数；
    /// 宽字符续格 width=0，grapheme 簇成员只作为附着码点存在基字符格。
    fn assert_snapshot_invariant(&self, columns: usize) {
        let t = self.emu.active_transcript_rows();
        for y in -t..(self.emu.active_rows() - t) {
            let snap = self.emu.row_snapshot(y);
            assert_eq!(snap.styles.len(), columns, "row {y} styles len");
            let cells = self.emu.debug_row_cells(y).expect("row must exist");
            assert_eq!(cells.len(), columns, "row {y} cell count");
            let width: usize = cells.iter().map(|(_, w, _)| *w as usize).sum();
            assert_eq!(width, columns, "row {y} cell width sum, text={:?}", snap.text);
            // 宽字符首格后必须紧跟一个续格。
            for (i, (_, w, _)) in cells.iter().enumerate() {
                if *w == 2 {
                    assert!(i + 1 < cells.len() && cells[i + 1].1 == 0, "row {y} wide char continuation missing at {i}");
                } else if *w == 0 {
                    assert!(i > 0 && cells[i - 1].1 == 2, "row {y} orphan continuation at {i}");
                } else {
                    assert_eq!(*w, 1, "row {y} invalid width {w} at {i}");
                }
            }
        }
    }
}

fn fore(st: u64) -> i32 {
    style::decode_fore(st)
}

fn back(st: u64) -> i32 {
    style::decode_back(st)
}

fn effect(st: u64) -> u16 {
    style::decode_effect(st)
}

// ── 基础输出与光标 ────────────────────────────────────────────────

#[test]
fn prints_text_and_moves_cursor() {
    let mut h = Harness::new(10, 3);
    h.feed("hello");
    assert_eq!(h.lines(), vec!["hello", "", ""]);
    assert_eq!(h.cursor(), (0, 5));
    h.feed("\r\nworld");
    assert_eq!(h.lines(), vec!["hello", "world", ""]);
    assert_eq!(h.cursor(), (1, 5));
    assert_eq!(h.emu.row_snapshot(0).text, "hello     ");
    h.assert_snapshot_invariant(10);
}

#[test]
fn autowrap_and_pending_wrap() {
    let mut h = Harness::new(4, 3);
    h.feed("abcdef");
    assert_eq!(h.lines(), vec!["abcd", "ef", ""]);
    // 满行后光标停在末列并处于「待折行」状态
    h.assert_snapshot_invariant(4);
    h.feed("gh");
    assert_eq!(h.lines(), vec!["abcd", "efgh", ""]);
    assert_eq!(h.cursor(), (1, 3));
    h.feed("ij");
    assert_eq!(h.lines(), vec!["abcd", "efgh", "ij"]);
    assert_eq!(h.cursor(), (2, 2));
    // 折行标志使选区 join_back 生效（默认即 join_back = true）
    assert_eq!(h.emu.get_selected_text(0, 0, 4, 3).unwrap(), "abcdefghij");
    assert_eq!(
        h.emu.selected_text_ex(0, 0, 4, 2, true, false).unwrap(),
        "abcdefghij"
    );
    // join_full：填满选区宽度的整行也不插换行
    assert_eq!(
        h.emu.selected_text_ex(0, 0, 4, 2, false, true).unwrap(),
        "abcdefghij"
    );
    // 两个都不开：按物理行拼接
    assert_eq!(
        h.emu.selected_text_ex(0, 0, 4, 2, false, false).unwrap(),
        "abcd\nefgh\nij"
    );
}

#[test]
fn wide_chars_wrap_at_boundary_and_keep_width_invariant() {
    let mut h = Harness::new(6, 2);
    h.feed("中文a");
    assert_eq!(h.row(0), "中文a");
    assert_eq!(h.cursor(), (0, 5));
    assert_eq!(h.emu.row_snapshot(0).text, "中文a ");
    h.feed("中");
    // 第 5 列放不下宽字符：补一个空白并折到下一行
    assert_eq!(h.row(0), "中文a");
    assert_eq!(h.emu.row_snapshot(0).text, "中文a ");
    assert_eq!(h.row(1), "中");
    assert_eq!(h.cursor(), (1, 2));
    h.assert_snapshot_invariant(6);
    // 宽字符的快照字节：一个码点 + 空格补位
    assert_eq!(h.emu.row_snapshot(1).text, "中    ");
}

#[test]
fn combining_chars_attach_and_snapshot_width_is_stable() {
    let mut h = Harness::new(4, 1);
    h.feed("e\u{0301}x");
    assert_eq!(h.emu.row_snapshot(0).text, "e\u{0301}x  ");
    assert_eq!(h.cursor(), (0, 2));
    // 组合字符宽度为 0，快照宽度仍等于列数
    h.assert_snapshot_invariant(4);
    // 行首（无基字符）的组合字符被忽略
    h.feed("\x1b[1;1H\u{0301}A");
    // 抹掉旧列的 x 后只剩新写入的 A
    assert_eq!(h.row(0), "Ax");
    assert_eq!(h.cursor(), (0, 1));
    h.feed("\x1b[2K");
    assert_eq!(h.row(0), "");
}

#[test]
fn backspace_tab_and_tab_stops() {
    let mut h = Harness::new(20, 2);
    h.feed("ab\x08X");
    assert_eq!(h.row(0), "aX");
    assert_eq!(h.cursor(), (0, 2));

    // 默认制表位每 8 列一个
    h.feed("\x1b[1;1H\t");
    assert_eq!(h.cursor(), (0, 8));
    h.feed("\t");
    assert_eq!(h.cursor(), (0, 16));
    h.feed("\t");
    assert_eq!(h.cursor(), (0, 19));
    h.feed("\x1b[2Z");
    assert_eq!(h.cursor(), (0, 8));
    h.feed("\x1b[11@\x1b[2K"); // 清掉第 1 行，避免 ICH 干扰后续
    h.feed("\x1b[1;1H\x1b[2I");
    assert_eq!(h.cursor(), (0, 16));
    h.feed("\x1b[1Z");
    assert_eq!(h.cursor(), (0, 8));

    // HTS 在第 3 列设制表位；TBC 3 清除全部
    h.feed("\x1b[1;4H\x1bH\x1b[1;1H\t");
    assert_eq!(h.cursor(), (0, 3));
    h.feed("\x1b[3g\t");
    assert_eq!(h.cursor(), (0, 19));
}

#[test]
fn bel_counts() {
    let mut h = Harness::new(4, 1);
    h.feed("a\x07b\x07");
    assert_eq!(h.cap.lock().unwrap().bells, 2);
    assert_eq!(h.row(0), "ab");
}

// ── 滚动与回滚 ────────────────────────────────────────────────────

#[test]
fn line_feed_scrolls_full_screen_into_transcript() {
    let mut h = Harness::new(4, 3);
    h.feed("1\r\n2\r\n3\r\n4");
    assert_eq!(h.lines(), vec!["2", "3", "4"]);
    assert_eq!(h.transcript(), vec!["1"]);
    assert_eq!(h.emu.active_transcript_rows(), 1);
    assert_eq!(h.emu.active_rows(), 4);
    assert_eq!(h.row(-1), "1");
    assert_eq!(h.emu.get_scroll_counter(), 1);
    h.emu.clear_scroll_counter();
    assert_eq!(h.emu.get_scroll_counter(), 0);
    h.assert_snapshot_invariant(4);

    // top_row 范围钳制在 [-transcript, 0]
    h.emu.set_top_row(-1);
    assert_eq!(h.emu.get_top_row(), -1);
    h.emu.set_top_row(-99);
    assert_eq!(h.emu.get_top_row(), -1);
    h.emu.set_top_row(7);
    assert_eq!(h.emu.get_top_row(), 0);

    // 越界外部行返回全空格快照
    let snap = h.emu.row_snapshot(-5);
    assert_eq!(snap.text, "    ");
    assert_eq!(snap.styles, vec![style::normal(); 4]);
    let snap = h.emu.row_snapshot(9);
    assert_eq!(snap.text, "    ");

    // auto_scroll 开关
    assert!(!h.emu.is_auto_scroll_disabled());
    h.emu.toggle_auto_scroll_disabled();
    assert!(h.emu.is_auto_scroll_disabled());
}

#[test]
fn newline_mode_and_lf_without_cr() {
    let mut h = Harness::new(6, 6);
    h.feed("a\nb");
    // 默认 LNM 关闭：换行保留列位置
    assert_eq!(h.row(0), "a");
    assert_eq!(h.row(1), " b");
    // 开启 LNM：换行同时回车
    h.feed("\x1b[20h\x1b[5;1Hc\nd");
    assert_eq!(h.row(4), "c");
    assert_eq!(h.row(5), "d");
    assert_eq!(h.cursor(), (5, 1));
    h.feed("\x1b[20l\x1b[3;1He\nf");
    assert_eq!(h.row(2), "e");
    assert_eq!(h.row(3), " f");
    assert_eq!(h.emu.get_cursor_col(), 2);
}

#[test]
fn scroll_region_limits_lf_and_ri() {
    let mut h = Harness::new(4, 4);
    h.feed("0\r\n1\r\n2\r\n3");
    h.feed("\x1b[2;3r");
    // DECSTBM 后光标归位
    assert_eq!(h.cursor(), (0, 0));
    h.feed("\x1b[3;1H\n");
    assert_eq!(h.lines(), vec!["0", "2", "", "3"]);
    // 局部滚动不进入回滚、不增加滚动计数
    assert_eq!(h.transcript().len(), 0);
    assert_eq!(h.emu.get_scroll_counter(), 0);
    // 顶部反向索引：在区域内向下滚动
    h.feed("\x1b[2;1H\x1bM");
    assert_eq!(h.lines(), vec!["0", "", "2", "3"]);
    // SU / SD
    h.feed("\x1b[S");
    assert_eq!(h.lines(), vec!["0", "2", "", "3"]);
    h.feed("\x1b[T");
    assert_eq!(h.lines(), vec!["0", "", "2", "3"]);
    // 光标在区域外时 CUD / CUU 不受滚动区限制
    h.feed("\x1b[4;1H\x1b[B");
    assert_eq!(h.cursor(), (3, 0));
    h.feed("\x1b[1;1H\x1b[B");
    assert_eq!(h.cursor(), (1, 0));
    h.feed("\x1b[1;1H\x1b[A");
    assert_eq!(h.cursor(), (0, 0));
    // 重置滚动区
    h.feed("\x1b[r");
    assert_eq!(h.cursor(), (0, 0));
}

// ── 光标定位与限制 ────────────────────────────────────────────────

#[test]
fn cursor_movement_sequences() {
    let mut h = Harness::new(10, 5);
    h.feed("\x1b[3;4H");
    assert_eq!(h.cursor(), (2, 3));
    h.feed("\x1b[A");
    assert_eq!(h.cursor(), (1, 3));
    h.feed("\x1b[B");
    assert_eq!(h.cursor(), (2, 3));
    h.feed("\x1b[10B");
    assert_eq!(h.cursor(), (4, 3));
    h.feed("\x1b[C\x1b[C");
    assert_eq!(h.cursor(), (4, 5));
    h.feed("\x1b[9D");
    assert_eq!(h.cursor(), (4, 0));
    h.feed("\x1b[2A\x1b[3E");
    assert_eq!(h.cursor(), (4, 0));
    h.feed("\x1b[2F");
    assert_eq!(h.cursor(), (2, 0));
    h.feed("\x1b[5G");
    assert_eq!(h.cursor(), (2, 4));
    h.feed("\x1b[2d");
    assert_eq!(h.cursor(), (1, 4));
    h.feed("\x1b[3a");
    assert_eq!(h.cursor(), (1, 7));
    h.feed("\x1b[2e");
    assert_eq!(h.cursor(), (3, 7));
    // 0 参数按缺省 1 处理
    h.feed("\x1b[0;0H");
    assert_eq!(h.cursor(), (0, 0));
    h.feed("\x1b[;5H");
    assert_eq!(h.cursor(), (0, 4));
    h.feed("\x1b[2;2f");
    assert_eq!(h.cursor(), (1, 1));
    h.feed("\x1b[99;99H");
    assert_eq!(h.cursor(), (4, 9));
}

#[test]
fn origin_mode_and_margins_clamp_cup() {
    let mut h = Harness::new(10, 6);
    h.feed("\x1b[3;5r");
    h.feed("\x1b[?6h");
    // 原点模式：光标回到滚动区左上角
    assert_eq!(h.cursor(), (2, 0));
    h.feed("\x1b[1;2H");
    assert_eq!(h.cursor(), (2, 1));
    h.feed("\x1b[99;99H");
    assert_eq!(h.cursor(), (4, 9));
    h.feed("\x1b[4d");
    assert_eq!(h.cursor(), (4, 9));
    h.feed("\x1b[?6l");
    assert_eq!(h.cursor(), (0, 0));
    h.feed("\x1b[2;3H");
    assert_eq!(h.cursor(), (1, 2));
}

#[test]
fn left_right_margins_limit_insert_delete_and_cup() {
    let mut h = Harness::new(10, 3);
    h.feed("abcdefghij");
    // 开启左右边距模式并设置边距为第 3..=6 列
    h.feed("\x1b[?69h\x1b[3;6s");
    assert!(!h.emu.is_alternate_buffer_active());
    h.feed("\x1b[1;4H\x1b[@");
    assert_eq!(h.row(0), "abc deghij");
    // 关闭边距模式后恢复默认（整行可插入）
    h.feed("\x1b[?69l\x1b[1;1H\x1b[@");
    assert_eq!(h.row(0), " abc deghi");
    // 边距模式 + 原点模式：CUP 相对左边距
    h.feed("\x1b[2J\x1b[2;1H\x1b[?69h\x1b[3;6s\x1b[?6h\x1b[1;1H");
    assert_eq!(h.cursor(), (0, 2));
    h.feed("\x1b[1;99H");
    assert_eq!(h.cursor(), (0, 5));
}

// ── 擦除与编辑 ────────────────────────────────────────────────────

#[test]
fn erase_display_and_line_variants() {
    let mut h = Harness::new(6, 3);
    h.feed("abcdef\x1b[2;1H123456\x1b[3;1Huvwxyz");
    h.feed("\x1b[2;3H\x1b[J");
    assert_eq!(h.lines(), vec!["abcdef", "12", ""]);
    h.feed("\x1b[2J");
    assert_eq!(h.lines(), vec!["", "", ""]);
    h.feed("\x1b[1;1Habcdef\x1b[2;1H123456\x1b[3;1Huvwxyz");
    h.feed("\x1b[2;3H\x1b[1J");
    // ED 1：擦除光标之上所有行 + 光标所在行 [0, col]
    assert_eq!(h.lines(), vec!["", "   456", "uvwxyz"]);
    h.feed("\x1b[1;1Habcdef\x1b[1;3H\x1b[K");
    assert_eq!(h.row(0), "ab");
    h.feed("\x1b[1;1Habcdef\x1b[1;3H\x1b[1K");
    assert_eq!(h.row(0), "   def");
    h.feed("\x1b[2K");
    assert_eq!(h.row(0), "");
    // ED 3：只清回滚历史，不动屏幕
    let mut h2 = Harness::new(6, 3);
    h2.feed("t1\r\nt2\r\nl1\r\nl2\r\nl3");
    assert_eq!(h2.transcript(), vec!["t1", "t2"]);
    h2.feed("\x1b[3J");
    assert_eq!(h2.transcript().len(), 0);
    assert_eq!(h2.lines(), vec!["l1", "l2", "l3"]);
    let _ = &mut h;
}

#[test]
fn erase_uses_current_background_color() {
    let mut h = Harness::new(4, 2);
    h.feed("\x1b[41m\x1b[2J");
    let snap = h.emu.row_snapshot(0);
    assert_eq!(back(snap.styles[0]), 1);
    assert_eq!(fore(snap.styles[0]), style::COLOR_INDEX_FOREGROUND);
    assert_eq!(effect(snap.styles[0]), 0);
    // 写入字符同样带背景色；SGR 0 后恢复默认
    h.feed("\x1b[1;1HX\x1b[0mY");
    let snap = h.emu.row_snapshot(0);
    assert_eq!(back(snap.styles[0]), 1);
    assert_eq!(snap.styles[1], style::normal());
}

#[test]
fn insert_delete_erase_characters() {
    let mut h = Harness::new(8, 2);
    h.feed("abcdef\x1b[1;2H\x1b[2@");
    assert_eq!(h.row(0), "a  bcdef");
    h.feed("\x1b[2K\x1b[1;1Habcdef\x1b[1;2H\x1b[2P");
    assert_eq!(h.row(0), "adef");
    h.feed("\x1b[2K\x1b[1;1Habcdef\x1b[1;3H\x1b[3X");
    assert_eq!(h.row(0), "ab   f");
}

#[test]
fn insert_and_delete_lines_within_region() {
    let mut h = Harness::new(4, 4);
    h.feed("R0\r\nR1\r\nR2\r\nR3");
    h.feed("\x1b[2;4r\x1b[2;1H\x1b[L");
    assert_eq!(h.lines(), vec!["R0", "", "R1", "R2"]);
    h.feed("\x1b[2;1H\x1b[2M");
    assert_eq!(h.lines(), vec!["R0", "R2", "", ""]);
    // 光标在区域外时 IL/DL 无效
    h.feed("\x1b[1;1H\x1b[L");
    assert_eq!(h.lines(), vec!["R0", "R2", "", ""]);
}

// ── SGR ──────────────────────────────────────────────────────────

#[test]
fn sgr_attributes_and_colors() {
    let mut h = Harness::new(24, 1);
    let push = |h: &mut Harness, sgr: &str| {
        h.feed(sgr);
        h.feed("X");
    };
    push(&mut h, "\x1b[1;3;4;7;31;42m");
    let s = h.emu.row_snapshot(0).styles[0];
    let bold = style::CHARACTER_ATTRIBUTE_BOLD;
    let italic = style::CHARACTER_ATTRIBUTE_ITALIC;
    let underline = style::CHARACTER_ATTRIBUTE_UNDERLINE;
    let inverse = style::CHARACTER_ATTRIBUTE_INVERSE;
    assert_eq!(effect(s), bold | italic | underline | inverse);
    assert_eq!(fore(s), 1);
    assert_eq!(back(s), 2);

    push(&mut h, "\x1b[0;38;5;196;48;5;21m");
    let s = h.emu.row_snapshot(0).styles[1];
    assert_eq!(fore(s), 196);
    assert_eq!(back(s), 21);
    assert_eq!(effect(s), 0);

    push(&mut h, "\x1b[38:5:200m");
    let s = h.emu.row_snapshot(0).styles[2];
    assert_eq!(fore(s), 200);
    assert_eq!(back(s), 21);

    push(&mut h, "\x1b[38;2;10;20;30;48:2::1:2:3m");
    let s = h.emu.row_snapshot(0).styles[3];
    assert_eq!(fore(s), 0xFF0A141Eu32 as i32);
    assert_eq!(back(s), 0xFF010203u32 as i32);

    push(&mut h, "\x1b[0;92;101m");
    let s = h.emu.row_snapshot(0).styles[4];
    assert_eq!(fore(s), 10);
    assert_eq!(back(s), 9);

    push(&mut h, "\x1b[39;49m");
    let s = h.emu.row_snapshot(0).styles[5];
    assert_eq!(fore(s), style::COLOR_INDEX_FOREGROUND);
    assert_eq!(back(s), style::COLOR_INDEX_BACKGROUND);

    push(&mut h, "\x1b[0;4m");
    assert_eq!(
        effect(h.emu.row_snapshot(0).styles[6]),
        style::CHARACTER_ATTRIBUTE_UNDERLINE
    );
    push(&mut h, "\x1b[4:0m");
    assert_eq!(effect(h.emu.row_snapshot(0).styles[7]), 0);

    push(&mut h, "\x1b[1;2m");
    assert_eq!(
        effect(h.emu.row_snapshot(0).styles[8]),
        style::CHARACTER_ATTRIBUTE_BOLD | style::CHARACTER_ATTRIBUTE_DIM
    );
    push(&mut h, "\x1b[22m");
    assert_eq!(effect(h.emu.row_snapshot(0).styles[9]), 0);

    push(&mut h, "\x1b[5;8;9m");
    assert_eq!(
        effect(h.emu.row_snapshot(0).styles[10]),
        style::CHARACTER_ATTRIBUTE_BLINK
            | style::CHARACTER_ATTRIBUTE_INVISIBLE
            | style::CHARACTER_ATTRIBUTE_STRIKETHROUGH
    );
    push(&mut h, "\x1b[25;28;29m");
    assert_eq!(effect(h.emu.row_snapshot(0).styles[11]), 0);

    // 无参数 SGR 等价于复位
    push(&mut h, "\x1b[1;31m");
    let _ = &mut h;
    h.feed("\x1b[mX");
    assert_eq!(h.emu.row_snapshot(0).styles[13], style::normal());
    // 索引色按低 8 位截断
    push(&mut h, "\x1b[38;5;300m");
    assert_eq!(fore(h.emu.row_snapshot(0).styles[14]), 44);
}

// ── 模式 ─────────────────────────────────────────────────────────

#[test]
fn cursor_visibility_notifies_client() {
    let mut h = Harness::new(4, 1);
    assert!(h.emu.is_cursor_enabled());
    h.feed("\x1b[?25l");
    assert!(!h.emu.is_cursor_enabled());
    h.feed("\x1b[?25l");
    h.feed("\x1b[?25h");
    h.feed("\x1b[?25h");
    assert!(h.emu.is_cursor_enabled());
    assert_eq!(h.cap.lock().unwrap().cursor_states, vec![false, true]);
}

#[test]
fn insert_mode_shifts_text() {
    let mut h = Harness::new(8, 1);
    h.feed("abcdef\x1b[1;2H\x1b[4hXY");
    assert_eq!(h.row(0), "aXYbcdef");
    assert_eq!(h.cursor(), (0, 3));
    h.feed("\x1b[4lZ");
    assert_eq!(h.row(0), "aXYZcdef");
}

#[test]
fn autowrap_disabled_overwrites_last_column() {
    let mut h = Harness::new(4, 3);
    h.feed("\x1b[?7labcdef");
    assert_eq!(h.lines(), vec!["abcf", "", ""]);
    assert_eq!(h.cursor(), (0, 3));
}

#[test]
fn dec_private_modes_flags() {
    let mut h = Harness::new(4, 2);
    assert!(!h.emu.is_cursor_keys_application_mode());
    assert!(!h.emu.is_reverse_video());
    assert!(!h.emu.is_keypad_application_mode());
    assert!(!h.emu.is_mouse_tracking_active());
    h.feed("\x1b[?1h\x1b[?5h");
    assert!(h.emu.is_cursor_keys_application_mode());
    assert!(h.emu.is_reverse_video());
    h.feed("\x1b=");
    assert!(h.emu.is_keypad_application_mode());
    h.feed("\x1b>");
    assert!(!h.emu.is_keypad_application_mode());
    h.feed("\x1b[?1l\x1b[?5l");
    assert!(!h.emu.is_cursor_keys_application_mode());
    assert!(!h.emu.is_reverse_video());
}

#[test]
fn alternate_screen_1049_saves_and_restores_cursor_and_content() {
    let mut h = Harness::new(6, 3);
    h.feed("main");
    assert_eq!(h.cursor(), (0, 4));
    h.feed("\x1b[?1049h");
    assert!(h.emu.is_alternate_buffer_active());
    assert_eq!(h.lines(), vec!["", "", ""]);
    assert_eq!(h.cursor(), (0, 0));
    h.feed("alt");
    assert_eq!(h.lines(), vec!["alt", "", ""]);
    h.feed("\x1b[?1049l");
    assert!(!h.emu.is_alternate_buffer_active());
    assert_eq!(h.lines(), vec!["main", "", ""]);
    assert_eq!(h.cursor(), (0, 4));
}

#[test]
fn alternate_screen_47_and_1047_and_1048() {
    let mut h = Harness::new(6, 2);
    h.feed("main\x1b[?1047h");
    assert!(h.emu.is_alternate_buffer_active());
    h.feed("alt");
    h.feed("\x1b[?1047l");
    assert!(!h.emu.is_alternate_buffer_active());
    assert_eq!(h.row(0), "main");

    h.feed("\x1b[?47h");
    assert!(h.emu.is_alternate_buffer_active());
    assert_eq!(h.row(0), "");
    h.feed("\x1b[?47l");
    assert_eq!(h.row(0), "main");

    h.feed("\x1b[2;3H\x1b[?1048h\x1b[1;1H\x1b[?1048l");
    assert_eq!(h.cursor(), (1, 2));
}

#[test]
fn decsc_decrc_restores_pen_and_position() {
    let mut h = Harness::new(6, 1);
    h.feed("\x1b[1;31m\x1b[1;3H\x1b7\x1b[0;44m\x1b[1;1H\x1b8X");
    assert_eq!(h.cursor(), (0, 3));
    let s = h.emu.row_snapshot(0).styles[2];
    assert_eq!(effect(s), style::CHARACTER_ATTRIBUTE_BOLD);
    assert_eq!(fore(s), 1);
    assert_eq!(back(s), style::COLOR_INDEX_BACKGROUND);
    // SCOSC / SCORC
    h.feed("\x1b[s\x1b[1;1H\x1b[u");
    assert_eq!(h.cursor(), (0, 3));
}

#[test]
fn decscusr_and_cursor_style_override() {
    let mut h = Harness::with(4, 1, Some(100), false);
    assert_eq!(h.emu.get_cursor_style(), 0);
    h.feed("\x1b[4 q");
    assert_eq!(h.emu.get_cursor_style(), 1);
    h.feed("\x1b[6 q");
    assert_eq!(h.emu.get_cursor_style(), 2);
    h.feed("\x1b[1 q");
    assert_eq!(h.emu.get_cursor_style(), 0);
    h.feed("\x1b[9 q");
    assert_eq!(h.emu.get_cursor_style(), 0);

    // 会话层设定优先于 DECSCUSR
    let cap = Arc::new(Mutex::new(Capture::default()));
    cap.lock().unwrap().preferred_style = Some(2);
    let emu = Emulator::new(
        Box::new(TestOutput(cap.clone())),
        4,
        1,
        10,
        20,
        Some(100),
        None,
    );
    let mut h = Harness { emu, cap };
    h.feed("\x1b[4 q");
    assert_eq!(h.emu.get_cursor_style(), 1);
    let client_cap = h.cap.clone();
    h.emu
        .update_terminal_session_client(Some(Box::new(TestClient(client_cap))));
    assert_eq!(h.emu.get_cursor_style(), 2);
    h.emu.set_cursor_style_value(1);
    assert_eq!(h.emu.get_cursor_style(), 1);
    h.emu.update_terminal_session_client(None);
    assert_eq!(h.emu.get_cursor_style(), 1);
}

// ── 字符集 ────────────────────────────────────────────────────────

#[test]
fn charsets_dec_graphics_uk_and_shifts() {
    let mut h = Harness::new(16, 1);
    h.feed("\x1b(0qx");
    assert_eq!(h.emu.row_snapshot(0).text.replace(' ', ""), "─│");
    h.feed("\x1b(Bq");
    assert_eq!(h.emu.row_snapshot(0).text.replace(' ', ""), "─│q");
    h.feed("\x1b(A#");
    assert_eq!(h.emu.row_snapshot(0).text.replace(' ', ""), "─│q£");
    // G1 指定为图形字符集，SO/SI 切换调用
    h.feed("\x1b(B\x1b[1;1H\x1b)0a\x0eq\x0fq");
    let text = h.emu.row_snapshot(0).text;
    assert!(text.starts_with("a─q"), "got {text:?}");
    // SS2：G2 指定的图形字符集只作用于下一个字符
    h.feed("\x1b[1;1H\x1b[2K\x1b*0q\x1bNqq");
    let text = h.emu.row_snapshot(0).text;
    assert!(text.starts_with("q─q"), "got {text:?}");
}

#[test]
fn repeat_and_decaln() {
    let mut h = Harness::new(8, 1);
    h.feed("x\x1b[4b");
    assert_eq!(h.row(0), "xxxxx");
    assert_eq!(h.cursor(), (0, 5));
    h.feed("\x1b#8");
    assert_eq!(h.lines(), vec!["EEEEEEEE"]);
    assert_eq!(h.cursor(), (0, 0));
}

// ── OSC ──────────────────────────────────────────────────────────

#[test]
fn osc_title_notifies_only_on_change() {
    let mut h = Harness::new(4, 1);
    assert_eq!(h.emu.get_title(), None);
    h.feed("\x1b]0;hello\x07");
    assert_eq!(h.emu.get_title(), Some("hello"));
    h.feed("\x1b]0;hello\x07");
    h.feed("\x1b]2;world\x1b\\");
    assert_eq!(h.emu.get_title(), Some("world"));
    let titles = h.cap.lock().unwrap().titles.clone();
    assert_eq!(
        titles,
        vec![
            (None, Some("hello".to_string())),
            (Some("hello".to_string()), Some("world".to_string())),
        ]
    );
    // RIS 清标题并通知
    h.feed("\x1bc");
    assert_eq!(h.emu.get_title(), None);
    let titles = h.cap.lock().unwrap().titles.clone();
    assert_eq!(titles.last(), Some(&(Some("world".to_string()), None)));
}

#[test]
fn osc_color_queries_respond_with_current_rgb() {
    let mut h = Harness::new(4, 1);
    let mut pal = [0i32; style::NUM_INDEXED_COLORS];
    for (i, v) in pal.iter_mut().enumerate() {
        *v = 0xFF000000u32 as i32 | (i as i32) * 0x010101;
    }
    h.emu.apply_palette(&pal);
    h.feed("\x1b]4;3;rgb:01/02/03\x07");
    h.feed("\x1b]10;#aabbcc\x07");
    h.feed("\x1b]11;#112233\x07");
    h.feed("\x1b]12;#445566\x07");
    let _ = h.take_written_str();

    // OSC 4;<idx>;?：回当前调色板色（8bit → 16bit ×0x101）。
    h.feed("\x1b]4;3;?\x07");
    assert_eq!(h.take_written_str(), "\x1b]4;3;rgb:0101/0202/0303\x07");
    // 一次查询多个：每项一条响应。
    h.feed("\x1b]4;1;?;2;?\x07");
    assert_eq!(
        h.take_written_str(),
        "\x1b]4;1;rgb:0101/0101/0101\x07\x1b]4;2;rgb:0202/0202/0202\x07"
    );
    // OSC 10/11/12;?：回前景/背景/光标色。
    h.feed("\x1b]10;?\x07");
    assert_eq!(h.take_written_str(), "\x1b]10;rgb:aaaa/bbbb/cccc\x07");
    h.feed("\x1b]11;?\x1b\\");
    assert_eq!(h.take_written_str(), "\x1b]11;rgb:1111/2222/3333\x07");
    h.feed("\x1b]12;?\x07");
    assert_eq!(h.take_written_str(), "\x1b]12;rgb:4444/5555/6666\x07");
    // 非法索引不响应；查询不触发 colors_changed（不改色）。
    let cc = h.cap.lock().unwrap().colors_changed;
    h.feed("\x1b]4;999;?\x07");
    assert_eq!(h.take_written_str(), "");
    h.feed("\x1b]4;abc;?\x07");
    assert_eq!(h.take_written_str(), "");
    assert_eq!(h.cap.lock().unwrap().colors_changed, cc);
}

#[test]
fn osc_palette_changes_and_resets() {
    let mut h = Harness::new(4, 1);
    let mut pal = [0i32; style::NUM_INDEXED_COLORS];
    for (i, v) in pal.iter_mut().enumerate() {
        *v = 0xFF000000u32 as i32 | (i as i32) * 0x010101;
    }
    pal[1] = 0xFF010203u32 as i32;
    h.emu.apply_palette(&pal);
    assert_eq!(h.emu.colors().current[1], pal[1]);

    h.feed("\x1b]4;1;rgb:ff/00/00;2;#00ff00\x07");
    assert_eq!(h.emu.colors().current[1], 0xFFFF0000u32 as i32);
    assert_eq!(h.emu.colors().current[2], 0xFF00FF00u32 as i32);
    assert_eq!(h.cap.lock().unwrap().colors_changed, 1);

    h.feed("\x1b]10;#ffffff\x07");
    assert_eq!(h.emu.colors().current[256], 0xFFFFFFFFu32 as i32);
    h.feed("\x1b]11;rgb:00/00/00\x07");
    assert_eq!(h.emu.colors().current[257], 0xFF000000u32 as i32);
    h.feed("\x1b]12;#123456\x1b\\");
    assert_eq!(h.emu.colors().current[258], 0xFF123456u32 as i32);
    assert_eq!(h.cap.lock().unwrap().colors_changed, 4);

    // 非法颜色串不改动、不通知
    h.feed("\x1b]4;3;notacolor\x07");
    assert_eq!(h.emu.colors().current[3], pal[3]);
    assert_eq!(h.cap.lock().unwrap().colors_changed, 4);

    h.feed("\x1b]104;1\x07");
    assert_eq!(h.emu.colors().current[1], pal[1]);
    h.feed("\x1b]104\x07");
    assert_eq!(h.emu.colors().current[2], pal[2]);
    h.feed("\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    assert_eq!(h.emu.colors().current[256], pal[256]);
    assert_eq!(h.emu.colors().current[257], pal[257]);
    assert_eq!(h.emu.colors().current[258], pal[258]);

    // reset_color_index 复位单个槽位
    h.emu.colors_mut().current[5] = 0xFF0A0B0Cu32 as i32;
    h.emu.reset_color_index(5);
    assert_eq!(h.emu.colors().current[5], pal[5]);
}

#[test]
fn osc_52_clipboard_copy_and_paste_query() {
    let mut h = Harness::new(4, 1);
    h.feed("\x1b]52;c;aGVsbG8=\x07");
    assert_eq!(h.cap.lock().unwrap().clipboard, vec!["hello".to_string()]);
    // 安全加固：OSC 52 读取查询（`?`）不得触发宿主剪贴板读取/自动粘贴。
    h.feed("\x1b]52;c;?\x07");
    assert_eq!(h.cap.lock().unwrap().paste_requests, 0);
    // 非法 Base64 / 空载荷忽略
    h.feed("\x1b]52;c;!!!\x07");
    h.feed("\x1b]52;c;\x07");
    assert_eq!(h.cap.lock().unwrap().clipboard.len(), 1);
    // 超长载荷整体丢弃
    let big = format!("\x1b]52;c;{}\x07", "A".repeat(100_000));
    h.feed(&big);
    assert_eq!(h.cap.lock().unwrap().clipboard.len(), 1);
}

#[test]
fn paste_payload_normalizes_newlines_and_wraps_when_bracketed() {
    let mut h = Harness::new(4, 1);
    assert_eq!(h.emu.paste_payload("a\r\nb\nc"), "a\rb\rc");
    h.feed("\x1b[?2004h");
    assert_eq!(
        h.emu.paste_payload("a\r\nb\nc"),
        "\x1b[200~a\rb\rc\x1b[201~"
    );
    h.emu.paste("x\ny");
    assert_eq!(h.take_written_str(), "\x1b[200~x\ry\x1b[201~");
}

#[test]
fn osc_8_hyperlink_spans_and_query() {
    let mut h = Harness::new(10, 1);
    h.feed("ab\x1b]8;id=1;https://example.com\x1b\\link\x1b]8;;\x1b\\e");
    assert_eq!(h.row(0), "ablinke");
    assert_eq!(h.emu.link_at(0, 1), None);
    assert_eq!(h.emu.link_at(0, 2), Some("https://example.com"));
    assert_eq!(h.emu.link_at(0, 5), Some("https://example.com"));
    assert_eq!(h.emu.link_at(0, 6), None);
    let snap = h.emu.row_snapshot(0);
    assert_eq!(
        snap.links,
        vec![(2, 6, "https://example.com".to_string())]
    );
    // 超长 URI 视为关闭链接
    let long = format!("\x1b]8;;{}\x1b\\x", "h".repeat(4096));
    h.feed(&long);
    assert_eq!(h.emu.link_at(0, 7), None);
}

#[test]
fn osc_133_semantic_marks_and_exit_codes() {
    let mut h = Harness::new(20, 2);
    h.feed("\x1b]133;A\x07\x1b]133;B\x07");
    h.feed("\x1b]133;C;cmdline_url=echo%20hi\x07");
    h.feed("\x1b]133;D;7;aid=42\x07");
    // 没有退出码的 D、未知子标记、带 BEL/ST 两种终止符
    h.feed("\x1b]133;D\x1b\\");
    h.feed("\x1b]133;Z;ignored\x07");
    // 第一次提示符前就可能只有 D（由宿主状态机自行忽略）
    h.feed("\x1b]133;D;0\x07");
    let marks = h.cap.lock().unwrap().semantic_marks.clone();
    assert_eq!(
        marks,
        vec![
            (SemanticMark::PromptStart, None),
            (SemanticMark::PromptEnd, None),
            (SemanticMark::CommandStart, None),
            (SemanticMark::CommandEnd, Some(7)),
            (SemanticMark::CommandEnd, None),
            (SemanticMark::CommandEnd, Some(0)),
        ]
    );
    // 控制序列不得泄漏到屏幕可见文本
    assert_eq!(h.row(0), "");
    assert_eq!(h.row(1), "");
}

#[test]
fn osc_133_survives_split_chunks_without_screen_leak() {
    let mut h = Harness::new(20, 2);
    for chunk in ["\x1b]13", "3;A\x07\x1b]133;", "B\x07\x1b]133;C", "\x07\x1b]133;D;0\x07"] {
        h.feed(chunk);
    }
    let marks = h.cap.lock().unwrap().semantic_marks.clone();
    assert_eq!(
        marks,
        vec![
            (SemanticMark::PromptStart, None),
            (SemanticMark::PromptEnd, None),
            (SemanticMark::CommandStart, None),
            (SemanticMark::CommandEnd, Some(0)),
        ]
    );
    assert_eq!(h.row(0), "");
}

#[test]
fn dcs_termcap_and_responses() {
    let mut h = Harness::new(80, 24);
    h.feed("\x1bP+q544e\x1b\\");
    let out = h.take_written_str();
    assert!(
        out.starts_with("\x1bP1+r544e="),
        "unexpected termcap reply: {out:?}"
    );
    assert!(out.contains("787465726d"), "TN value should encode xterm");
    h.feed("\x1bP+q7a7a7a\x1b\\");
    assert_eq!(h.take_written_str(), "\x1bP0+r7a7a7a\x1b\\");
    // 超长 DCS 被丢弃，不产生应答
    let big = format!("\x1bP+q{}\x1b\\", "61".repeat(5000));
    h.feed(&big);
    assert_eq!(h.take_written(), Vec::<u8>::new());
}

#[test]
fn device_attributes_and_status_reports() {
    let mut h = Harness::new(10, 4);
    h.feed("\x1b[c");
    assert_eq!(h.take_written_str(), "\x1b[?62;22c");
    h.feed("\x1b[>c");
    assert_eq!(h.take_written_str(), "\x1b[>41;10;0c");
    h.feed("\x1bZ");
    assert_eq!(h.take_written_str(), "\x1b[?1;2c");
    h.feed("\x1b[2;3H");
    h.feed("\x1b[6n");
    assert_eq!(h.take_written_str(), "\x1b[2;3R");
    h.feed("\x1b[5n");
    assert_eq!(h.take_written_str(), "\x1b[0n");
    h.feed("\x1b[?6n");
    assert_eq!(h.take_written_str(), "\x1b[?2;3R");
}

#[test]
fn window_ops_report_character_and_pixel_size() {
    let mut h = Harness::new(10, 3);
    h.feed("\x1b[18t");
    assert_eq!(h.take_written_str(), "\x1b[8;3;10t");
    h.feed("\x1b[14t");
    assert_eq!(h.take_written_str(), "\x1b[4;60;100t");
    h.emu.resize(20, 5, 8, 16);
    h.feed("\x1b[18t\x1b[14t");
    assert_eq!(h.take_written_str(), "\x1b[8;5;20t\x1b[4;80;160t");
}

#[test]
fn decrqm_reports_known_and_unknown_modes() {
    let mut h = Harness::new(4, 1);
    h.feed("\x1b[?2004h");
    h.feed("\x1b[?2004$p");
    assert_eq!(h.take_written_str(), "\x1b[?2004;1$y");
    h.feed("\x1b[?1$p");
    assert_eq!(h.take_written_str(), "\x1b[?1;2$y");
    h.feed("\x1b[?999$p");
    assert_eq!(h.take_written_str(), "\x1b[?999;0$y");
    h.feed("\x1b[4$p");
    assert_eq!(h.take_written_str(), "\x1b[4;2$y");
    h.feed("\x1b[4h\x1b[4$p");
    assert_eq!(h.take_written_str(), "\x1b[4;1$y");
}

// ── 鼠标与粘贴 ────────────────────────────────────────────────────

#[test]
fn mouse_events_respect_mode_and_encoding() {
    let mut h = Harness::new(10, 5);
    h.emu.send_mouse_event(0, 2, 1, true);
    assert_eq!(h.take_written(), Vec::<u8>::new());

    h.feed("\x1b[?1000h");
    assert!(h.emu.is_mouse_tracking_active());
    h.emu.send_mouse_event(0, 2, 1, true);
    assert_eq!(h.take_written(), b"\x1b[M #\"".to_vec());
    h.emu.send_mouse_event(0, 2, 1, false);
    assert_eq!(h.take_written(), b"\x1b[M##\"".to_vec());
    // Normal 模式忽略移动事件
    h.emu.send_mouse_event(32, 2, 1, true);
    assert_eq!(h.take_written(), Vec::<u8>::new());
    // 滚轮：键号 64/65
    h.emu.send_mouse_event(65, 0, 0, true);
    assert_eq!(h.take_written(), b"\x1b[Ma!!".to_vec());

    // 1002：拖动事件上报
    h.feed("\x1b[?1002h");
    h.emu.send_mouse_event(32, 2, 1, true);
    assert_eq!(h.take_written(), b"\x1b[M@#\"".to_vec());

    // 1003：任意移动
    h.feed("\x1b[?1003h");
    h.emu.send_mouse_event(35, 0, 0, true);
    assert_eq!(h.take_written(), b"\x1b[MC!!".to_vec());
    h.feed("\x1b[?1003l\x1b[?1002l");

    // SGR 编码
    h.feed("\x1b[?1006h");
    h.emu.send_mouse_event(0, 2, 1, true);
    assert_eq!(h.take_written_str(), "\x1b[<0;3;2M");
    h.emu.send_mouse_event(0, 2, 1, false);
    assert_eq!(h.take_written_str(), "\x1b[<0;3;2m");
    h.emu.send_mouse_event(64, 2, 1, true);
    assert_eq!(h.take_written_str(), "\x1b[<64;3;2M");
    // 坐标越界钳制到屏幕范围
    h.emu.send_mouse_event(0, -5, 99, true);
    assert_eq!(h.take_written_str(), "\x1b[<0;1;5M");

    // urxvt 编码
    h.feed("\x1b[?1015h");
    h.emu.send_mouse_event(0, 2, 1, true);
    assert_eq!(h.take_written_str(), "\x1b[32;3;2M");
    h.emu.send_mouse_event(0, 2, 1, false);
    assert_eq!(h.take_written_str(), "\x1b[35;3;2M");

    // 关闭追踪后不再上报
    h.feed("\x1b[?1000l");
    assert!(!h.emu.is_mouse_tracking_active());
    h.emu.send_mouse_event(0, 2, 1, true);
    assert_eq!(h.take_written(), Vec::<u8>::new());
}

#[test]
fn mouse_utf8_encoding_uses_multibyte_coordinates() {
    let mut h = Harness::new(120, 5);
    h.feed("\x1b[?1000h\x1b[?1005h");
    h.emu.send_mouse_event(0, 118, 0, true);
    // 列 118 → 119 + 32 = 151 → UTF-8 双字节 C2 97；左键按下 Cb = 0 + 32 = 32
    assert_eq!(
        h.take_written(),
        vec![0x1b, b'[', b'M', 32, 0xC2, 0x97, 33]
    );
}

#[test]
fn paste_normalizes_newlines_and_wraps_when_bracketed() {
    let mut h = Harness::new(6, 2);
    h.emu.paste("a\nb\r\nc");
    assert_eq!(h.take_written(), b"a\rb\rc".to_vec());
    h.feed("\x1b[?2004h");
    h.emu.paste("x\ny");
    assert_eq!(h.take_written(), b"\x1b[200~x\ry\x1b[201~".to_vec());
    h.feed("\x1b[?2004l");
    h.emu.paste("z");
    assert_eq!(h.take_written(), b"z".to_vec());
}

// ── 选区与文本 ────────────────────────────────────────────────────

#[test]
fn selection_is_inclusive_and_trims_padding() {
    let mut h = Harness::new(8, 3);
    h.feed("hello world");
    assert_eq!(h.lines(), vec!["hello wo", "rld", ""]);
    assert_eq!(h.emu.get_selected_text(0, 0, 4, 0).unwrap(), "hello");
    // 单格查询：空白格返回 ""（Kotlin 选区扩展用它判断词边界），普通字符返回本身
    assert_eq!(h.emu.get_selected_text(5, 0, 5, 0).unwrap(), "");
    assert_eq!(h.emu.get_selected_text(7, 0, 7, 0).unwrap(), "o");
    assert_eq!(h.emu.get_selected_text(0, 2, 0, 2).unwrap(), "");
    // 跨行（不合并折行）：每行去掉尾部补齐空格
    assert_eq!(
        h.emu.selected_text_ex(0, 0, 7, 1, false, false).unwrap(),
        "hello wo\nrld"
    );
    // join_back：折行不插换行
    assert_eq!(
        h.emu.selected_text_ex(0, 0, 7, 1, true, false).unwrap(),
        "hello world"
    );
    // 默认 get_selected_text 与旧契约一致，合并折行
    assert_eq!(h.emu.get_selected_text(0, 0, 7, 1).unwrap(), "hello world");
    // 列超界按行尾处理（终端视图取文本的调用形态）；空白末行保留一个换行
    let text = h.emu.get_selected_text(0, 0, 8, 3).unwrap();
    assert_eq!(text, "hello world\n");
    assert_eq!(h.emu.get_selected_text(0, 0, 8, 1).unwrap(), "hello world");
    // 完全越界返回 None
    assert_eq!(h.emu.get_selected_text(0, 5, 2, 6), None);
    assert_eq!(h.emu.get_selected_text(0, -20, 2, -10), None);
    // 同一行内起止列倒置也能取
    assert_eq!(h.emu.get_selected_text(4, 0, 0, 0).unwrap(), "hello");

    // 跨行选区首行列 > 末行列是合法形态（不能把两行各自的列交换）
    let mut h2 = Harness::new(8, 3);
    h2.feed("abcdefgh\r\n12345678");
    assert_eq!(
        h2.emu.selected_text_ex(5, 0, 2, 1, false, false).unwrap(),
        "fgh\n123"
    );
}

#[test]
fn selection_covers_wide_chars() {
    let mut h = Harness::new(6, 1);
    h.feed("a中b");
    assert_eq!(h.emu.get_selected_text(0, 0, 0, 0).unwrap(), "a");
    assert_eq!(h.emu.get_selected_text(1, 0, 1, 0).unwrap(), "中");
    // 续格查询返回其首格字符
    assert_eq!(h.emu.get_selected_text(2, 0, 2, 0).unwrap(), "中");
    assert_eq!(h.emu.get_selected_text(0, 0, 3, 0).unwrap(), "a中b");
    assert_eq!(h.emu.get_selected_text(0, 0, 5, 0).unwrap(), "a中b");
}

#[test]
fn selection_reads_transcript_rows() {
    let mut h = Harness::new(8, 2);
    h.feed("one\r\ntwo\r\nthree\r\nfour");
    assert_eq!(h.lines(), vec!["three", "four"]);
    assert_eq!(h.transcript(), vec!["one", "two"]);
    assert_eq!(
        h.emu.selected_text_ex(0, -2, 7, 1, false, false).unwrap(),
        "one\ntwo\nthree\nfour"
    );
    assert_eq!(h.emu.get_selected_text(0, -1, 2, -1).unwrap(), "two");
    assert_eq!(
        h.emu.selected_text_ex(0, -2, 7, 0, false, false).unwrap(),
        "one\ntwo\nthree"
    );
}

#[test]
fn word_at_location_expands_over_non_blank_cells() {
    let mut h = Harness::new(14, 2);
    h.feed("foo bar 中文x");
    assert_eq!(h.emu.word_at_location(0, 0), Some("foo".to_string()));
    assert_eq!(h.emu.word_at_location(2, 0), Some("foo".to_string()));
    assert_eq!(h.emu.word_at_location(4, 0), Some("bar".to_string()));
    assert_eq!(h.emu.word_at_location(3, 0), None);
    assert_eq!(h.emu.word_at_location(8, 0), Some("中文x".to_string()));
    // 续格列也归到同一词
    assert_eq!(h.emu.word_at_location(9, 0), Some("中文x".to_string()));
    assert_eq!(h.emu.word_at_location(12, 0), Some("中文x".to_string()));
    assert_eq!(h.emu.word_at_location(13, 0), None);
    assert_eq!(h.emu.word_at_location(0, 1), None);
    assert_eq!(h.emu.word_at_location(0, 5), None);

    // 自动折行的逻辑词可跨行取全
    let mut wrapped = Harness::new(5, 2);
    wrapped.feed("abcdefg");
    assert_eq!(wrapped.emu.word_at_location(0, 0), Some("abcdefg".to_string()));
    assert_eq!(wrapped.emu.word_at_location(1, 1), Some("abcdefg".to_string()));
}

// ── 复位、重排与健壮性 ────────────────────────────────────────────

#[test]
fn soft_reset_keeps_content_but_clears_modes() {
    let mut h = Harness::new(6, 2);
    h.feed("\x1b[1;31m\x1b[2;3Habc\x1b[?25l\x1b[?5h");
    assert!(!h.emu.is_cursor_enabled());
    assert!(h.emu.is_reverse_video());
    h.feed("\x1b[!p");
    assert_eq!(h.lines(), vec!["", "  abc"]);
    assert!(h.emu.is_cursor_enabled());
    assert!(!h.emu.is_reverse_video());
    let states = h.cap.lock().unwrap().cursor_states.clone();
    assert_eq!(states, vec![false, true]);
    // 画笔复位：后续字符为普通样式
    h.feed("\x1b[2;6HX");
    let snap = h.emu.row_snapshot(1);
    assert_eq!(snap.styles[5], style::normal());
}

#[test]
fn full_reset_clears_screen_transcript_and_colors() {
    let mut h = Harness::new(6, 2);
    let mut pal = [0i32; style::NUM_INDEXED_COLORS];
    pal[1] = 0xFF112233u32 as i32;
    h.emu.apply_palette(&pal);
    h.feed("a\r\nb\r\nc\x1b[?1049h\x1b[31m\x1b[?5h");
    assert!(h.emu.is_alternate_buffer_active());
    h.feed("\x1b]0;title\x07");
    h.emu.colors_mut().current[1] = 0xFF445566u32 as i32;
    h.emu.reset();
    assert!(!h.emu.is_alternate_buffer_active());
    assert!(!h.emu.is_reverse_video());
    assert_eq!(h.lines(), vec!["", ""]);
    assert_eq!(h.transcript().len(), 0);
    assert_eq!(h.emu.active_transcript_rows(), 0);
    assert_eq!(h.emu.colors().current[1], pal[1]);
    assert_eq!(h.emu.get_title(), None);
    assert_eq!(h.emu.get_cursor_row(), 0);
    assert_eq!(h.emu.get_cursor_col(), 0);
    h.assert_snapshot_invariant(6);
    // 复位后解析器可继续工作
    h.feed("ok");
    assert_eq!(h.row(0), "ok");
}

#[test]
fn resize_reflows_main_screen_and_updates_cursor() {
    let mut h = Harness::new(6, 3);
    h.feed("abcdefghij");
    assert_eq!(h.cursor(), (1, 4));
    h.emu.resize(4, 3, 8, 16);
    // 逻辑行 10 格在 4 列下重排为 abcd/efgh/ij；多出的一行进入回滚
    assert_eq!(h.transcript(), vec!["abcd"]);
    assert_eq!(h.lines(), vec!["efgh", "ij", ""]);
    assert_eq!(h.cursor(), (1, 2));
    assert_eq!(h.emu.active_transcript_rows(), 1);
    h.assert_snapshot_invariant(4);
    // 恢复宽屏后内容重新合并
    h.emu.resize(10, 3, 10, 20);
    assert_eq!(h.emu.active_transcript_rows(), 0);
    assert_eq!(h.row(0), "abcdefghij");
}

#[test]
fn resize_same_dimensions_still_updates_pixels() {
    let mut h = Harness::new(10, 3);
    h.feed("abc");
    h.emu.resize(10, 3, 7, 13);
    assert_eq!(h.row(0), "abc");
    h.feed("\x1b[14t");
    assert_eq!(h.take_written_str(), "\x1b[4;39;70t");
}

#[test]
fn split_feed_across_chunks_is_stable() {
    let mut h = Harness::new(10, 2);
    h.feed_bytes_helper(b"\x1b");
    h.feed_bytes_helper(b"[31");
    h.feed_bytes_helper(b"mR");
    h.feed_bytes_helper("中".as_bytes());
    assert_eq!(h.row(0), "R中");
    assert_eq!(fore(h.emu.row_snapshot(0).styles[0]), 1);
    // OSC 跨块：标题
    h.feed_bytes_helper(b"\x1b]0;he");
    h.feed_bytes_helper(b"llo\x1b");
    h.feed_bytes_helper(b"\\");
    assert_eq!(h.emu.get_title(), Some("hello"));
    // OSC 超长整体丢弃，后续内容照常解析
    h.feed_bytes_helper(b"\x1b]0;");
    h.feed_bytes_helper(&vec![b'a'; 130 * 1024]);
    h.feed_bytes_helper(b"\x07Z");
    assert_eq!(h.emu.get_title(), Some("hello"));
    assert_eq!(h.row(0), "R中Z");
}

#[test]
fn malformed_and_extreme_sequences_do_not_panic() {
    let mut h = Harness::new(8, 2);
    h.feed("\x1b[?1;2;3;4;5;6;7;8;9;10;11;12;13;14;15;16;17;18;19;20;21;22;23;24;25;26;27;28;29;30;31;32;33;34;35h");
    h.feed("\x1b[999999999999999999;999999999999m");
    h.feed("\x1b[38;2m\x1b[38;5m\x1b[48;2;1m\x1b[38:2m");
    h.feed("\x1b[99999999999999S\x1b[99999999999999T");
    h.feed("\x1b[999999999999@\x1b[999999999999P\x1b[999999999999X");
    h.feed("\x1b[999;999r\x1b[999;999H");
    h.feed("\x1bP");
    h.feed("\x1b[12\x18ok");
    h.feed("\x1b\\");
    h.feed("\x1b[1;1H\x1b[2Kdone");
    assert_eq!(h.row(0), "done");
    h.assert_snapshot_invariant(8);

    // 极小尺寸与最大参数下 resize 不 panic
    h.emu.resize(1, 1, 1, 1);
    h.feed("ab\x1b[2J");
    h.emu.resize(1, 1, 1, 1);
    h.assert_snapshot_invariant(1);
    // 非法 UTF-8 输出替换符且不破坏宽度不变量
    h.emu.resize(6, 2, 10, 20);
    h.feed_bytes_helper(&[0xFF, 0xFE, b'a', 0xE4, 0xB8]);
    h.assert_snapshot_invariant(6);
}

#[test]
fn transcript_rows_parameter_is_normalized() {
    let mut h = Harness::with(4, 2, Some(3), true);
    // 低于下限（100）按默认 2000 处理：滚动超过 3 行仍保留回滚
    h.feed("l0\r\nl1\r\nl2\r\nl3\r\nl4\r\nl5");
    assert!(h.emu.active_transcript_rows() >= 4);

    let mut h = Harness::with(4, 2, None, true);
    h.feed("a\r\nb\r\nc\r\nd");
    assert_eq!(h.emu.active_transcript_rows(), 2);
}

#[test]
fn cursor_state_and_session_client_swap() {
    let mut h = Harness::new(4, 1);
    h.feed("\x1b[?25l");
    assert_eq!(h.cap.lock().unwrap().cursor_states, vec![false]);
    let new_cap = Arc::new(Mutex::new(Capture::default()));
    h.emu
        .update_terminal_session_client(Some(Box::new(TestClient(new_cap.clone()))));
    h.feed("\x1b[?25h");
    assert_eq!(new_cap.lock().unwrap().cursor_states, vec![true]);
    assert_eq!(h.cap.lock().unwrap().cursor_states, vec![false]);
}

#[test]
fn exhaustive_csi_finals_and_noise_do_not_panic() {
    let mut h = Harness::new(6, 3);
    // 覆盖全部 CSI 终止字节（0x40..=0x7e）与常见私有前缀/极端参数组合。
    for prefix in ["", "?", ">", "="] {
        for params in [
            "", "0", "1", "2", "0;0", "999;999", "65535;65535", "38;2;1;2;3", "38;5;255",
        ] {
            for final_byte in 0x40u8..=0x7e {
                let mut seq = Vec::with_capacity(24);
                seq.push(0x1b);
                seq.extend_from_slice(prefix.as_bytes());
                seq.extend_from_slice(params.as_bytes());
                seq.push(final_byte);
                h.feed_bytes_helper(&seq);
            }
        }
    }
    h.assert_snapshot_invariant(6);

    // 固定种子的伪随机字节流（含 ESC/UTF-8/非法字节），只断言不 panic、不破坏行宽不变量。
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for _ in 0..64 {
        let mut bytes = Vec::with_capacity(384);
        for _ in 0..384 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            bytes.push((state & 0xff) as u8);
        }
        h.feed_bytes_helper(&bytes);
        h.assert_snapshot_invariant(6);
    }
}

#[test]
fn multi_codepoint_graphemes_stay_in_one_cell_and_preserve_text() {
    let family = "👨\u{200D}👩\u{200D}👧\u{200D}👦";
    let flag = "🇨🇳";
    let thumbs = "👍🏽";
    let mut h = Harness::new(10, 2);
    h.feed(&format!("{family}{flag}{thumbs}A"));
    assert_eq!(h.row(0), format!("{family}{flag}{thumbs}A"));
    // family=2 列、flag=2 列、thumbs+肤色=2 列、A=1 列。
    assert_eq!(h.cursor(), (0, 7));
    let snap = h.emu.row_snapshot(0);
    assert_eq!(snap.styles.len(), 10);
    // 宽字符续格保留为独立列（styles 仍按列对齐）；簇成员只挂在基字符格上。
    h.assert_snapshot_invariant(10);

    // 变体选择符（FE0F）与键帽组合仍按零宽附着，不多占列。
    let mut k = Harness::new(6, 1);
    k.feed("\u{2764}\u{FE0F}1\u{FE0F}\u{20E3}X");
    assert_eq!(k.cursor(), (0, 3));
    assert_eq!(k.row(0), "\u{2764}\u{FE0F}1\u{FE0F}\u{20E3}X");
    k.assert_snapshot_invariant(6);
}

#[test]
fn grapheme_cluster_at_right_margin_wraps_once_and_stray_zwj_is_dropped() {
    let family = "👨\u{200D}👩\u{200D}👧\u{200D}👦";
    let mut h = Harness::new(4, 2);
    h.feed(&format!("ab{family}c"));
    assert_eq!(h.row(0), format!("ab{family}"));
    assert_eq!(h.row(1), "c");
    assert_eq!(h.cursor(), (1, 1));
    h.assert_snapshot_invariant(4);

    // 孤立 ZWJ 后面不是 emoji：不吞掉后面的 ASCII，也不把 ZWJ 留在快照里。
    let mut z = Harness::new(4, 1);
    z.feed("a\u{200D}b");
    assert_eq!(z.row(0), "ab");
    assert_eq!(z.cursor(), (0, 2));
    z.assert_snapshot_invariant(4);

    // 三个连续区域指示符：前两枚成旗，第三枚另起一格（占 2 列）。
    let mut r = Harness::new(8, 1);
    r.feed("🇨🇳🇨");
    assert_eq!(r.cursor(), (0, 4));
    r.assert_snapshot_invariant(8);
}

#[test]
fn grapheme_fuzz_never_panics_or_breaks_snapshot_invariant() {
    let palette = [
        "a", "中", "e\u{0301}", "👨", "👩", "👧", "👦", "\u{200D}", "🇨", "🇳", "👍", "🏽",
        "\u{FE0F}", "\u{20E3}", "\r", "\n", "\x1b[31m", "\x1b[0m",
    ];
    let mut h = Harness::new(12, 4);
    let mut state = 0xD1B5_4A32_D192_ED03u64;
    for _ in 0..120 {
        for _ in 0..40 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let pick = (state as usize) % palette.len();
            h.feed(palette[pick]);
        }
        h.assert_snapshot_invariant(12);
    }
}

#[test]
fn transcript_rows_are_capped_by_cell_budget_on_wide_screens() {
    // 2048 列下 256Ki 格预算只允许 128 行回滚；即使请求 50000 行也必须收紧。
    let mut h = Harness::with(2048, 2, Some(50000), true);
    let line = format!("{}x\r\n", "y".repeat(2046));
    for _ in 0..190 {
        h.feed(&line);
    }
    let active = h.emu.active_transcript_rows() as usize;
    assert!(active > 0 && active <= 128, "active transcript rows = {active}");
    assert_eq!(h.emu.rows(), 2);
    // 窄屏默认回滚仍保持 1000/2000 行量级，不被误伤。
    let mut n = Harness::with(80, 24, Some(1000), true);
    n.feed("ok");
    assert_eq!(n.row(0), "ok");
}