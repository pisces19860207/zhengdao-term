// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! `.docx` 正文提取（纯 Rust、零额外依赖）：
//! 最小 ZIP 中央目录读取（stored / deflate）→ `word/document.xml` → 流式标签扫描。
//! 与 Kotlin 侧原实现保持相同的容错与空白收敛口径；Kotlin 仅保留 JVM 回退。

use flate2::read::DeflateDecoder;
use std::io::Read;

const DOCUMENT_XML: &str = "word/document.xml";
const MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024;
const MAX_DOCX_BYTES: usize = 40 * 1024 * 1024;
/// base64 文本本身的硬上限（约 64MB）：先挡住超长输入，解码后还会再按 `MAX_DOCX_BYTES` 截断校验。
const MAX_B64_INPUT_BYTES: usize = 64 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 200_000;

fn le_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn le_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn find_eocd(b: &[u8]) -> Option<usize> {
    if b.len() < 22 {
        return None;
    }
    let min = b.len().saturating_sub(65_557);
    let mut p = b.len() - 22;
    loop {
        if b[p..p + 4] == [0x50, 0x4b, 0x05, 0x06] {
            return Some(p);
        }
        if p == min {
            return None;
        }
        p -= 1;
    }
}

fn read_document_xml(bytes: &[u8]) -> Option<String> {
    let eocd = find_eocd(bytes)?;
    let entries = le_u16(bytes, eocd + 10)? as usize;
    let cd_size = le_u32(bytes, eocd + 12)? as usize;
    let cd_offset = le_u32(bytes, eocd + 16)? as usize;
    if cd_offset.checked_add(cd_size)? > bytes.len() {
        return None;
    }
    let mut p = cd_offset;
    let cd_end = cd_offset + cd_size;
    for _ in 0..entries {
        if p + 46 > cd_end || bytes.get(p..p + 4)? != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        let method = le_u16(bytes, p + 10)?;
        let comp_size = le_u32(bytes, p + 20)? as usize;
        let name_len = le_u16(bytes, p + 28)? as usize;
        let extra_len = le_u16(bytes, p + 30)? as usize;
        let comment_len = le_u16(bytes, p + 32)? as usize;
        let local_offset = le_u32(bytes, p + 42)? as usize;
        let name = bytes.get(p + 46..p + 46 + name_len)?;
        let next = p + 46 + name_len + extra_len + comment_len;
        if name == DOCUMENT_XML.as_bytes() {
            return extract_entry(bytes, local_offset, method, comp_size);
        }
        if next <= p || next > cd_end {
            break;
        }
        p = next;
    }
    None
}

fn extract_entry(bytes: &[u8], local_offset: usize, method: u16, comp_size: usize) -> Option<String> {
    if bytes.get(local_offset..local_offset + 4)? != [0x50, 0x4b, 0x03, 0x04] {
        return None;
    }
    let name_len = le_u16(bytes, local_offset + 26)? as usize;
    let extra_len = le_u16(bytes, local_offset + 28)? as usize;
    let data_start = local_offset.checked_add(30)?.checked_add(name_len)?.checked_add(extra_len)?;
    let data_end = data_start.checked_add(comp_size)?;
    if data_end > bytes.len() || comp_size == 0 {
        return None;
    }
    let compressed = &bytes[data_start..data_end];
    let mut out = Vec::new();
    match method {
        0 => {
            if compressed.len() > MAX_ENTRY_BYTES {
                return None;
            }
            out.extend_from_slice(compressed);
        }
        8 => {
            let decoder = DeflateDecoder::new(compressed);
            let mut limited = decoder.take((MAX_ENTRY_BYTES + 1) as u64);
            limited.read_to_end(&mut out).ok()?;
            if out.len() > MAX_ENTRY_BYTES {
                return None;
            }
        }
        _ => return None,
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

fn tag_name(tag: &str) -> &str {
    let t = tag.strip_prefix('/').unwrap_or(tag);
    t.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("")
}

pub fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < s.len() {
        if b[i] != b'&' {
            // i 恒在字符边界（i += ch.len_utf8()），不满足时按损坏输入直接结束，不 panic。
            let Some(ch) = s[i..].chars().next() else { break };
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let Some(rel) = s[i..].find(';') else {
            out.push('&');
            i += 1;
            continue;
        };
        if rel > 12 {
            out.push('&');
            i += 1;
            continue;
        }
        let semi = i + rel;
        let ent = &s[i + 1..semi];
        let decoded = match ent {
            "amp" => Some("&".to_string()),
            "lt" => Some("<".to_string()),
            "gt" => Some(">".to_string()),
            "quot" => Some("\"".to_string()),
            "apos" => Some("'".to_string()),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16).ok().and_then(code_to_string)
            }
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(code_to_string),
            _ => None,
        };
        match decoded {
            Some(d) => {
                out.push_str(&d);
                i = semi + 1;
            }
            None => {
                out.push('&');
                i += 1;
            }
        }
    }
    out
}

fn code_to_string(code: u32) -> Option<String> {
    if (1..=0x10FFFF).contains(&code) {
        char::from_u32(code).map(|c| c.to_string())
    } else {
        None
    }
}

pub fn xml_to_text(xml: &str) -> String {
    let mut raw = String::new();
    let mut i = 0;
    while i < xml.len() {
        let Some(lt_rel) = xml[i..].find('<') else {
            break;
        };
        let lt = i + lt_rel;
        let Some(gt_rel) = xml[lt..].find('>') else {
            break;
        };
        let gt = lt + gt_rel;
        let tag = &xml[lt + 1..gt];
        match tag_name(tag) {
            "w:p" | "w:br" | "w:cr" => raw.push('\n'),
            "w:tab" => raw.push(' '),
            "w:t" => {
                if let Some(close_rel) = xml[gt..].find("</w:t>") {
                    let close = gt + close_rel;
                    raw.push_str(&unescape_xml(&xml[gt + 1..close]));
                    i = close + "</w:t>".len();
                    continue;
                }
            }
            _ => {}
        }
        i = gt + 1;
    }
    normalize(&raw)
}

fn normalize(s: &str) -> String {
    let unified = s.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for line in unified.split('\n') {
        let mut collapsed = String::with_capacity(line.len());
        // 直接流式折叠连续空格/制表符，不再为每行 collect 一份 Vec<char>（避免 4 倍内存放大）。
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if c == ' ' || c == '\t' {
                let mut run = 1usize;
                while matches!(chars.peek(), Some(' ' | '\t')) {
                    chars.next();
                    run += 1;
                }
                if run >= 2 {
                    collapsed.push(' ');
                } else {
                    collapsed.push(c);
                }
            } else {
                collapsed.push(c);
            }
        }
        let trimmed = collapsed.trim_end_matches(char::is_whitespace).to_string();
        lines.push(trimmed);
    }
    let mut out: Vec<&str> = Vec::new();
    let mut blank = false;
    for line in &lines {
        if line.trim().is_empty() {
            if !blank && !out.is_empty() {
                out.push("");
            }
            blank = true;
        } else {
            out.push(line.as_str());
            blank = false;
        }
    }
    let mut text = out.join("\n");
    text = text.trim_matches(char::is_whitespace).to_string();
    let count = text.chars().count();
    if count > MAX_TEXT_CHARS {
        let mut truncated: String = text.chars().take(MAX_TEXT_CHARS).collect();
        truncated.push_str("\n…（已截断）");
        truncated
    } else {
        text
    }
}

pub fn extract(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let Some(xml) = read_document_xml(bytes) else {
        return String::new();
    };
    if xml.trim().is_empty() {
        return String::new();
    }
    xml_to_text(&xml)
}

pub fn extract_file(path: &str) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("读取 docx 元数据失败: {e}"))?;
    if meta.len() > MAX_DOCX_BYTES as u64 {
        return Err("docx 文件超过 40MB 上限".to_string());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("读取 docx 失败: {e}"))?;
    Ok(extract(&bytes))
}

fn decode_b64(input: &str, max_bytes: usize) -> Option<Vec<u8>> {
    if input.len() > MAX_B64_INPUT_BYTES {
        return None;
    }
    // 预分配同时受输入长度与输出上限约束：超大输入不会先放大出一大块 Vec。
    let cap = (input.len() * 3 / 4).min(max_bytes.saturating_add(1));
    let mut out = Vec::with_capacity(cap);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for ch in input.bytes() {
        if ch == b'=' || ch.is_ascii_whitespace() {
            continue;
        }
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            let byte = ((buf >> bits) & 0xFF) as u8;
            if out.len() >= max_bytes {
                return None;
            }
            out.push(byte);
        }
    }
    Some(out)
}

pub fn dispatch(op: &str, a: Option<&str>, _b: Option<&str>, _c: Option<&str>, _d: Option<&str>) -> Option<Result<String, String>> {
    match op {
        "docx.extract_b64" => Some((|| {
            let raw = a.unwrap_or("");
            if raw.len() > MAX_B64_INPUT_BYTES {
                return Err("docx base64 输入超过上限".to_string());
            }
            let bytes = decode_b64(raw, MAX_DOCX_BYTES)
                .ok_or_else(|| "docx base64 解码失败或解码后超过 40MB 上限".to_string())?;
            Ok(extract(&bytes))
        })()),
        "docx.extract_file" => Some((|| {
            let path = a.ok_or_else(|| "docx path 为空".to_string())?;
            extract_file(path)
        })()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    fn stored_zip(name: &str, content: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let crc = crc32(content);
        let n = name.len() as u16;
        let size = content.len() as u32;
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(content);
        let cd_off = out.len() as u32;
        out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(name.as_bytes());
        let cd_size = out.len() as u32 - cd_off;
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0]);
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn xml_to_text_extracts_paragraphs_and_entities() {
        let xml = "<w:document><w:body><w:p><w:r><w:t>第一段 &amp; </w:t></w:r></w:p>\
                   <w:p><w:r><w:t>A</w:t><w:tab/><w:t>B</w:t></w:r></w:p></w:body></w:document>";
        assert_eq!(xml_to_text(xml), "第一段 &\n\nA B");
        assert_eq!(unescape_xml("&#20013;&#x41;"), "中A");
    }

    fn deflated_zip(name: &str, content: &[u8]) -> Vec<u8> {
        use flate2::write::DeflateEncoder;
        use flate2::Compression;
        use std::io::Write;
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(content).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut out = Vec::new();
        let crc = crc32(content);
        let n = name.len() as u16;
        let csize = compressed.len() as u32;
        let usize = content.len() as u32;
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&csize.to_le_bytes());
        out.extend_from_slice(&usize.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&compressed);
        let cd_off = out.len() as u32;
        out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&csize.to_le_bytes());
        out.extend_from_slice(&usize.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(name.as_bytes());
        let cd_size = out.len() as u32 - cd_off;
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0]);
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn extracts_document_xml_from_stored_zip() {
        let xml = b"<w:document><w:p><w:r><w:t>hello</w:t></w:r></w:p></w:document>";
        let zip = stored_zip("word/document.xml", xml);
        assert_eq!(extract(&zip), "hello");
        assert_eq!(extract(b"garbage"), "");
        let deflated = deflated_zip("word/document.xml", xml);
        assert_eq!(extract(&deflated), "hello");
    }

    #[test]
    fn base64_decodes_standard_payload() {
        assert_eq!(decode_b64("aGVsbG8=", MAX_DOCX_BYTES).unwrap(), b"hello");
        assert!(decode_b64("!!", MAX_DOCX_BYTES).is_none());
        // 解码输出超过上限必须拒绝（9 字节 payload，上限 8）。
        let nine = "QUFB".repeat(3);
        assert!(decode_b64(&nine, 8).is_none());
        assert_eq!(decode_b64(&nine, 9).unwrap().len(), 9);
        // 40MB 文档对应的 base64 文本必须落在输入上限内。
        assert!(MAX_B64_INPUT_BYTES >= (MAX_DOCX_BYTES / 3 + 1) * 4);
    }

    #[test]
    fn normalize_collapses_whitespace_runs_without_char_vec() {
        assert_eq!(normalize("a  b\t\tc"), "a b c");
        assert_eq!(normalize("a b\tc"), "a b\tc");
        assert_eq!(normalize("  a\t \n\nb  "), "a\n\nb");
        assert_eq!(normalize("中文  测试\t表"), "中文 测试\t表");
    }
}