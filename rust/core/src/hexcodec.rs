// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 第一方十六进制编解码（替换 `hex` crate）。
//! 只做本项目用到的两件事：小写编码与严格解码（奇数长度 / 非十六进制字符返回 `Err`）。

/// 字节切片 → 小写十六进制字符串（每字节固定两位）。
pub fn encode(bytes: impl AsRef<[u8]>) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let bytes = bytes.as_ref();
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 0x0f) as usize] as char);
    }
    out
}

fn nibble(b: u8) -> Result<u8, &'static str> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err("非法十六进制字符"),
    }
}

/// 十六进制文本（ASCII 字节）→ 字节串；长度为奇数或含非法字符返回 `Err`。
pub fn decode(input: impl AsRef<[u8]>) -> Result<Vec<u8>, &'static str> {
    let input = input.as_ref();
    if input.len() % 2 != 0 {
        return Err("十六进制长度为奇数");
    }
    let mut out = Vec::with_capacity(input.len() / 2);
    for pair in input.chunks_exact(2) {
        let hi = nibble(pair[0])?;
        let lo = nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 编码小写且严格解码往返() {
        let data = [0x00u8, 0x0f, 0x10, 0xa5, 0xff];
        let text = encode(&data);
        assert_eq!(text, "000f10a5ff");
        assert_eq!(decode(text.as_bytes()).unwrap(), data);
        assert_eq!(decode("00FF").unwrap(), [0x00, 0xff]);
        assert!(decode("0").is_err());
        assert!(decode("zz").is_err());
    }
}