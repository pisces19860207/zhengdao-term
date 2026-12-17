// 独立开发声明：本文件为本项目原创，按规格独立编写，不含任何第三方源码的拷贝。
//! 64 位单元格样式编码（与渲染层 `TextStyle` 共用的位布局契约）。
//!
//! 位布局：
//! - bit 0..8：文字效果位（加粗 / 斜体 / 下划线 / 闪烁 / 反显 / 隐藏 / 删除线 / 保护 / 暗淡）；
//! - bit 9：前景为真彩色；bit 10：背景为真彩色；
//! - bit 16..24（索引色 9 位）或 bit 16..39（真彩色 24 位）：背景色；
//! - bit 40..48（索引色 9 位）或 bit 40..63（真彩色 24 位）：前景色。

pub const CHARACTER_ATTRIBUTE_BOLD: u16 = 1;
pub const CHARACTER_ATTRIBUTE_ITALIC: u16 = 1 << 1;
pub const CHARACTER_ATTRIBUTE_UNDERLINE: u16 = 1 << 2;
pub const CHARACTER_ATTRIBUTE_BLINK: u16 = 1 << 3;
pub const CHARACTER_ATTRIBUTE_INVERSE: u16 = 1 << 4;
pub const CHARACTER_ATTRIBUTE_INVISIBLE: u16 = 1 << 5;
pub const CHARACTER_ATTRIBUTE_STRIKETHROUGH: u16 = 1 << 6;
pub const CHARACTER_ATTRIBUTE_PROTECTED: u16 = 1 << 7;
pub const CHARACTER_ATTRIBUTE_DIM: u16 = 1 << 8;

/// 效果位掩码（低 9 位）。
pub const EFFECT_MASK: u16 = 0x1FF;

const TRUECOLOR_FOREGROUND_FLAG: u64 = 1 << 9;
const TRUECOLOR_BACKGROUND_FLAG: u64 = 1 << 10;

/// 索引色槽位：默认前景 / 默认背景 / 光标 / 选区底色。
pub const COLOR_INDEX_FOREGROUND: i32 = 256;
pub const COLOR_INDEX_BACKGROUND: i32 = 257;
pub const COLOR_INDEX_CURSOR: i32 = 258;
pub const COLOR_INDEX_SELECTION: i32 = 259;
/// 调色板槽位总数（0..=255 为 ANSI 索引色，其后为特殊色）。
pub const NUM_INDEXED_COLORS: usize = 260;

const INDEXED_MASK: i32 = 0x1FF;
const TRUE_COLOR_MASK: i32 = 0xFF000000u32 as i32;

/// 判断一个颜色值是否为 `0xFFRRGGBB` 形式的真彩色。
#[inline]
pub fn is_truecolor(color: i32) -> bool {
    (color & TRUE_COLOR_MASK) == TRUE_COLOR_MASK
}

/// 把前景 / 背景 / 效果编码为 64 位样式。
///
/// 颜色参数：`0..=255` 为索引色，`256` 为默认前景，`257` 为默认背景，
/// `0xFFRRGGBB`（最高字节为 0xFF）为真彩色。
pub fn encode(fore: i32, back: i32, effect: u16) -> u64 {
    let mut result = (effect & EFFECT_MASK) as u64;
    if is_truecolor(fore) {
        result |= TRUECOLOR_FOREGROUND_FLAG | (((fore & 0x00FF_FFFF) as u64) << 40);
    } else {
        result |= ((fore & INDEXED_MASK) as u64) << 40;
    }
    if is_truecolor(back) {
        result |= TRUECOLOR_BACKGROUND_FLAG | (((back & 0x00FF_FFFF) as u64) << 16);
    } else {
        result |= ((back & INDEXED_MASK) as u64) << 16;
    }
    result
}

/// 解出前景色：非真彩色返回索引（含 256），真彩色返回 `0xFFRRGGBB as i32`。
#[inline]
pub fn decode_fore(style: u64) -> i32 {
    if style & TRUECOLOR_FOREGROUND_FLAG == 0 {
        ((style >> 40) & INDEXED_MASK as u64) as i32
    } else {
        (0xFF00_0000u32 | (((style >> 40) & 0x00FF_FFFF) as u32)) as i32
    }
}

/// 解出背景色。
#[inline]
pub fn decode_back(style: u64) -> i32 {
    if style & TRUECOLOR_BACKGROUND_FLAG == 0 {
        ((style >> 16) & INDEXED_MASK as u64) as i32
    } else {
        (0xFF00_0000u32 | (((style >> 16) & 0x00FF_FFFF) as u32)) as i32
    }
}

/// 解出效果位（低 9 位）。
#[inline]
pub fn decode_effect(style: u64) -> u16 {
    (style & EFFECT_MASK as u64) as u16
}

/// 默认样式：默认前景 + 默认背景 + 无效果。
#[inline]
pub fn normal() -> u64 {
    encode(COLOR_INDEX_FOREGROUND, COLOR_INDEX_BACKGROUND, 0)
}

/// 空白单元格填充样式：默认前景 + 指定背景 + 无效果（背景色擦除 BCE）。
#[inline]
pub fn blank_with_background(background: i32) -> u64 {
    encode(COLOR_INDEX_FOREGROUND, background, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_style_is_default_indices() {
        let n = normal();
        assert_eq!(decode_fore(n), COLOR_INDEX_FOREGROUND);
        assert_eq!(decode_back(n), COLOR_INDEX_BACKGROUND);
        assert_eq!(decode_effect(n), 0);
    }

    #[test]
    fn indexed_and_effects_roundtrip() {
        let s = encode(196, 21, CHARACTER_ATTRIBUTE_BOLD | CHARACTER_ATTRIBUTE_UNDERLINE);
        assert_eq!(decode_fore(s), 196);
        assert_eq!(decode_back(s), 21);
        assert_eq!(
            decode_effect(s),
            CHARACTER_ATTRIBUTE_BOLD | CHARACTER_ATTRIBUTE_UNDERLINE
        );
    }

    #[test]
    fn truecolor_roundtrip_keeps_alpha_byte() {
        let fg = 0xFF12_3456u32 as i32;
        let bg = 0xFFAB_CDEFu32 as i32;
        let s = encode(fg, bg, CHARACTER_ATTRIBUTE_ITALIC);
        assert_eq!(decode_fore(s), fg);
        assert_eq!(decode_back(s), bg);
        assert_eq!(decode_effect(s), CHARACTER_ATTRIBUTE_ITALIC);
        // 真彩色标志不得污染低位效果位
        assert_eq!(decode_effect(s) & !CHARACTER_ATTRIBUTE_ITALIC, 0);
    }

    #[test]
    fn mixed_indexed_and_truecolor() {
        let s = encode(0xFF00FF00u32 as i32, 9, 0);
        assert_eq!(decode_fore(s), 0xFF00FF00u32 as i32);
        assert_eq!(decode_back(s), 9);
        let s2 = encode(3, 0xFFFF0000u32 as i32, 0);
        assert_eq!(decode_fore(s2), 3);
        assert_eq!(decode_back(s2), 0xFFFF0000u32 as i32);
    }
}