// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 纯逻辑层：winsize 编码与 waitpid 状态解码（按 POSIX `struct winsize` / `waitpid` 语义）。
//!
//! 终端视图的可见行/列、`[Process completed (code N)]` 的退出码文案都依赖它们。

/// 由行列数 + 单元格像素尺寸算出 `struct winsize` 四个字段。
///
/// 与 POSIX C 的 `struct winsize sz = { rows, cols, (unsigned short)(cols * cell_width),
/// (unsigned short)(rows * cell_height) };` 等价：乘积用 i32 计算后**截断**成 u16
/// （不是 saturating——真实终端尺寸不会溢出，但保持与 C 相同的截断行为便于对拍）。
pub fn encode(rows: i32, cols: i32, cell_width: i32, cell_height: i32) -> (u16, u16, u16, u16) {
    // 行列与单元格尺寸统一先钳到非负：负数输入下行列 0、像素也必须 0，不能出现
    // cols=-2 × cell=8 → wrapping_mul 变成 65520 的自相矛盾结果。
    let row = (rows.max(0) as u32 & 0xFFFF) as u16;
    let col = (cols.max(0) as u32 & 0xFFFF) as u16;
    let xpixel = cols.max(0).wrapping_mul(cell_width.max(0)) as u16;
    let ypixel = rows.max(0).wrapping_mul(cell_height.max(0)) as u16;
    (row, col, xpixel, ypixel)
}

/// `waitpid` 失败（ECHILD/EINVAL 等）时的返回值：与退出码 0..=255、负信号号都不冲突。
pub const WAIT_FAILED: i32 = i32::MIN;

/// `waitpid` 的 raw status → JNI `waitFor` 的返回值。
///
/// - 正常退出：`WIFEXITED` → 退出码（0..=255）
/// - 被信号杀：`WIFSIGNALED` → 负的信号号（-1..=-64）
/// - 其他（stopped/continued 等）：0（与 C 的 else 分支一致）
///
/// 按 POSIX 宏定义自行解码（不依赖 libc 的平台 cfg）：
/// `WIFEXITED(s) = (s & 0x7f) == 0`，`WIFSIGNALED(s) = ((s & 0x7f) + 1) >> 1 > 0`。
pub fn decode_wait_status(status: i32) -> i32 {
    let low = status & 0x7f;
    if low == 0 {
        // WIFEXITED → WEXITSTATUS = (status >> 8) & 0xff
        (status >> 8) & 0xff
    } else if ((low + 1) as i8 >> 1) > 0 {
        // WIFSIGNALED：POSIX 宏是 `(signed char)((s & 0x7f) + 1) >> 1 > 0`；
        // 0x7f（stopped）会溢出成 -128 → -64，不算 signaled。
        -low
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winsize_basic_encoding() {
        assert_eq!(encode(24, 80, 8, 16), (24, 80, 640, 384));
        assert_eq!(encode(49, 31, 20, 40), (49, 31, 620, 1960));
        assert_eq!(encode(0, 0, 10, 10), (0, 0, 0, 0));
        // 负数与 0 钳制一致：像素不能变成 655xx
        assert_eq!(encode(-2, -2, 8, 16), (0, 0, 0, 0));
        assert_eq!(encode(24, 80, -8, -16), (24, 80, 0, 0));
    }

    #[test]
    fn winsize_pixel_product_truncates_like_c_u16_cast() {
        // 300 * 300 = 90000 → u16 截断 = 90000 - 65536 = 24464
        assert_eq!(encode(300, 300, 300, 300).2, 24464);
        assert_eq!(encode(300, 300, 300, 300).3, 24464);
    }

    #[test]
    fn wait_status_exited() {
        assert_eq!(decode_wait_status(0 << 8), 0);
        assert_eq!(decode_wait_status(1 << 8), 1);
        assert_eq!(decode_wait_status(42 << 8), 42);
        assert_eq!(decode_wait_status(255 << 8), 255);
    }

    #[test]
    fn wait_status_signaled() {
        assert_eq!(decode_wait_status(9), -9); // SIGKILL
        assert_eq!(decode_wait_status(15), -15); // SIGTERM
        assert_eq!(decode_wait_status(2), -2); // SIGINT
    }

    #[test]
    fn wait_status_stopped_or_other_is_zero() {
        // 0x7f = stopped (WIFSTOPPED): low=0x7f → ((low+1)>>1)=0x40>0? 
        // 注意：WIFSTOPPED 用 0x7f 判定，((0x7f+1)>>1)=0x40 非零 —— POSIX 用 WIFSTOPPED 先判。
        // C 的 else 分支本来就只在非 exited/signaled 时返回 0；这里按 C 宏顺序对齐：
        // 0x7f 在 WIFSIGNALED 也为假（(0x7f & 0x7f) == 0x7f，WIFSIGNALED 定义 (s&0x7f)+1>>1 >0 仅当 low!=0x7f）。
        assert_eq!(decode_wait_status(0x7f), 0); // stopped
        assert_eq!(decode_wait_status((5 << 8) | 0x7f), 0);
        // waitpid 失败哨兵不与退出码 0..=255 / 负信号号冲突
        assert_eq!(WAIT_FAILED, i32::MIN);
    }
}
