// 独立开发声明：本文件为本项目原创，按 ECMA-48 的字节流控制序列结构独立编写，不含任何第三方源码的拷贝。
//! 输入字节流解析：增量 UTF-8 解码 + 控制序列（ESC / CSI / OSC / DCS）状态机。
//!
//! 解析器只做「分帧」：把字节流拆成可打印码点、C0 控制字符、ESC 序列、CSI 序列、
//! OSC 字符串与 DCS 字符串，交给 [`VtHandler`] 处理语义。字符串类（OSC/DCS）超长时整条丢弃，
//! 直到终止符为止。

/// 一次 CSI 参数字段：外层按 `;` 分隔，内层按 `:` 分隔（子参数，用于 SGR 真彩色等）。
pub type CsiParams = Vec<Vec<u32>>;

/// 解析结果消费者（由仿真器实现）。
pub(crate) trait VtHandler {
    fn vt_print(&mut self, cp: u32);
    fn vt_execute(&mut self, byte: u8);
    fn vt_csi(&mut self, private: u8, params: &CsiParams, interm: &[u8], final_byte: u8);
    fn vt_esc(&mut self, interm: &[u8], final_byte: u8);
    fn vt_osc(&mut self, data: &[u8]);
    fn vt_dcs(&mut self, data: &[u8]);
}

/// OSC 字符串长度上限（字节）：超限整条丢弃。
pub(crate) const OSC_MAX_BYTES: usize = 128 * 1024;
/// DCS 字符串长度上限（字节）：超限整条丢弃。
pub(crate) const DCS_MAX_BYTES: usize = 4096;
/// CSI 参数个数上限（多余参数忽略）。
const CSI_MAX_PARAMS: usize = 32;
/// 单个参数/子参数最大值（饱和）。
const CSI_MAX_VALUE: u32 = 65535;
/// 每个参数最多子参数个数。
const CSI_MAX_SUBPARAMS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Ground,
    Escape,
    EscInterm,
    Csi,
    Osc,
    Dcs,
    SkipString,
}

pub(crate) struct Parser {
    state: State,
    esc_interm: Vec<u8>,
    csi_private: u8,
    csi_started: bool,
    csi_params: CsiParams,
    csi_drop_value: bool,
    csi_interm: Vec<u8>,
    str_buf: Vec<u8>,
    str_overflow: bool,
    str_saw_esc: bool,
    utf8_rem: u8,
    utf8_cp: u32,
    utf8_min: u32,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    pub fn new() -> Parser {
        Parser {
            state: State::Ground,
            esc_interm: Vec::new(),
            csi_private: 0,
            csi_started: false,
            csi_params: Vec::new(),
            csi_drop_value: false,
            csi_interm: Vec::new(),
            str_buf: Vec::new(),
            str_overflow: false,
            str_saw_esc: false,
            utf8_rem: 0,
            utf8_cp: 0,
            utf8_min: 0,
        }
    }

    /// 序列中途调用 reset（RIS）时丢弃半截状态。
    pub fn soft_reset(&mut self) {
        let utf8_rem = self.utf8_rem;
        let utf8_cp = self.utf8_cp;
        let utf8_min = self.utf8_min;
        *self = Parser::new();
        // 保留进行中的 UTF-8 解码状态：RIS 本身是 ASCII 序列，不会截断多字节字符。
        self.utf8_rem = utf8_rem;
        self.utf8_cp = utf8_cp;
        self.utf8_min = utf8_min;
    }

    fn reset_sequence(&mut self) {
        self.esc_interm.clear();
        self.csi_private = 0;
        self.csi_started = false;
        self.csi_params.clear();
        self.csi_drop_value = false;
        self.csi_interm.clear();
    }

    fn reset_string(&mut self) {
        self.str_buf.clear();
        self.str_overflow = false;
        self.str_saw_esc = false;
    }

    /// 送入一段字节流。
    pub fn feed(&mut self, bytes: &[u8], handler: &mut dyn VtHandler) {
        for &b in bytes {
            self.feed_byte(b, handler);
        }
    }

    fn feed_byte(&mut self, b: u8, handler: &mut dyn VtHandler) {
        // 字符串态按原始字节收集（UTF-8 原样保留给上层解码）。
        if matches!(self.state, State::Osc | State::Dcs | State::SkipString) {
            self.feed_string_byte(b, handler);
            return;
        }
        // 增量 UTF-8 解码。
        if self.utf8_rem > 0 {
            if b & 0xC0 == 0x80 {
                self.utf8_cp = (self.utf8_cp << 6) | (b & 0x3F) as u32;
                self.utf8_rem -= 1;
                if self.utf8_rem == 0 {
                    let cp = self.utf8_cp;
                    let ok = cp >= self.utf8_min
                        && cp <= 0x10FFFF
                        && !(0xD800..=0xDFFF).contains(&cp);
                    handler.vt_print(if ok { cp } else { 0xFFFD });
                }
                return;
            }
            // 非法续字节：吐出替换符，当前字节按新起点重新处理。
            self.utf8_rem = 0;
            handler.vt_print(0xFFFD);
        }
        if b < 0x80 {
            self.feed_ascii(b, handler);
            return;
        }
        match b {
            0xC2..=0xDF => {
                self.utf8_rem = 1;
                self.utf8_cp = (b & 0x1F) as u32;
                self.utf8_min = 0x80;
            }
            0xE0..=0xEF => {
                self.utf8_rem = 2;
                self.utf8_cp = (b & 0x0F) as u32;
                self.utf8_min = 0x800;
            }
            0xF0..=0xF4 => {
                self.utf8_rem = 3;
                self.utf8_cp = (b & 0x07) as u32;
                self.utf8_min = 0x10000;
            }
            _ => handler.vt_print(0xFFFD),
        }
    }

    fn feed_string_byte(&mut self, b: u8, handler: &mut dyn VtHandler) {
        if self.str_saw_esc {
            if b == b'\\' {
                // ST：ESC \ 结束字符串
                let is_osc = self.state == State::Osc;
                let is_dcs = self.state == State::Dcs;
                let overflow = self.str_overflow;
                if is_osc || is_dcs {
                    if overflow {
                        // 超限：整条丢弃
                    } else if is_osc {
                        handler.vt_osc(&self.str_buf);
                    } else {
                        handler.vt_dcs(&self.str_buf);
                    }
                }
                self.state = State::Ground;
                self.reset_string();
                return;
            }
            // ESC 后不是 '\'：当前字符串作废，按新的 ESC 序列处理本字节。
            self.state = State::Escape;
            self.reset_sequence();
            self.reset_string();
            self.feed_ascii(b, handler);
            return;
        }
        match b {
            0x1B => {
                self.str_saw_esc = true;
            }
            0x07 if self.state == State::Osc => {
                // BEL 结束 OSC
                let overflow = self.str_overflow;
                if !overflow {
                    handler.vt_osc(&self.str_buf);
                }
                self.state = State::Ground;
                self.reset_string();
            }
            0x18 | 0x1A => {
                self.state = State::Ground;
                self.reset_string();
            }
            _ => {
                if self.state != State::SkipString && !self.str_overflow {
                    let limit = if self.state == State::Osc {
                        OSC_MAX_BYTES
                    } else {
                        DCS_MAX_BYTES
                    };
                    if self.str_buf.len() < limit {
                        self.str_buf.push(b);
                    } else {
                        self.str_overflow = true;
                        self.str_buf.clear();
                    }
                }
            }
        }
    }

    fn feed_ascii(&mut self, b: u8, handler: &mut dyn VtHandler) {
        // 全局中断：CAN/SUB 取消当前序列；ESC 重新起序列。
        if b == 0x1B {
            self.state = State::Escape;
            self.reset_sequence();
            return;
        }
        if b == 0x18 || b == 0x1A {
            self.state = State::Ground;
            self.reset_sequence();
            return;
        }
        match self.state {
            State::Ground => {
                if b < 0x20 {
                    handler.vt_execute(b);
                } else if b != 0x7F {
                    handler.vt_print(b as u32);
                }
            }
            State::Escape | State::EscInterm => {
                if b < 0x20 {
                    handler.vt_execute(b);
                } else if b == 0x7F {
                    // 忽略
                } else if (0x20..=0x2F).contains(&b) {
                    if self.esc_interm.len() < 4 {
                        self.esc_interm.push(b);
                    }
                    self.state = State::EscInterm;
                } else if self.esc_interm.is_empty() && b == b'[' {
                    // CSI 引导字节
                    self.state = State::Csi;
                    self.reset_sequence();
                } else if self.esc_interm.is_empty() && b == b']' {
                    // OSC 引导字节
                    self.state = State::Osc;
                    self.reset_string();
                } else if self.esc_interm.is_empty() && b == b'P' {
                    // DCS 引导字节
                    self.state = State::Dcs;
                    self.reset_string();
                } else if self.esc_interm.is_empty()
                    && (b == b'X' || b == b'^' || b == b'_')
                {
                    // SOS / PM / APC：整段忽略到 ST 为止
                    self.state = State::SkipString;
                    self.reset_string();
                } else {
                    // 0x30..=0x7E：终结字节
                    handler.vt_esc(&self.esc_interm, b);
                    self.state = State::Ground;
                    self.reset_sequence();
                }
            }
            State::Csi => {
                if b < 0x20 {
                    handler.vt_execute(b);
                    return;
                }
                if b == 0x7F {
                    return;
                }
                match b {
                    b'0'..=b'9' => {
                        if self.csi_params.is_empty() {
                            if !self.csi_started && self.csi_interm.is_empty() {
                                self.csi_params.push(vec![0]);
                                self.csi_started = true;
                            } else {
                                return;
                            }
                        }
                        if !self.csi_drop_value {
                            if let Some(last_param) = self.csi_params.last_mut() {
                                if let Some(last_sub) = last_param.last_mut() {
                                    *last_sub = last_sub
                                        .saturating_mul(10)
                                        .saturating_add((b - b'0') as u32)
                                        .min(CSI_MAX_VALUE);
                                }
                            }
                        }
                    }
                    b';' => {
                        if !self.csi_started {
                            if !self.csi_interm.is_empty() {
                                return;
                            }
                            self.csi_params.push(vec![0]);
                            self.csi_started = true;
                        }
                        if self.csi_params.len() < CSI_MAX_PARAMS {
                            self.csi_params.push(vec![0]);
                            self.csi_drop_value = false;
                        } else {
                            // 超出参数个数上限：后续参数（包括其数字）整段忽略，
                            // 不能把数字折进最后一个有效参数里冒充它。
                            self.csi_drop_value = true;
                        }
                    }
                    b':' => {
                        if self.csi_drop_value {
                            return;
                        }
                        if !self.csi_started {
                            if !self.csi_interm.is_empty() {
                                return;
                            }
                            self.csi_params.push(vec![0]);
                            self.csi_started = true;
                        }
                        if let Some(last_param) = self.csi_params.last_mut() {
                            if last_param.len() < CSI_MAX_SUBPARAMS {
                                last_param.push(0);
                            } else {
                                // 子参数溢出同理：多余子参数不回填、不污染最后一个子参数。
                                self.csi_drop_value = true;
                            }
                        }
                    }
                    0x3C..=0x3F => {
                        // 私有前缀字符：只能出现在序列开头
                        if !self.csi_started && self.csi_params.is_empty() && self.csi_private == 0 {
                            self.csi_private = b;
                        }
                    }
                    0x20..=0x2F => {
                        if self.csi_interm.len() < 4 {
                            self.csi_interm.push(b);
                        }
                    }
                    0x40..=0x7E => {
                        handler.vt_csi(
                            self.csi_private,
                            &self.csi_params,
                            &self.csi_interm,
                            b,
                        );
                        self.state = State::Ground;
                        self.reset_sequence();
                    }
                    _ => {}
                }
            }
            State::Osc | State::Dcs | State::SkipString => {
                // 字符串状态由 feed_byte 前段的分流处理，正常不可达；
                // 但这里吃的是不可信终端字节流，绝不使用 unreachable!() panic，直接忽略。
                debug_assert!(false, "string state should be handled before main dispatch");
            }
        }
    }
}

/// 从 CSI 参数表取第 `index` 个参数的首个子参数；缺省返回 `default`。
/// 参数值为 0 时也按 `default` 处理（VT 惯例）。
pub(crate) fn csi_param(params: &CsiParams, index: usize, default: u32) -> u32 {
    match params.get(index).and_then(|p| p.first()) {
        Some(&v) if v != 0 => v.min(CSI_MAX_VALUE),
        _ => default,
    }
}

/// 从 CSI 参数表取第 `index` 个参数的首个子参数；缺省返回 0（0 保留本身含义）。
pub(crate) fn csi_raw(params: &CsiParams, index: usize) -> u32 {
    params.get(index).and_then(|p| p.first()).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        prints: Vec<u32>,
        execs: Vec<u8>,
        csis: Vec<(u8, CsiParams, Vec<u8>, u8)>,
        escs: Vec<(Vec<u8>, u8)>,
        oscs: Vec<Vec<u8>>,
        dcss: Vec<Vec<u8>>,
    }

    impl VtHandler for Recorder {
        fn vt_print(&mut self, cp: u32) {
            self.prints.push(cp);
        }
        fn vt_execute(&mut self, byte: u8) {
            self.execs.push(byte);
        }
        fn vt_csi(&mut self, private: u8, params: &CsiParams, interm: &[u8], final_byte: u8) {
            self.csis
                .push((private, params.clone(), interm.to_vec(), final_byte));
        }
        fn vt_esc(&mut self, interm: &[u8], final_byte: u8) {
            self.escs.push((interm.to_vec(), final_byte));
        }
        fn vt_osc(&mut self, data: &[u8]) {
            self.oscs.push(data.to_vec());
        }
        fn vt_dcs(&mut self, data: &[u8]) {
            self.dcss.push(data.to_vec());
        }
    }

    #[test]
    fn plain_ascii_and_c0() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed(b"ab\r\n", &mut r);
        assert_eq!(r.prints, vec!['a' as u32, 'b' as u32]);
        assert_eq!(r.execs, vec![b'\r', b'\n']);
    }

    #[test]
    fn utf8_and_invalid_sequences() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed("中é😀".as_bytes(), &mut r);
        assert_eq!(r.prints, vec![0x4E2D, 0xE9, 0x1F600]);
        r.prints.clear();
        // 非法首字节 / 过长编码 / 孤立续字节
        p.feed(&[0xFF, 0xC0, 0xAF], &mut r);
        assert_eq!(r.prints, vec![0xFFFD, 0xFFFD, 0xFFFD]);
        r.prints.clear();
        // 截断的三字节序列：遇到下一个非续字节时吐出替换符再正常处理该字节
        p.feed(&[0xE4, 0xB8], &mut r);
        assert!(r.prints.is_empty());
        p.feed(b"!", &mut r);
        assert_eq!(r.prints, vec![0xFFFD, '!' as u32]);
        r.prints.clear();
        // 孤立的续字节
        p.feed(&[0x80], &mut r);
        assert_eq!(r.prints, vec![0xFFFD]);
    }

    #[test]
    fn csi_params_with_subparams_and_private() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed(b"\x1b[?25h", &mut r);
        assert_eq!(r.csis.len(), 1);
        assert_eq!(r.csis[0].0, b'?');
        assert_eq!(r.csis[0].1, vec![vec![25]]);
        assert_eq!(r.csis[0].3, b'h');
        r.csis.clear();
        p.feed(b"\x1b[38:2::255:0:128;1m", &mut r);
        assert_eq!(r.csis[0].1[0], vec![38, 2, 0, 255, 0, 128]);
        assert_eq!(r.csis[0].1[1], vec![1]);
        r.csis.clear();
        // 空参数
        p.feed(b"\x1b[;m", &mut r);
        assert_eq!(r.csis[0].1, vec![vec![0], vec![0]]);
    }

    #[test]
    fn csi_intermediate_and_execute_inside() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed(b"\x1b[2 q", &mut r);
        assert_eq!(r.csis[0].2, vec![b' ']);
        assert_eq!(r.csis[0].3, b'q');
        r.csis.clear();
        r.execs.clear();
        p.feed(b"\x1b[3\nC", &mut r);
        assert_eq!(r.execs, vec![b'\n']);
        assert_eq!(r.csis[0].3, b'C');
    }

    #[test]
    fn esc_and_charset_designation() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed(b"\x1b(0\x1b7\x1b#8", &mut r);
        assert_eq!(r.escs.len(), 3);
        assert_eq!(r.escs[0], (vec![b'('], b'0'));
        assert_eq!(r.escs[1], (vec![], b'7'));
        assert_eq!(r.escs[2], (vec![b'#'], b'8'));
    }

    #[test]
    fn osc_terminated_by_bel_or_st() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed(b"\x1b]0;hello\x07x\x1b]2;world\x1b\\y", &mut r);
        assert_eq!(r.oscs, vec![b"0;hello".to_vec(), b"2;world".to_vec()]);
        assert_eq!(r.prints, vec!['x' as u32, 'y' as u32]);
    }

    #[test]
    fn osc_overflow_is_discarded_whole() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed(b"\x1b]0;", &mut r);
        let big = vec![b'a'; OSC_MAX_BYTES + 10];
        p.feed(&big, &mut r);
        p.feed(b"\x07z", &mut r);
        assert!(r.oscs.is_empty());
        assert_eq!(r.prints, vec!['z' as u32]);
    }

    #[test]
    fn dcs_and_ignored_strings() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed(b"\x1bP+q544e\x1b\\\x1b_apc\x1b\\q", &mut r);
        assert_eq!(r.dcss, vec![b"+q544e".to_vec()]);
        assert_eq!(r.prints, vec!['q' as u32]);
    }

    #[test]
    fn csi_param_and_subparam_overflow_ignores_extra_digits() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        let mut seq = String::from("\x1b[");
        for i in 0..CSI_MAX_PARAMS {
            if i > 0 {
                seq.push(';');
            }
            seq.push('1');
        }
        // 第 33 个参数：;7 应被整段忽略，不能把 7 折进第 32 个参数（1 → 17）
        seq.push_str(";7m");
        p.feed(seq.as_bytes(), &mut r);
        assert_eq!(r.csis.len(), 1);
        let (_, params, _, final_byte) = &r.csis[0];
        assert_eq!(*final_byte, b'm');
        assert_eq!(params.len(), CSI_MAX_PARAMS);
        assert_eq!(params.last().unwrap(), &vec![1]);

        // 子参数第 9 个起忽略：不能把 8/9 折进第 8 个子参数
        let mut p2 = Parser::new();
        let mut r2 = Recorder::default();
        p2.feed(b"\x1b[38:1:2:3:4:5:6:7:8:9m", &mut r2);
        assert_eq!(r2.csis.len(), 1);
        let params = &r2.csis[0].1;
        assert_eq!(params.len(), 1);
        assert_eq!(params[0], vec![38, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn can_cancels_sequence() {
        let mut p = Parser::new();
        let mut r = Recorder::default();
        p.feed(b"\x1b[12\x18ok", &mut r);
        assert!(r.csis.is_empty());
        assert_eq!(r.prints, vec!['o' as u32, 'k' as u32]);
    }
}