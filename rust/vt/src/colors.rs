// 独立开发声明：本文件为本项目原创，按 X11 `XParseColor` 语法与 xterm 动态配色约定编写。
//! 终端调色板（260 槽：0..=255 ANSI 索引色 + 默认前景/背景/光标/选区底色）与颜色解析。

use crate::style::NUM_INDEXED_COLORS;

/// 默认调色板由宿主（主题）在初始化时下发；本结构只负责保存「默认」与「当前」两份表。
#[derive(Clone)]
pub struct Colors {
    /// 当前生效调色板（渲染层直接读取）。
    pub current: [i32; NUM_INDEXED_COLORS],
    /// 默认调色板（OSC 104/110/111/112 复位时的目标）。
    default: [i32; NUM_INDEXED_COLORS],
}

impl Default for Colors {
    fn default() -> Self {
        Self::new()
    }
}

impl Colors {
    pub fn new() -> Self {
        Self {
            current: [0; NUM_INDEXED_COLORS],
            default: [0; NUM_INDEXED_COLORS],
        }
    }

    /// 用主题默认色表重建默认表与当前表。
    pub fn apply_palette(&mut self, palette: &[i32; NUM_INDEXED_COLORS]) {
        self.default = *palette;
        self.current = *palette;
    }

    /// 把单个槽位恢复为默认色。
    pub fn reset_index(&mut self, index: usize) -> bool {
        if index >= NUM_INDEXED_COLORS {
            return false;
        }
        let changed = self.current[index] != self.default[index];
        self.current[index] = self.default[index];
        changed
    }

    /// 把一组槽位恢复为默认色；返回是否有实际变化。
    pub fn reset_indices(&mut self, indices: &[usize]) -> bool {
        let mut changed = false;
        for &i in indices {
            changed |= self.reset_index(i);
        }
        changed
    }

    /// 把所有槽位恢复为默认色。
    pub fn reset_all(&mut self) -> bool {
        let changed = self.current != self.default;
        self.current = self.default;
        changed
    }

    /// 写入单个槽位；返回是否有实际变化。
    pub fn set_index(&mut self, index: usize, color: i32) -> bool {
        if index >= NUM_INDEXED_COLORS {
            return false;
        }
        let changed = self.current[index] != color;
        self.current[index] = color;
        changed
    }
}

/// 解析 XParseColor 颜色串，成功返回 `0xFFRRGGBB as i32`，失败返回 `None`。
///
/// 支持：`#RGB`、`#RRGGBB`、`#RRRGGGBBB`、`#RRRRGGGGBBBB`、`rgb:r/g/b`（每段 1..=4 位十六进制）。
pub fn parse_x_color(spec: &str) -> Option<i32> {
    let bytes = spec.as_bytes();
    let (r, g, b) = if let Some(hex) = spec.strip_prefix('#') {
        let hex = hex.as_bytes();
        if hex.is_empty() || hex.len() % 3 != 0 || hex.len() > 12 {
            return None;
        }
        let len = hex.len() / 3;
        let r = parse_hex_scaled(&hex[0..len])?;
        let g = parse_hex_scaled(&hex[len..2 * len])?;
        let b = parse_hex_scaled(&hex[2 * len..3 * len])?;
        (r, g, b)
    } else if let Some(rest) = spec.strip_prefix("rgb:") {
        let mut parts = rest.split('/');
        let r = parts.next()?;
        let g = parts.next()?;
        let b = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        (
            parse_hex_scaled(r.as_bytes())?,
            parse_hex_scaled(g.as_bytes())?,
            parse_hex_scaled(b.as_bytes())?,
        )
    } else {
        return None;
    };
    let _ = bytes;
    Some((0xFF00_0000u32 | ((r as u32) << 16) | ((g as u32) << 8) | b as u32) as i32)
}

/// 1..=4 位十六进制归一化到 0..=255（按该段位数对应的最大值的比例截断取整）。
fn parse_hex_scaled(digits: &[u8]) -> Option<u8> {
    if digits.is_empty() || digits.len() > 4 {
        return None;
    }
    let mut value: u32 = 0;
    for &d in digits {
        let v = match d {
            b'0'..=b'9' => (d - b'0') as u32,
            b'a'..=b'f' => (d - b'a' + 10) as u32,
            b'A'..=b'F' => (d - b'A' + 10) as u32,
            _ => return None,
        };
        value = value * 16 + v;
    }
    let max = (1u32 << (4 * digits.len() as u32)) - 1;
    // 与 X11 约定一致：component * 255 / max，向下取整。
    Some(((value * 255) / max) as u8)
}

/// 标准 Base64 解码（忽略空白；遇到非法字符返回 None）。用于 OSC 52。
pub fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    let mut seen_pad = false;
    for &b in input {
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
        let v = val(b)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    // 余下的不足一字节的比特应为 0；非 0 说明截断数据有误，仍按已解出部分返回。
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hash_forms() {
        assert_eq!(parse_x_color("#fff"), Some(0xFFFFFFFFu32 as i32));
        assert_eq!(parse_x_color("#000"), Some(0xFF000000u32 as i32));
        assert_eq!(parse_x_color("#123456"), Some(0xFF123456u32 as i32));
        assert_eq!(parse_x_color("#fff/"), None);
        assert_eq!(parse_x_color("#12345"), None);
        assert_eq!(parse_x_color("red"), None);
    }

    #[test]
    fn parse_rgb_form() {
        assert_eq!(parse_x_color("rgb:ff/00/80"), Some(0xFFFF0080u32 as i32));
        assert_eq!(parse_x_color("rgb:f/0/8"), Some(0xFFFF0088u32 as i32));
    }

    #[test]
    fn base64_roundtrip_known_vectors() {
        assert_eq!(base64_decode(b"aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(base64_decode(b"aGVsbG8"), Some(b"hello".to_vec()));
        assert_eq!(base64_decode(b"YQ=="), Some(b"a".to_vec()));
        assert_eq!(base64_decode(b""), Some(Vec::new()));
        assert_eq!(base64_decode(b"!!!"), None);
    }

    #[test]
    fn palette_reset_and_set() {
        let mut c = Colors::new();
        let mut pal = [0i32; NUM_INDEXED_COLORS];
        for (i, v) in pal.iter_mut().enumerate() {
            *v = 0xFF000000u32 as i32 | i as i32;
        }
        c.apply_palette(&pal);
        assert!(c.set_index(1, 0xFF112233u32 as i32));
        assert!(!c.set_index(1, 0xFF112233u32 as i32));
        assert!(c.reset_index(1));
        assert_eq!(c.current[1], pal[1]);
        c.set_index(2, 0);
        assert!(c.reset_all());
        assert_eq!(c.current[2], pal[2]);
    }
}