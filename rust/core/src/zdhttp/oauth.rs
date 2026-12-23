// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开标准：RFC 6749 OAuth 2.0、RFC 7636 PKCE、RFC 8252 原生应用回环重定向。
//
//! 桌面/移动原生 OAuth 辅助：loopback 监听（127.0.0.1 随机端口）、state + PKCE(S256) 校验、
//! 授权码接收、token 交换与刷新（form POST）。token 不实现 Debug 明文、不进日志/错误文本。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use rustls::crypto::ring::default_provider;
use sha2::{Digest, Sha256};

use super::{
    parse_retry_after_ms, query_urlencoded, send, HttpRequest, SendOptions,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OAuthError {
    StateMismatch,
    AccessDenied(String),
    Unauthorized,
    Forbidden,
    RateLimited { retry_after_ms: u64 },
    Http(u16),
    Network(String),
    Protocol(String),
    Timeout,
    Cancelled,
}

impl std::fmt::Display for OAuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OAuthError::StateMismatch => write!(f, "OAuth state 校验失败（可能 CSRF/回调串台）"),
            OAuthError::AccessDenied(e) => write!(f, "OAuth 授权被拒绝：{e}"),
            OAuthError::Unauthorized => write!(f, "OAuth 401：客户端凭证/授权码无效"),
            OAuthError::Forbidden => write!(f, "OAuth 403：无权访问"),
            OAuthError::RateLimited { retry_after_ms } => write!(f, "OAuth 429：频率限制，建议退避 {retry_after_ms}ms"),
            OAuthError::Http(s) => write!(f, "OAuth HTTP {s}"),
            OAuthError::Network(m) => write!(f, "OAuth 网络错误：{m}"),
            OAuthError::Protocol(m) => write!(f, "OAuth 协议错误：{m}"),
            OAuthError::Timeout => write!(f, "OAuth 回调超时"),
            OAuthError::Cancelled => write!(f, "OAuth 已取消"),
        }
    }
}

impl std::error::Error for OAuthError {}

/// 令牌集合：Debug 永远脱敏，防止误进日志。
#[derive(Clone)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub token_type: String,
    pub expires_in: Option<u64>,
    pub scope: Option<String>,
}

impl std::fmt::Debug for TokenSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenSet")
            .field("access_token", &"<redacted>")
            .field("refresh_token", &self.refresh_token.as_ref().map(|_| "<redacted>"))
            .field("token_type", &self.token_type)
            .field("expires_in", &self.expires_in)
            .field("scope", &self.scope)
            .finish()
    }
}

fn b64url_nopad(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4 + 2) / 3);
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    match bytes.len() - i {
        1 => {
            let n = (bytes[i] as u32) << 16;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
        }
        2 => {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        _ => {}
    }
    out
}

fn random_token(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut bytes = vec![0u8; len];
    default_provider().secure_random.fill(&mut bytes).expect("secure_random");
    bytes.into_iter().map(|b| ALPHABET[(b as usize) % ALPHABET.len()] as char).collect()
}

/// 生成 PKCE code_verifier（43–128 字符，RFC 7636 unreserved 字符集）。
pub fn generate_pkce_verifier() -> String {
    random_token(64)
}

/// 由 verifier 计算 S256 code_challenge（base64url 无填充）。
pub fn challenge_for_verifier(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    b64url_nopad(&digest)
}

/// 生成 PKCE 对：(verifier, challenge)。
pub fn generate_pkce() -> (String, String) {
    let v = generate_pkce_verifier();
    let c = challenge_for_verifier(&v);
    (v, c)
}

pub fn generate_state() -> String {
    random_token(32)
}

/// 常量时间比较（长度不同直接 false，内容逐字节异或）。
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// 构造浏览器授权 URL（已做 query 百分号编码）。
pub fn build_auth_url(
    auth_endpoint: &str,
    client_id: &str,
    redirect_uri: &str,
    scope: Option<&str>,
    state: &str,
    code_challenge: &str,
    extra_params: &[(&str, &str)],
) -> String {
    let mut pairs: Vec<(&str, &str)> = vec![
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("state", state),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
    ];
    if let Some(s) = scope {
        if !s.is_empty() {
            pairs.push(("scope", s));
        }
    }
    pairs.extend_from_slice(extra_params);
    let q = query_urlencoded(&pairs);
    let sep = if auth_endpoint.contains('?') { '&' } else { '?' };
    format!("{auth_endpoint}{sep}{q}")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query(path_and_query: &str) -> Vec<(String, String)> {
    let Some((_, q)) = path_and_query.split_once('?') else {
        return Vec::new();
    };
    q.split('&')
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            Some((percent_decode(k), percent_decode(v)))
        })
        .collect()
}

/// 本机回环回调监听器：绑定 127.0.0.1 随机端口。
pub struct LoopbackReceiver {
    listener: TcpListener,
    port: u16,
}

impl LoopbackReceiver {
    pub fn bind() -> Result<Self, OAuthError> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| OAuthError::Network(format!("绑定回环端口失败: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| OAuthError::Network(format!("读取回环端口失败: {e}")))?
            .port();
        Ok(Self { listener, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    fn respond(stream: &mut TcpStream, status: &str, body: &str) {
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
    }

    fn reject_outcome(
        stream: &mut TcpStream,
        status: &str,
        body: &str,
        kind: LoopbackReject,
        tx: &mpsc::Sender<LoopbackOutcome>,
    ) {
        Self::respond(stream, status, body);
        let _ = tx.send(LoopbackOutcome::Reject(kind));
    }

    /// 单连接处理器：有界读取完整 HTTP 请求头，总读取时间受 min(3s, 回调总 deadline) 约束。
    /// 它运行在独立线程里，慢连接不会阻塞监听线程接收其他回环连接。
    fn handle_loopback_connection(
        mut stream: TcpStream,
        expected_state: String,
        deadline: Instant,
        tx: mpsc::Sender<LoopbackOutcome>,
    ) {
        const MAX_REQ_BYTES: usize = 8192;
        const MAX_HEADERS: usize = 64;
        const MAX_TARGET_BYTES: usize = 2048;
        let conn_deadline = deadline.min(Instant::now() + Duration::from_secs(3));
        let mut req = Vec::with_capacity(1024);
        let mut chunk = [0u8; 1024];
        let header_end = loop {
            let now = Instant::now();
            if now >= conn_deadline {
                Self::reject_outcome(&mut stream, "400 Bad Request", "<h3>OAuth 回调请求超时</h3>", LoopbackReject::Malformed, &tx);
                return;
            }
            let remaining = conn_deadline.saturating_duration_since(now).max(Duration::from_millis(1));
            let _ = stream.set_read_timeout(Some(remaining));
            match stream.read(&mut chunk) {
                Ok(0) => {
                    Self::reject_outcome(&mut stream, "400 Bad Request", "<h3>OAuth 回调请求不完整</h3>", LoopbackReject::Malformed, &tx);
                    return;
                }
                Ok(n) => {
                    if req.len() + n > MAX_REQ_BYTES {
                        Self::reject_outcome(&mut stream, "400 Bad Request", "<h3>OAuth 回调请求过大</h3>", LoopbackReject::Malformed, &tx);
                        return;
                    }
                    req.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos;
                    }
                    if let Some(pos) = req.windows(2).position(|w| w == b"\n\n") {
                        break pos;
                    }
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    Self::reject_outcome(&mut stream, "400 Bad Request", "<h3>OAuth 回调请求不完整</h3>", LoopbackReject::Malformed, &tx);
                    return;
                }
                Err(_) => {
                    let _ = tx.send(LoopbackOutcome::Reject(LoopbackReject::Malformed));
                    return;
                }
            }
        };
        let head = String::from_utf8_lossy(&req[..header_end]);
        let mut lines = head.lines();
        let first = lines.next().unwrap_or("");
        if head.lines().count() > MAX_HEADERS + 1 {
            Self::reject_outcome(&mut stream, "400 Bad Request", "<h3>OAuth 回调请求头过多</h3>", LoopbackReject::Malformed, &tx);
            return;
        }
        let mut parts = first.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        let version = parts.next().unwrap_or("");
        if target.len() > MAX_TARGET_BYTES {
            Self::reject_outcome(&mut stream, "400 Bad Request", "<h3>OAuth 回调 URL 过长</h3>", LoopbackReject::Malformed, &tx);
            return;
        }
        let path_only = target.split('?').next().unwrap_or("");
        let path_ok = path_only == "/callback";
        if method != "GET" || !path_ok || !version.starts_with("HTTP/1.") {
            Self::reject_outcome(&mut stream, "404 Not Found", "<h3>证道 OAuth 回调：路径无效</h3>", LoopbackReject::Path, &tx);
            return;
        }
        let params = parse_query(target);
        let get = |name: &str| -> Option<String> {
            params.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
        };
        let state = get("state").unwrap_or_default();
        if !constant_time_eq(&state, &expected_state) {
            Self::reject_outcome(&mut stream, "400 Bad Request", "<h3>state 校验失败，已拒绝</h3>", LoopbackReject::State, &tx);
            return;
        }
        if let Some(err) = get("error") {
            let desc = get("error_description").unwrap_or_else(|| err.clone());
            Self::respond(&mut stream, "400 Bad Request", "<h3>授权失败，可关闭此页面</h3>");
            let _ = tx.send(LoopbackOutcome::AccessDenied(desc));
            return;
        }
        let code = get("code").unwrap_or_default();
        if code.is_empty() {
            Self::reject_outcome(&mut stream, "400 Bad Request", "<h3>缺少授权码</h3>", LoopbackReject::MissingCode, &tx);
            return;
        }
        Self::respond(&mut stream, "200 OK", "<h3>授权完成，可返回证道</h3>");
        let _ = tx.send(LoopbackOutcome::Code(code));
    }

    /// 等待一次授权回调并校验 state；只接受 127.0.0.1 回环连接。
    /// 每个连接交给独立有界读取线程，监听线程持续 accept，慢连接不会独占整个授权等待；
    /// 连接总数、单请求字节/请求头/URL 长度、单连接读取期限和累计无效请求数分别限额。
    pub fn accept_once(&self, expected_state: &str, timeout: Duration) -> Result<String, OAuthError> {
        let deadline = Instant::now() + timeout;
        let mut bad_attempts = 0usize;
        let mut accepted = 0usize;
        const MAX_BAD_ATTEMPTS: usize = 8;
        const MAX_CONNECTIONS: usize = 16;
        let (tx, rx) = mpsc::channel::<LoopbackOutcome>();
        let _ = self.listener.set_nonblocking(true);
        loop {
            // 先处理已完成的回调，不因后续慢连接被拖延。
            while let Ok(outcome) = rx.try_recv() {
                match outcome {
                    LoopbackOutcome::Code(code) => return Ok(code),
                    LoopbackOutcome::AccessDenied(desc) => return Err(OAuthError::AccessDenied(desc)),
                    LoopbackOutcome::Reject(kind) => {
                        bad_attempts += 1;
                        if bad_attempts >= MAX_BAD_ATTEMPTS {
                            return Err(match kind {
                                LoopbackReject::State => OAuthError::StateMismatch,
                                LoopbackReject::MissingCode => OAuthError::Protocol("回调缺少 code".into()),
                                LoopbackReject::Path | LoopbackReject::Malformed => {
                                    OAuthError::Protocol("无效 OAuth 回调次数过多".into())
                                }
                            });
                        }
                    }
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(OAuthError::Timeout);
            }
            match self.listener.accept() {
                Ok((mut stream, _peer)) => {
                    if accepted >= MAX_CONNECTIONS {
                        Self::respond(&mut stream, "429 Too Many Requests", "<h3>OAuth 回调连接过多</h3>");
                        return Err(OAuthError::Protocol("OAuth 回调连接次数过多".into()));
                    }
                    accepted += 1;
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                    let tx_conn = tx.clone();
                    let state = expected_state.to_string();
                    if thread::Builder::new()
                        .name("zd-oauth-loopback".into())
                        .spawn(move || Self::handle_loopback_connection(stream, state, deadline, tx_conn))
                        .is_err()
                    {
                        return Err(OAuthError::Network("创建 OAuth 回调处理线程失败".into()));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    thread::sleep(remaining.min(Duration::from_millis(5)));
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(OAuthError::Network(format!("等待回环回调失败: {e}"))),
            }
        }
    }
}

#[derive(Debug)]
enum LoopbackOutcome {
    Code(String),
    AccessDenied(String),
    Reject(LoopbackReject),
}

#[derive(Debug, Clone, Copy)]
enum LoopbackReject {
    Path,
    State,
    MissingCode,
    Malformed,
}

pub fn classify_oauth_error(status: u16, retry_after: Option<&str>) -> OAuthError {
    match status {
        400 => OAuthError::Protocol("HTTP 400 授权请求非法/授权码失效".into()),
        401 => OAuthError::Unauthorized,
        403 => OAuthError::Forbidden,
        429 => OAuthError::RateLimited {
            retry_after_ms: parse_retry_after_ms(retry_after).unwrap_or(1_000),
        },
        other => OAuthError::Http(other),
    }
}

/// 取顶层 JSON 对象字段（重复键按解析器口径取最后一个值）。
fn token_field<'a>(pairs: &'a [(String, crate::providerstore::J)], key: &str) -> Option<&'a crate::providerstore::J> {
    pairs.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn token_string_field(
    pairs: &[(String, crate::providerstore::J)],
    key: &str,
) -> Result<Option<String>, OAuthError> {
    use crate::providerstore::J;
    match token_field(pairs, key) {
        None | Some(J::Null) => Ok(None),
        Some(J::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(OAuthError::Protocol(format!("token 响应字段 {key} 类型非法"))),
    }
}

fn parse_token_set(body: &str) -> Result<TokenSet, OAuthError> {
    use crate::providerstore::{parse_json, J};
    let root = parse_json(body, "OAuth token 响应").map_err(OAuthError::Protocol)?;
    let J::Obj(pairs) = root else {
        return Err(OAuthError::Protocol("token 响应根节点必须是 JSON 对象".into()));
    };
    let access_token = token_string_field(&pairs, "access_token")?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| OAuthError::Protocol("token 响应缺少 access_token".into()))?;
    let token_type = token_string_field(&pairs, "token_type")?
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Bearer".into());
    let expires_in = match token_field(&pairs, "expires_in") {
        None | Some(J::Null) => None,
        Some(J::Num(n)) => Some(
            n.parse::<u64>()
                .map_err(|_| OAuthError::Protocol("token 响应字段 expires_in 非法".into()))?,
        ),
        Some(J::Str(s)) => Some(
            s.parse::<u64>()
                .map_err(|_| OAuthError::Protocol("token 响应字段 expires_in 非法".into()))?,
        ),
        Some(_) => return Err(OAuthError::Protocol("token 响应字段 expires_in 类型非法".into())),
    };
    Ok(TokenSet {
        access_token,
        refresh_token: token_string_field(&pairs, "refresh_token")?.filter(|s| !s.is_empty()),
        token_type,
        expires_in,
        scope: token_string_field(&pairs, "scope")?,
    })
}

fn token_request(params: &[(&str, &str)], opts: &SendOptions, token_endpoint: &str) -> Result<TokenSet, OAuthError> {
    let req = HttpRequest::post(token_endpoint)
        .header("Accept", "application/json")
        .form(params);
    let send_opts = SendOptions {
        follow_redirects: false,
        ..opts.clone()
    };
    let mut resp = send(&req, &send_opts).map_err(|e| {
        if e.contains("取消") {
            OAuthError::Cancelled
        } else {
            OAuthError::Network(e)
        }
    })?;
    if resp.status != 200 {
        let ra = resp.header("retry-after").map(str::to_string);
        return Err(classify_oauth_error(resp.status, ra.as_deref()));
    }
    let mut body = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = resp
            .read_body(&mut buf)
            .map_err(|e| OAuthError::Network(format!("读取 token 响应失败: {e}")))?;
        if n == 0 {
            break;
        }
        if body.len() + n > 64 * 1024 {
            return Err(OAuthError::Protocol("token 响应过大".into()));
        }
        body.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8(body).map_err(|_| OAuthError::Protocol("token 响应非 UTF-8".into()))?;
    parse_token_set(&text)
}

/// 授权码换取 token（application/x-www-form-urlencoded POST，含 PKCE code_verifier）。
pub fn exchange_code(
    token_endpoint: &str,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    opts: &SendOptions,
) -> Result<TokenSet, OAuthError> {
    let params = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id),
        ("code_verifier", code_verifier),
    ];
    token_request(&params, opts, token_endpoint)
}

/// 用 refresh_token 刷新 access_token（form POST）。
pub fn refresh_token(
    token_endpoint: &str,
    client_id: &str,
    refresh: &str,
    opts: &SendOptions,
) -> Result<TokenSet, OAuthError> {
    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh),
        ("client_id", client_id),
    ];
    token_request(&params, opts, token_endpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn spawn_oauth_server(status: &'static str, body: &'static str, capture: Arc<Mutex<String>>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming().take(3) {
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
                if let Ok(mut g) = capture.lock() {
                    *g = req;
                }
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes());
                let _ = s.flush();
            }
        });
        port
    }

    #[test]
    fn pkce_s256_matches_rfc7636_vector_and_challenge_is_url_safe() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(challenge_for_verifier(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let (v, c) = generate_pkce();
        assert!(v.len() >= 43 && v.len() <= 128);
        assert!(!c.contains('='));
        assert_eq!(challenge_for_verifier(&v), c);
        assert_ne!(generate_state(), generate_state());
    }

    #[test]
    fn auth_url_encodes_state_challenge_and_redirect() {
        let url = build_auth_url(
            "https://auth.example.com/authorize",
            "client 1",
            "http://127.0.0.1:43210/callback",
            Some("read write"),
            "st&ate",
            "challenge_abc",
            &[("prompt", "select_account")],
        );
        assert!(url.starts_with("https://auth.example.com/authorize?"));
        assert!(url.contains("client_id=client%201"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A43210%2Fcallback"));
        assert!(url.contains("state=st%26ate"));
        assert!(url.contains("code_challenge=challenge_abc"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("prompt=select_account"));
    }

    #[test]
    fn loopback_ignores_wrong_state_and_accepts_valid_code() {
        let rx = LoopbackReceiver::bind().unwrap();
        assert!(rx.redirect_uri().starts_with("http://127.0.0.1:"));
        assert_ne!(rx.port(), 0);
        let uri = rx.redirect_uri();
        let addr = uri.strip_prefix("http://").unwrap().split('/').next().unwrap().to_string();
        let t = thread::spawn(move || {
            // 先发一个本机伪造的错误 state / 相似路径，不能提前终止正常授权流程。
            let mut s = TcpStream::connect(&addr).unwrap();
            let _ = s.write_all(b"GET /callback?code=evil&state=WRONG HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            assert!(resp.contains("400 Bad Request"), "resp={resp}");
            drop(s);
            let mut s = TcpStream::connect(&addr).unwrap();
            let _ = s.write_all(b"GET /callback-evil?code=evil&state=good-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
            let mut resp2 = String::new();
            let _ = s.read_to_string(&mut resp2);
            assert!(resp2.contains("404 Not Found"), "resp2={resp2}");
            drop(s);
            let mut s = TcpStream::connect(&addr).unwrap();
            let _ = s.write_all(b"GET /callback?code=auth-code-123&state=good-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
            let mut resp3 = String::new();
            let _ = s.read_to_string(&mut resp3);
            assert!(resp3.contains("200 OK"), "resp3={resp3}");
        });
        let code = rx.accept_once("good-state", Duration::from_secs(4)).unwrap();
        assert_eq!(code, "auth-code-123");
        t.join().unwrap();
    }

    #[test]
    fn loopback_caps_invalid_state_attempts() {
        let rx = LoopbackReceiver::bind().unwrap();
        let addr = rx.redirect_uri().strip_prefix("http://").unwrap().split('/').next().unwrap().to_string();
        let t = thread::spawn(move || {
            for _ in 0..8 {
                let mut s = TcpStream::connect(&addr).unwrap();
                let _ = s.write_all(b"GET /callback?code=evil&state=wrong HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
                let mut resp = String::new();
                let _ = s.read_to_string(&mut resp);
            }
        });
        let err = rx.accept_once("EXPECTED", Duration::from_secs(4)).unwrap_err();
        assert_eq!(err, OAuthError::StateMismatch);
        t.join().unwrap();
    }

    #[test]
    fn token_exchange_posts_form_and_redacts_debug() {
        let capture = Arc::new(Mutex::new(String::new()));
        let port = spawn_oauth_server(
            "200 OK",
            r#"{"access_token":"secret-access-xyz","refresh_token":"secret-refresh-xyz","token_type":"Bearer","expires_in":3600}"#,
            Arc::clone(&capture),
        );
        let opts = SendOptions::new();
        let tokens = exchange_code(
            &format!("http://127.0.0.1:{port}/token"),
            "my client",
            "code+a/b",
            "http://127.0.0.1:9999/callback",
            "verifier-~._",
            &opts,
        )
        .unwrap();
        assert_eq!(tokens.access_token, "secret-access-xyz");
        assert_eq!(tokens.refresh_token.as_deref(), Some("secret-refresh-xyz"));
        assert_eq!(tokens.expires_in, Some(3600));
        let req = capture.lock().unwrap().clone();
        assert!(req.starts_with("POST /token HTTP/1.1"), "{req}");
        assert!(req.to_ascii_lowercase().contains("content-type: application/x-www-form-urlencoded"));
        assert!(req.contains("grant_type=authorization_code"));
        assert!(req.contains("code=code%2Ba%2Fb"));
        assert!(req.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A9999%2Fcallback"));
        assert!(req.contains("client_id=my+client"));
        assert!(req.contains("code_verifier=verifier-~._"));
        let dbg = format!("{tokens:?}");
        assert!(!dbg.contains("secret-access-xyz"));
        assert!(!dbg.contains("secret-refresh-xyz"));
        assert!(dbg.contains("<redacted>"));
    }

    #[test]
    fn token_response_uses_top_level_json_ast_and_rejects_malformed() {
        let nested_decoy = r#"{
            "error": {"access_token":"nested-evil","expires_in":1},
            "access_token":"tok\u002d1",
            "refresh_token":"",
            "expires_in":"7200",
            "scope":"read write"
        }"#;
        let t = parse_token_set(nested_decoy).unwrap();
        assert_eq!(t.access_token, "tok-1");
        assert_eq!(t.refresh_token, None);
        assert_eq!(t.token_type, "Bearer");
        assert_eq!(t.expires_in, Some(7200));
        assert_eq!(t.scope.as_deref(), Some("read write"));

        for bad in [
            "not json",
            r#"["access_token"]"#,
            r#"{"access_token":123}"#,
            r#"{"access_token":"ok","expires_in":-1}"#,
            r#"{"access_token":"ok","expires_in":"soon"}"#,
            r#"{"access_token":"ok","token_type":1}"#,
            r#"{"access_token":""}"#,
        ] {
            assert!(matches!(parse_token_set(bad), Err(OAuthError::Protocol(_))), "bad={bad}");
        }
    }

    #[test]
    fn refresh_and_error_classification_401_403_429() {
        let capture = Arc::new(Mutex::new(String::new()));
        let port = spawn_oauth_server(
            "200 OK",
            r#"{"access_token":"new-access","refresh_token":"new-refresh","token_type":"bearer"}"#,
            Arc::clone(&capture),
        );
        let tokens = refresh_token(
            &format!("http://127.0.0.1:{port}/token"),
            "cid",
            "old refresh",
            &SendOptions::new(),
        )
        .unwrap();
        assert_eq!(tokens.access_token, "new-access");
        let req = capture.lock().unwrap().clone();
        assert!(req.contains("grant_type=refresh_token"));
        assert!(req.contains("refresh_token=old+refresh"));
        assert_eq!(classify_oauth_error(401, None), OAuthError::Unauthorized);
        assert_eq!(classify_oauth_error(403, None), OAuthError::Forbidden);
        assert_eq!(classify_oauth_error(429, Some("2")), OAuthError::RateLimited { retry_after_ms: 2000 });

        let port2 = spawn_oauth_server("401 Unauthorized", r#"{"error":"invalid_client"}"#, Arc::new(Mutex::new(String::new())));
        let err = exchange_code(&format!("http://127.0.0.1:{port2}/token"), "c", "bad", "http://127.0.0.1/cb", "v", &SendOptions::new()).unwrap_err();
        assert_eq!(err, OAuthError::Unauthorized);
    }

    fn loopback_addr(rx: &LoopbackReceiver) -> String {
        rx.redirect_uri()
            .strip_prefix("http://")
            .unwrap()
            .split('/')
            .next()
            .unwrap()
            .to_string()
    }

    #[test]
    fn loopback_slow_connection_does_not_block_valid_callback() {
        let rx = LoopbackReceiver::bind().unwrap();
        let addr = loopback_addr(&rx);
        let slow_addr = addr.clone();
        let slow = thread::spawn(move || {
            let _idle = TcpStream::connect(&slow_addr).unwrap();
            thread::sleep(Duration::from_millis(500));
        });
        let valid_addr = addr.clone();
        let valid = thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            let mut s = TcpStream::connect(&valid_addr).unwrap();
            let _ = s.write_all(b"GET /callback?code=fast-code&state=good HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            assert!(resp.contains("200 OK"), "resp={resp}");
        });
        let started = Instant::now();
        let code = rx.accept_once("good", Duration::from_secs(4)).unwrap();
        let elapsed = started.elapsed();
        assert_eq!(code, "fast-code");
        assert!(elapsed < Duration::from_secs(1), "慢连接不应拖住授权回调，elapsed={elapsed:?}");
        valid.join().unwrap();
        slow.join().unwrap();
    }

    #[test]
    fn loopback_reassembles_fragmented_request_and_rejects_oversized() {
        let rx = LoopbackReceiver::bind().unwrap();
        let addr = loopback_addr(&rx);
        let t = thread::spawn(move || {
            // 超长请求头应被拒并继续监听。
            let mut big = TcpStream::connect(&addr).unwrap();
            let mut req = b"GET /callback?code=evil&state=good HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Pad: ".to_vec();
            req.extend(std::iter::repeat_n(b'A', 9000));
            req.extend_from_slice(b"\r\n\r\n");
            let _ = big.write_all(&req);
            let mut resp = String::new();
            let _ = big.read_to_string(&mut resp);
            assert!(resp.contains("400 Bad Request"), "resp={resp}");
            // TCP 分片送达的合法请求必须被完整拼装。
            let mut s = TcpStream::connect(&addr).unwrap();
            let parts: [&[u8]; 3] = [
                b"GET /callback?code=frag",
                b"-code&state=good HTTP/1.1\r\nHo",
                b"st: 127.0.0.1\r\n\r\n",
            ];
            for part in parts {
                let _ = s.write_all(part);
                let _ = s.flush();
                thread::sleep(Duration::from_millis(60));
            }
            let mut resp2 = String::new();
            let _ = s.read_to_string(&mut resp2);
            assert!(resp2.contains("200 OK"), "resp2={resp2}");
        });
        let code = rx.accept_once("good", Duration::from_secs(4)).unwrap();
        assert_eq!(code, "frag-code");
        t.join().unwrap();
    }

    #[test]
    fn loopback_connection_cap_bounds_idle_connection_flood() {
        let rx = LoopbackReceiver::bind().unwrap();
        let addr = loopback_addr(&rx);
        let accepted = thread::spawn(move || rx.accept_once("good", Duration::from_secs(4)));
        let mut idle = Vec::new();
        for _ in 0..17 {
            if let Ok(s) = TcpStream::connect(&addr) {
                idle.push(s);
            }
            thread::sleep(Duration::from_millis(15));
        }
        let res = accepted.join().unwrap();
        assert!(res.is_err(), "超过连接上限应快速失败: {res:?}");
        let msg = res.unwrap_err().to_string();
        assert!(msg.contains("连接次数过多"), "msg={msg}");
        drop(idle);
    }
}
