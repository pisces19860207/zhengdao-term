// 独立开发声明：本文件为本项目原创，按 xterm `XTGETTCAP` 约定与 ncurses `xterm-256color`
// 公开的 terminfo 能力值（事实数据）编写，不含任何第三方源码的拷贝。
//! DCS `+q`（XTGETTCAP）termcap/terminfo 查询应答。

/// 十六进制解码（XTGETTCAP 查询名以十六进制 ASCII 传输）。
fn hex_decode(bytes: &[u8]) -> Option<Vec<u8>> {
    fn nibble(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    if bytes.is_empty() || bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks(2) {
        out.push((nibble(pair[0])? << 4) | nibble(pair[1])?);
    }
    Some(out)
}

/// 十六进制编码为小写。
fn hex_encode(bytes: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize]);
        out.push(HEX[(b & 0x0F) as usize]);
    }
    out
}

/// 查询单个能力名，返回其字节值（`None` 表示不认识）。
fn lookup(name: &str, columns: usize, rows: usize) -> Option<Vec<u8>> {
    let value: Vec<u8> = match name {
        // 终端标识与尺寸（动态值）
        "TN" => b"xterm-256color".to_vec(),
        "co" | "cols" => columns.to_string().into_bytes(),
        "li" | "lines" => rows.to_string().into_bytes(),
        "colors" => b"256".to_vec(),
        "RGB" => b"8/8/8".to_vec(),
        // 光标键（xterm-256color 的 terminfo：应用模式序列）
        "kcuu1" => b"\x1bOA".to_vec(),
        "kcud1" => b"\x1bOB".to_vec(),
        "kcuf1" => b"\x1bOC".to_vec(),
        "kcub1" => b"\x1bOD".to_vec(),
        "khome" => b"\x1bOH".to_vec(),
        "kend" => b"\x1bOF".to_vec(),
        // 功能键 F1..F12
        "kf1" => b"\x1bOP".to_vec(),
        "kf2" => b"\x1bOQ".to_vec(),
        "kf3" => b"\x1bOR".to_vec(),
        "kf4" => b"\x1bOS".to_vec(),
        "kf5" => b"\x1b[15~".to_vec(),
        "kf6" => b"\x1b[17~".to_vec(),
        "kf7" => b"\x1b[18~".to_vec(),
        "kf8" => b"\x1b[19~".to_vec(),
        "kf9" => b"\x1b[20~".to_vec(),
        "kf10" => b"\x1b[21~".to_vec(),
        "kf11" => b"\x1b[23~".to_vec(),
        "kf12" => b"\x1b[24~".to_vec(),
        // 编辑与翻页键
        "kpp" => b"\x1b[5~".to_vec(),
        "knp" => b"\x1b[6~".to_vec(),
        "kich1" => b"\x1b[2~".to_vec(),
        "kdch1" => b"\x1b[3~".to_vec(),
        "kbs" => vec![0x7F],
        "kht" | "kcbt" => b"\x1b[Z".to_vec(),
        "kb" => vec![0x7F],
        "kB" => b"\x1b[Z".to_vec(),
        _ => return None,
    };
    Some(value)
}

/// 处理一条 DCS 字符串。若它是 `+q`（XTGETTCAP）查询，返回要写回给子进程的应答字节；
/// 其它 DCS 一律忽略（返回 `None`）。
pub fn handle_dcs(data: &[u8], columns: usize, rows: usize) -> Option<Vec<u8>> {
    let query = data.strip_prefix(b"+q")?;
    let mut response = Vec::new();
    for raw_name in query.split(|&b| b == b';') {
        if raw_name.is_empty() {
            continue;
        }
        // 名称为十六进制编码的 ASCII；解码失败（或非 ASCII）时按「不认识」应答。
        let decoded = hex_decode(raw_name).filter(|d| d.iter().all(|b| b.is_ascii_graphic()));
        match decoded
            .as_deref()
            .and_then(|d| std::str::from_utf8(d).ok())
            .and_then(|name| lookup(name, columns, rows))
        {
            Some(value) => {
                response.extend_from_slice(b"\x1bP1+r");
                response.extend_from_slice(raw_name);
                response.push(b'=');
                response.extend_from_slice(&hex_encode(&value));
                response.extend_from_slice(b"\x1b\\");
            }
            None => {
                response.extend_from_slice(b"\x1bP0+r");
                response.extend_from_slice(raw_name);
                response.extend_from_slice(b"\x1b\\");
            }
        }
    }
    if response.is_empty() {
        None
    } else {
        Some(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminfo_name_and_size_queries() {
        // "TN" = 544e, "co" = 636f
        let out = handle_dcs(b"+q544e;636f", 120, 40).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1bP1+r544e=787465726d2d323536636f6c6f72\x1b\\"));
        assert!(text.contains(&format!(
            "\x1bP1+r636f={}\x1b\\",
            hex_encode(b"120").iter().map(|&b| b as char).collect::<String>()
        )));
    }

    #[test]
    fn unknown_capability_reports_failure() {
        let out = handle_dcs(b"+q9999", 80, 24).unwrap();
        assert_eq!(out, b"\x1bP0+r9999\x1b\\");
    }

    #[test]
    fn non_query_dcs_ignored() {
        assert!(handle_dcs(b"$q\"p\x1b\\", 80, 24).is_none());
        assert!(handle_dcs(b"+qzz", 80, 24).is_some()); // 非法十六进制 → 0+r
    }
}