// 本文件移植自 Termux terminal-emulator 的 TextStyle.java（Apache-2.0，v0.119.0-beta.3）。
//! 64 位单元格样式编码，位布局与 Java `TextStyle` 逐位一致：
//! - 低 11 位：效果位（粗体/斜体/下划线/闪烁/反色/隐藏/删除线/保护/暗淡）
//! - bit 9/10：前景/背景是否为 24 位真彩色
//! - bit 16..39：背景色（索引色用低 9 位，真彩色用低 24 位）
//! - bit 40..63：前景色（同上）

pub const CHARACTER_ATTRIBUTE_BOLD: i32 = 1;
pub const CHARACTER_ATTRIBUTE_ITALIC: i32 = 1 << 1;
pub const CHARACTER_ATTRIBUTE_UNDERLINE: i32 = 1 << 2;
pub const CHARACTER_ATTRIBUTE_BLINK: i32 = 1 << 3;
pub const CHARACTER_ATTRIBUTE_INVERSE: i32 = 1 << 4;
pub const CHARACTER_ATTRIBUTE_INVISIBLE: i32 = 1 << 5;
pub const CHARACTER_ATTRIBUTE_STRIKETHROUGH: i32 = 1 << 6;
pub const CHARACTER_ATTRIBUTE_PROTECTED: i32 = 1 << 7;
pub const CHARACTER_ATTRIBUTE_DIM: i32 = 1 << 8;

pub const CHARACTER_ATTRIBUTE_TRUECOLOR_FOREGROUND: i32 = 1 << 9;
pub const CHARACTER_ATTRIBUTE_TRUECOLOR_BACKGROUND: i32 = 1 << 10;

pub const COLOR_INDEX_FOREGROUND: i32 = 256;
pub const COLOR_INDEX_BACKGROUND: i32 = 257;
pub const COLOR_INDEX_CURSOR: i32 = 258;
/// 选区底色（证道新增；0 表示配色未指定，渲染层退回反色）。
pub const COLOR_INDEX_SELECTION: i32 = 259;
pub const NUM_INDEXED_COLORS: usize = 260;

/// 正常前景/背景、无效果。
pub const NORMAL: u64 = encode(COLOR_INDEX_FOREGROUND, COLOR_INDEX_BACKGROUND, 0);

pub const fn encode(fore_color: i32, back_color: i32, effect: i32) -> u64 {
    let mut result = (effect & 0b111_111_111) as u64;
    if (fore_color as u32 & 0xff00_0000) == 0xff00_0000 {
        result |= CHARACTER_ATTRIBUTE_TRUECOLOR_FOREGROUND as u64
            | (((fore_color & 0x00ff_ffff) as u64) << 40);
    } else {
        result |= ((fore_color & 0b1_1111_1111) as u64) << 40;
    }
    if (back_color as u32 & 0xff00_0000) == 0xff00_0000 {
        result |= CHARACTER_ATTRIBUTE_TRUECOLOR_BACKGROUND as u64
            | (((back_color & 0x00ff_ffff) as u64) << 16);
    } else {
        result |= ((back_color & 0b1_1111_1111) as u64) << 16;
    }
    result
}

pub fn decode_fore_color(style: u64) -> i32 {
    if (style as i32 & CHARACTER_ATTRIBUTE_TRUECOLOR_FOREGROUND) == 0 {
        ((style >> 40) & 0b1_1111_1111) as i32
    } else {
        (0xff00_0000u32 | ((style >> 40) as u32 & 0x00ff_ffff)) as i32
    }
}

pub fn decode_back_color(style: u64) -> i32 {
    if (style as i32 & CHARACTER_ATTRIBUTE_TRUECOLOR_BACKGROUND) == 0 {
        ((style >> 16) & 0b1_1111_1111) as i32
    } else {
        (0xff00_0000u32 | ((style >> 16) as u32 & 0x00ff_ffff)) as i32
    }
}

pub fn decode_effect(style: u64) -> i32 {
    (style & 0b111_1111_1111) as i32
}
