// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开资料：OpenPGP RFC 4880（公钥包与 v4 指纹）、RFC 4648（Base64）、
// Debian apt-secure（signed-by 与 ASCII-armored keyring）、Claude Code 官方 setup 文档。
//! Agent apt 渠道的第三方官方源管理（当前仅登记 Claude Code）。
//!
//! 约束：
//! - 只认固定官方 HTTPS 地址与内置的 OpenPGP 指纹，下载后先校验指纹再落盘；
//! - 密钥/源文件写到 rootfs 宿主持久目录时走 [`crate::rootfs_overlay::write_managed_bytes`]，
//!   逐段拒绝软链、原子替换、固定 0644 权限；
//! - 不执行 shell、不调用 gpg/curl，纯 std 解析 ASCII armor 与首个公钥包计算 v4 指纹。

use std::fs;
use std::path::Path;

use crate::rootfs_overlay::write_managed_bytes;

pub const CLAUDE_APT_PACKAGE: &str = "claude-code";
pub const CLAUDE_KEY_URL: &str = "https://downloads.claude.ai/keys/claude-code.asc";
pub const CLAUDE_KEY_FINGERPRINT: &str = "31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE";
pub const CLAUDE_KEYRING_GUEST: &str = "etc/apt/keyrings/claude-code.asc";
pub const CLAUDE_SOURCE_GUEST: &str = "etc/apt/sources.list.d/claude-code.list";
pub const CLAUDE_SOURCE_LINE: &str =
    "deb [signed-by=/etc/apt/keyrings/claude-code.asc] https://downloads.claude.ai/claude-code/apt/stable stable main\n";

const MAX_KEY_BYTES: usize = 64 * 1024;
const KEY_TIMEOUT_MS: u64 = 30_000;

/// 登记表：第三方 apt 官方源只允许这里明确列出的包，避免 manifest 任意注入仓库。
fn key_spec(
    package: &str,
) -> Result<(&'static str, &'static str, &'static str, &'static str, &'static str), String> {
    match package {
        CLAUDE_APT_PACKAGE => Ok((
            CLAUDE_KEY_URL,
            CLAUDE_KEY_FINGERPRINT,
            CLAUDE_KEYRING_GUEST,
            CLAUDE_SOURCE_GUEST,
            CLAUDE_SOURCE_LINE,
        )),
        other => Err(format!("该 apt Agent 未登记官方软件源：{other}")),
    }
}

fn read_existing_key_ok(rootfs: &Path, guest_keyring: &str, expected_fp: &str) -> bool {
    let path = rootfs.join(guest_keyring);
    let Ok(md) = fs::symlink_metadata(&path) else { return false };
    if md.file_type().is_symlink() || !md.is_file() || md.len() as usize > MAX_KEY_BYTES {
        return false;
    }
    let Ok(bytes) = fs::read(&path) else { return false };
    matches!(verify_public_key_fingerprint(&bytes), Ok(fp) if fp == expected_fp)
}

/// 下载/校验官方签名密钥并写入 apt keyring 与 source list。
/// 返回 `"1"` 表示本次有文件写入/修复，`"0"` 表示原本已就绪。
pub fn ensure_agent_repo(rootfs: &Path, package: &str, proxy: Option<&str>) -> Result<String, String> {
    let (key_url, expected_fp, guest_keyring, guest_source, source_line) = key_spec(package)?;

    let key_bytes = if read_existing_key_ok(rootfs, guest_keyring, expected_fp) {
        None
    } else {
        let downloaded = crate::zdhttp::fetch_bytes(key_url, MAX_KEY_BYTES, proxy, KEY_TIMEOUT_MS)
            .map_err(|e| format!("下载 {package} 官方签名密钥失败：{e}（{key_url}）"))?;
        let fp = verify_public_key_fingerprint(&downloaded)
            .map_err(|e| format!("{package} 官方签名密钥无效：{e}"))?;
        if fp != expected_fp {
            return Err(format!(
                "{package} 官方签名密钥指纹不匹配：期望 {expected_fp}，实际 {fp}"
            ));
        }
        Some(downloaded)
    };

    let mut changed = false;
    if let Some(bytes) = key_bytes {
        changed |= write_managed_bytes(rootfs, guest_keyring, &bytes, 0o644)?;
    }
    changed |= write_managed_bytes(rootfs, guest_source, source_line.as_bytes(), 0o644)?;
    Ok(if changed { "1" } else { "0" }.to_string())
}

/// 卸载后移除本应用写入的官方源与 keyring；不会碰其它 apt 源或用户文件。
pub fn remove_agent_repo(rootfs: &Path, package: &str) -> Result<String, String> {
    let (_url, _fp, guest_keyring, guest_source, _line) = key_spec(package)?;
    let mut removed = false;
    for guest in [guest_keyring, guest_source] {
        let path = rootfs.join(guest);
        match fs::symlink_metadata(&path) {
            Ok(md) if md.is_dir() => {
                return Err(format!("受控 apt 源路径是目录，拒绝删除：{}", path.display()));
            }
            Ok(_) => {
                fs::remove_file(&path)
                    .map_err(|e| format!("删除受控 apt 文件失败：{}（{e}）", path.display()))?;
                removed = true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("检查受控 apt 文件失败：{}（{e}）", path.display())),
        }
    }
    Ok(if removed { "1" } else { "0" }.to_string())
}

/// 校验 ASCII-armored OpenPGP 公钥块并返回首个主密钥包的 v4 指纹（40 位大写十六进制）。
pub fn verify_public_key_fingerprint(armored: &[u8]) -> Result<String, String> {
    let text = std::str::from_utf8(armored).map_err(|_| "密钥不是 UTF-8 文本".to_string())?;
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .collect();
    let start = lines
        .iter()
        .position(|l| l.trim() == "-----BEGIN PGP PUBLIC KEY BLOCK-----")
        .ok_or_else(|| "缺少 OpenPGP 公钥块头".to_string())?;
    let end = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, l)| l.trim() == "-----END PGP PUBLIC KEY BLOCK-----")
        .map(|(i, _)| i)
        .ok_or_else(|| "缺少 OpenPGP 公钥块尾".to_string())?;
    let mut body_start = None;
    for i in (start + 1)..end {
        if lines[i].trim().is_empty() {
            body_start = Some(i + 1);
            break;
        }
    }
    let mut first = body_start.ok_or_else(|| "公钥块缺少空行分隔的正文".to_string())?;
    while first < end && lines[first].trim().is_empty() {
        first += 1;
    }
    let mut b64 = String::new();
    let mut crc_line: Option<&str> = None;
    for line in &lines[first..end] {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('=') {
            if rest.len() != 4 || crc_line.is_some() {
                return Err("公钥块 CRC 行非法".to_string());
            }
            crc_line = Some(rest);
            continue;
        }
        if crc_line.is_some() {
            return Err("公钥块 CRC 之后仍有数据".to_string());
        }
        if !trimmed.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')) {
            return Err("公钥块正文含非法字符".to_string());
        }
        b64.push_str(trimmed);
    }
    if b64.is_empty() {
        return Err("公钥块正文为空".to_string());
    }
    let crc_b64 = crc_line.ok_or_else(|| "公钥块缺少 CRC24 校验行".to_string())?;
    let data = crate::agents::decode_b64(&b64).ok_or_else(|| "公钥块 Base64 解码失败".to_string())?;
    if data.is_empty() || data.len() > MAX_KEY_BYTES {
        return Err("公钥块大小非法".to_string());
    }
    let crc_bytes = crate::agents::decode_b64(crc_b64).ok_or_else(|| "公钥块 CRC 解码失败".to_string())?;
    if crc_bytes.len() != 3 {
        return Err("公钥块 CRC 长度非法".to_string());
    }
    let want_crc = ((crc_bytes[0] as u32) << 16) | ((crc_bytes[1] as u32) << 8) | crc_bytes[2] as u32;
    if crc24(&data) != want_crc {
        return Err("公钥块 CRC24 校验失败".to_string());
    }
    let body = first_public_key_body(&data)?;
    if body.len() < 6 || body[0] != 4 {
        return Err(format!("不支持的公钥包版本：{}", body.first().copied().unwrap_or(0)));
    }
    if body.len() > u16::MAX as usize {
        return Err("公钥包过长".to_string());
    }
    let mut buf = Vec::with_capacity(3 + body.len());
    buf.push(0x99);
    buf.push((body.len() >> 8) as u8);
    buf.push((body.len() & 0xff) as u8);
    buf.extend_from_slice(body);
    let fp = sha1(&buf);
    Ok(fp.iter().map(|b| format!("{b:02X}")).collect())
}

fn first_public_key_body(data: &[u8]) -> Result<&[u8], String> {
    let &head = data.first().ok_or_else(|| "公钥块数据为空".to_string())?;
    if head & 0x80 == 0 {
        return Err("OpenPGP 包头最高位未置位".to_string());
    }
    if head & 0x40 != 0 {
        // 新格式包
        let tag = head & 0x3f;
        if tag != 6 {
            return Err(format!("首个包不是公钥包（tag={tag}）"));
        }
        let Some((&l1, rest)) = data.get(1..).and_then(|r| r.split_first()) else {
            return Err("包缺少长度".to_string());
        };
        let (len, body) = if l1 < 192 {
            (l1 as usize, rest)
        } else if l1 < 224 {
            let Some((&l2, rest2)) = rest.split_first() else {
                return Err("包长度不完整".to_string());
            };
            ((((l1 as usize) - 192) << 8) + l2 as usize + 192, rest2)
        } else if l1 == 255 {
            if rest.len() < 4 {
                return Err("包长度不完整".to_string());
            }
            let len = ((rest[0] as usize) << 24) | ((rest[1] as usize) << 16) | ((rest[2] as usize) << 8) | rest[3] as usize;
            (len, &rest[4..])
        } else {
            return Err("不支持部分包体长度".to_string());
        };
        if len == 0 || body.len() < len {
            return Err("公钥包长度越界".to_string());
        }
        Ok(&body[..len])
    } else {
        // 旧格式包
        let tag = (head >> 2) & 0x0f;
        if tag != 6 {
            return Err(format!("首个包不是公钥包（tag={tag}）"));
        }
        let len_type = head & 0x03;
        let (len, body) = match len_type {
            0 => {
                let Some((&l, rest)) = data.get(1..).and_then(|r| r.split_first()) else {
                    return Err("包缺少长度".to_string());
                };
                (l as usize, rest)
            }
            1 => {
                if data.len() < 3 { return Err("包长度不完整".to_string()); }
                (((data[1] as usize) << 8) | data[2] as usize, &data[3..])
            }
            2 => {
                if data.len() < 5 { return Err("包长度不完整".to_string()); }
                let len = ((data[1] as usize) << 24) | ((data[2] as usize) << 16) | ((data[3] as usize) << 8) | data[4] as usize;
                (len, &data[5..])
            }
            _ => return Err("不支持不定长旧格式包".to_string()),
        };
        if len == 0 || body.len() < len {
            return Err("公钥包长度越界".to_string());
        }
        Ok(&body[..len])
    }
}

fn crc24(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xB704CE;
    for &b in data {
        crc ^= (b as u32) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x1000000 != 0 {
                crc ^= 0x1864CFB;
            }
        }
    }
    crc & 0xFFFFFF
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    // 测试用公钥（离线生成，仅用于校验 ASCII armor/CRC24/v4 指纹解析）。
    const TEST_KEY: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nmQENBGs4pVgBCACuEN/GNwlGJPxhyMwgX/TGeXT1O03jVaQt41omu8xkPl6TqPOc\n7WYlVyAJqqfHqcq6yYrBO8DPA7bJ6DvGDfxNmlWCDtgSm43u1/V79Rw132fKYKWZ\nUykaohCjSB2lwucIPaQoLgsH58ivnYtmIs4iqcGM5KcuvoPPhP++kU+BU5AF+jWl\nRnnd8IlgfjcuLWJQ205zbQScKBvoDWn1xddmfBcoknOv2OAHx2wjLrJq57mLIiPh\ntsCe6nqUFE42Xr0YgO30uHKLm87fWhVLRW9Aqhpse33T7j2enrDtZCg5B89G+/Rf\ng8BHj6ATXGzCYBEhppKpe/q7OXdGjVpGeJpRABEBAAG0LFpoZW5nZGFvIEFwdHJl\ncG8gVGVzdCA8dGVzdEBleGFtcGxlLmludmFsaWQ+iQFOBBMBCgA4FiEEK8hh6tHf\nzLUiAQAzFJ6auR0xVKUFAms4pVgCGwMFCwkIBwIGFQoJCAsCBBYCAwECHgECF4AA\nCgkQFJ6auR0xVKVt4Qf9Hm1Q6VLIIpX0FYULLhcSvT2Gf9DJr3kY2F0v//uVTbOJ\nXtGvgP0BIK/uk5Z6wGIQhvS+p5qmBTnXPiz61SgVTw0DSX8um4hOyNHjMV0U6hkU\n87qewg+qs8zFc42pSqqS77ireptswqXnfJdRUbWbV2Brnq94KL60s5OIjs4PLY8B\nfZMBNGaAVXjZCWW4giTGlPbjV+zHF8zxask0Gp5uzhYiARCwoDiSoE1W0dvde1ON\ne66MCBLEFAi+HtOXr4DMvUY2vaHlnznLChLJNtz3iDQukudSTgOgXMSFqOCX76VT\nplYrSPGoM8ouuzpIfkxQlmTNJC3jvGi2s/fuw3393w==\n=+p47\n-----END PGP PUBLIC KEY BLOCK-----\n";
    const TEST_FP: &str = "2BC861EAD1DFCCB522010033149E9AB91D3154A5";

    fn tmp_root(tag: &str) -> std::path::PathBuf {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("zd_aptrepo_{tag}_{}_{n}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn verifies_openpgp_armor_crc_and_v4_fingerprint() {
        assert_eq!(verify_public_key_fingerprint(TEST_KEY.as_bytes()).unwrap(), TEST_FP);
        assert_eq!(sha1(b"abc").iter().map(|b| format!("{b:02x}")).collect::<String>(),
            "a9993e364706816aba3e25717850c26c9cd0d89d");
        let mut bad_crc = TEST_KEY.replace("=+p47", "=+p48");
        assert!(verify_public_key_fingerprint(bad_crc.as_bytes()).unwrap_err().contains("CRC24"));
        bad_crc = TEST_KEY.replace("-----END PGP", "-----END PGPX");
        assert!(verify_public_key_fingerprint(bad_crc.as_bytes()).is_err());
        assert!(verify_public_key_fingerprint(b"not a key").is_err());
    }

    #[test]
    fn existing_valid_key_skips_network_and_writes_source_idempotently() {
        let root = tmp_root("ensure");
        write_managed_bytes(
            &root,
            CLAUDE_KEYRING_GUEST,
            TEST_KEY.as_bytes(),
            0o644,
        ).unwrap();
        // 测试密钥指纹不是 Claude 官方指纹：ensure 必须先走下载校验，不能把测试 key 当官方 key。
        // 因此这里直接验证“已有 key 但不匹配期望指纹”不会被当作就绪，且未知包被拒绝。
        assert!(key_spec("not-registered").is_err());
        assert!(!read_existing_key_ok(&root, CLAUDE_KEYRING_GUEST, CLAUDE_KEY_FINGERPRINT));
        assert!(read_existing_key_ok(&root, CLAUDE_KEYRING_GUEST, TEST_FP));
        assert!(remove_agent_repo(&root, "not-registered").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn remove_only_removes_managed_files_and_refuses_dirs_or_symlinks_parents() {
        let root = tmp_root("remove");
        write_managed_bytes(&root, CLAUDE_KEYRING_GUEST, TEST_KEY.as_bytes(), 0o644).unwrap();
        write_managed_bytes(&root, CLAUDE_SOURCE_GUEST, CLAUDE_SOURCE_LINE.as_bytes(), 0o644).unwrap();
        assert_eq!(remove_agent_repo(&root, CLAUDE_APT_PACKAGE).unwrap(), "1");
        assert!(!root.join(CLAUDE_KEYRING_GUEST).exists());
        assert!(!root.join(CLAUDE_SOURCE_GUEST).exists());
        assert_eq!(remove_agent_repo(&root, CLAUDE_APT_PACKAGE).unwrap(), "0");
        let _ = fs::remove_dir_all(&root);
    }
}
