// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! JNI 输入预算的纯逻辑部分（不依赖 JNIEnv，可在任意宿主上跑单测）。
//! 字符串数组输入：元素数、单字符串字节数、累计字节数三层上限。

/// 字符串数组最多允许的元素数（分配/循环前检查）。
pub const MAX_ARRAY_ELEMENTS: usize = 4096;
/// 单个字符串最大 UTF-8 字节数。
pub const MAX_STRING_BYTES: usize = 1024 * 1024;
/// 整个字符串数组所有元素累计最大 UTF-8 字节数。
pub const MAX_ARRAY_TOTAL_BYTES: usize = 8 * 1024 * 1024;
/// 字节数组输入上限（nativeSha256Hex / nativeVerifyEd25519 等入口）。
pub const MAX_BYTE_ARRAY_BYTES: usize = 64 * 1024 * 1024;

pub fn check_array_len(len: usize) -> Result<(), String> {
    if len > MAX_ARRAY_ELEMENTS {
        return Err(format!(
            "字符串数组元素数 {len} 超过上限 {MAX_ARRAY_ELEMENTS}"
        ));
    }
    Ok(())
}

/// 核对并计入单个字符串的字节预算；拒绝时不修改 `total`。
pub fn account_string(total: &mut usize, s: &str) -> Result<(), String> {
    if s.len() > MAX_STRING_BYTES {
        return Err(format!(
            "字符串长度 {} 字节超过上限 {MAX_STRING_BYTES}",
            s.len()
        ));
    }
    let next = total
        .checked_add(s.len())
        .ok_or_else(|| "字符串数组累计字节数溢出".to_string())?;
    if next > MAX_ARRAY_TOTAL_BYTES {
        return Err(format!(
            "字符串数组累计 {next} 字节超过上限 {MAX_ARRAY_TOTAL_BYTES}"
        ));
    }
    *total = next;
    Ok(())
}

/// 初始预分配上限：按真实长度逐项读取，但一次性预分配不超过元素数上限。
pub fn initial_array_capacity(len: i32) -> usize {
    len.max(0).min(MAX_ARRAY_ELEMENTS as i32) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_array_capacity_is_bounded() {
        assert_eq!(initial_array_capacity(-1), 0);
        assert_eq!(initial_array_capacity(10), 10);
        assert_eq!(initial_array_capacity(4096), 4096);
        assert_eq!(initial_array_capacity(i32::MAX), MAX_ARRAY_ELEMENTS);
    }

    #[test]
    fn array_element_budget_accepts_4096_and_rejects_4097() {
        assert!(check_array_len(0).is_ok());
        assert!(check_array_len(MAX_ARRAY_ELEMENTS).is_ok());
        let err = check_array_len(MAX_ARRAY_ELEMENTS + 1).unwrap_err();
        assert!(err.contains("超过上限"), "{err}");
    }

    #[test]
    fn single_string_over_budget_is_rejected() {
        let mut total = 0usize;
        let ok = "a".repeat(MAX_STRING_BYTES);
        assert!(account_string(&mut total, &ok).is_ok());
        assert_eq!(total, MAX_STRING_BYTES);
        let mut rejected_total = 0usize;
        let too_long = "a".repeat(MAX_STRING_BYTES + 1);
        let err = account_string(&mut rejected_total, &too_long).unwrap_err();
        assert!(err.contains("超过上限"), "{err}");
        assert_eq!(rejected_total, 0, "拒绝时不得记入累计");
    }

    #[test]
    fn cumulative_short_strings_are_bounded_by_total_budget() {
        let mut total = 0usize;
        let chunk = "b".repeat(1024 * 1024);
        for _ in 0..(MAX_ARRAY_TOTAL_BYTES / chunk.len()) {
            account_string(&mut total, &chunk).unwrap();
        }
        assert_eq!(total, MAX_ARRAY_TOTAL_BYTES);
        // 已到上限，再短的一个字节也必须拒绝，且总计数不变。
        let err = account_string(&mut total, "x").unwrap_err();
        assert!(err.contains("累计"), "{err}");
        assert_eq!(total, MAX_ARRAY_TOTAL_BYTES);
    }
}
