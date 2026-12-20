// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! T13 阶段 3b：rootfs 索引抓取 / Ed25519 验签 / 更新计划（唯一真源）。
//!
//! Kotlin `RootfsIndexFetcher` / `EnvUpdatePolicy` 只通过 `CoreNative.op` 调用这里：
//! - `runtime.rootfs_fetch_index`：多源抓取索引与同名 `.sig`，每源独立验签，四类失败
//!   （Unreachable / Unsigned / BadSignature / Malformed）区分并保持优先级；
//! - `runtime.rootfs_check_update`：在读本地标记的基础上串联索引抓取与更新决策，
//!   一次返回抓取结果、更新计划（最新/全量/补丁/重装）和日志事件；
//! - `runtime.rootfs_verify_signature`：供薄壳/测试复用同一套 Ed25519 验签口径。
//!
//! 约束：不新增第三方依赖；验签失败、签名格式不合法、索引损坏、Rust 不可用一律
//! fail-closed；任何非法输入都不 panic。

use std::path::Path;

use crate::ops::{parse_rootfs_index, read_marker_file, IndexData, MarkerData};
use crate::runtime_policy::{
    decode_std_base64, decide_env_update, encode_decision, hex_encode, is_env16,
    normalize_signature, opt_hex, EnvDecision, FetchInput, IndexInput, MarkerInput, PatchInput,
    DOWNLOAD_CHAIN,
};

/// 默认索引地址（与 Kotlin `RootfsIndexFetcher.URL` 保持同一发布资产）。
pub const DEFAULT_INDEX_URL: &str =
    "https://github.com/pisces19860207/zhengdao-term/releases/download/rootfs-13.8-2026.12.19/rootfs-index.json";

/// 索引签名公钥（32 字节 raw 的 base64）。生产环境只信这一把；
/// `tools/sign-rootfs-index.py` 直接从本常量自检，换钥需同步发版。
pub const INDEX_SIGNING_PUBKEY_B64: &str = "o504TEF3eRPtLicRzp7qBF5AJyTam4voaO89tGYgxxk=";

/// 索引/签名单文件上限，与旧 Kotlin `MAX_SMALL_FILE_BYTES` 一致。
pub const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;
/// 单次小文件读取超时，与旧 Kotlin `SMALL_FILE_TIMEOUT_MS` 一致。
pub const FETCH_TIMEOUT_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogLevel {
    Info,
    Warn,
    RunLog,
}

impl LogLevel {
    fn as_str(self) -> &'static str {
        match self {
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::RunLog => "runlog",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogEvent {
    pub level: LogLevel,
    pub message: String,
}

/// 索引抓取结果。四类失败必须可区分，不能都退化成"没查到更新"。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FetchOutcome {
    /// 验签通过 + 解析成功。
    Ok { index: IndexData, source: String },
    /// 所有源都没拿到索引字节。
    Unreachable,
    /// 索引拿到了，但没有任何源给出格式合法的 64 字节签名。
    Unsigned(String),
    /// 索引 + 格式合法签名都拿到了，但验签失败。
    BadSignature(String),
    /// 验签通过但索引内容解析失败。
    Malformed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckPlan {
    pub fetch: FetchOutcome,
    pub decision: EnvDecision,
    pub marker: Option<MarkerData>,
}

pub(crate) fn default_pubkey() -> Option<[u8; 32]> {
    let raw = decode_std_base64(INDEX_SIGNING_PUBKEY_B64)?;
    raw.try_into().ok()
}

/// 原始字节验签（签名覆盖索引全部字节，不能先 trim 消息）。
/// `pubkey_b64` 为 None/空串时使用内置发布公钥；任何格式错误返回 false。
pub(crate) fn verify_index_signature(
    index_bytes: &[u8],
    signature_b64: &str,
    pubkey_b64: Option<&str>,
) -> bool {
    let Some(sig_norm) = normalize_signature(signature_b64) else {
        return false;
    };
    let Some(sig) = decode_std_base64(&sig_norm) else {
        return false;
    };
    if sig.len() != 64 {
        return false;
    }
    let pub_raw = match pubkey_b64.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => match decode_std_base64(p) {
            Some(v) => v,
            None => return false,
        },
        None => match default_pubkey() {
            Some(v) => v.to_vec(),
            None => return false,
        },
    };
    if pub_raw.len() != 32 {
        return false;
    }
    crate::ed25519::verify(&pub_raw, &sig, index_bytes)
}

/// 索引抓取核心（可注入取字节函数，便于离线单测）。
///
/// 每个候选源独立取索引 + 同名 `.sig` 并独立验签，任一源通过即成功；
/// 全部失败时的优先级：BadSignature > Malformed > Unsigned > Unreachable。
pub(crate) fn fetch_index_with<F>(
    index_url: &str,
    chain_nl: &str,
    pubkey_b64: Option<&str>,
    mut fetch_bytes: F,
) -> (FetchOutcome, Vec<LogEvent>)
where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    let index_url = {
        let t = index_url.trim();
        if t.is_empty() { DEFAULT_INDEX_URL } else { t }
    };
    let candidates = crate::rules::github_candidates(index_url, chain_nl);
    let mut events = Vec::new();
    let mut bad_sig_source: Option<String> = None;
    let mut unsigned_source: Option<String> = None;
    let mut malformed_source: Option<String> = None;

    for u in candidates.split('\n').filter(|s| !s.is_empty()) {
        let Some(bytes) = fetch_bytes(u).filter(|b| !b.is_empty()) else {
            continue;
        };
        let sig_raw = fetch_bytes(&format!("{u}.sig"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .and_then(|s| normalize_signature(&s));
        let Some(sig) = sig_raw else {
            if unsigned_source.is_none() {
                unsigned_source = Some(u.to_string());
            }
            continue;
        };
        if !verify_index_signature(&bytes, &sig, pubkey_b64) {
            if bad_sig_source.is_none() {
                bad_sig_source = Some(u.to_string());
            }
            events.push(LogEvent {
                level: LogLevel::Warn,
                message: format!("该源的索引验签不通过：{u}"),
            });
            continue;
        }
        let parsed = std::str::from_utf8(&bytes)
            .ok()
            .and_then(parse_rootfs_index);
        let Some(index) = parsed else {
            if malformed_source.is_none() {
                malformed_source = Some(u.to_string());
            }
            continue;
        };
        events.push(LogEvent {
            level: LogLevel::Info,
            message: format!("索引验签通过：{u}"),
        });
        return (
            FetchOutcome::Ok {
                index,
                source: u.to_string(),
            },
            events,
        );
    }

    if let Some(source) = bad_sig_source {
        events.push(LogEvent {
            level: LogLevel::RunLog,
            message: "环境索引验签失败：内容与发布方签名不符（发布源可能被篡改，或签名密钥已更换）。\
已拒绝使用该索引，联网安装已停止"
                .to_string(),
        });
        return (FetchOutcome::BadSignature(source), events);
    }
    if let Some(source) = malformed_source {
        return (FetchOutcome::Malformed(source), events);
    }
    if let Some(source) = unsigned_source {
        return (FetchOutcome::Unsigned(source), events);
    }
    events.push(LogEvent {
        level: LogLevel::Warn,
        message: "索引抓取失败（已试全部源，一个字节都没拿到）".to_string(),
    });
    (FetchOutcome::Unreachable, events)
}

/// 走真实 HTTP（`zdhttp::fetch_bytes`，支持系统代理）抓取索引。
pub(crate) fn fetch_index(index_url: &str, proxy: Option<&str>) -> (FetchOutcome, Vec<LogEvent>) {
    let chain = DOWNLOAD_CHAIN.join("\n");
    let proxy = proxy.map(str::trim).filter(|s| !s.is_empty());
    fetch_index_with(index_url, &chain, None, |u| {
        match crate::zdhttp::fetch_bytes(u, MAX_INDEX_BYTES, proxy, FETCH_TIMEOUT_MS) {
            Ok(b) if !b.is_empty() => Some(b),
            _ => None,
        }
    })
}

fn index_to_input(idx: &IndexData) -> IndexInput {
    IndexInput {
        schema: idx.schema,
        distro: idx.distro.clone(),
        version: idx.version.clone(),
        env: idx.env.clone(),
        url: idx.url.clone(),
        sha256: idx.sha256.clone(),
        size: idx.size,
        manifest_url: idx.manifest_url.clone(),
        patch: idx.patch.as_ref().map(|p| PatchInput {
            from: p.from.clone(),
            url: p.url.clone(),
            sha256: p.sha256.clone(),
            size: p.size,
        }),
    }
}

fn fetch_to_input(fetch: &FetchOutcome) -> FetchInput {
    match fetch {
        FetchOutcome::Ok { index, .. } => FetchInput::Ok(index_to_input(index)),
        FetchOutcome::Unreachable => FetchInput::Unreachable,
        FetchOutcome::Unsigned(s) => FetchInput::Unsigned(s.clone()),
        FetchOutcome::BadSignature(s) => FetchInput::BadSignature(s.clone()),
        FetchOutcome::Malformed(s) => FetchInput::Malformed(s.clone()),
    }
}

fn marker_to_input(m: &MarkerData) -> MarkerInput {
    MarkerInput {
        distro: m.distro.clone(),
        env: m.env.clone(),
        installed_at: m.installed_at.clone(),
        archive_sha256: m.archive_sha256.clone(),
    }
}

fn installed_env_from_marker(marker: Option<&MarkerData>) -> Option<String> {
    marker
        .and_then(|m| m.env.as_deref())
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .filter(|s| is_env16(s))
}

/// 更新计划核心：读标记 → 抓取验签索引 → `decide_env_update`。
pub(crate) fn check_update_with<F>(
    rootfs: &Path,
    index_url: &str,
    chain_nl: &str,
    pubkey_b64: Option<&str>,
    fetch_bytes: F,
) -> (CheckPlan, Vec<LogEvent>)
where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    let marker = read_marker_file(rootfs);
    let installed = installed_env_from_marker(marker.as_ref());
    let (fetch, events) = fetch_index_with(index_url, chain_nl, pubkey_b64, fetch_bytes);
    let fetch_input = fetch_to_input(&fetch);
    let marker_input = marker.as_ref().map(marker_to_input);
    let decision = decide_env_update(&fetch_input, installed.as_deref(), marker_input.as_ref());
    (
        CheckPlan {
            fetch,
            decision,
            marker,
        },
        events,
    )
}

pub(crate) fn check_update(rootfs: &Path, index_url: &str, proxy: Option<&str>) -> (CheckPlan, Vec<LogEvent>) {
    let chain = DOWNLOAD_CHAIN.join("\n");
    let proxy = proxy.map(str::trim).filter(|s| !s.is_empty());
    check_update_with(rootfs, index_url, &chain, None, |u| {
        match crate::zdhttp::fetch_bytes(u, MAX_INDEX_BYTES, proxy, FETCH_TIMEOUT_MS) {
            Ok(b) if !b.is_empty() => Some(b),
            _ => None,
        }
    })
}

fn push_hex_line(out: &mut String, s: &str) {
    out.push_str(&hex_encode(s));
    out.push('\n');
}

fn push_opt_hex_line(out: &mut String, s: Option<&str>) {
    out.push_str(&opt_hex(s));
    out.push('\n');
}

fn push_fetch_body(out: &mut String, fetch: &FetchOutcome) {
    let (kind, source) = match fetch {
        FetchOutcome::Ok { source, .. } => ("ok", source.as_str()),
        FetchOutcome::Unreachable => ("unreachable", ""),
        FetchOutcome::Unsigned(s) => ("unsigned", s.as_str()),
        FetchOutcome::BadSignature(s) => ("bad_signature", s.as_str()),
        FetchOutcome::Malformed(s) => ("malformed", s.as_str()),
    };
    out.push_str(kind);
    out.push('\n');
    push_hex_line(out, source);
    if let FetchOutcome::Ok { index, .. } = fetch {
        out.push_str(&format!("{}\n", index.schema));
        push_hex_line(out, &index.distro);
        push_hex_line(out, &index.version);
        push_opt_hex_line(out, index.env.as_deref());
        push_hex_line(out, &index.url);
        push_hex_line(out, &index.sha256);
        out.push_str(&format!("{}\n", index.size));
        push_opt_hex_line(out, index.manifest_url.as_deref());
        match &index.patch {
            Some(p) => {
                out.push_str("1\n");
                push_hex_line(out, &p.from);
                push_hex_line(out, &p.url);
                push_hex_line(out, &p.sha256);
                out.push_str(&format!("{}\n", p.size));
            }
            None => out.push_str("0\n"),
        }
    }
}

fn push_events(out: &mut String, events: &[LogEvent]) {
    out.push_str("EVENTS\n");
    out.push_str(&events.len().to_string());
    out.push('\n');
    for ev in events {
        out.push_str(ev.level.as_str());
        out.push('\t');
        push_hex_line(out, &ev.message);
    }
}

/// `runtime.rootfs_fetch_index` 响应（所有字符串字段十六进制编码）。
pub(crate) fn encode_fetch_response(fetch: &FetchOutcome, events: &[LogEvent]) -> String {
    let mut out = String::from("V1\nFETCH\n");
    push_fetch_body(&mut out, fetch);
    push_events(&mut out, events);
    out
}

/// `runtime.rootfs_check_update` 响应：FETCH + EVENTS + DECISION + MARKER。
pub(crate) fn encode_check_response(plan: &CheckPlan, events: &[LogEvent]) -> String {
    let mut out = String::from("V1\nFETCH\n");
    push_fetch_body(&mut out, &plan.fetch);
    push_events(&mut out, events);
    out.push_str("DECISION\n");
    out.push_str(&encode_decision(&plan.decision));
    out.push('\n');
    out.push_str("MARKER\n");
    match &plan.marker {
        Some(m) => {
            out.push_str("1\n");
            push_opt_hex_line(&mut out, m.distro.as_deref());
            push_opt_hex_line(&mut out, m.env.as_deref());
            push_opt_hex_line(&mut out, m.installed_at.as_deref());
            push_opt_hex_line(&mut out, m.archive_sha256.as_deref());
        }
        None => out.push_str("0\n"),
    }
    out
}

pub(crate) fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    let _ = d;
    Some(match op {
        "runtime.rootfs_fetch_index" => {
            let index_url = a.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_INDEX_URL);
            let proxy = b.map(str::trim).filter(|s| !s.is_empty());
            let (fetch, events) = fetch_index(index_url, proxy);
            Ok(encode_fetch_response(&fetch, &events))
        }
        "runtime.rootfs_check_update" => (|| {
            let rootfs = a.ok_or("rootfsDir 为空")?;
            if rootfs.trim().is_empty() {
                return Err("rootfsDir 为空".to_string());
            }
            let index_url = b.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_INDEX_URL);
            let proxy = c.map(str::trim).filter(|s| !s.is_empty());
            let (plan, events) = check_update(Path::new(rootfs), index_url, proxy);
            Ok(encode_check_response(&plan, &events))
        })(),
        "runtime.rootfs_verify_signature" => (|| {
            let index_hex = a.unwrap_or("");
            let index_bytes = crate::hexcodec::decode(index_hex.as_bytes())
                .map_err(|e| format!("索引字节不是合法十六进制: {e}"))?;
            let sig_b64 = b.unwrap_or("");
            let public_key = c.map(str::trim).filter(|s| !s.is_empty());
            Ok(if verify_index_signature(&index_bytes, sig_b64, public_key) {
                "1".to_string()
            } else {
                "0".to_string()
            })
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const TEST_PUB_B64: &str = "A6EHv/POEL4dcN0Y50vAmWfk1jCbpQ1fHdyGZBJVMbg=";
    const TEST_INDEX_JSON: &str = r#"{"schema":2,"distro":"debian-13.8","version":"13.8","env":"64e5e26d4fbe48f3","url":"https://example.invalid/full.tar.zst","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":123456}"#;
    const TEST_SIG_B64: &str = "FUpLit0OA78u2nd9j7GKFGnQWcZ9s/B7HxPP3L5bm/VBMs8QzGMKwzGtaE/ugIb7PzylTvREILUCF5lMTskeDg==";
    const TEST_PATCH_JSON: &str = r#"{"schema":2,"distro":"debian-13.8","version":"13.8","env":"64e5e26d4fbe48f3","url":"https://example.invalid/full.tar.zst","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":201999860,"patch":{"from":"04c641b0f3ec4825","url":"https://example.invalid/patch.tar.zst","sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","size":59503051}}"#;
    const TEST_PATCH_SIG_B64: &str = "6VsEYYeMcpp955Seh52vlGxbxWN4saMfy3w/QX7L5zVNpYO41RuYmbbO/f2WoIICtEGgWjL/q1fWUBZrq430CA==";
    const MALFORMED_SIG_B64: &str = "uGs28Qzd+n5JBljRU7LHQ2p25EC4VkSVhwNKwy+VSCLtFITk5yyiZAUDe9GqianCfdZRM7skWSAEu9h2jAlXAA==";
    const GH_URL: &str = "https://github.com/pisces19860207/zhengdao-term/releases/download/rootfs-13.8-2026.12.19/rootfs-index.json";

    fn chain() -> String {
        DOWNLOAD_CHAIN.join("\n")
    }

    fn unique_dir(tag: &str) -> std::path::PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("zd-runtime-rootfs-{tag}-{}-{n}-{ts}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn map_fetch(entries: HashMap<String, Vec<u8>>) -> impl FnMut(&str) -> Option<Vec<u8>> {
        move |url| entries.get(url).cloned()
    }

    #[test]
    fn 验签向量_正确签名通过_改消息或坏格式失败() {
        assert!(verify_index_signature(TEST_INDEX_JSON.as_bytes(), TEST_SIG_B64, Some(TEST_PUB_B64)));
        assert!(
            verify_index_signature(TEST_PATCH_JSON.as_bytes(), TEST_PATCH_SIG_B64, Some(TEST_PUB_B64)),
            "patch 测试向量必须能被 Rust 验签"
        );
        assert!(verify_index_signature(
            TEST_INDEX_JSON.as_bytes(),
            &format!("  {}\n", TEST_SIG_B64),
            Some(TEST_PUB_B64)
        ));
        assert!(!verify_index_signature(
            format!("{TEST_INDEX_JSON} ").as_bytes(),
            TEST_SIG_B64,
            Some(TEST_PUB_B64)
        ));
        assert!(!verify_index_signature(TEST_INDEX_JSON.as_bytes(), "not-base64", Some(TEST_PUB_B64)));
        assert!(!verify_index_signature(TEST_INDEX_JSON.as_bytes(), TEST_SIG_B64, Some("AAAA")));
        // 默认内置公钥不是测试公钥 ⇒ 测试签名必须被拒绝（证明默认值确实生效而不是放行）。
        assert!(!verify_index_signature(TEST_INDEX_JSON.as_bytes(), TEST_SIG_B64, None));
    }

    #[test]
    fn github候选源_聚合命中与四类失败优先级() {
        let direct = GH_URL.to_string();
        let mirror1 = format!("https://ghfast.top/{GH_URL}");
        let mirror2 = format!("https://gh-proxy.org/{GH_URL}");

        // 直连无签名，第一镜像验签失败，第二镜像成功：成功优先并保留失败日志。
        let mut ok_map = HashMap::new();
        ok_map.insert(direct.clone(), TEST_INDEX_JSON.as_bytes().to_vec());
        ok_map.insert(mirror1.clone(), TEST_INDEX_JSON.as_bytes().to_vec());
        ok_map.insert(format!("{mirror1}.sig"), MALFORMED_SIG_B64.as_bytes().to_vec());
        ok_map.insert(mirror2.clone(), TEST_INDEX_JSON.as_bytes().to_vec());
        ok_map.insert(format!("{mirror2}.sig"), TEST_SIG_B64.as_bytes().to_vec());
        let (outcome, events) = fetch_index_with(GH_URL, &chain(), Some(TEST_PUB_B64), map_fetch(ok_map));
        match outcome {
            FetchOutcome::Ok { index, source } => {
                assert_eq!(source, mirror2);
                assert_eq!(index.env.as_deref(), Some("64e5e26d4fbe48f3"));
            }
            other => panic!("expected Ok, got {other:?}"),
        }
        assert!(events.iter().any(|e| e.level == LogLevel::Warn));
        assert!(events.iter().any(|e| e.level == LogLevel::Info));

        // 无签名 / 验签失败 / 验签通过但 JSON 损坏 → 最终必须报 BadSignature（安全事件优先）。
        let mut mix = HashMap::new();
        mix.insert(direct.clone(), b"garbage".to_vec());
        mix.insert(mirror1.clone(), TEST_INDEX_JSON.as_bytes().to_vec());
        mix.insert(format!("{mirror1}.sig"), b"<html>404</html>".to_vec());
        mix.insert(mirror2.clone(), TEST_INDEX_JSON.as_bytes().to_vec());
        mix.insert(format!("{mirror2}.sig"), b"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==".to_vec());
        let (outcome, events) = fetch_index_with(GH_URL, &chain(), Some(TEST_PUB_B64), map_fetch(mix));
        assert_eq!(outcome, FetchOutcome::BadSignature(mirror2));
        assert!(events.iter().any(|e| e.level == LogLevel::RunLog));

        // 验签通过但 JSON 损坏 > 无签名 > 不可达。
        let mut malformed = HashMap::new();
        malformed.insert(direct.clone(), b"{}".to_vec());
        malformed.insert(format!("{direct}.sig"), MALFORMED_SIG_B64.as_bytes().to_vec());
        malformed.insert(mirror1.clone(), TEST_INDEX_JSON.as_bytes().to_vec());
        let (outcome, _) = fetch_index_with(GH_URL, &chain(), Some(TEST_PUB_B64), map_fetch(malformed));
        assert_eq!(outcome, FetchOutcome::Malformed(direct.clone()));

        let mut unsigned_only = HashMap::new();
        unsigned_only.insert(mirror1.clone(), TEST_INDEX_JSON.as_bytes().to_vec());
        let (outcome, _) = fetch_index_with(GH_URL, &chain(), Some(TEST_PUB_B64), map_fetch(unsigned_only));
        assert_eq!(outcome, FetchOutcome::Unsigned(mirror1));

        let (outcome, events) = fetch_index_with(GH_URL, &chain(), Some(TEST_PUB_B64), map_fetch(HashMap::new()));
        assert_eq!(outcome, FetchOutcome::Unreachable);
        assert!(events.iter().any(|e| e.message.contains("索引抓取失败")));
    }

    #[test]
    fn 非github地址不拼接镜像() {
        let url = "http://127.0.0.1:1/index.json";
        let (outcome, _) = fetch_index_with(url, &chain(), Some(TEST_PUB_B64), map_fetch(HashMap::new()));
        assert_eq!(outcome, FetchOutcome::Unreachable);
    }

    fn write_marker(rootfs: &Path, env: Option<&str>, sha: Option<&str>) {
        let mut text = String::from("distro=debian-13.8\n");
        if let Some(e) = env {
            text.push_str(&format!("env={e}\n"));
        }
        if let Some(s) = sha {
            text.push_str(&format!("archive-sha256={s}\n"));
        }
        text.push_str("installed-by=zhengdao\n");
        fs::write(rootfs.join(crate::install::MARKER_NAME), text).unwrap();
    }

    #[test]
    fn 更新计划_最新_补写_增量_失败() {
        let rootfs = unique_dir("plan");
        let mut map = HashMap::new();
        map.insert("https://x.invalid/rootfs-index.json".to_string(), TEST_PATCH_JSON.as_bytes().to_vec());
        map.insert("https://x.invalid/rootfs-index.json.sig".to_string(), TEST_PATCH_SIG_B64.as_bytes().to_vec());

        // 旧标记缺 env、archive-sha 等于索引全量包 ⇒ 最新 + backfill。
        write_marker(&rootfs, None, Some(&"a".repeat(64)));
        let (plan, _) = check_update_with(
            &rootfs,
            "https://x.invalid/rootfs-index.json",
            &chain(),
            Some(TEST_PUB_B64),
            map_fetch(map.clone()),
        );
        match plan.decision {
            EnvDecision::UpToDate { distro, env, backfill_env } => {
                assert_eq!(distro, "debian-13.8");
                assert_eq!(env, "64e5e26d4fbe48f3");
                assert_eq!(backfill_env.as_deref(), Some("64e5e26d4fbe48f3"));
            }
            other => panic!("expected UpToDate, got {other:?}"),
        }
        assert!(plan.marker.is_some());

        // 已装旧 env 命中 patch.from ⇒ UpdateAvailable 可走增量。
        write_marker(&rootfs, Some("04C641B0F3EC4825"), Some(&"b".repeat(64)));
        let (plan, _) = check_update_with(
            &rootfs,
            "https://x.invalid/rootfs-index.json",
            &chain(),
            Some(TEST_PUB_B64),
            map_fetch(map.clone()),
        );
        match plan.decision {
            EnvDecision::UpdateAvailable {
                latest_env,
                installed_env,
                can_use_delta,
                legacy_marker,
                full_size,
                patch_size,
                ..
            } => {
                assert_eq!(latest_env, "64e5e26d4fbe48f3");
                assert_eq!(installed_env.as_deref(), Some("04c641b0f3ec4825"));
                assert!(can_use_delta);
                assert!(!legacy_marker);
                assert_eq!(full_size, 201999860);
                assert_eq!(patch_size, 59503051);
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }

        // 已装 env 与索引一致 ⇒ UpToDate 且无 backfill。
        write_marker(&rootfs, Some("64e5e26d4fbe48f3"), Some(&"a".repeat(64)));
        let (plan, _) = check_update_with(
            &rootfs,
            "https://x.invalid/rootfs-index.json",
            &chain(),
            Some(TEST_PUB_B64),
            map_fetch(map),
        );
        match plan.decision {
            EnvDecision::UpToDate { backfill_env, .. } => assert_eq!(backfill_env, None),
            other => panic!("expected UpToDate, got {other:?}"),
        }

        // 抓取失败 ⇒ Unavailable，不得判成有更新。
        let (plan, _) = check_update_with(
            &rootfs,
            "https://x.invalid/rootfs-index.json",
            &chain(),
            Some(TEST_PUB_B64),
            map_fetch(HashMap::new()),
        );
        assert!(matches!(plan.decision, EnvDecision::Unavailable { .. }));

        let _ = fs::remove_dir_all(&rootfs);
    }

    fn spawn_http(routes: HashMap<String, Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let mut stream = conn;
                let routes = routes.clone();
                thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let (status, body) = match routes.get(&path) {
                        Some(b) => ("200 OK", b.clone()),
                        None => ("404 Not Found", Vec::new()),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body);
                });
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    #[test]
    fn 真http抓取与check_update编码闭环() {
        let base = spawn_http(HashMap::from([
            ("/index.json".to_string(), TEST_PATCH_JSON.as_bytes().to_vec()),
            ("/index.json.sig".to_string(), TEST_PATCH_SIG_B64.as_bytes().to_vec()),
        ]));
        let url = format!("{base}/index.json");
        let rootfs = unique_dir("http");
        write_marker(&rootfs, Some("04c641b0f3ec4825"), Some(&"b".repeat(64)));

        // 真实 HTTP 走 zdhttp::fetch_bytes；测试向量用测试公钥，避免依赖生产私钥。
        let net_pubkey = |u: &str| match crate::zdhttp::fetch_bytes(u, MAX_INDEX_BYTES, None, FETCH_TIMEOUT_MS) {
            Ok(b) if !b.is_empty() => Some(b),
            _ => None,
        };
        let (fetch, fetch_events) = fetch_index_with(&url, &chain(), Some(TEST_PUB_B64), net_pubkey);
        match &fetch {
            FetchOutcome::Ok { index, source } => {
                assert_eq!(source, &url);
                assert_eq!(index.patch.as_ref().map(|p| p.size), Some(59503051));
            }
            other => panic!("expected Ok, got {other:?}"),
        }
        assert!(fetch_events.iter().any(|e| e.level == LogLevel::Info));

        let (plan, check_events) = check_update_with(
            &rootfs,
            &url,
            &chain(),
            Some(TEST_PUB_B64),
            net_pubkey,
        );
        match &plan.decision {
            EnvDecision::UpdateAvailable { can_use_delta, patch_size, .. } => {
                assert!(*can_use_delta);
                assert_eq!(*patch_size, 59503051);
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }
        assert_eq!(plan.marker.as_ref().and_then(|m| m.env.as_deref()), Some("04c641b0f3ec4825"));
        let raw = encode_check_response(&plan, &check_events);
        assert!(raw.starts_with("V1\nFETCH\nok\n"));
        assert!(raw.contains("\nEVENTS\n"));
        assert!(raw.contains("\nDECISION\nUPDATE\n"));
        assert!(raw.contains("\nMARKER\n1\n"));

        // dispatch 入口：不可达 URL 必须走生产默认公钥并 fail-closed 成 Unreachable/Unavailable。
        let missing = dispatch(
            "runtime.rootfs_check_update",
            Some(rootfs.to_str().unwrap()),
            Some(&format!("{base}/missing.json")),
            None,
            None,
        )
        .unwrap()
        .unwrap();
        assert!(missing.starts_with("V1\nFETCH\nunreachable\n\nEVENTS\n"), "raw={missing:?}");
        assert!(missing.contains("\nDECISION\nUNAVAILABLE\n"));
        assert!(missing.contains("\nMARKER\n1\n"));
        let raw_missing = dispatch("runtime.rootfs_fetch_index", Some(&format!("{base}/missing.json")), None, None, None)
            .unwrap()
            .unwrap();
        assert!(raw_missing.starts_with("V1\nFETCH\nunreachable\n\nEVENTS\n"), "raw={raw_missing:?}");

        let verify = dispatch(
            "runtime.rootfs_verify_signature",
            Some(&crate::hexcodec::encode(TEST_INDEX_JSON.as_bytes())),
            Some(TEST_SIG_B64),
            Some(TEST_PUB_B64),
            None,
        )
        .unwrap()
        .unwrap();
        assert_eq!(verify, "1");

        let _ = fs::remove_dir_all(&rootfs);
    }
}