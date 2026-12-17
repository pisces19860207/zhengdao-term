// 本文件移植自 Termux terminal-emulator 的 WcWidth.java（Apache-2.0，v0.119.0-beta.3）；
// 区间表见本文件 includes 的 wcwidth_tables.rs（由 WcWidth.java 自动转写，数值逐项一致）。
//! Unicode 15 的 wcwidth(3)：返回 0 / 1 / 2。
//! 与上游一致：不可打印/零宽返回 **0**（不是 -1），C0/C1 控制字符返回 0。

include!("wcwidth_tables.rs");

fn in_table(table: &[(u32, u32)], c: u32) -> bool {
    if c < table[0].0 {
        return false;
    }
    let mut bot = 0usize;
    let mut top = table.len() - 1;
    while top >= bot {
        let mid = (bot + top) / 2;
        if table[mid].1 < c {
            bot = mid + 1;
        } else if table[mid].0 > c {
            if mid == 0 {
                break;
            }
            top = mid - 1;
        } else {
            return true;
        }
    }
    false
}

/// 返回码点的终端显示宽度：0、1 或 2。
pub fn width(ucs: u32) -> i32 {
    if ucs == 0
        || ucs == 0x034F
        || (0x200B..=0x200F).contains(&ucs)
        || ucs == 0x2028
        || ucs == 0x2029
        || (0x202A..=0x202E).contains(&ucs)
        || (0x2060..=0x2063).contains(&ucs)
    {
        return 0;
    }
    if ucs < 32 || (0x7F..0xA0).contains(&ucs) {
        return 0;
    }
    if in_table(ZERO_WIDTH, ucs) {
        return 0;
    }
    if in_table(WIDE_EASTASIAN, ucs) {
        2
    } else {
        1
    }
}
