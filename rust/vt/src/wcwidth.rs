// 独立开发声明：本文件为本项目原创，按 Unicode 数据独立生成。
//! 终端字符显示宽度（每码点返回 0 / 1 / 2）。
//!
//! 区间表 [`super::wcwidth_tables`] 由 `tools/gen_wcwidth.py` 从 Unicode 字符数据库
//! 生成（组合字符、格式字符与谚文中终声字母为 0，East Asian Wide/Fullwidth 为 2），
//! 不来自任何终端实现的转写。

include!("wcwidth_tables.rs");

#[inline]
fn in_ranges(table: &[(u32, u32)], cp: u32) -> bool {
    // 区间表按起点升序且互不重叠：二分查找最后一个起点 <= cp 的区间。
    let idx = table.partition_point(|&(lo, _)| lo <= cp);
    if idx == 0 {
        return false;
    }
    let (lo, hi) = table[idx - 1];
    cp >= lo && cp <= hi
}

/// 返回码点 `cp` 在终端中占用的列数。
///
/// - 控制字符（C0、DEL、C1）与组合/格式字符：0；
/// - East Asian Wide / Fullwidth、emoji 等：2；
/// - 其余：1。
/// 与渲染层约定一致：不可打印字符返回 0（不是 -1）。
pub fn width(cp: u32) -> i32 {
    if cp < 0x20 || (0x7F..0xA0).contains(&cp) {
        return 0;
    }
    if cp < 0x300 {
        // 0x20..=0x7E 与 0xA0..=0x2FF（含拉丁扩展、希腊、西里尔等）全为单列；
        // U+00AD 软连字符按 1 列处理。
        return 1;
    }
    if cp == 0xFEFF {
        return 0;
    }
    if in_ranges(ZERO_WIDTH_RANGES, cp) {
        return 0;
    }
    if in_ranges(WIDE_RANGES, cp) {
        return 2;
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_chars_are_zero() {
        assert_eq!(width(0), 0);
        assert_eq!(width(0x07), 0);
        assert_eq!(width(0x1B), 0);
        assert_eq!(width(0x7F), 0);
        assert_eq!(width(0x9B), 0);
    }

    #[test]
    fn ascii_and_latin_are_one() {
        assert_eq!(width(b' ' as u32), 1);
        assert_eq!(width(b'A' as u32), 1);
        assert_eq!(width(0x00AD), 1);
        assert_eq!(width(0x00E9), 1);
        assert_eq!(width(0x0416), 1);
    }

    #[test]
    fn cjk_and_emoji_are_two() {
        assert_eq!(width(0x4E2D), 2); // 中
        assert_eq!(width(0x3042), 2); // あ
        assert_eq!(width(0xFF21), 2); // Ａ
        assert_eq!(width(0x1F600), 2); // 😀
        assert_eq!(width(0x4E0A), 2); // 上（U+4E0A）
    }

    #[test]
    fn combining_and_format_are_zero() {
        assert_eq!(width(0x0301), 0); // 组合重音
        assert_eq!(width(0x200B), 0); // 零宽空格
        assert_eq!(width(0x200D), 0); // ZWJ
        assert_eq!(width(0xFE0F), 0); // 变体选择符
        assert_eq!(width(0x1160), 0); // 谚文中声
    }
}