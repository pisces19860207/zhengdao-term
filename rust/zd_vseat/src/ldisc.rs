// 证道终端第一方原型 · zd_vseat host 用户态行规程（纯状态机，可宿主单测）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 仅用于 T35 A vseat 原型候选验证，不进入生产 APK／jniLibs。

use crate::seat::{
    Termios, ECHO, ECHOCTL, ECHOE, ECHOK, ECHOKE, ECHONL, ICANON, ICRNL, IEXTEN, IUTF8, NOFLSH,
    ONLCR, OPOST, VEOF, VERASE, VINTR, VKILL, VLNEXT, VQUIT, VREPRINT, VSUSP, VWERASE,
};

pub const SIGINT: i32 = 2;
pub const SIGQUIT: i32 = 3;
pub const SIGTSTP: i32 = 20;
pub const SIGWINCH: i32 = 28;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LdiscOutput {
    /// Bytes the line discipline decides to deliver to guest stdin socket.
    pub guest_bytes: Vec<u8>,
    /// Bytes echoed back toward the test observation endpoint.
    pub echo: Vec<u8>,
    /// Signals the host should deliver to the current foreground process group.
    pub signals: Vec<i32>,
    /// Empty-buffer VEOF events; the host publishes each as an EOF sequence
    /// number in the seat page for the guest read trap to synthesize read()==0.
    pub eof_events: u32,
}

pub struct LineDiscipline {
    line: Vec<u8>,
    last_flush_seq: u32,
    max_line: usize,
    lnext_quote: bool,
}

impl Default for LineDiscipline {
    fn default() -> Self {
        Self::new()
    }
}

fn pop_utf8_codepoint(line: &mut Vec<u8>, utf8: bool) -> usize {
    if line.is_empty() {
        return 0;
    }
    if !utf8 {
        line.pop();
        return 1;
    }
    let len = line.len();
    let mut start = len - 1;
    let mut have = 1usize;
    while start > 0 && have < 4 && (line[start] & 0xC0) == 0x80 {
        start -= 1;
        have += 1;
    }
    let lead = line[start];
    let expected = if lead < 0x80 {
        1
    } else if (0xC2..=0xDF).contains(&lead) {
        2
    } else if (0xE0..=0xEF).contains(&lead) {
        3
    } else if (0xF0..=0xF4).contains(&lead) {
        4
    } else {
        0
    };
    if expected == have && expected == len - start && std::str::from_utf8(&line[start..]).is_ok() {
        line.truncate(start);
        expected
    } else {
        line.pop();
        1
    }
}

fn echo_codepoint_count(line: &[u8], utf8: bool) -> usize {
    if !utf8 {
        return line.len();
    }
    std::str::from_utf8(line)
        .map(|s| s.chars().count())
        .unwrap_or(line.len())
}

impl LineDiscipline {
    pub fn new() -> Self {
        LineDiscipline {
            line: Vec::new(),
            last_flush_seq: 0,
            max_line: 4096,
            lnext_quote: false,
        }
    }

    /// Called when the guest issued TCSETSF; drops not-yet-delivered canonical bytes.
    pub fn note_flush_seq(&mut self, seq: u32) {
        if seq != self.last_flush_seq {
            self.line.clear();
            self.lnext_quote = false;
            self.last_flush_seq = seq;
        }
    }

    pub fn pending_len(&self) -> usize {
        self.line.len()
    }

    pub fn clear_line(&mut self) {
        self.line.clear();
        self.lnext_quote = false;
    }

    fn echo_byte(&self, t: &Termios, b: u8, out: &mut Vec<u8>) {
        if !t.is_echo() {
            return;
        }
        if b < 0x20 && b != b'\t' && b != b'\n' && (t.lflag & ECHOCTL) != 0 {
            out.push(b'^');
            out.push(b + 64);
        } else {
            out.push(b);
        }
    }

    fn echo_signal_char(&self, t: &Termios, ch: u8, caret: u8, out: &mut Vec<u8>) {
        if !t.is_echo() {
            return;
        }
        if (t.lflag & ECHOCTL) != 0 {
            out.push(b'^');
            out.push(caret);
        } else {
            out.push(ch);
        }
        out.extend_from_slice(b"\r\n");
    }

    fn echo_erase_chars(&self, t: &Termios, count: usize, out: &mut Vec<u8>) {
        if !t.is_echo() {
            return;
        }
        if (t.lflag & ECHOE) != 0 {
            for _ in 0..count {
                out.extend_from_slice(b"\x08 \x08");
            }
        } else {
            let erase = t.cc[VERASE];
            if erase != 0 {
                self.echo_byte(t, erase, out);
            }
        }
    }

    fn is_special(&self, t: &Termios, b: u8, idx: usize) -> bool {
        let c = t.cc[idx];
        c != 0 && b == c
    }

    pub fn process(&mut self, input: &[u8], t: &Termios) -> LdiscOutput {
        let mut out = LdiscOutput::default();
        for &raw in input {
            if self.lnext_quote {
                self.lnext_quote = false;
                let q = raw;
                if t.is_canon() {
                    if self.line.len() < self.max_line {
                        self.line.push(q);
                    }
                } else {
                    out.guest_bytes.push(q);
                }
                self.echo_byte(t, q, &mut out.echo);
                continue;
            }
            let b = if raw == b'\r' && (t.iflag & ICRNL) != 0 {
                b'\n'
            } else {
                raw
            };
            if t.is_isig() && self.is_special(t, b, VINTR) {
                if (t.lflag & NOFLSH) == 0 {
                    self.line.clear();
                }
                self.echo_signal_char(t, t.cc[VINTR], b'C', &mut out.echo);
                out.signals.push(SIGINT);
                continue;
            }
            if t.is_isig() && self.is_special(t, b, VQUIT) {
                if (t.lflag & NOFLSH) == 0 {
                    self.line.clear();
                }
                self.echo_signal_char(t, t.cc[VQUIT], b'\\', &mut out.echo);
                out.signals.push(SIGQUIT);
                continue;
            }
            if t.is_isig() && self.is_special(t, b, VSUSP) {
                if (t.lflag & NOFLSH) == 0 {
                    self.line.clear();
                }
                self.echo_signal_char(t, t.cc[VSUSP], b'Z', &mut out.echo);
                out.signals.push(SIGTSTP);
                continue;
            }
            if t.is_canon() {
                if (t.lflag & IEXTEN) != 0 && self.is_special(t, b, VLNEXT) {
                    self.lnext_quote = true;
                    if t.is_echo() {
                        self.echo_signal_char(t, t.cc[VLNEXT], b'V', &mut out.echo);
                    }
                    continue;
                }
                if self.is_special(t, b, VEOF) {
                    if !self.line.is_empty() {
                        out.guest_bytes.extend_from_slice(&self.line);
                        self.line.clear();
                    } else {
                        out.eof_events += 1;
                    }
                    continue;
                }
                if self.is_special(t, b, VERASE) {
                    let utf8 = (t.iflag & IUTF8) != 0;
                    if pop_utf8_codepoint(&mut self.line, utf8) != 0 {
                        self.echo_erase_chars(t, 1, &mut out.echo);
                    }
                    continue;
                }
                if self.is_special(t, b, VKILL) {
                    if !self.line.is_empty() {
                        let utf8 = (t.iflag & IUTF8) != 0;
                        let n = echo_codepoint_count(&self.line, utf8);
                        if t.is_echo() {
                            if (t.lflag & (ECHOKE | ECHOE)) == (ECHOKE | ECHOE) {
                                for _ in 0..n {
                                    out.echo.extend_from_slice(b"\x08 \x08");
                                }
                            } else if (t.lflag & ECHOK) != 0 {
                                out.echo.push(b'\n');
                            }
                        }
                        self.line.clear();
                    }
                    continue;
                }
                if (t.lflag & IEXTEN) != 0 && self.is_special(t, b, VWERASE) {
                    let utf8 = (t.iflag & IUTF8) != 0;
                    let mut erased = 0usize;
                    while let Some(&c) = self.line.last() {
                        if c == b' ' || c == b'\t' {
                            self.line.pop();
                            erased += 1;
                        } else {
                            break;
                        }
                    }
                    while let Some(&c) = self.line.last() {
                        if c == b' ' || c == b'\t' {
                            break;
                        }
                        if pop_utf8_codepoint(&mut self.line, utf8) == 0 {
                            break;
                        }
                        erased += 1;
                    }
                    self.echo_erase_chars(t, erased, &mut out.echo);
                    continue;
                }
                if (t.lflag & IEXTEN) != 0 && self.is_special(t, b, VREPRINT) {
                    if t.is_echo() {
                        out.echo.extend_from_slice(b"^R\r\n");
                        let line = self.line.clone();
                        for c in line {
                            self.echo_byte(t, c, &mut out.echo);
                        }
                    }
                    continue;
                }
                if b == b'\n' {
                    if t.is_echo() || (t.lflag & ECHONL) != 0 {
                        out.echo.push(b'\n');
                    }
                    out.guest_bytes.extend_from_slice(&self.line);
                    out.guest_bytes.push(b'\n');
                    self.line.clear();
                    continue;
                }
                if self.line.len() < self.max_line {
                    self.line.push(b);
                }
                self.echo_byte(t, b, &mut out.echo);
            } else {
                out.guest_bytes.push(b);
                self.echo_byte(t, b, &mut out.echo);
            }
        }
        out
    }
}

pub struct OutputPost {
    last_was_cr: bool,
}

impl Default for OutputPost {
    fn default() -> Self {
        Self::new()
    }
}

impl OutputPost {
    pub fn new() -> Self {
        OutputPost { last_was_cr: false }
    }

    pub fn translate(&mut self, bytes: &[u8], t: &Termios) -> Vec<u8> {
        let do_onlcr = (t.oflag & (OPOST | ONLCR)) == (OPOST | ONLCR);
        let mut out = Vec::with_capacity(bytes.len() + 8);
        for &b in bytes {
            if b == b'\n' && do_onlcr && !self.last_was_cr {
                out.push(b'\r');
            }
            out.push(b);
            self.last_was_cr = b == b'\r';
        }
        out
    }
}

/// Convert `u32` Linux termios flags to a `Termios` copy with optional lflag tweaks.
pub fn termios_with_lflag(mut t: Termios, clear: u32, set: u32) -> Termios {
    t.lflag = (t.lflag & !clear) | set;
    t
}

/// Convenience: ensure canonical/echo flags are visible to tests without relying
/// on external crates.
pub fn canonical_echo(t: &Termios) -> bool {
    (t.lflag & (ICANON | ECHO)) == (ICANON | ECHO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seat::{
        ECHO, ECHOCTL, ECHOE, ECHOK, ECHOKE, ICANON, ICRNL, IEXTEN, ISIG, IUTF8, IXOFF, IXON,
        ONLCR, VEOF, VERASE, VINTR, VKILL, VWERASE,
    };

    #[test]
    fn canonical_line_edit_and_erase_echo() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let out = ld.process(b"abX\x7fY\n", &t);
        assert_eq!(out.guest_bytes, b"abY\n");
        assert!(out.echo.starts_with(b"abX\x08 \x08Y\n"));
        assert!(out.signals.is_empty());
        assert_eq!(ld.pending_len(), 0);
    }

    #[test]
    fn canonical_waits_until_newline() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let a = ld.process(b"echo hi", &t);
        assert!(a.guest_bytes.is_empty());
        assert_eq!(a.echo, b"echo hi");
        let b = ld.process(b"\n", &t);
        assert_eq!(b.guest_bytes, b"echo hi\n");
        assert_eq!(b.echo, b"\n");
    }

    #[test]
    fn canonical_icrnl_maps_cr_to_newline() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let out = ld.process(b"x\r", &t);
        assert_eq!(out.guest_bytes, b"x\n");
        assert_eq!(out.echo, b"x\n");
    }

    #[test]
    fn raw_mode_passes_bytes_immediately() {
        let mut t = Termios::default_linux_tty();
        t.lflag &= !(ICANON | ECHO | ISIG);
        let mut ld = LineDiscipline::new();
        let out = ld.process(b"abc\n", &t);
        assert_eq!(out.guest_bytes, b"abc\n");
        assert!(out.echo.is_empty());
    }

    #[test]
    fn vintr_sends_sigint_and_clears_line() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let a = ld.process(b"partial", &t);
        assert!(a.guest_bytes.is_empty());
        let b = ld.process(&[3], &t);
        assert!(b.guest_bytes.is_empty());
        assert_eq!(b.signals, vec![SIGINT]);
        assert_eq!(b.echo, b"^C\r\n");
        assert_eq!(ld.pending_len(), 0);
    }

    #[test]
    fn vquit_and_vsusp_emit_signals_and_echo() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let q = ld.process(&[t.cc[VQUIT]], &t);
        assert_eq!(q.signals, vec![SIGQUIT]);
        assert_eq!(q.echo, b"^\\\r\n");
        let z = ld.process(&[t.cc[VSUSP]], &t);
        assert_eq!(z.signals, vec![SIGTSTP]);
        assert_eq!(z.echo, b"^Z\r\n");
        assert!(z.guest_bytes.is_empty());
    }

    #[test]
    fn isig_off_passes_ctrl_c_as_byte() {
        let mut t = Termios::default_linux_tty();
        t.lflag &= !(ISIG | ICANON);
        let mut ld = LineDiscipline::new();
        let out = ld.process(&[3], &t);
        assert_eq!(out.guest_bytes, vec![3]);
        assert!(out.signals.is_empty());
    }

    #[test]
    fn echo_off_suppresses_echo() {
        let mut t = Termios::default_linux_tty();
        t.lflag &= !ECHO;
        let mut ld = LineDiscipline::new();
        let out = ld.process(b"abX\x7fY\n", &t);
        assert_eq!(out.guest_bytes, b"abY\n");
        assert!(out.echo.is_empty());
    }

    #[test]
    fn veof_submits_partial_line_without_newline() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let a = ld.process(b"abc", &t);
        assert!(a.guest_bytes.is_empty());
        let b = ld.process(&[4], &t);
        assert_eq!(b.guest_bytes, b"abc");
        assert_eq!(ld.pending_len(), 0);
    }

    #[test]
    fn veof_empty_buffer_publishes_eof_event() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let out = ld.process(&[4], &t);
        assert!(out.guest_bytes.is_empty());
        assert!(out.signals.is_empty());
        assert_eq!(out.eof_events, 1);
    }

    #[test]
    fn vkill_werase_reprint_and_iexten_gate() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let out = ld.process(b"junk\x15ok\n", &t);
        assert_eq!(out.guest_bytes, b"ok\n");
        assert!(out
            .echo
            .starts_with(b"junk\x08 \x08\x08 \x08\x08 \x08\x08 \x08"));
        let out = ld.process(b"one two\x17three\n", &t);
        assert_eq!(out.guest_bytes, b"one three\n");
        let out = ld.process(b"par\x12tial\n", &t);
        assert_eq!(out.guest_bytes, b"partial\n");
        assert!(out.echo.starts_with(b"par^R\r\npar"));
        let mut noext = t;
        noext.lflag &= !IEXTEN;
        let out = ld.process(b"a\x17b\x12c\n", &noext);
        assert_eq!(out.guest_bytes, b"a\x17b\x12c\n");
    }

    #[test]
    fn echo_flags_change_observable_editing() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let mut noctl = t;
        noctl.lflag &= !ECHOCTL;
        let out = ld.process(&[1, b'\n'], &noctl);
        assert_eq!(out.echo, vec![1, b'\n']);
        let out = ld.process(&[1, b'\n'], &t);
        assert_eq!(out.echo, b"^A\n");
        let mut noechoe = t;
        noechoe.lflag &= !ECHOE;
        let out = ld.process(b"a\x7fb\n", &noechoe);
        assert_eq!(out.guest_bytes, b"b\n");
        assert!(out.echo.starts_with(b"a\x7fb\n"));
        let mut echok = t;
        echok.lflag &= !(ECHOKE | ECHOE);
        echok.lflag |= ECHOK;
        let out = ld.process(b"abc\x15z\n", &echok);
        assert_eq!(out.guest_bytes, b"z\n");
        assert_eq!(out.echo, b"abc\nz\n");
    }

    #[test]
    fn flush_seq_drops_pending_canonical_line() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        ld.process(b"partial", &t);
        assert_eq!(ld.pending_len(), 7);
        ld.note_flush_seq(1);
        assert_eq!(ld.pending_len(), 0);
        let out = ld.process(b"x\n", &t);
        assert_eq!(out.guest_bytes, b"x\n");
    }

    #[test]
    fn onlcr_output_translation_no_duplicate_cr() {
        let t = Termios::default_linux_tty();
        let mut post = OutputPost::new();
        assert_eq!(post.translate(b"a\nb\n", &t), b"a\r\nb\r\n");
        let mut post = OutputPost::new();
        assert_eq!(post.translate(b"a\r\nb\n", &t), b"a\r\nb\r\n");
        let mut t2 = t;
        t2.oflag &= !ONLCR;
        let mut post = OutputPost::new();
        assert_eq!(post.translate(b"a\n", &t2), b"a\n");
        let mut t3 = t;
        t3.oflag &= !OPOST;
        let mut post = OutputPost::new();
        assert_eq!(post.translate(b"a\n", &t3), b"a\n");
    }

    #[test]
    fn helpers_are_const_consistent() {
        let t = Termios::default_linux_tty();
        assert!(canonical_echo(&t));
        assert_eq!(t.cc[VERASE], 127);
        assert_eq!(t.cc[VINTR], 3);
        assert_eq!(t.cc[VEOF], 4);
        assert_ne!(t.lflag & ICANON, 0);
        assert_ne!(t.iflag & ICRNL, 0);
        assert_ne!(t.lflag & ECHOK, 0);
        assert_ne!(t.lflag & IEXTEN, 0);
        let t2 = termios_with_lflag(t, ECHO | ICANON, 0);
        assert!(!canonical_echo(&t2));
    }

    #[test]
    fn iutf8_verase_erases_whole_codepoint_not_bytes_or_graphemes() {
        let t = Termios::default_linux_tty();
        assert_ne!(t.iflag & IUTF8, 0);
        let mut ld = LineDiscipline::new();
        // CJK (3-byte) codepoint + ASCII.
        let out = ld.process("A中".as_bytes(), &t);
        assert!(out.guest_bytes.is_empty());
        let out = ld.process(&[t.cc[VERASE]], &t);
        assert_eq!(out.echo, b"\x08 \x08");
        let out = ld.process(b"\n", &t);
        assert_eq!(out.guest_bytes, b"A\n");
        // Emoji (4-byte) codepoint: one VERASE removes all 4 bytes, not 1 byte.
        let mut ld = LineDiscipline::new();
        let _ = ld.process("😀".as_bytes(), &t);
        let _ = ld.process(&[t.cc[VERASE]], &t);
        let out = ld.process(b"\n", &t);
        assert_eq!(out.guest_bytes, b"\n");
        // ZWJ sequence: each erase removes one codepoint, never the whole grapheme.
        let family = "👩\u{200d}👩";
        let mut ld = LineDiscipline::new();
        let _ = ld.process(family.as_bytes(), &t);
        assert_eq!(ld.pending_len(), family.len());
        let _ = ld.process(&[t.cc[VERASE]], &t);
        assert_eq!(ld.pending_len(), family.len() - "👩".len());
        let _ = ld.process(&[t.cc[VERASE]], &t);
        assert_eq!(ld.pending_len(), "👩".len());
        let _ = ld.process(&[t.cc[VERASE]], &t);
        assert_eq!(ld.pending_len(), 0);
        // Invalid trailing byte falls back to single-byte erase.
        let mut ld = LineDiscipline::new();
        let _ = ld.process(&[b'x', 0xff], &t);
        let _ = ld.process(&[t.cc[VERASE]], &t);
        let out = ld.process(b"\n", &t);
        assert_eq!(out.guest_bytes, b"x\n");
    }

    #[test]
    fn iutf8_off_keeps_legacy_byte_erase_and_vwerase_word_utf8() {
        let mut t = Termios::default_linux_tty();
        t.iflag &= !IUTF8;
        let mut ld = LineDiscipline::new();
        let _ = ld.process("中".as_bytes(), &t);
        let _ = ld.process(&[t.cc[VERASE]], &t);
        let out = ld.process(b"\n", &t);
        assert_eq!(out.guest_bytes.len(), 3);
        assert_eq!(&out.guest_bytes[..2], &"中".as_bytes()[..2]);
        assert_eq!(out.guest_bytes[2], b'\n');
        // WERASE with IUTF8 enabled drops a whole multibyte word.
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let _ = ld.process("one 中文😀".as_bytes(), &t);
        let out = ld.process(&[t.cc[VWERASE]], &t);
        assert!(out.guest_bytes.is_empty());
        assert!(!out.echo.is_empty());
        let out = ld.process(b"\n", &t);
        assert_eq!(out.guest_bytes, b"one \n");
    }

    #[test]
    fn escape_sequences_pass_through_untouched() {
        // G3 色彩链路回归：真彩 SGR / OSC 字节在行规程里不得变形或丢弃（App 主题
        // 依赖 guest 原样输出的转义序列）。
        let payload = "\x1b[38;2;255;128;0m█\x1b[0m\x1b]11;rgb:1/2/3\x07";
        let mut raw = Termios::default_linux_tty();
        raw.lflag &= !(ICANON | ECHO | ISIG | IEXTEN);
        let mut ld = LineDiscipline::new();
        let out = ld.process(payload.as_bytes(), &raw);
        assert_eq!(out.guest_bytes, payload.as_bytes());
        assert!(out.signals.is_empty());
        assert!(out.echo.is_empty());

        // canonical：含 ESC 的整行在换行后原样交付。
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let a = ld.process("\x1b[38;2;1;2;3mhi".as_bytes(), &t);
        assert!(a.guest_bytes.is_empty());
        let b = ld.process(b"\n", &t);
        assert_eq!(b.guest_bytes, "\x1b[38;2;1;2;3mhi\n".as_bytes());

        // 输出方向（OPOST/ONLCR）：只加 \r，不动 ESC 字节本身。
        let mut post = OutputPost::new();
        assert_eq!(
            post.translate("\x1b[31mred\x1b[0m\n".as_bytes(), &t),
            "\x1b[31mred\x1b[0m\r\n".as_bytes()
        );
    }

    #[test]
    fn iutf8_vkill_echo_counts_codepoints_and_default_flow_flags_off() {
        let t = Termios::default_linux_tty();
        assert_eq!(t.iflag & (IXON | IXOFF), 0);
        let mut ld = LineDiscipline::new();
        let _ = ld.process("中文".as_bytes(), &t);
        let out = ld.process(&[t.cc[VKILL]], &t);
        // ECHOKE|ECHOE echoes one erase sequence per codepoint (2), not 6 bytes.
        assert_eq!(out.echo, b"\x08 \x08\x08 \x08");
        let out = ld.process(b"\n", &t);
        assert_eq!(out.guest_bytes, b"\n");
    }
}
