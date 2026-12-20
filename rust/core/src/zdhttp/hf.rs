// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 参考的公开接口：Hugging Face Hub resolve URL、hf-mirror.com、ModelScope 模型文件地址。
//
//! Hugging Face 多源下载：huggingface.co 直连首位 → hf-mirror.com → ModelScope 兜底；
//! 支持重定向到 cdn-lfs/xet 域名（跨域去 Authorization）、健康探针、失败切换、
//! Range 续传/分片、ETag/If-Modified-Since、LFS oid SHA-256 校验、429 Retry-After 退避。
//! HF_TOKEN 只从调用输入或环境变量读取；只在发往官方 huggingface.co 的请求上附带，
//! 不进入日志/报告/错误文本。

use std::path::Path;
use std::time::Duration;

use super::{
    download, DownloadCfg, DlErr, DlErrKind, HttpRequest, SendOptions, Url,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HfEndpoint {
    HuggingFace,
    HfMirror,
    ModelScope,
    /// 自定义镜像前缀，例如 `https://mirror.example.com`，拼接原始路径。
    Prefix(String),
}

#[derive(Debug, Clone)]
pub struct HfConfig {
    pub endpoints: Vec<HfEndpoint>,
}

impl Default for HfConfig {
    fn default() -> Self {
        Self {
            endpoints: vec![HfEndpoint::HuggingFace, HfEndpoint::HfMirror, HfEndpoint::ModelScope],
        }
    }
}

fn path_of(url: &str) -> Result<Url, String> {
    Url::parse(url)
}

/// 把标准 HF resolve URL 转成按策略排序的候选 URL（去重、可配置）。
pub fn hf_candidate_urls(hf_url: &str, cfg: &HfConfig) -> Result<Vec<String>, String> {
    let u = path_of(hf_url)?;
    let host = u.host.to_ascii_lowercase();
    if host != "huggingface.co" && host != "hf-mirror.com" && host != "www.huggingface.co" {
        return Err(format!("不是 Hugging Face 模型文件地址：{hf_url}"));
    }
    if !u.path.contains("/resolve/") {
        return Err("HF 地址缺少 /resolve/ 路径段".into());
    }
    let endpoints = if cfg.endpoints.is_empty() { HfConfig::default().endpoints } else { cfg.endpoints.clone() };
    let mut out: Vec<String> = Vec::new();
    for ep in endpoints {
        let cand = match &ep {
            HfEndpoint::HuggingFace => format!("https://huggingface.co{}", u.path),
            HfEndpoint::HfMirror => format!("https://hf-mirror.com{}", u.path),
            HfEndpoint::ModelScope => format!("https://modelscope.cn/models{}", u.path),
            HfEndpoint::Prefix(prefix) => format!("{}{}", prefix.trim_end_matches('/'), u.path),
        };
        if !out.contains(&cand) {
            out.push(cand);
        }
    }
    Ok(out)
}

/// 读取 HF token：优先显式输入，否则环境变量 `HF_TOKEN`；空串视为无。
pub fn resolve_hf_token(input: Option<&str>) -> Option<String> {
    if let Some(t) = input.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(t.to_string());
    }
    std::env::var("HF_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn host_of(url: &str) -> String {
    Url::parse(url).map(|u| u.host.to_ascii_lowercase()).unwrap_or_default()
}

fn token_allowed_host(url: &str) -> bool {
    matches!(host_of(url).as_str(), "huggingface.co" | "www.huggingface.co")
}

fn sanitize_url(url: &str) -> String {
    match Url::parse(url) {
        Ok(u) => format!("{}://{}{}", u.scheme, u.authority(), u.path.split('?').next().unwrap_or(&u.path)),
        Err(_) => "<invalid>".into(),
    }
}

fn headers_for_source(cfg: &DownloadCfg, url: &str, token: Option<&str>, if_modified_since: Option<&str>, etag: Option<&str>) -> Vec<(String, String)> {
    let host = host_of(url);
    let use_hf_token = token.is_some() && token_allowed_host(url);
    // 已知第三方镜像不得接收任何 Authorization（既不带 HF token，也不透传调用方的显式头）；
    // 官方域用 HF token 覆盖显式 Authorization；自定义 Prefix 保留显式头。
    let third_party = matches!(host.as_str(), "hf-mirror.com" | "modelscope.cn" | "www.modelscope.cn");
    let mut headers: Vec<(String, String)> = cfg
        .extra_headers
        .iter()
        .filter(|(k, _)| !((use_hf_token || third_party) && k.eq_ignore_ascii_case("authorization")))
        .cloned()
        .collect();
    if use_hf_token {
        if let Some(t) = token {
            headers.push(("Authorization".into(), format!("Bearer {t}")));
        }
    }
    if let Some(ims) = if_modified_since.filter(|s| !s.trim().is_empty()) {
        headers.push(("If-Modified-Since".into(), ims.trim().to_string()));
    }
    if let Some(et) = etag.filter(|s| !s.trim().is_empty()) {
        headers.push(("If-None-Match".into(), et.trim().to_string()));
    }
    headers
}

fn probe_endpoint(url: &str, cfg: &DownloadCfg, extra_headers: &[(String, String)]) -> bool {
    let mut req = HttpRequest::get(url)
        .header("Range", "bytes=0-0")
        .header("Accept-Encoding", "identity")
        .header("Accept", "*/*");
    for (k, v) in extra_headers {
        if k.eq_ignore_ascii_case("if-modified-since") || k.eq_ignore_ascii_case("if-none-match") {
            continue;
        }
        req = req.header(k, v);
    }
    let opts = SendOptions {
        proxy: cfg.proxy.clone(),
        connect_timeout_ms: cfg.connect_timeout_ms,
        read_timeout_ms: cfg.read_timeout_ms,
        use_dns_config: true,
        follow_redirects: true,
        ..SendOptions::new()
    };
    match super::send(&req, &opts) {
        Ok(resp) => matches!(resp.status, 200 | 206 | 304 | 416),
        Err(_) => false,
    }
}

#[derive(Debug, Clone)]
pub struct HfDownloadRequest<'a> {
    pub hf_url: &'a str,
    pub dest: &'a Path,
    pub expected_oid: Option<&'a str>,
    pub token_input: Option<&'a str>,
    pub if_modified_since: Option<&'a str>,
    pub etag: Option<&'a str>,
    pub config: &'a DownloadCfg,
    pub hf_config: &'a HfConfig,
}

#[derive(Debug, Clone)]
pub struct HfDownloadReport {
    pub selected_url: String,
    pub attempted: Vec<(String, String)>,
    pub health: Vec<(String, bool)>,
    pub sha256: String,
}

pub fn hf_download(req: &HfDownloadRequest<'_>) -> Result<HfDownloadReport, DlErr> {
    let candidates = hf_candidate_urls(req.hf_url, req.hf_config)
        .map_err(|e| DlErr::new(DlErrKind::Failed, e))?;
    if candidates.is_empty() {
        return Err(DlErr::new(DlErrKind::Failed, "HF 没有可用候选源"));
    }
    let expected_oid = req.expected_oid.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    if let Some(oid) = expected_oid.as_deref() {
        if oid.len() != 64 || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(DlErr::new(DlErrKind::ShaMismatch, "HF LFS oid 非法（应为 64 位 hex sha256）"));
        }
    }
    let token = resolve_hf_token(req.token_input);
    let cond_ims = req.if_modified_since;
    let cond_etag = req.etag;

    // 健康探针：跳过明确不可用的源；全部探针失败时仍按候选顺序真下，避免探针口径误伤。
    let mut health = Vec::new();
    let mut healthy: Vec<String> = Vec::new();
    for cand in &candidates {
        let hdrs = headers_for_source(req.config, cand, token.as_deref(), None, None);
        let ok = probe_endpoint(cand, req.config, &hdrs);
        health.push((sanitize_url(cand), ok));
        if ok {
            healthy.push(cand.clone());
        }
    }
    let order = if healthy.is_empty() { candidates.clone() } else { healthy };

    let mut attempted = Vec::new();
    let mut last: Option<DlErr> = None;
    for cand in order {
        let mut cfg = req.config.clone();
        cfg.retain_part_on_failure = true;
        cfg.extra_headers = headers_for_source(&req.config, &cand, token.as_deref(), cond_ims, cond_etag);
        match download(&[cand.clone()], req.dest, expected_oid.as_deref(), &cfg) {
            Ok(sha) => {
                return Ok(HfDownloadReport {
                    selected_url: sanitize_url(&cand),
                    attempted,
                    health,
                    sha256: sha,
                });
            }
            Err(e) => {
                attempted.push((sanitize_url(&cand), format!("{}: {}", e.kind_str(), e.message)));
                last = Some(e);
            }
        }
    }
    let mut err = last.unwrap_or_else(|| DlErr::new(DlErrKind::Failed, "HF 全部候选源失败"));
    let detail = attempted
        .iter()
        .map(|(u, m)| format!("{u} -> {m}"))
        .collect::<Vec<_>>()
        .join("；");
    if !detail.is_empty() {
        err.message = format!("{}（{detail}）", err.message);
    }
    Err(err)
}

/// 默认配置的便捷封装。
pub fn hf_download_default(
    hf_url: &str,
    dest: &Path,
    expected_oid: Option<&str>,
    token_input: Option<&str>,
    cfg: &DownloadCfg,
) -> Result<HfDownloadReport, DlErr> {
    let hf_cfg = HfConfig::default();
    hf_download(&HfDownloadRequest {
        hf_url,
        dest,
        expected_oid,
        token_input,
        if_modified_since: None,
        etag: None,
        config: cfg,
        hf_config: &hf_cfg,
    })
}

/// 给调用方/诊断用的端点标签（不含任何凭证）。
pub fn endpoint_label(url: &str) -> &'static str {
    match host_of(url).as_str() {
        "huggingface.co" | "www.huggingface.co" => "huggingface.co",
        "hf-mirror.com" => "hf-mirror.com",
        "modelscope.cn" | "www.modelscope.cn" => "modelscope.cn",
        _ => "mirror",
    }
}

/// 退避时间（毫秒）统一到 DownloadCfg 的 max_delay 上限；供上层诊断展示。
pub fn bounded_retry_after(retry_after_ms: Option<u64>, max_delay_ms: u64) -> Duration {
    Duration::from_millis(retry_after_ms.unwrap_or(1_000).min(max_delay_ms.max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("zdhttp_hf_{tag}_{}_{}", std::process::id(), super::super::now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn spawn_file_server(body: Vec<u8>, capture: Arc<Mutex<Vec<String>>>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 8192];
                let mut req = String::new();
                loop {
                    let n = s.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    req.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if let Some(pos) = req.find("\r\n\r\n") {
                        let cl = req[..pos]
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    v.trim().parse::<usize>().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);
                        let need = pos + 4 + cl;
                        while req.len() < need {
                            let m = s.read(&mut buf).unwrap_or(0);
                            if m == 0 {
                                break;
                            }
                            req.push_str(&String::from_utf8_lossy(&buf[..m]));
                        }
                        break;
                    }
                }
                if req.is_empty() {
                    continue;
                }
                let first = req.lines().next().unwrap_or("").to_string();
                let range = req.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case("range") {
                        Some(v.trim().to_string())
                    } else {
                        None
                    }
                });
                capture.lock().unwrap().push(req.clone());
                if let Some(r) = &range {
                    let spec = r.strip_prefix("bytes=").unwrap_or("");
                    let (a, b) = spec.split_once('-').unwrap_or(("0", "0"));
                    let start: usize = a.parse().unwrap_or(0);
                    let end: usize = b.parse().unwrap_or(body.len().saturating_sub(1) as usize).min(body.len().saturating_sub(1));
                    if start >= body.len() {
                        let _ = s.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        continue;
                    }
                    let slice = &body[start..=end];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\nAccept-Ranges: bytes\r\nETag: \"etag-1\"\r\nConnection: close\r\n\r\n",
                        slice.len(), body.len()
                    );
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(slice);
                } else {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"etag-1\"\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(&body);
                }
            }
        });
        port
    }

    #[test]
    fn candidate_order_default_hf_mirror_modelscope_and_custom() {
        let u = "https://huggingface.co/org/model/resolve/main/config.json";
        let urls = hf_candidate_urls(u, &HfConfig::default()).unwrap();
        assert_eq!(urls, vec![
            "https://huggingface.co/org/model/resolve/main/config.json".to_string(),
            "https://hf-mirror.com/org/model/resolve/main/config.json".to_string(),
            "https://modelscope.cn/models/org/model/resolve/main/config.json".to_string(),
        ]);
        let custom = HfConfig { endpoints: vec![HfEndpoint::Prefix("https://mirror.example.com/".into()), HfEndpoint::HfMirror] };
        let urls = hf_candidate_urls(u, &custom).unwrap();
        assert_eq!(urls[0], "https://mirror.example.com/org/model/resolve/main/config.json");
        assert_eq!(urls[1], "https://hf-mirror.com/org/model/resolve/main/config.json");
        assert!(hf_candidate_urls("https://example.com/a.bin", &HfConfig::default()).is_err());
        assert!(hf_candidate_urls("https://huggingface.co/org/model/main/a.bin", &HfConfig::default()).is_err());
    }

    #[test]
    fn hf_download_falls_back_when_first_endpoint_unhealthy_and_strips_token() {
        let body = b"hello-hf-model-file".to_vec();
        let capture = Arc::new(Mutex::new(Vec::new()));
        let good_port = spawn_file_server(body.clone(), Arc::clone(&capture));
        // 第一端点返回 503（健康探针失败）
        let bad_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let bad_port = bad_listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in bad_listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = s.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        let dir = temp_dir("fallback");
        let dest = dir.join("config.bin");
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 1;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 5;
        cfg.segment_min_bytes = 1024 * 1024;
        let hf_cfg = HfConfig {
            endpoints: vec![
                HfEndpoint::Prefix(format!("http://127.0.0.1:{bad_port}")),
                HfEndpoint::Prefix(format!("http://127.0.0.1:{good_port}")),
            ],
        };
        let report = hf_download(&HfDownloadRequest {
            hf_url: "https://huggingface.co/org/model/resolve/main/config.bin",
            dest: &dest,
            expected_oid: None,
            token_input: Some("hf_secret_token_123"),
            if_modified_since: Some("Wed, 21 Oct 2015 07:28:00 GMT"),
            etag: Some("\"etag-1\""),
            config: &cfg,
            hf_config: &hf_cfg,
        })
        .unwrap();
        assert_eq!(report.sha256, crate::sha256::sha256_hex(&body));
        assert_eq!(fs::read(&dest).unwrap(), body);
        assert!(report.selected_url.contains(&good_port.to_string()));
        assert_eq!(report.health.iter().filter(|(_, ok)| *ok).count(), 1);
        let reqs = capture.lock().unwrap().clone();
        // token 只给官方 huggingface.co；本地 Prefix 不是官方域，必须不带 Authorization
        assert!(reqs.iter().all(|r| !r.to_ascii_lowercase().contains("authorization")));
        assert!(reqs.iter().any(|r| r.to_ascii_lowercase().contains("if-modified-since:")));
        assert!(reqs.iter().any(|r| r.to_ascii_lowercase().contains("if-none-match:")));
        // 报告/错误文本不含 token
        assert!(!format!("{report:?}").contains("hf_secret_token_123"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hf_download_validates_lfs_oid_and_keeps_part_on_failure() {
        let body = vec![0x41u8; 4096];
        let capture = Arc::new(Mutex::new(Vec::new()));
        let port = spawn_file_server(body.clone(), Arc::clone(&capture));
        let dir = temp_dir("oid");
        let dest = dir.join("model.bin");
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 1;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 5;
        cfg.segment_min_bytes = 1024 * 1024;
        let hf_cfg = HfConfig { endpoints: vec![HfEndpoint::Prefix(format!("http://127.0.0.1:{port}"))] };
        // oid 错误 => ShaMismatch，清理坏文件
        let err = hf_download(&HfDownloadRequest {
            hf_url: "https://huggingface.co/org/model/resolve/main/model.bin",
            dest: &dest,
            expected_oid: Some(&"0".repeat(64)),
            token_input: None,
            if_modified_since: None,
            etag: None,
            config: &cfg,
            hf_config: &hf_cfg,
        })
        .unwrap_err();
        assert_eq!(err.kind, DlErrKind::ShaMismatch);
        assert!(!dest.exists());
        // 正确 oid 成功
        let good_oid = crate::sha256::sha256_hex(&body);
        let report = hf_download(&HfDownloadRequest {
            hf_url: "https://huggingface.co/org/model/resolve/main/model.bin",
            dest: &dest,
            expected_oid: Some(&good_oid),
            token_input: None,
            if_modified_since: None,
            etag: None,
            config: &cfg,
            hf_config: &hf_cfg,
        })
        .unwrap();
        assert_eq!(report.sha256, good_oid);
        assert_eq!(fs::read(&dest).unwrap(), body);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hf_download_respects_304_if_modified_since_and_range_segments() {
        let body: Vec<u8> = (0..2000u32).map(|i| (i % 251) as u8).collect();
        let capture = Arc::new(Mutex::new(Vec::new()));
        // 支持 If-Modified-Since 返回 304 的服务器
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let cap2 = Arc::clone(&capture);
        let b2 = body.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 8192];
                let mut req = String::new();
                loop {
                    let n = s.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    req.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if req.contains("\r\n\r\n") {
                        break;
                    }
                }
                if req.is_empty() {
                    continue;
                }
                cap2.lock().unwrap().push(req.clone());
                if req.to_ascii_lowercase().contains("if-modified-since:") {
                    let _ = s.write_all(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let range = req.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case("range") { Some(v.trim().to_string()) } else { None }
                });
                if let Some(r) = range {
                    let spec = r.strip_prefix("bytes=").unwrap_or("");
                    let (a, b) = spec.split_once('-').unwrap_or(("0", "0"));
                    let start: usize = a.parse().unwrap_or(0);
                    let end: usize = b.parse().unwrap_or(b2.len().saturating_sub(1) as usize).min(b2.len().saturating_sub(1));
                    if start >= b2.len() {
                        let _ = s.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        continue;
                    }
                    let slice = &b2[start..=end];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\nConnection: close\r\n\r\n",
                        slice.len(), b2.len()
                    );
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(slice);
                } else {
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b2.len());
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(&b2);
                }
            }
        });
        let dir = temp_dir("seg");
        let dest = dir.join("seg.bin");
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 1;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 5;
        cfg.segment_min_bytes = 16;
        cfg.segment_parts = 4;
        let hf_cfg = HfConfig { endpoints: vec![HfEndpoint::Prefix(format!("http://127.0.0.1:{port}"))] };
        let oid = crate::sha256::sha256_hex(&body);
        let report = hf_download(&HfDownloadRequest {
            hf_url: "https://huggingface.co/org/model/resolve/main/seg.bin",
            dest: &dest,
            expected_oid: Some(&oid),
            token_input: None,
            if_modified_since: Some("Tue, 01 Dec 2026 00:00:00 GMT"),
            etag: None,
            config: &cfg,
            hf_config: &hf_cfg,
        })
        .unwrap();
        assert_eq!(report.sha256, oid);
        assert_eq!(fs::read(&dest).unwrap(), body);
        let reqs = capture.lock().unwrap().clone();
        // 出现多个 range 请求（分片），且有 If-Modified-Since
        assert!(reqs.iter().filter(|r| r.to_ascii_lowercase().contains("range: bytes=")).count() >= 2);
        assert!(reqs.iter().any(|r| r.to_ascii_lowercase().contains("if-modified-since:")));
        // 已有目标文件 + If-Modified-Since => 304 视为未修改（随后 sha 校验旧文件）
        let report2 = hf_download(&HfDownloadRequest {
            hf_url: "https://huggingface.co/org/model/resolve/main/seg.bin",
            dest: &dest,
            expected_oid: Some(&oid),
            token_input: None,
            if_modified_since: Some("Tue, 01 Dec 2026 00:00:00 GMT"),
            etag: None,
            config: &cfg,
            hf_config: &hf_cfg,
        })
        .unwrap();
        assert_eq!(report2.sha256, oid);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hf_download_classifies_401_403_and_backs_off_429_retry_after() {
        // 429 第一次，随后成功；Retry-After: 0 避免测试变慢
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let h2 = Arc::clone(&hits);
        thread::spawn(move || {
            let body = b"rate-limited-then-ok";
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let n = h2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if n < 2 {
                    let _ = s.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                } else {
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                    let _ = s.write_all(body);
                }
            }
        });
        let dir = temp_dir("429");
        let dest = dir.join("r.bin");
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 2;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 5;
        cfg.segment_min_bytes = 1024 * 1024;
        let hf_cfg = HfConfig { endpoints: vec![HfEndpoint::Prefix(format!("http://127.0.0.1:{port}"))] };
        // probe 用 Range 0-0 -> 第一次 429 健康探针失败，但全部探针失败会按候选顺序真下
        let report = hf_download(&HfDownloadRequest {
            hf_url: "https://huggingface.co/o/m/resolve/main/r.bin",
            dest: &dest,
            expected_oid: None,
            token_input: None,
            if_modified_since: None,
            etag: None,
            config: &cfg,
            hf_config: &hf_cfg,
        });
        assert!(report.is_ok(), "429 退避后应成功: {report:?}");
        assert_eq!(fs::read(&dest).unwrap(), b"rate-limited-then-ok");

        // 401/403 归类（纯分类函数 + 下载路径）
        let e401 = super::super::classify_http_status(401, None);
        let e403 = super::super::classify_http_status(403, None);
        let e429 = super::super::classify_http_status(429, Some("3"));
        assert_eq!(e401.kind_str(), "unauthorized");
        assert_eq!(e403.kind_str(), "forbidden");
        assert_eq!(e429.kind_str(), "rate_limited");
        assert_eq!(e429.retry_after_ms, Some(3000));
        // 401 服务器只返回 401：不允许自动重试，直接 unauthorized
        let l401 = TcpListener::bind("127.0.0.1:0").unwrap();
        let p401 = l401.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in l401.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = s.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        let hf401 = HfConfig { endpoints: vec![HfEndpoint::Prefix(format!("http://127.0.0.1:{p401}"))] };
        let err = hf_download(&HfDownloadRequest {
            hf_url: "https://huggingface.co/o/m/resolve/main/x.bin",
            dest: &dir.join("x.bin"),
            expected_oid: None,
            token_input: None,
            if_modified_since: None,
            etag: None,
            config: &cfg,
            hf_config: &hf401,
        })
        .unwrap_err();
        assert_eq!(err.kind_str(), "unauthorized");
        let _ = hits;
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hf_redirect_cross_origin_strips_authorization_and_token_host_policy() {
        // 目标 CDN 服务器（不同 origin）
        let body = b"cdn-redirect-body".to_vec();
        let cdn_capture = Arc::new(Mutex::new(Vec::new()));
        let cdn_port = spawn_file_server(body.clone(), Arc::clone(&cdn_capture));
        let redir = TcpListener::bind("127.0.0.1:0").unwrap();
        let rport = redir.local_addr().unwrap().port();
        let cap3 = Arc::new(Mutex::new(Vec::new()));
        let cap4 = Arc::clone(&cap3);
        thread::spawn(move || {
            for stream in redir.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                cap4.lock().unwrap().push(req);
                let head = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{cdn_port}/file.bin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = s.write_all(head.as_bytes());
            }
        });
        let dir = temp_dir("redir");
        let dest = dir.join("f.bin");
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 1;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 5;
        cfg.segment_min_bytes = 1024 * 1024;
        // 显式额外 Authorization 头：request_send 跨域重定向时必须去掉
        cfg.extra_headers = vec![("Authorization".into(), "Bearer must-not-leak".into())];
        let hf_cfg = HfConfig { endpoints: vec![HfEndpoint::Prefix(format!("http://127.0.0.1:{rport}"))] };
        let report = hf_download(&HfDownloadRequest {
            hf_url: "https://huggingface.co/o/m/resolve/main/f.bin",
            dest: &dest,
            expected_oid: None,
            token_input: None,
            if_modified_since: None,
            etag: None,
            config: &cfg,
            hf_config: &hf_cfg,
        })
        .unwrap();
        assert_eq!(report.sha256, crate::sha256::sha256_hex(&body));
        let cdn_reqs = cdn_capture.lock().unwrap().clone();
        assert!(!cdn_reqs.is_empty());
        assert!(cdn_reqs.iter().all(|r| !r.to_ascii_lowercase().contains("authorization")));
        let first_reqs = cap3.lock().unwrap().clone();
        assert!(first_reqs.iter().any(|r| r.to_ascii_lowercase().contains("authorization: bearer must-not-leak")));
        // token 仅官方 huggingface.co 附带，镜像/第三方不附带
        let h_off = headers_for_source(&cfg, "https://huggingface.co/o/m/resolve/main/f.bin", Some("tok"), None, None);
        assert!(h_off.iter().any(|(k, v)| k == "Authorization" && v == "Bearer tok"));
        let h_mirror = headers_for_source(&cfg, "https://hf-mirror.com/o/m/resolve/main/f.bin", Some("tok"), None, None);
        assert!(h_mirror.iter().all(|(k, _)| !k.eq_ignore_ascii_case("authorization")));
        let h_ms = headers_for_source(&cfg, "https://modelscope.cn/models/o/m/resolve/main/f.bin", Some("tok"), None, None);
        assert!(h_ms.iter().all(|(k, _)| !k.eq_ignore_ascii_case("authorization")));
        let _ = fs::remove_dir_all(&dir);
    }
}
