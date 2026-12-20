// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开标准：RFC 6749 OAuth 2.0、RFC 7636 PKCE、RFC 8252 原生应用回环重定向。
//
//! 桌面/移动原生 OAuth 辅助：loopback 监听（127.0.0.1 随机端口）、state + PKCE(S256) 校验、
//! 授权码接收、token 交换与刷新（form POST）。token 不实现 Debug 明文、不进日志/错误文本。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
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

    /// 等待一次授权回调并校验 state；只接受 127.0.0.1 回环连接。
    /// 本机伪造的无效请求（错 state / 缺 code / 非 /callback 路径 / 带 error 但 state 不匹配）
    /// 只回 400 后继续监听，不能提前终止正常授权；连续无效请求过多才失败。
    pub fn accept_once(&self, expected_state: &str, timeout: Duration) -> Result<String, OAuthError> {
        let deadline = Instant::now() + timeout;
        let mut bad_attempts = 0usize;
        const MAX_BAD_ATTEMPTS: usize = 8;
        loop {
            if Instant::now() >= deadline {
                return Err(OAuthError::Timeout);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let _ = self.listener.set_nonblocking(true);
            match self.listener.accept() {
                Ok((mut stream, _peer)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                    let mut buf = [0u8; 8192];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let target = parts.next().unwrap_or("");
                    let path_ok = target == "/callback" || target.starts_with("/callback?");
                    if method != "GET" || !path_ok {
                        Self::respond(&mut stream, "404 Not Found", "<h3>证道 OAuth 回调：路径无效</h3>");
                        bad_attempts += 1;
                        if bad_attempts >= MAX_BAD_ATTEMPTS {
                            return Err(OAuthError::Protocol("无效 OAuth 回调次数过多".into()));
                        }
                        continue;
                    }
                    let params = parse_query(target);
                    let get = |name: &str| -> Option<String> {
                        params.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
                    };
                    let state = get("state").unwrap_or_default();
                    if !constant_time_eq(&state, expected_state) {
                        Self::respond(&mut stream, "400 Bad Request", "<h3>state 校验失败，已拒绝</h3>");
                        bad_attempts += 1;
                        if bad_attempts >= MAX_BAD_ATTEMPTS {
                            return Err(OAuthError::StateMismatch);
                        }
                        continue;
                    }
                    if let Some(err) = get("error") {
                        let desc = get("error_description").unwrap_or_else(|| err.clone());
                        Self::respond(&mut stream, "400 Bad Request", "<h3>授权失败，可关闭此页面</h3>");
                        return Err(OAuthError::AccessDenied(desc));
                    }
                    let code = get("code").unwrap_or_default();
                    if code.is_empty() {
                        Self::respond(&mut stream, "400 Bad Request", "<h3>缺少授权码</h3>");
                        bad_attempts += 1;
                        if bad_attempts >= MAX_BAD_ATTEMPTS {
                            return Err(OAuthError::Protocol("回调缺少 code".into()));
                        }
                        continue;
                    }
                    Self::respond(&mut stream, "200 OK", "<h3>授权完成，可返回证道</h3>");
                    return Ok(code);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    let nap = remaining.min(Duration::from_millis(20));
                    std::thread::sleep(nap);
                }
                Err(e) => return Err(OAuthError::Network(format!("等待回环回调失败: {e}"))),
            }
        }
    }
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

/// 极简 JSON 字段提取（只取顶层字符串/数字，够 OAuth token 响应使用）。
pub fn json_get_string(body: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut from = 0usize;
    while let Some(i) = body[from..].find(&needle) {
        let start = from + i + needle.len();
        let rest = body[start..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = rest.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => return Some(out),
                        '\\' => {
                            if let Some(n) = chars.next() {
                                match n {
                                    'n' => out.push('\n'),
                                    't' => out.push('\t'),
                                    'r' => out.push('\r'),
                                    'u' => {
                                        let hex: String = chars.by_ref().take(4).collect();
                                        if let Ok(v) = u32::from_str_radix(&hex, 16) {
                                            if let Some(ch) = char::from_u32(v) {
                                                out.push(ch);
                                            }
                                        }
                                    }
                                    other => out.push(other),
                                }
                            }
                        }
                        c => out.push(c),
                    }
                }
            }
        }
        from = start;
    }
    None
}

pub fn json_get_u64(body: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    let i = body.find(&needle)?;
    let rest = body[i + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn parse_token_set(body: &str) -> Result<TokenSet, OAuthError> {
    let access_token = json_get_string(body, "access_token")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| OAuthError::Protocol("token 响应缺少 access_token".into()))?;
    let token_type = json_get_string(body, "token_type").unwrap_or_else(|| "Bearer".into());
    Ok(TokenSet {
        access_token,
        refresh_token: json_get_string(body, "refresh_token").filter(|s| !s.is_empty()),
        token_type,
        expires_in: json_get_u64(body, "expires_in"),
        scope: json_get_string(body, "scope"),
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
}