// 证道终端第一方原型 · zd_vseat host 用户态行规程（纯状态机，可宿主单测）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 仅用于 T35 A vseat 原型候选验证，不进入生产 APK／jniLibs。

use crate::seat::{Termios, ECHO, ECHOCTL, ICANON, ICRNL, ONLCR, OPOST, VEOF, VERASE, VINTR};

pub const SIGINT: i32 = 2;
pub const SIGWINCH: i32 = 28;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LdiscOutput {
    /// Bytes the line discipline decides to deliver to guest stdin socket.
    pub guest_bytes: Vec<u8>,
    /// Bytes echoed back toward the test observation endpoint.
    pub echo: Vec<u8>,
    /// Signals the host should deliver to the current foreground process group.
    pub signals: Vec<i32>,
}

pub struct LineDiscipline {
    line: Vec<u8>,
    last_flush_seq: u32,
    max_line: usize,
}

impl Default for LineDiscipline {
    fn default() -> Self {
        Self::new()
    }
}

impl LineDiscipline {
    pub fn new() -> Self {
        LineDiscipline {
            line: Vec::new(),
            last_flush_seq: 0,
            max_line: 4096,
        }
    }

    /// Called when the guest issued TCSETSF; drops not-yet-delivered canonical bytes.
    pub fn note_flush_seq(&mut self, seq: u32) {
        if seq != self.last_flush_seq {
            self.line.clear();
            self.last_flush_seq = seq;
        }
    }

    pub fn pending_len(&self) -> usize {
        self.line.len()
    }

    pub fn clear_line(&mut self) {
        self.line.clear();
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

    pub fn process(&mut self, input: &[u8], t: &Termios) -> LdiscOutput {
        let mut out = LdiscOutput::default();
        for &raw in input {
            let b = if raw == b'\r' && (t.iflag & ICRNL) != 0 {
                b'\n'
            } else {
                raw
            };
            let is_intr = t.is_isig() && b == t.cc[VINTR] && t.cc[VINTR] != 0;
            if is_intr {
                self.line.clear();
                if t.is_echo() {
                    out.echo.extend_from_slice(b"^C\r\n");
                }
                out.signals.push(SIGINT);
                continue;
            }
            if t.is_canon() {
                let is_eof = b == t.cc[VEOF] && t.cc[VEOF] != 0;
                let is_erase = b == t.cc[VERASE] && t.cc[VERASE] != 0;
                if is_eof {
                    if !self.line.is_empty() {
                        out.guest_bytes.extend_from_slice(&self.line);
                        self.line.clear();
                    }
                    // 空缓冲 VEOF -> read(0)==0 的本批不支持边界见设计文档 §5。
                    continue;
                }
                if is_erase {
                    if !self.line.is_empty() {
                        self.line.pop();
                        if t.is_echo() {
                            out.echo.extend_from_slice(b"\x08 \x08");
                        }
                    }
                    continue;
                }
                if b == b'\n' {
                    if t.is_echo() {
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
    use crate::seat::{ECHO, ICANON, ICRNL, ISIG, ONLCR, VEOF, VERASE, VINTR};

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
    fn veof_empty_buffer_is_documented_noop_this_batch() {
        let t = Termios::default_linux_tty();
        let mut ld = LineDiscipline::new();
        let out = ld.process(&[4], &t);
        assert!(out.guest_bytes.is_empty());
        assert!(out.signals.is_empty());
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
        let t2 = termios_with_lflag(t, ECHO | ICANON, 0);
        assert!(!canonical_echo(&t2));
    }
}
