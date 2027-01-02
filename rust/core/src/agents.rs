// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 第 24/25 项：Agent 清单（`rootfs/agents.json`）的抓取、验签与解析收归 Rust。
//!
//! - `agents.fetch_verified`：按 Contents API → raw.githubusercontent → jsDelivr 顺序拉取
//!   `agents.json` 与 `.sig`，用 APK 内置公钥做 Ed25519 验签；返回验签通过的正文。
//! - `agents.parse`：把清单正文解析成规范 JSON 数组（字段清洗、id/包名白名单、渠道校验），
//!   Kotlin 只负责把返回的规范字段装进 `Entry` 数据模型。
//! - `agents.parse_manifest`：单元测试/纯逻辑入口。

use crate::ed25519;
use crate::zdhttp as http;
use crate::json::json_escape;
use crate::providerstore::{parse_json, J};

fn obj_get<'a>(v: &'a J, key: &str) -> Option<&'a J> {
    match v {
        J::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, x)| x),
        _ => None,
    }
}

fn jstr(v: Option<&J>) -> String {
    match v {
        Some(J::Str(s)) => s.clone(),
        Some(J::Num(_)) | Some(J::Bool(_)) => String::new(),
        _ => String::new(),
    }
}

fn jarr(v: Option<&J>) -> Vec<String> {
    match v {
        Some(J::Arr(items)) => items
            .iter()
            .filter_map(|x| match x {
                J::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn safe_id(id: &str) -> bool {
    let b = id.as_bytes();
    if b.is_empty() || b.len() > 64 {
        return false;
    }
    let first = b[0];
    if !(first.is_ascii_alphanumeric()) {
        return false;
    }
    b[1..]
        .iter()
        .all(|c| c.is_ascii_alphanumeric() || *c == b'.' || *c == b'_' || *c == b'-')
}

fn safe_npm(pkg: &str) -> bool {
    if pkg.is_empty() || pkg.len() > 128 || pkg.contains("..") {
        return false;
    }
    let mut chars = pkg.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return false,
    };
    if first == '@' {
        let second = match chars.next() {
            Some(c) => c,
            None => return false,
        };
        if !second.is_ascii_alphanumeric() {
            return false;
        }
    } else if !first.is_ascii_alphanumeric() {
        return false;
    }
    pkg.chars()
        .enumerate()
        .all(|(i, c)| {
            c == '@' && i == 0
                || c.is_ascii_alphanumeric()
                || c == '.'
                || c == '_'
                || c == '/'
                || c == '-'
        })
}

fn safe_apt(pkg: &str) -> bool {
    let b = pkg.as_bytes();
    if b.len() < 2 {
        return false;
    }
    if !b[0].is_ascii_lowercase() && !b[0].is_ascii_digit() {
        return false;
    }
    b[1..]
        .iter()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'+' | b'.' | b'-'))
}

fn safe_sha(s: &str) -> Option<String> {
    let low = s.to_ascii_lowercase();
    if low.len() == 64 && low.bytes().all(|c| c.is_ascii_hexdigit()) {
        Some(low)
    } else {
        None
    }
}

fn path_list(v: Option<&J>) -> Vec<String> {
    jarr(v)
        .into_iter()
        .filter(|s| s.starts_with('/') && !s.contains(".."))
        .collect()
}

fn json_str_field(out: &mut String, key: &str, value: &str, first: &mut bool) {
    if !*first {
        out.push(',');
    }
    *first = false;
    out.push('"');
    out.push_str(key);
    out.push_str("\":\"");
    out.push_str(&json_escape(value));
    out.push('"');
}

fn json_opt_field(out: &mut String, key: &str, value: Option<&str>, first: &mut bool) {
    if !*first {
        out.push(',');
    }
    *first = false;
    out.push('"');
    out.push_str(key);
    out.push_str("\":");
    match value {
        Some(s) => {
            out.push('"');
            out.push_str(&json_escape(s));
            out.push('"');
        }
        None => out.push_str("null"),
    }
}

fn json_array_field(out: &mut String, key: &str, values: &[String], first: &mut bool) {
    if !*first {
        out.push(',');
    }
    *first = false;
    out.push('"');
    out.push_str(key);
    out.push_str("\":[");
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&json_escape(v));
        out.push('"');
    }
    out.push(']');
}

/// 解析清单正文 → 规范 JSON 数组（`Entry` 字段一一对应；**不认识的 id/字段会被清洗**）。
pub fn parse_manifest(text: &str) -> Result<String, String> {
    let root = parse_json(text, "Agent 清单")?;
    if !matches!(root, J::Obj(_)) {
        return Err("Agent 清单根节点必须是 JSON 对象".to_string());
    }
    let agents = match obj_get(&root, "agents") {
        Some(J::Arr(a)) => a,
        _ => return Err("Agent 清单缺少 agents 数组".to_string()),
    };
    let mut out = String::from("[");
    let mut first_entry = true;
    for item in agents {
        if !matches!(item, J::Obj(_)) {
            continue;
        }
        let id = jstr(obj_get(item, "id"));
        if !safe_id(&id) {
            continue;
        }
        let name = jstr(obj_get(item, "name"));
        let install = jstr(obj_get(item, "installCmd"));
        let channel_raw = jstr(obj_get(item, "channel")).to_ascii_lowercase();
        let channel = match channel_raw.as_str() {
            "apt" | "direct" | "script" => channel_raw.as_str(),
            _ => "script",
        };
        if name.trim().is_empty() || (channel == "script" && install.trim().is_empty()) {
            continue;
        }
        let launch_raw = jstr(obj_get(item, "launchCmd"));
        let launch = if launch_raw.trim().is_empty() { id.as_str() } else { launch_raw.as_str() };
        let npm_raw = jstr(obj_get(item, "npmPackage"));
        let npm = if safe_npm(&npm_raw) { Some(npm_raw.as_str()) } else { None };
        let uninstall_raw = jstr(obj_get(item, "uninstall"));
        let uninstall = if uninstall_raw.trim().is_empty() { None } else { Some(uninstall_raw.as_str()) };
        let version_raw = jstr(obj_get(item, "version"));
        let version = if version_raw.trim().is_empty() { None } else { Some(version_raw.as_str()) };
        let url_raw = jstr(obj_get(item, "url"));
        let url = if url_raw.trim().is_empty() { None } else { Some(url_raw.as_str()) };
        let sha = safe_sha(&jstr(obj_get(item, "sha256")));
        let entry_raw = jstr(obj_get(item, "entry"));
        let entry = if entry_raw.trim().is_empty() { None } else { Some(entry_raw.as_str()) };
        let acp_raw = jstr(obj_get(item, "acpCmd"));
        let acp = if acp_raw.trim().is_empty() { None } else { Some(acp_raw.as_str()) };
        let apt_raw = jstr(obj_get(item, "aptPackage"));
        let apt = if safe_apt(&apt_raw) { Some(apt_raw.as_str()) } else { None };
        if channel == "apt" && apt.is_none() {
            continue;
        }
        let dir_raw = jstr(obj_get(item, "installDir"));
        let dir_trim = dir_raw.trim_end_matches('/');
        let install_dir = if dir_trim.starts_with("/root/") && !dir_trim.contains("..") {
            Some(dir_trim)
        } else {
            None
        };
        let files = path_list(obj_get(item, "files"));
        let configs = path_list(obj_get(item, "configs"));

        if !first_entry {
            out.push(',');
        }
        first_entry = false;
        out.push('{');
        let mut first = true;
        json_str_field(&mut out, "id", &id, &mut first);
        json_str_field(&mut out, "name", &name, &mut first);
        json_str_field(&mut out, "desc", &jstr(obj_get(item, "desc")), &mut first);
        json_str_field(&mut out, "launchCmd", launch, &mut first);
        json_str_field(&mut out, "installCmd", &install, &mut first);
        json_opt_field(&mut out, "npmPackage", npm, &mut first);
        json_opt_field(&mut out, "uninstallCmd", uninstall, &mut first);
        json_str_field(&mut out, "channel", channel, &mut first);
        json_opt_field(&mut out, "version", version, &mut first);
        json_opt_field(&mut out, "url", url, &mut first);
        json_opt_field(&mut out, "sha256", sha.as_deref(), &mut first);
        json_opt_field(&mut out, "entry", entry, &mut first);
        json_opt_field(&mut out, "acpCmd", acp, &mut first);
        json_opt_field(&mut out, "aptPackage", apt, &mut first);
        json_opt_field(&mut out, "installDir", install_dir, &mut first);
        json_array_field(&mut out, "files", &files, &mut first);
        json_array_field(&mut out, "configs", &configs, &mut first);
        out.push('}');
    }
    out.push(']');
    Ok(out)
}

/// 宽松 base64 解码（忽略空白与换行；支持可选 `=` 补齐）。
pub(crate) fn decode_b64(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 4];
    let mut n = 0usize;
    for &c in input.as_bytes() {
        if c.is_ascii_whitespace() || c == b'=' {
            continue;
        }
        let v = val(c)?;
        buf[n] = v;
        n += 1;
        if n == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            out.push((buf[1] << 4) | (buf[2] >> 2));
            out.push((buf[2] << 6) | buf[3]);
            n = 0;
        }
    }
    match n {
        0 => {}
        2 => out.push((buf[0] << 2) | (buf[1] >> 4)),
        3 => {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            out.push((buf[1] << 4) | (buf[2] >> 2));
        }
        _ => return None,
    }
    Some(out)
}

fn contents_api_content(json_text: &str) -> Option<String> {
    let v = parse_json(json_text, "Contents API").ok()?;
    let content = jstr(obj_get(&v, "content"));
    if content.trim().is_empty() {
        return None;
    }
    let bytes = decode_b64(&content)?;
    String::from_utf8(bytes).ok()
}

/// 抓取一条通道的 `(正文, 签名)`。
fn fetch_one_channel(
    url: &str,
    contents_api: bool,
    proxy: Option<&str>,
) -> Result<(String, String), String> {
    const MAX_JSON: usize = 1024 * 1024;
    let body_bytes = http::fetch_bytes(url, MAX_JSON, proxy, 60_000)?;
    let body_text = String::from_utf8(body_bytes).map_err(|_| "清单不是 UTF-8".to_string())?;
    let body = if contents_api {
        contents_api_content(&body_text).ok_or_else(|| "Contents API 返回无法解码".to_string())?
    } else {
        body_text
    };
    let sig_bytes = http::fetch_bytes(&format!("{url}.sig"), MAX_JSON, proxy, 60_000)?;
    let sig_text = String::from_utf8(sig_bytes).map_err(|_| "签名不是 UTF-8".to_string())?;
    Ok((body, sig_text.trim().to_string()))
}

pub fn verify_manifest(pub_b64: &str, body: &str, sig_b64: &str) -> Result<(), String> {
    let pub_key = decode_b64(pub_b64).ok_or_else(|| "公钥 base64 非法".to_string())?;
    if pub_key.len() != 32 {
        return Err(format!("公钥长度 {} != 32", pub_key.len()));
    }
    let sig = decode_b64(sig_b64).ok_or_else(|| "签名 base64 非法".to_string())?;
    if !ed25519::verify(&pub_key, &sig, body.as_bytes()) {
        return Err("清单验签失败".to_string());
    }
    Ok(())
}

/// 按 Contents API → raw.githubusercontent → jsDelivr 依序拉取并验签，返回正文。
pub fn fetch_verified(pub_b64: &str, proxy: Option<&str>) -> Result<String, String> {
    let repo = "pisces19860207/zhengdao-term/main";
    let channels: Vec<(String, bool)> = vec![
        (format!("https://api.github.com/repos/{repo}/rootfs/agents.json"), true),
        (format!("https://raw.githubusercontent.com/{repo}/rootfs/agents.json"), false),
        (format!("https://cdn.jsdelivr.net/gh/pisces19860207/zhengdao-term@main/rootfs/agents.json"), false),
    ];
    let mut errors = Vec::new();
    for (url, is_api) in channels {
        match fetch_one_channel(&url, is_api, proxy) {
            Ok((body, sig)) => match verify_manifest(pub_b64, &body, &sig) {
                Ok(()) => {
                    // 验签通过后再确认能按结构解析（解析失败不允许污染缓存）
                    if let Err(e) = parse_manifest(&body) {
                        errors.push(format!("{url}: 验签通过但解析失败: {e}"));
                        continue;
                    }
                    return Ok(body);
                }
                Err(e) => errors.push(format!("{url}: {e}")),
            },
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }
    Err(errors.join(" | "))
}

pub(crate) fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    _c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "agents.parse" => parse_manifest(a.unwrap_or("")),
        "agents.fetch_verified" => fetch_verified(a.unwrap_or(""), b.filter(|s| !s.is_empty())),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> String {
        format!(
            r#"{{"id":"{}","name":"N-{}","desc":"d","channel":"script","launchCmd":"x","installCmd":"echo hi","version":"1","files":["/root/a","bad"],"configs":["/root/c"],"npmPackage":"@scope/pkg","aptPackage":"pkg","sha256":"{}","installDir":"/root/app/"}}"#,
            id,
            id,
            "A".repeat(64)
        )
    }

    fn manifest(items: &[String]) -> String {
        format!(r#"{{"schema":1,"agents":[{}]}}"#, items.join(","))
    }

    #[test]
    fn parses_good_entries_and_sanitizes_fields() {
        let text = manifest(&[entry("claude-code"), entry("codex")]);
        let out = parse_manifest(&text).unwrap();
        let v = parse_json(&out, "out").unwrap();
        let arr = match v { J::Arr(a) => a, _ => panic!("not array") };
        assert_eq!(arr.len(), 2);
        assert_eq!(jstr(obj_get(&arr[0], "id")), "claude-code");
        assert_eq!(jstr(obj_get(&arr[0], "sha256")), "a".repeat(64));
        assert_eq!(jstr(obj_get(&arr[0], "installDir")), "/root/app");
        assert_eq!(jarr(obj_get(&arr[0], "files")), vec!["/root/a".to_string()]);
        assert_eq!(jarr(obj_get(&arr[0], "configs")), vec!["/root/c".to_string()]);
        assert_eq!(jstr(obj_get(&arr[0], "npmPackage")), "@scope/pkg");
    }

    #[test]
    fn rejects_unsafe_ids_and_empty_required_fields() {
        let text = manifest(&[
            entry("a(b"),
            entry(".*"),
            entry("x;rm -rf /"),
            entry("../../etc"),
            entry("a"),
        ]);
        let out = parse_manifest(&text).unwrap();
        let v = parse_json(&out, "out").unwrap();
        let arr = match v { J::Arr(a) => a, _ => panic!() };
        assert_eq!(arr.len(), 1);
        assert_eq!(jstr(obj_get(&arr[0], "id")), "a");

        let bad = r#"{"agents":[{"id":"x","name":"","channel":"script","installCmd":"curl x"}]}"#;
        let out = parse_manifest(bad).unwrap();
        assert_eq!(out, "[]");
    }

    #[test]
    fn channel_defaults_to_script_and_apt_allows_missing_install() {
        let text = r#"{"agents":[{"id":"one","name":"One","channel":"weird","installCmd":"x"},{"id":"apt1","name":"Apt","channel":"apt","aptPackage":"jq"},{"id":"apt-bad","name":"Bad","channel":"apt"}]}"#;
        let out = parse_manifest(text).unwrap();
        let v = parse_json(&out, "out").unwrap();
        let arr = match v { J::Arr(a) => a, _ => panic!() };
        assert_eq!(arr.len(), 2);
        assert_eq!(jstr(obj_get(&arr[0], "channel")), "script");
        assert_eq!(jstr(obj_get(&arr[1], "channel")), "apt");
        assert_eq!(jstr(obj_get(&arr[1], "aptPackage")), "jq");
        assert_eq!(jstr(obj_get(&arr[1], "installCmd")), "");
    }

    #[test]
    fn real_manifest_parses_four_factory_agents() {
        let text = include_str!("../../../rootfs/agents.json");
        let out = parse_manifest(text).unwrap();
        let v = parse_json(&out, "out").unwrap();
        let arr = match v { J::Arr(a) => a, _ => panic!() };
        assert_eq!(arr.len(), 4);
        assert_eq!(jstr(obj_get(&arr[0], "id")), "claude-code");
    }

    #[test]
    fn verify_manifest_fail_closed_on_tamper_and_bad_inputs() {
        // 用 runtime_rootfs 的测试向量验证 verify_manifest 的 fail-closed 行为：
        // 验签通过才 Ok；正文/签名/公钥任一被改动或格式非法都返回 Err。
        const TEST_PUB_B64: &str = "A6EHv/POEL4dcN0Y50vAmWfk1jCbpQ1fHdyGZBJVMbg=";
        const TEST_BODY: &str = r#"{"schema":2,"distro":"debian-13.8"}"#;
        const TEST_SIG_B64: &str = "FUpLit0OA78u2nd9j7GKFGnQWcZ9s/B7HxPP3L5bm/VBMs8QzGMKwzGtaE/ugIb7PzylTvREILUCF5lMTskeDg==";
        // 上述签名覆盖的是 runtime_rootfs 的 13.8 测试索引正文，这里先构造同一正文片段。
        let real_body = r#"{"schema":2,"distro":"debian-13.8","version":"13.8","env":"64e5e26d4fbe48f3","url":"https://example.invalid/full.tar.zst","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":123456}"#;
        assert!(verify_manifest(TEST_PUB_B64, real_body, TEST_SIG_B64).is_ok());
        assert!(verify_manifest(TEST_PUB_B64, &format!("{real_body} "), TEST_SIG_B64).is_err());
        assert!(verify_manifest(TEST_PUB_B64, TEST_BODY, TEST_SIG_B64).is_err());
        assert!(verify_manifest(TEST_PUB_B64, real_body, "not-base64").is_err());
        assert!(verify_manifest("AAAA", real_body, TEST_SIG_B64).is_err());
        assert!(verify_manifest("not-base64", real_body, TEST_SIG_B64).is_err());
        assert!(verify_manifest(TEST_PUB_B64, real_body, "").is_err());
    }

    #[test]
    fn base64_helper_matches_std_payload() {
        assert_eq!(decode_b64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_b64("aGVs\nbG8").unwrap(), b"hello");
        assert_eq!(decode_b64("!!!!"), None);
    }
}
