// 本文件移植自 Termux terminal-emulator 的 TerminalColors.java / TerminalColorScheme.java
// （Apache-2.0，v0.119.0-beta.3）。
//! 终端调色板：出厂默认色（xterm 256 色 + 前景/背景/光标/选区）+ OSC 4/10/11/12/104 设置。

use crate::style::NUM_INDEXED_COLORS;

/// 出厂默认调色板（与 TerminalColorScheme.DEFAULT_COLORSCHEME 逐项一致，可用公式验算）。
pub fn default_palette() -> [i32; NUM_INDEXED_COLORS] {
    let mut p = [0i32; NUM_INDEXED_COLORS];
    // 16 个 ANSI 基础色（前 8 暗色，后 8 亮色）
    let base16: [u32; 16] = [
        0xff00_0000, 0xffcd_0000, 0xff00_cd00, 0xffcd_cd00, 0xff64_95ed, 0xffcd_00cd, 0xff00_cdcd,
        0xffe5_e5e5, 0xff7f_7f7f, 0xffff_0000, 0xff00_ff00, 0xffff_ff00, 0xff5c_5cff, 0xffff_00ff,
        0xff00_ffff, 0xffff_ffff,
    ];
    for (i, v) in base16.iter().enumerate() {
        p[i] = *v as i32;
    }
    // 216 色立方体：6 级 [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff]
    let levels: [u32; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
    let mut idx = 16usize;
    for r in levels {
        for g in levels {
            for b in levels {
                p[idx] = (0xff00_0000 | (r << 16) | (g << 8) | b) as i32;
                idx += 1;
            }
        }
    }
    // 24 级灰阶
    for i in 0..24u32 {
        let v = 8 + 10 * i;
        p[232 + i as usize] = (0xff00_0000 | (v << 16) | (v << 8) | v) as i32;
    }
    // 前景、背景、光标、选区（证道：选区 0 = 未指定，渲染层反色）
    p[256] = 0xffff_ffffu32 as i32;
    p[257] = 0xff00_0000u32 as i32;
    p[258] = 0xffff_ffffu32 as i32;
    p[259] = 0;
    p
}

/// 当前终端颜色（可被 OSC 4/10/11/12 动态改写，OSC 104/110/111/112 恢复默认）。
/// `defaults` 是「默认色表」——Java 侧主题（TerminalColors.COLOR_SCHEME）通过 JNI 下发覆盖，
/// 这样 OSC 104/110/111/112 与应用重置都恢复到主题色而不是写死的 xterm 色。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colors {
    pub current: [i32; NUM_INDEXED_COLORS],
    pub defaults: [i32; NUM_INDEXED_COLORS],
}

impl Default for Colors {
    fn default() -> Self {
        Self::new()
    }
}

impl Colors {
    pub fn new() -> Self {
        let p = default_palette();
        Colors {
            current: p,
            defaults: p,
        }
    }

    pub fn reset(&mut self) {
        self.current = self.defaults;
    }

    pub fn reset_at(&mut self, index: usize) {
        if index < NUM_INDEXED_COLORS {
            self.current[index] = self.defaults[index];
        }
    }

    /// 把默认色表与当前色表整体替换为给定调色板（Java 主题下发；不触发回调）。
    pub fn set_default_palette_and_reset(&mut self, palette: &[i32]) {
        if palette.len() == NUM_INDEXED_COLORS {
            self.defaults.copy_from_slice(palette);
            self.current.copy_from_slice(palette);
        }
    }

    /// 根据 XParseColor 语法解析颜色（`#RGB` / `#RRGGBB` / `#RRRGGGBBB` / `#RRRRGGGGBBBB`
    /// 或 `rgb:r/g/b`）；失败返回 0，成功返回 `0xFFRRGGBB`。
    pub fn parse(c: &str) -> i32 {
        let bytes = c.as_bytes();
        if bytes.is_empty() {
            return 0;
        }
        let (skip_initial, skip_between) = if bytes[0] == b'#' {
            (1usize, 0usize)
        } else if c.starts_with("rgb:") {
            (4usize, 1usize)
        } else {
            return 0;
        };
        let total = match c.len().checked_sub(skip_initial + 2 * skip_between) {
            Some(v) => v,
            None => return 0,
        };
        if total == 0 || total % 3 != 0 {
            return 0;
        }
        let comp_len = total / 3;
        if comp_len > 8 {
            return 0;
        }
        // mult = 255 / (2^(4*len) - 1)
        let denom = (1u64 << (4 * comp_len)) - 1;
        let mult = 255.0f64 / denom as f64;
        let part = |pos: usize| -> Option<u32> {
            let s = c.get(pos..pos + comp_len)?;
            u32::from_str_radix(s, 16).ok()
        };
        let r = match part(skip_initial) {
            Some(v) => (v as f64 * mult) as i32,
            None => return 0,
        };
        let g_pos = skip_initial + comp_len + skip_between;
        let g = match part(g_pos) {
            Some(v) => (v as f64 * mult) as i32,
            None => return 0,
        };
        let b_pos = g_pos + comp_len + skip_between;
        let b = match part(b_pos) {
            Some(v) => (v as f64 * mult) as i32,
            None => return 0,
        };
        (0xff00_0000u32 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)) as i32
    }

    pub fn try_parse_color(&mut self, into_index: usize, text_parameter: &str) {
        let c = Self::parse(text_parameter);
        if c != 0 && into_index < NUM_INDEXED_COLORS {
            self.current[into_index] = c;
        }
    }

    /// 感知亮度（0..255），公式与上游一致：sqrt(0.241 R² + 0.691 G² + 0.068 B²)。
    pub fn perceived_brightness(color: i32) -> i32 {
        let c = color as u32;
        let r = ((c >> 16) & 0xff) as f64;
        let g = ((c >> 8) & 0xff) as f64;
        let b = (c & 0xff) as f64;
        (r * r * 0.241 + g * g * 0.691 + b * b * 0.068).sqrt().floor() as i32
    }
}
