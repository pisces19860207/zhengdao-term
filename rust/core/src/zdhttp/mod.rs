// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开标准：HTTP/1.1（RFC 9110/9112）、TLS（rustls 文档）、FIPS 180-4。
//
//! 第一方阻塞 HTTP/1.1 客户端（P5 第 24 项，去 OkHttp）。
//!
//! 覆盖：URL 解析、DNS 多地址回退、连接/读取超时、HTTP 代理（CONNECT 隧道与
//! 明文 absolute-form）、重定向（跳数上限、https→http 拒绝、跨域去掉 Authorization）、
//! Content-Length / chunked / EOF 响应体、keep-alive 连接池（可清空）、Range/206/416、
//! 4MiB 小文件流式上限、大文件多源重试/指数退避/慢速换源/`.part` 断点续传/
//! 16MiB 以上 4 分片并行与降级、SHA-256 校验、取消与异常分类。
//!
//! TLS 使用 `rustls` + `rustls-platform-verifier`（Android 系统 TrustManager /
//! 桌面系统证书库）；不引 reqwest/hyper/tokio，全部同步阻塞 IO。

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use rustls_platform_verifier::BuilderVerifierExt;

pub const MAX_SMALL_FILE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_ATTEMPTS_PER_URL: usize = 3;
pub const RETRY_BASE_DELAY_MS: u64 = 800;
pub const RETRY_MAX_DELAY_MS: u64 = 8_000;
pub const CONNECT_TIMEOUT_MS: u64 = 20_000;
pub const READ_TIMEOUT_MS: u64 = 60_000;
/// 下载连接建立上限：移动网络抖动时不能在一个不可达地址上干等 20s。
pub const DOWNLOAD_CONNECT_TIMEOUT_MS: u64 = 10_000;
/// 下载无数据停顿上限：超过即保留进度重建连接，避免弱网/旧连接假死拖 25s 以上。
pub const DOWNLOAD_READ_TIMEOUT_MS: u64 = 10_000;
/// 下载响应头等待上限：覆盖 connect 后又卡在响应头的情况。
pub const DOWNLOAD_HEADER_TIMEOUT_MS: u64 = 10_000;
/// 小文件单次请求的停顿上限（总预算仍由调用方 timeout_ms 决定）。
pub const FETCH_STALL_TIMEOUT_MS: u64 = 10_000;
pub const SPEED_MIN_BYTES_PER_SEC: u64 = 192 * 1024;
/// 单源/镜像分片慢速回收阈值（每片），只重建连接续传，不放弃源。
pub const SLOW_RECYCLE_MIN_BPS: u64 = 16 * 1024;
pub const SPEED_GRACE_MS: u64 = 15_000;
pub const SEGMENT_MIN_BYTES: u64 = 16 * 1024 * 1024;
pub const SEGMENT_PARTS: usize = 4;
const MAX_REDIRECTS: usize = 8;
const MAX_HEAD_BYTES: usize = 64 * 1024;
const MAX_POOL_PER_KEY: usize = 4;
const POOL_IDLE_MS: u64 = 60_000;

// ───────────────────────────── 基础解析 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path: String,
}

fn is_http_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.'
                        | b'^' | b'_' | b'`' | b'|' | b'~'
                )
        })
}

fn valid_method(method: &str) -> bool {
    is_http_token(method) && method.len() <= 32
}

fn valid_header_name(name: &str) -> bool {
    is_http_token(name)
}

fn valid_header_value(value: &str) -> bool {
    !value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0 || (b < 0x20 && b != b'\t') || b == 0x7f)
}

fn forbidden_user_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "host" | "content-length" | "transfer-encoding" | "connection" | "trailer" | "upgrade" | "proxy-connection"
    )
}

fn url_has_forbidden_chars(s: &str) -> bool {
    s.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n' || b < 0x20 || b == 0x7f || b == b' ')
}

impl Url {
    pub fn parse(input: &str) -> Result<Self, String> {
        let s = input.trim();
        if s.is_empty() {
            return Err("URL 为空".into());
        }
        if url_has_forbidden_chars(s) {
            return Err("URL 包含控制字符、空格或非法字符".into());
        }
        let (scheme, rest) = s
            .split_once("://")
            .ok_or_else(|| format!("URL 缺少 scheme：{input}"))?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(format!("不支持的协议：{scheme}"));
        }
        let rest = rest.split('#').next().unwrap_or(rest);
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        if authority.is_empty() {
            return Err("URL 缺少主机名".into());
        }
        if authority.contains('@') {
            return Err("不支持带用户信息的 URL".into());
        }
        let default_port = if scheme == "https" { 443 } else { 80 };
        let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
            let (h, after) = rest
                .split_once(']')
                .ok_or_else(|| format!("IPv6 地址缺少 ]：{authority}"))?;
            let p = if let Some(p) = after.strip_prefix(':') {
                p.parse::<u16>().map_err(|_| format!("端口非法：{after}"))?
            } else if after.is_empty() {
                default_port
            } else {
                return Err(format!("主机地址非法：{authority}"));
            };
            (h.to_string(), p)
        } else if let Some((h, p)) = authority.rsplit_once(':') {
            if h.is_empty() {
                return Err("URL 缺少主机名".into());
            }
            let port = p.parse::<u16>().map_err(|_| format!("端口非法：{p}"))?;
            (h.to_string(), port)
        } else {
            (authority.to_string(), default_port)
        };
        if host.is_empty() {
            return Err("URL 缺少主机名".into());
        }
        let path = if path.is_empty() { "/" } else { path };
        if host.bytes().any(|b| b <= 0x20 || b == 0x7f || b == b'/' || b == b'\\') {
            return Err("URL 主机名非法".into());
        }
        Ok(Self {
            scheme,
            host,
            port,
            path: path.to_string(),
        })
    }

    fn host_header(&self) -> String {
        let default_port = if self.scheme == "https" { 443 } else { 80 };
        if self.port == default_port {
            self.host.clone()
        } else if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn pool_key(&self, proxy: Option<&Proxy>) -> String {
        match proxy {
            Some(p) => format!(
                "{}|{}:{}|proxy={:?}:{}:{}",
                self.scheme, self.host, self.port, p.kind, p.host, p.port
            ),
            None => format!("{}|{}:{}", self.scheme, self.host, self.port),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProxyKind {
    Http,
    Socks5,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proxy {
    pub(crate) kind: ProxyKind,
    pub(crate) host: String,
    pub(crate) port: u16,
}

/// 请求是否使用"跟随当前系统代理"哨兵。
pub(crate) fn proxy_is_dynamic(raw: Option<&str>) -> bool {
    raw.map(str::trim) == Some(netstate::DYNAMIC_PROXY)
}

/// 解析请求代理：`@system` 实时读取最近网络快照，其余按显式代理处理。
pub(crate) fn parse_proxy_for_request(raw: Option<&str>) -> Result<Option<Proxy>, String> {
    let resolved = if proxy_is_dynamic(raw) {
        netstate::current_proxy()
    } else {
        raw.map(str::to_string)
    };
    parse_proxy(resolved.as_deref())
}

/// 清掉会随默认网络变化的进程级缓存（连接池 / DNS / 熔断器）。
pub(crate) fn reset_network_caches() {
    release_idle_resources();
    global_breaker().reset();
    dns::clear_cache();
}

fn parse_proxy(raw: Option<&str>) -> Result<Option<Proxy>, String> {
    let raw = raw.map(str::trim).filter(|s| !s.is_empty());
    let Some(raw) = raw else {
        return Ok(None);
    };
    let lower = raw.to_ascii_lowercase();
    let (kind, rest) = if let Some(r) = lower.strip_prefix("http://") {
        (ProxyKind::Http, &raw[raw.len() - r.len()..])
    } else if let Some(r) = lower.strip_prefix("socks5://") {
        (ProxyKind::Socks5, &raw[raw.len() - r.len()..])
    } else if let Some(r) = lower.strip_prefix("socks5h://") {
        (ProxyKind::Socks5, &raw[raw.len() - r.len()..])
    } else if lower.contains("://") {
        return Err(format!("不支持的代理协议：{raw}"));
    } else {
        (ProxyKind::Http, raw)
    };
    let rest = rest.trim_end_matches('/');
    let (host, port) = if let Some(r) = rest.strip_prefix('[') {
        let (h, after) = r.split_once(']').ok_or_else(|| format!("代理地址非法：{raw}"))?;
        let p = after
            .strip_prefix(':')
            .ok_or_else(|| format!("代理地址缺少端口：{raw}"))?
            .parse::<u16>()
            .map_err(|_| format!("代理端口非法：{raw}"))?;
        (h.to_string(), p)
    } else {
        let (h, p) = rest
            .rsplit_once(':')
            .ok_or_else(|| format!("代理地址缺少端口：{raw}"))?;
        let p = p.parse::<u16>().map_err(|_| format!("代理端口非法：{raw}"))?;
        (h.to_string(), p)
    };
    if host.is_empty() || port == 0 {
        return Err(format!("代理地址非法：{raw}"));
    }
    Ok(Some(Proxy { kind, host, port }))
}

fn resolve_location(base: &Url, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if loc.starts_with("http://") || loc.starts_with("https://") {
        return Ok(loc.to_string());
    }
    if let Some(rest) = loc.strip_prefix("//") {
        return Ok(format!("{}://{}", base.scheme, rest));
    }
    let origin = format!("{}://{}:{}", base.scheme, base.host, base.port);
    if loc.starts_with('/') {
        return Ok(format!("{origin}{loc}"));
    }
    let dir = match base.path.rfind('/') {
        Some(i) => &base.path[..=i],
        None => "/",
    };
    let merged = format!("{dir}{loc}");
    let mut parts: Vec<&str> = Vec::new();
    for seg in merged.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let trailing = merged.ends_with('/');
    let mut path = format!("/{}", parts.join("/"));
    if trailing && !path.ends_with('/') {
        path.push('/');
    }
    Ok(format!("{origin}{path}"))
}

// ───────────────────────────── 连接与 TLS ─────────────────────────────

enum Conn {
    Plain(TcpStream),
    Tls(StreamOwned<ClientConnection, TcpStream>),
}

impl Conn {
    fn set_timeouts(&self, read: Duration, write: Duration) -> io::Result<()> {
        let sock = match self {
            Conn::Plain(s) => s,
            Conn::Tls(s) => &s.sock,
        };
        sock.set_read_timeout(Some(read))?;
        sock.set_write_timeout(Some(write))?;
        Ok(())
    }

    fn try_clone_tcp(&self) -> io::Result<TcpStream> {
        match self {
            Conn::Plain(s) => s.try_clone(),
            Conn::Tls(s) => s.sock.try_clone(),
        }
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Conn::Plain(s) => s.read(buf),
            Conn::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Conn::Plain(s) => s.write(buf),
            Conn::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Conn::Plain(s) => s.flush(),
            Conn::Tls(s) => s.flush(),
        }
    }
}

fn tls_config() -> Result<Arc<ClientConfig>, String> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            // ring provider 作为进程默认 provider；重复安装会被忽略。
            let _ = rustls::crypto::ring::default_provider().install_default();
            let provider = rustls::crypto::ring::default_provider();
            let builder = ClientConfig::builder_with_provider(Arc::new(provider))
                .with_safe_default_protocol_versions()
                .map_err(|e| format!("TLS 协议配置失败: {e}"))?;
            let builder = builder
                .with_platform_verifier()
                .map_err(|e| format!("系统证书验证器初始化失败: {e}"))?;
            let config = builder.with_no_client_auth();
            Ok(Arc::new(config))
        })
        .clone()
}

struct PoolEntry {
    idle_since: Instant,
    reader: BufReader<Conn>,
}

fn pool() -> &'static Mutex<HashMap<String, Vec<PoolEntry>>> {
    static POOL: OnceLock<Mutex<HashMap<String, Vec<PoolEntry>>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn release_idle_resources() {
    let mut guard = pool().lock().unwrap_or_else(|p| p.into_inner());
    guard.clear();
}

fn pool_take(key: &str) -> Option<BufReader<Conn>> {
    let mut guard = pool().lock().unwrap_or_else(|p| p.into_inner());
    let now = Instant::now();
    if let Some(v) = guard.get_mut(key) {
        while let Some(e) = v.pop() {
            if now.duration_since(e.idle_since).as_millis() as u64 <= POOL_IDLE_MS {
                return Some(e.reader);
            }
        }
    }
    None
}

fn pool_put(key: &str, reader: BufReader<Conn>) {
    let mut guard = pool().lock().unwrap_or_else(|p| p.into_inner());
    let v = guard.entry(key.to_string()).or_default();
    if v.len() >= MAX_POOL_PER_KEY {
        v.remove(0);
    }
    v.push(PoolEntry {
        idle_since: Instant::now(),
        reader,
    });
}

fn system_resolve_addrs(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("解析 {host} 失败: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("解析 {host} 无地址"));
    }
    Ok(addrs)
}

fn resolve_addrs(host: &str, port: u16, force: bool, bypass_dns: bool) -> Result<Vec<SocketAddr>, String> {
    if bypass_dns {
        return system_resolve_addrs(host, port);
    }
    crate::zdhttp::dns::resolve(host, port, force)
}

/// RFC 8305 风格地址交错：IPv6/IPv4 交替发出，保留解析器返回的相对顺序。
fn interleave_addrs(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let mut v6: Vec<SocketAddr> = Vec::new();
    let mut v4: Vec<SocketAddr> = Vec::new();
    for a in addrs {
        if a.is_ipv6() { v6.push(a); } else { v4.push(a); }
    }
    let mut out = Vec::with_capacity(v6.len() + v4.len());
    let mut first_v6 = true;
    let (mut i, mut j) = (0, 0);
    while i < v6.len() || j < v4.len() {
        if first_v6 {
            if i < v6.len() { out.push(v6[i]); i += 1; }
            if j < v4.len() { out.push(v4[j]); j += 1; }
        } else {
            if j < v4.len() { out.push(v4[j]); j += 1; }
            if i < v6.len() { out.push(v6[i]); i += 1; }
        }
        first_v6 = !first_v6;
    }
    out
}

struct ActiveConnectAttempt(Option<Arc<AtomicUsize>>);

impl ActiveConnectAttempt {
    fn new(counter: Option<Arc<AtomicUsize>>) -> Self {
        if let Some(c) = &counter {
            c.fetch_add(1, Ordering::SeqCst);
        }
        Self(counter)
    }
}

impl Drop for ActiveConnectAttempt {
    fn drop(&mut self) {
        if let Some(c) = &self.0 {
            c.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

fn connect_tcp_addrs(addrs: Vec<SocketAddr>, timeout: Duration) -> Result<TcpStream, String> {
    connect_tcp_addrs_impl(addrs, timeout, None)
}

fn connect_tcp_addrs_impl(
    addrs: Vec<SocketAddr>,
    timeout: Duration,
    active_attempts: Option<Arc<AtomicUsize>>,
) -> Result<TcpStream, String> {
    // 限制解析结果数量，避免恶意/异常 DNS 返回大量地址放大线程与连接消耗。
    let mut addrs = interleave_addrs(addrs);
    addrs.truncate(8);
    if addrs.is_empty() {
        return Err("无可用地址".into());
    }
    if addrs.len() == 1 {
        return TcpStream::connect_timeout(&addrs[0], timeout)
            .map(|s| { let _ = s.set_nodelay(true); s })
            .map_err(|e| format!("{}: {e}", addrs[0]));
    }
    // Happy Eyeballs：首个地址先发 250ms，未成功再并发其余地址，谁先连上就用谁。
    // 每个 connect 尝试按 150ms 切片执行：done 置位后，未成功的线程在下一切片退出并关闭套接字，
    // 最多只启动 8 个尝试（地址已截断），避免阻塞 connect 在线程里滞留到完整超时。
    let (tx, rx) = mpsc::channel::<(SocketAddr, io::Result<TcpStream>)>();
    let done = Arc::new(AtomicBool::new(false));
    let mut idx = 0usize;
    let mut pending = 0usize;
    let mut last_err = String::from("无可用地址");
    let overall_deadline = Instant::now() + timeout + Duration::from_millis(250 * addrs.len() as u64);
    let mut next_launch = Instant::now();
    loop {
        if idx < addrs.len() && Instant::now() >= next_launch && !done.load(Ordering::SeqCst) {
            let addr = addrs[idx];
            let tx = tx.clone();
            let done_flag = Arc::clone(&done);
            let per = timeout.min(Duration::from_secs(10));
            let active = active_attempts.clone();
            let _ = thread::Builder::new().name("zd-http-he".into()).spawn(move || {
                let _active = ActiveConnectAttempt::new(active);
                if done_flag.load(Ordering::SeqCst) {
                    return;
                }
                let deadline = Instant::now() + per;
                let mut last_timeout = None;
                loop {
                    if done_flag.load(Ordering::SeqCst) {
                        return;
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        let err = last_timeout.unwrap_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "连接超时"));
                        let _ = tx.send((addr, Err(err)));
                        return;
                    }
                    let step = deadline.saturating_duration_since(now).min(Duration::from_millis(150));
                    match TcpStream::connect_timeout(&addr, step) {
                        Ok(s) => {
                            if done_flag.swap(true, Ordering::SeqCst) {
                                drop(s);
                            } else {
                                let _ = s.set_nodelay(true);
                                let _ = tx.send((addr, Ok(s)));
                            }
                            return;
                        }
                        Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {
                            last_timeout = Some(e);
                            // 回到循环顶部检查 done；其他尝试成功后不会再用新 socket 重试。
                        }
                        Err(e) => {
                            let _ = tx.send((addr, Err(e)));
                            return;
                        }
                    }
                }
            });
            idx += 1;
            pending += 1;
            next_launch = Instant::now() + Duration::from_millis(250);
        }
        if pending == 0 && idx >= addrs.len() {
            break;
        }
        let now = Instant::now();
        if now >= overall_deadline {
            done.store(true, Ordering::SeqCst);
            break;
        }
        let wait_until = if idx < addrs.len() { next_launch.min(overall_deadline) } else { overall_deadline };
        let wait = wait_until.saturating_duration_since(now).max(Duration::from_millis(1));
        match rx.recv_timeout(wait) {
            Ok((_addr, Ok(stream))) => {
                done.store(true, Ordering::SeqCst);
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Ok((addr, Err(e))) => {
                pending -= 1;
                last_err = format!("{addr}: {e}");
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    done.store(true, Ordering::SeqCst);
    Err(format!("连接失败: {last_err}"))
}

fn connect_tcp_with(host: &str, port: u16, timeout: Duration, bypass_dns: bool) -> Result<TcpStream, String> {
    let first = resolve_addrs(host, port, false, bypass_dns)?;
    match connect_tcp_addrs(first.clone(), timeout) {
        Ok(s) => Ok(s),
        Err(first_err) => {
            if bypass_dns {
                return Err(format!("连接 {host}:{port} 失败: {first_err}"));
            }
            // 失败后强制重解析（丢弃缓存）；若地址集合变化或网络切换后恢复，再试一轮。
            let second = resolve_addrs(host, port, true, false)?;
            if second == first {
                return Err(format!("连接 {host}:{port} 失败: {first_err}"));
            }
            connect_tcp_addrs(second, timeout)
                .map_err(|e| format!("连接 {host}:{port} 失败: {first_err} / 重解析后 {e}"))
        }
    }
}

fn connect_tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    connect_tcp_with(host, port, timeout, false)
}

/// 仅供 DoH/DoT 解析器自身连接使用：绕过可配置 DNS，直接系统解析。
pub(crate) fn tcp_connect_system(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    connect_tcp_with(host, port, timeout, true)
}

fn socks5_connect(stream: &mut TcpStream, target: &Url) -> Result<(), String> {
    stream
        .write_all(&[0x05, 0x01, 0x00])
        .and_then(|_| stream.flush())
        .map_err(|e| format!("SOCKS5 握手写失败: {e}"))?;
    let mut greet = [0u8; 2];
    stream.read_exact(&mut greet).map_err(|e| format!("SOCKS5 握手读取失败: {e}"))?;
    if greet != [0x05, 0x00] {
        return Err(format!("SOCKS5 无认证协商失败：{:02x?}", greet));
    }
    let host_bytes = target.host.as_bytes();
    if host_bytes.is_empty() || host_bytes.len() > 255 {
        return Err("SOCKS5 目标主机名过长".into());
    }
    let mut req = Vec::with_capacity(7 + host_bytes.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
    req.extend_from_slice(host_bytes);
    req.extend_from_slice(&target.port.to_be_bytes());
    stream
        .write_all(&req)
        .and_then(|_| stream.flush())
        .map_err(|e| format!("SOCKS5 CONNECT 写失败: {e}"))?;
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).map_err(|e| format!("SOCKS5 CONNECT 读取失败: {e}"))?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(format!("SOCKS5 CONNECT 失败：rep={}", head[1]));
    }
    let addr_len = match head[3] {
        0x01 => 4,
        0x04 => 16,
        0x03 => {
            let mut l = [0u8; 1];
            stream.read_exact(&mut l).map_err(|e| format!("SOCKS5 地址读取失败: {e}"))?;
            l[0] as usize
        }
        other => return Err(format!("SOCKS5 地址类型非法：{other}")),
    };
    let mut skip = vec![0u8; addr_len + 2];
    stream.read_exact(&mut skip).map_err(|e| format!("SOCKS5 绑定地址读取失败: {e}"))?;
    Ok(())
}

fn read_head_raw(stream: &mut TcpStream, what: &str) -> Result<String, String> {
    let mut buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    loop {
        let n = stream
            .read(&mut byte)
            .map_err(|e| format!("{what}读取失败: {e}"))?;
        if n == 0 {
            return Err(format!("{what}连接提前关闭"));
        }
        buf.push(byte[0]);
        if buf.len() > MAX_HEAD_BYTES {
            return Err(format!("{what}响应头过大"));
        }
        if buf.ends_with(b"\r\n\r\n") {
            return String::from_utf8(buf).map_err(|_| format!("{what}响应头非 UTF-8"));
        }
    }
}

fn proxy_connect(stream: &mut TcpStream, target: &Url) -> Result<(), String> {
    let req = format!(
        "CONNECT {} HTTP/1.1\r\nHost: {}\r\nProxy-Connection: keep-alive\r\nUser-Agent: zdhttp/1.0\r\n\r\n",
        target.authority(),
        target.authority()
    );
    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| format!("代理 CONNECT 写失败: {e}"))?;
    let head = read_head_raw(stream, "代理 CONNECT")?;
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| "代理 CONNECT 响应状态行非法".to_string())?;
    if status != 200 {
        return Err(format!("代理 CONNECT 失败：HTTP {status}"));
    }
    Ok(())
}

fn open_conn(
    url: &Url,
    proxy: Option<&Proxy>,
    connect_timeout: Duration,
    read_timeout: Duration,
) -> Result<Conn, String> {
    open_conn_ex(url, proxy, connect_timeout, read_timeout, false)
}

fn open_conn_ex(
    url: &Url,
    proxy: Option<&Proxy>,
    connect_timeout: Duration,
    read_timeout: Duration,
    bypass_dns: bool,
) -> Result<Conn, String> {
    open_conn_ex_tls(url, proxy, connect_timeout, read_timeout, bypass_dns, None)
}

/// `tls_override` 仅供本地 TLS 测试服注入受信根证书；生产路径传 `None` 走系统证书验证器。
fn open_conn_ex_tls(
    url: &Url,
    proxy: Option<&Proxy>,
    connect_timeout: Duration,
    read_timeout: Duration,
    bypass_dns: bool,
    tls_override: Option<Arc<ClientConfig>>,
) -> Result<Conn, String> {
    let (host, port) = match proxy {
        Some(p) => (p.host.as_str(), p.port),
        None => (url.host.as_str(), url.port),
    };
    let mut tcp = connect_tcp_with(host, port, connect_timeout, bypass_dns)?;
    tcp.set_read_timeout(Some(read_timeout))
        .and_then(|_| tcp.set_write_timeout(Some(connect_timeout)))
        .map_err(|e| format!("设置超时失败: {e}"))?;
    if let Some(p) = proxy {
        match p.kind {
            ProxyKind::Http => {
                if url.scheme == "https" {
                    proxy_connect(&mut tcp, url)?;
                }
            }
            ProxyKind::Socks5 => {
                socks5_connect(&mut tcp, url)?;
            }
        }
    }
    if url.scheme == "https" {
        let config = match tls_override {
            Some(c) => c,
            None => tls_config()?,
        };
        let server_name = ServerName::try_from(url.host.clone())
            .map_err(|e| format!("TLS 主机名非法 {}: {e}", url.host))?;
        let mut conn = ClientConnection::new(config, server_name)
            .map_err(|e| format!("TLS 初始化失败: {e}"))?;
        while conn.is_handshaking() {
            conn.complete_io(&mut tcp)
                .map_err(|e| format!("TLS 握手失败: {e}"))?;
        }
        let stream = StreamOwned::new(conn, tcp);
        let c = Conn::Tls(stream);
        c.set_timeouts(read_timeout, connect_timeout)
            .map_err(|e| format!("设置 TLS 超时失败: {e}"))?;
        Ok(c)
    } else {
        Ok(Conn::Plain(tcp))
    }
}

// ───────────────────────────── 请求/响应对象 ─────────────────────────────

#[derive(Debug, Clone)]
pub struct HopTrace {
    pub attempt: usize,
    pub url: String,
    pub status: u16,
    pub elapsed_ms: u64,
    pub action: String,
}

fn sanitized_url(u: &Url) -> String {
    let path = u.path.split('?').next().unwrap_or(&u.path);
    let path = path.split('#').next().unwrap_or(path);
    format!("{}://{}{}", u.scheme, u.authority(), path)
}

#[derive(Clone)]
pub enum Body {
    Empty,
    Bytes(Vec<u8>),
    Multipart(crate::zdhttp::multipart::Multipart),
}

impl Body {
    fn len(&self) -> Option<u64> {
        match self {
            Body::Empty => Some(0),
            Body::Bytes(b) => Some(b.len() as u64),
            Body::Multipart(m) => Some(m.content_length()),
        }
    }
    fn is_empty(&self) -> bool {
        matches!(self, Body::Empty) || matches!(self, Body::Bytes(b) if b.is_empty())
    }
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        match self {
            Body::Empty => Ok(()),
            Body::Bytes(b) => out.write_all(b),
            Body::Multipart(m) => m.write_to(out),
        }
    }
}

static EMPTY_BODY: Body = Body::Empty;

/// 百分号编码（RFC 3986 unreserved 保留；空格在 form 模式下编码为 '+'）。
pub fn percent_encode(input: &str, space_plus: bool) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else if space_plus && c == ' ' {
            out.push('+');
        } else {
            out.push('%');
            out.push_str(&format!("{:02X}", b));
        }
    }
    out
}

pub fn form_urlencoded(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k, true), percent_encode(v, true)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn query_urlencoded(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k, false), percent_encode(v, false)))
        .collect::<Vec<_>>()
        .join("&")
}

#[derive(Clone)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Body,
}

impl HttpRequest {
    pub fn new(method: &str, url: &str) -> Self {
        Self {
            method: method.to_ascii_uppercase(),
            url: url.to_string(),
            headers: Vec::new(),
            body: Body::Empty,
        }
    }
    pub fn get(url: &str) -> Self { Self::new("GET", url) }
    pub fn post(url: &str) -> Self { Self::new("POST", url) }
    pub fn put(url: &str) -> Self { Self::new("PUT", url) }
    pub fn delete(url: &str) -> Self { Self::new("DELETE", url) }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
    pub fn header_set(mut self, name: &str, value: &str) -> Self {
        self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
    /// 建连前的统一请求合法性校验：method/URL/header 注入与关键帧头覆盖一律拒绝。
    pub fn validate(&self) -> Result<(), String> {
        if !valid_method(&self.method) {
            return Err(format!("HTTP method 非法：{}", self.method));
        }
        Url::parse(&self.url)?;
        let mut content_length_seen = false;
        for (k, v) in &self.headers {
            if !valid_header_name(k) {
                return Err(format!("HTTP 请求头名非法：{k:?}"));
            }
            if !valid_header_value(v) {
                return Err(format!("HTTP 请求头值含 CR/LF/NUL/控制字符：{k}"));
            }
            if forbidden_user_header(k) {
                return Err(format!("不允许调用方覆盖关键协议头：{k}"));
            }
            if k.eq_ignore_ascii_case("content-length") {
                content_length_seen = true;
            }
        }
        let _ = content_length_seen;
        if let Some(len) = self.body.len() {
            let _ = len;
        }
        Ok(())
    }
    pub fn body(mut self, bytes: Vec<u8>) -> Self {
        self.body = Body::Bytes(bytes);
        self
    }
    pub fn form(self, pairs: &[(&str, &str)]) -> Self {
        let encoded = form_urlencoded(pairs);
        self.header_set("Content-Type", "application/x-www-form-urlencoded")
            .body(encoded.into_bytes())
    }
    pub fn json(self, json: &str) -> Self {
        self.header_set("Content-Type", "application/json")
            .body(json.as_bytes().to_vec())
    }
}

fn header_has(headers: &[(String, String)], name: &str) -> bool {
    headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

fn strip_cross_origin_headers(headers: &mut Vec<(String, String)>) {
    headers.retain(|(k, _)| {
        !k.eq_ignore_ascii_case("authorization")
            && !k.eq_ignore_ascii_case("proxy-authorization")
            && !k.eq_ignore_ascii_case("cookie")
            && !k.eq_ignore_ascii_case("host")
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EncodingKind {
    Identity,
    Gzip,
    Deflate,
}

struct BodyDecoder {
    kind: EncodingKind,
    dec: flate2::Decompress,
    pending: Vec<u8>,
    pos: usize,
    stream_end: bool,
    gzip_header_done: bool,
    gzip_deflate_done: bool,
    /// 已校验并消费完一个 gzip member 的尾部，等待判断是否还有后续 member。
    gzip_between_members: bool,
    gzip_crc: u32,
    gzip_isize: u32,
}

const fn crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut j = 0usize;
        while j < 8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
            j += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC32_TABLE: [u32; 256] = crc32_table();

/// 标准 IEEE 802.3 CRC32（gzip/RFC 1952 使用）。`crc` 初始为 0，可分段累加。
fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in data {
        c = CRC32_TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

impl BodyDecoder {
    fn from_headers(headers: &HashMap<String, String>) -> Result<Option<Self>, String> {
        let enc = headers
            .get("content-encoding")
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let kind = match enc.as_str() {
            "" | "identity" => return Ok(None),
            "gzip" | "x-gzip" => EncodingKind::Gzip,
            "deflate" => EncodingKind::Deflate,
            other => return Err(format!("不支持的 Content-Encoding：{other}")),
        };
        // 未启用 flate2 的 any_zlib 特性时没有 new_gzip：自行解析 gzip 头/尾并按 raw DEFLATE 解压。
        let dec = match kind {
            EncodingKind::Gzip => flate2::Decompress::new(false),
            EncodingKind::Deflate => flate2::Decompress::new(true),
            EncodingKind::Identity => unreachable!(),
        };
        Ok(Some(Self {
            kind,
            dec,
            pending: Vec::new(),
            pos: 0,
            stream_end: false,
            gzip_header_done: kind != EncodingKind::Gzip,
            gzip_deflate_done: false,
            gzip_between_members: false,
            gzip_crc: 0,
            gzip_isize: 0,
        }))
    }

    fn has_pending(&self) -> bool {
        self.pos < self.pending.len()
    }

    /// 当前停滞是因为 gzip 头/尾尚未收齐，继续读底层字节即可，不是解压器卡死。
    fn waiting_for_gzip_frame(&self) -> bool {
        self.kind == EncodingKind::Gzip
            && (!self.gzip_header_done || self.gzip_deflate_done || self.gzip_between_members)
    }

    /// gzip 已在一个 member 的边界上且没有待处理字节；底层报文读完时这才是完整结束。
    fn at_gzip_member_boundary(&self) -> bool {
        self.kind == EncodingKind::Gzip
            && self.gzip_between_members
            && !self.has_pending()
            && !self.stream_end
    }

    /// 解析 gzip 头（RFC 1952）：完整返回 true，字节不足返回 false，非法则报错。
    fn strip_gzip_header(&mut self) -> io::Result<bool> {
        if self.gzip_header_done {
            return Ok(true);
        }
        let p = &self.pending[self.pos..];
        if p.len() < 10 {
            return Ok(false);
        }
        if p[0] != 0x1f || p[1] != 0x8b || p[2] != 8 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "gzip 头非法"));
        }
        let flg = p[3];
        if flg & 0xE0 != 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "gzip 保留标志位非零"));
        }
        let mut off = 10usize;
        // FEXTRA: 2 字节 XLEN + XLEN 字节扩展字段
        if flg & 0x04 != 0 {
            if p.len() < off + 2 {
                return Ok(false);
            }
            let xlen = u16::from_le_bytes([p[off], p[off + 1]]) as usize;
            off += 2;
            if p.len() < off + xlen {
                return Ok(false);
            }
            off += xlen;
        }
        // FNAME / FCOMMENT: NUL 结尾字符串
        for bit in [0x08u8, 0x10u8] {
            if flg & bit != 0 {
                match p[off.min(p.len())..].iter().position(|b| *b == 0) {
                    Some(i) => off += i + 1,
                    None => return Ok(false),
                }
            }
        }
        // FHCRC: 头部（不含本字段）CRC32 的低 16 位
        if flg & 0x02 != 0 {
            if p.len() < off + 2 {
                return Ok(false);
            }
            let want = u16::from_le_bytes([p[off], p[off + 1]]);
            let got = (crc32_update(0, &p[..off]) & 0xFFFF) as u16;
            if want != got {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "gzip 头 CRC16 校验失败"));
            }
            off += 2;
        }
        self.pos += off;
        self.pending.drain(..self.pos);
        self.pos = 0;
        self.gzip_header_done = true;
        self.gzip_crc = 0;
        self.gzip_isize = 0;
        Ok(true)
    }

    /// 校验并消费当前 gzip member 的 8 字节尾部（CRC32 + ISIZE）。
    /// 字节不足返回 false 保持等待；校验失败报错；成功后重置为“等待下一个 member”。
    fn try_finish_gzip_trailer(&mut self) -> io::Result<bool> {
        let avail = &self.pending[self.pos..];
        if avail.len() < 8 {
            return Ok(false);
        }
        let want_crc = u32::from_le_bytes([avail[0], avail[1], avail[2], avail[3]]);
        let want_isize = u32::from_le_bytes([avail[4], avail[5], avail[6], avail[7]]);
        if want_crc != self.gzip_crc {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "gzip CRC32 校验失败（期望 {want_crc:08x}，实际 {:08x}）",
                    self.gzip_crc
                ),
            ));
        }
        if want_isize != self.gzip_isize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "gzip ISIZE 校验失败（期望 {want_isize}，实际 {}）",
                    self.gzip_isize
                ),
            ));
        }
        self.pos += 8;
        // RFC 1952 允许连续多个 member：重置解压器与校验状态，继续解析后续 member。
        self.dec = flate2::Decompress::new(false);
        self.gzip_header_done = false;
        self.gzip_deflate_done = false;
        self.gzip_between_members = true;
        self.gzip_crc = 0;
        self.gzip_isize = 0;
        Ok(true)
    }

    /// 把压缩数据喂给解压器；返回本次产出的明文字节数（0 可能表示需要更多输入）。
    fn pump(&mut self, input: &[u8], out: &mut [u8]) -> io::Result<usize> {
        if !input.is_empty() {
            if self.pos > 0 {
                self.pending.drain(..self.pos);
                self.pos = 0;
            }
            self.pending.extend_from_slice(input);
        }
        if self.stream_end {
            return Ok(0);
        }
        loop {
            if self.kind == EncodingKind::Gzip {
                loop {
                    if self.gzip_deflate_done {
                        // 尾部未收齐就等后续字节；收齐后解压器已重置，继续准备下一个 member。
                        if !self.try_finish_gzip_trailer()? {
                            return Ok(0);
                        }
                        continue;
                    }
                    if self.gzip_header_done {
                        break;
                    }
                    if self.gzip_between_members {
                        if self.pos >= self.pending.len() {
                            return Ok(0);
                        }
                        self.gzip_between_members = false;
                    }
                    if !self.strip_gzip_header()? {
                        return Ok(0);
                    }
                    break;
                }
            }
            let before_in = self.dec.total_in();
            let before_out = self.dec.total_out();
            let status = self
                .dec
                .decompress(&self.pending[self.pos..], out, flate2::FlushDecompress::None)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{:?} 解压失败: {e}", self.kind)))?;
            let consumed = (self.dec.total_in() - before_in) as usize;
            let produced = (self.dec.total_out() - before_out) as usize;
            self.pos += consumed;
            if self.kind == EncodingKind::Gzip && produced > 0 {
                self.gzip_crc = crc32_update(self.gzip_crc, &out[..produced]);
                self.gzip_isize = self.gzip_isize.wrapping_add(produced as u32);
            }
            if status == flate2::Status::StreamEnd {
                if self.kind == EncodingKind::Gzip {
                    self.gzip_deflate_done = true;
                    let trailer_done = self.try_finish_gzip_trailer()?;
                    if produced > 0 {
                        return Ok(produced);
                    }
                    if !trailer_done {
                        return Ok(0);
                    }
                    continue;
                }
                self.stream_end = true;
                return Ok(produced);
            }
            if produced > 0 {
                return Ok(produced);
            }
            if consumed == 0 && self.pos >= self.pending.len() {
                return Ok(0);
            }
            if consumed == 0 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "压缩响应解压停滞"));
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BodyMode {
    Length(u64),
    Chunked,
    Eof,
    Done,
}

pub struct HttpResponse {
    pub status: u16,
    pub final_url: String,
    pub headers: HashMap<String, String>,
    pub raw_headers: Vec<(String, String)>,
    pub trace: Vec<HopTrace>,
    reader: Option<BufReader<Conn>>,
    mode: BodyMode,
    chunk_remaining: u64,
    keep_alive: bool,
    pool_key: String,
    finished: bool,
    raw_done: bool,
    decoder: Option<BodyDecoder>,
    /// 整次请求总 deadline（含读取响应体）；None 表示仅受单次读超时/取消约束（SSE/大下载）。
    deadline: Option<Instant>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(&name.to_ascii_lowercase()).map(String::as_str)
    }

    /// 给外部看门狗用的底层 socket 副本：切网/取消/分片失败时 `shutdown` 它，
    /// 可让阻塞在 `read` 上的下载线程立刻醒来，而不是干等读超时。
    fn interrupt_handle(&self) -> Option<TcpStream> {
        self.reader.as_ref()?.get_ref().try_clone_tcp().ok()
    }

    /// 保留重复响应头（例如多条 Set-Cookie、多个 WWW-Authenticate）。
    pub fn headers_all(&self, name: &str) -> Vec<&str> {
        self.raw_headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.raw_done = true;
        self.mode = BodyMode::Done;
        if let Some(reader) = self.reader.take() {
            if self.keep_alive {
                pool_put(&self.pool_key, reader);
            }
        }
    }

    /// 解压流已到尾部时，确认 HTTP 报文本身也读到了结束位置再回收连接；
    /// 否则 chunked 的终止块等分帧字节会残留在连接里，污染后续复用。
    fn finish_decoded(&mut self) -> io::Result<()> {
        let mut discarded = 0u64;
        while !self.raw_done {
            let mut scratch = [0u8; 4096];
            match self.raw_read(&mut scratch) {
                Ok(0) => break,
                Ok(n) => {
                    discarded += n as u64;
                    if discarded > 64 * 1024 {
                        // 解压流之后还有大量多余数据：不冒险复用连接，直接丢弃。
                        self.finished = true;
                        self.raw_done = true;
                        self.mode = BodyMode::Done;
                        self.reader.take();
                        return Ok(());
                    }
                }
                Err(e) => {
                    self.finished = true;
                    self.raw_done = true;
                    self.mode = BodyMode::Done;
                    self.reader.take();
                    return Err(e);
                }
            }
        }
        self.finish();
        Ok(())
    }

    fn raw_read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.raw_done {
            return Ok(0);
        }
        if let Some(d) = self.deadline {
            if Instant::now() >= d {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "请求总超时（deadline）"));
            }
        }
        match self.mode {
            BodyMode::Done => {
                self.raw_done = true;
                Ok(0)
            }
            BodyMode::Length(0) => {
                self.finish();
                Ok(0)
            }
            BodyMode::Length(rem) => {
                let want = (buf.len() as u64).min(rem) as usize;
                let n = {
                    let reader = self.reader.as_mut().ok_or_else(|| io::Error::other("连接已关闭"))?;
                    reader.read(&mut buf[..want])?
                };
                if n == 0 {
                    self.raw_done = true;
                    self.finished = true;
                    self.mode = BodyMode::Done;
                    self.reader.take();
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "响应体提前中断"));
                }
                let left = rem - n as u64;
                if left == 0 {
                    self.finish();
                } else {
                    self.mode = BodyMode::Length(left);
                }
                Ok(n)
            }
            BodyMode::Eof => {
                let n = {
                    let reader = self.reader.as_mut().ok_or_else(|| io::Error::other("连接已关闭"))?;
                    reader.read(buf)?
                };
                if n == 0 {
                    self.finish();
                }
                Ok(n)
            }
            BodyMode::Chunked => self.read_chunked(buf),
        }
    }

    /// 流式读取并在每次底层读取前检查取消令牌（大响应/SSE 用）。
    pub fn read_body_cancellable(&mut self, buf: &mut [u8], token: Option<&str>) -> io::Result<usize> {
        check_cancel(token).map_err(|m| io::Error::new(io::ErrorKind::Interrupted, m))?;
        self.read_body(buf)
    }

    pub fn read_body(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.decoder.is_none() {
            if self.finished {
                return Ok(0);
            }
            return self.raw_read(buf);
        }
        let mut tmp = [0u8; 16 * 1024];
        loop {
            let mut decoded_done = false;
            {
                let dec = self.decoder.as_mut().expect("decoder");
                if dec.stream_end {
                    decoded_done = true;
                } else {
                    // 先尝试从解压器内部/待处理输入继续产出（底层报文可能已读完，finished 已置位）。
                    let n = dec.pump(&[], buf)?;
                    if n > 0 {
                        return Ok(n);
                    }
                    if dec.stream_end {
                        decoded_done = true;
                    } else if dec.has_pending() && !dec.waiting_for_gzip_frame() {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, "压缩响应解压停滞"));
                    }
                }
            }
            if decoded_done {
                self.finish_decoded()?;
                return Ok(0);
            }
            if self.raw_done {
                // 底层 HTTP 报文已结束；gzip 若正好位于 member 边界则是完整结束，否则是截断。
                let boundary = self
                    .decoder
                    .as_ref()
                    .map(|d| d.at_gzip_member_boundary())
                    .unwrap_or(false);
                if boundary {
                    if let Some(d) = self.decoder.as_mut() {
                        d.stream_end = true;
                    }
                    self.finish_decoded()?;
                    return Ok(0);
                }
                self.finished = true;
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "压缩响应提前结束"));
            }
            let raw_n = self.raw_read(&mut tmp)?;
            if raw_n == 0 {
                continue;
            }
            let mut decoded_done = false;
            {
                let dec = self.decoder.as_mut().expect("decoder");
                let n = dec.pump(&tmp[..raw_n], buf)?;
                if n > 0 {
                    return Ok(n);
                }
                if dec.stream_end {
                    decoded_done = true;
                } else if dec.has_pending() && !dec.waiting_for_gzip_frame() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "压缩响应解压停滞"));
                }
            }
            if decoded_done {
                self.finish_decoded()?;
                return Ok(0);
            }
        }
    }

    fn read_chunked(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.chunk_remaining > 0 {
            let want = (buf.len() as u64).min(self.chunk_remaining) as usize;
            let n = {
                let reader = self.reader.as_mut().ok_or_else(|| io::Error::other("连接已关闭"))?;
                reader.read(&mut buf[..want])?
            };
            if n == 0 {
                self.raw_done = true;
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunked 响应提前中断"));
            }
            self.chunk_remaining -= n as u64;
            if self.chunk_remaining == 0 {
                let mut crlf = [0u8; 2];
                let reader = self.reader.as_mut().ok_or_else(|| io::Error::other("连接已关闭"))?;
                reader.read_exact(&mut crlf)?;
                if &crlf != b"\r\n" {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "chunk 结尾缺少 CRLF"));
                }
            }
            return Ok(n);
        }
        // 读下一块长度行（含可能的 chunk extension）
        let line = {
            let reader = self.reader.as_mut().ok_or_else(|| io::Error::other("连接已关闭"))?;
            read_bounded_line(reader, 4096)?
        };
        let size_part = line.trim().split(';').next().unwrap_or("").trim();
        if size_part.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "chunk 长度为空"));
        }
        let size = u64::from_str_radix(size_part, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "chunk 长度非法"))?;
        if size == 0 {
            // 读 trailers 直到空行；限制条目数与累计字节，防止对端用海量 trailer 拖死连接。
            let mut trailer_count = 0usize;
            let mut trailer_bytes = 0usize;
            loop {
                let trailer = {
                    let reader = self.reader.as_mut().ok_or_else(|| io::Error::other("连接已关闭"))?;
                    read_bounded_line(reader, 4096)?
                };
                if trailer.trim().is_empty() {
                    break;
                }
                trailer_count += 1;
                trailer_bytes += trailer.len() + 2;
                if trailer_count > 32 || trailer_bytes > 8192 {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "chunk trailer 超过上限"));
                }
            }
            self.finish();
            return Ok(0);
        }
        self.chunk_remaining = size;
        self.read_chunked(buf)
    }
}

impl std::fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("final_url", &self.final_url.split('?').next().unwrap_or(""))
            .field("header_count", &self.raw_headers.len())
            .field("trace", &self.trace)
            .finish()
    }
}

impl Drop for HttpResponse {
    fn drop(&mut self) {
        if !self.finished && self.keep_alive {
            // 未读完的响应不能回池，直接丢弃连接。
            self.reader.take();
        }
    }
}

fn read_bounded_line<R: BufRead>(reader: &mut R, max: usize) -> io::Result<String> {
    let mut line = Vec::new();
    loop {
        let mut b = [0u8; 1];
        let n = reader.read(&mut b)?;
        if n == 0 {
            if line.is_empty() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "响应头/块行提前结束"));
            }
            break;
        }
        line.push(b[0]);
        if line.len() > max {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "响应行过长"));
        }
        if line.ends_with(b"\n") {
            break;
        }
    }
    if line.ends_with(b"\n") {
        line.pop();
    }
    if line.ends_with(b"\r") {
        line.pop();
    }
    String::from_utf8(line).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "响应行非 UTF-8"))
}

fn read_response_head(
    reader: &mut BufReader<Conn>,
    deadline: Option<Instant>,
) -> Result<(String, u16, HashMap<String, String>, Vec<(String, String)>, usize), String> {
    fn timed_out(deadline: Option<Instant>) -> bool {
        deadline.map(|d| Instant::now() >= d).unwrap_or(false)
    }
    fn apply_deadline_timeout(reader: &BufReader<Conn>, deadline: Option<Instant>) -> Result<(), String> {
        let Some(d) = deadline else { return Ok(()) };
        let now = Instant::now();
        if now >= d {
            return Err("读取响应头超时（deadline）".into());
        }
        let rem = (d - now).max(Duration::from_millis(1));
        let _ = reader.get_ref().set_timeouts(rem, rem);
        Ok(())
    }
    loop {
        let mut total = 0usize;
        apply_deadline_timeout(reader, deadline)?;
        let status_line = read_bounded_line(reader, MAX_HEAD_BYTES)
            .map_err(|e| if is_timeout_io(&e) { "读取超时（timeout）".to_string() } else { e.to_string() })?;
        total += status_line.len() + 2;
        let mut parts = status_line.split_whitespace();
        let version = parts.next().unwrap_or("").to_string();
        let code = parts
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| format!("HTTP 状态行非法：{status_line}"))?;
        if !version.starts_with("HTTP/1.") {
            return Err(format!("不支持的 HTTP 版本：{version}"));
        }
        let mut headers: HashMap<String, String> = HashMap::new();
        let mut raw_headers: Vec<(String, String)> = Vec::new();
        loop {
            apply_deadline_timeout(reader, deadline)?;
            let line = read_bounded_line(reader, MAX_HEAD_BYTES)
            .map_err(|e| if is_timeout_io(&e) { "读取超时（timeout）".to_string() } else { e.to_string() })?;
            total += line.len() + 2;
            if total > MAX_HEAD_BYTES {
                return Err("HTTP 响应头过大".into());
            }
            if line.is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_string();
                if !valid_header_name(&key) || !valid_header_value(&val) {
                    return Err("HTTP 响应头包含非法字符".into());
                }
                raw_headers.push((key.clone(), val.clone()));
                headers
                    .entry(key)
                    .and_modify(|old| {
                        if !old.is_empty() {
                            old.push_str(", ");
                        }
                        old.push_str(&val);
                    })
                    .or_insert(val);
            } else {
                return Err("HTTP 响应头格式非法（缺少冒号）".into());
            }
        }
        // 响应 framing 歧义一律拒绝，避免连接池复用边界被走私/错分。
        let cl_vals: Vec<&str> = raw_headers
            .iter()
            .filter(|(k, _)| k == "content-length")
            .map(|(_, v)| v.as_str())
            .collect();
        if cl_vals.len() > 1 && cl_vals.iter().any(|v| *v != cl_vals[0]) {
            return Err("HTTP 响应存在冲突的多个 Content-Length".into());
        }
        if cl_vals.len() == 1 {
            let v = cl_vals[0].trim();
            if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                return Err("HTTP 响应 Content-Length 非法".into());
            }
        }
        let te_vals: Vec<&str> = raw_headers
            .iter()
            .filter(|(k, _)| k == "transfer-encoding")
            .map(|(_, v)| v.as_str())
            .collect();
        if !te_vals.is_empty() {
            if !cl_vals.is_empty() {
                return Err("HTTP 响应同时含 Transfer-Encoding 与 Content-Length".into());
            }
            if te_vals.len() != 1 || !te_vals[0].eq_ignore_ascii_case("chunked") {
                return Err("HTTP 响应 Transfer-Encoding 非法或不支持".into());
            }
        }
        if (100..200).contains(&code) {
            // 跳过 1xx 中间响应
            continue;
        }
        return Ok((version, code, headers, raw_headers, total));
    }
}

struct RequestOpts<'a> {
    proxy: Option<&'a Proxy>,
    connect_timeout: Duration,
    read_timeout: Duration,
    range: Option<(u64, u64)>,
    cancel_token: Option<&'a str>,
    method: &'a str,
    headers: &'a [(String, String)],
    body: &'a Body,
    follow_redirects: bool,
    bypass_dns: bool,
    identity_encoding: bool,
    header_timeout: Duration,
    /// 整次请求总 deadline；None 表示不设总时限（SSE/大文件下载）。
    total_timeout: Option<Duration>,
}

impl<'a> RequestOpts<'a> {
    fn get(proxy: Option<&'a Proxy>, connect_timeout: Duration, read_timeout: Duration) -> Self {
        static EMPTY: &[(String, String)] = &[];
        static EMPTY_BODY: Body = Body::Empty;
        Self {
            proxy,
            connect_timeout,
            read_timeout,
            range: None,
            cancel_token: None,
            method: "GET",
            headers: EMPTY,
            body: &EMPTY_BODY,
            follow_redirects: true,
            bypass_dns: false,
            identity_encoding: true,
            header_timeout: Duration::from_secs(60),
            total_timeout: None,
        }
    }
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme == b.scheme && a.host.eq_ignore_ascii_case(&b.host) && a.port == b.port
}

fn request_send(req: &HttpRequest, opts: &RequestOpts<'_>) -> Result<HttpResponse, String> {
    req.validate()?;
    let mut current = Url::parse(&req.url)?;
    let mut method = req.method.clone();
    let mut body = req.body.clone();
    let mut user_headers = req.headers.clone();
    let mut redirects = 0usize;
    let mut trace: Vec<HopTrace> = Vec::new();
    let request_started = Instant::now();
    let total_deadline = opts.total_timeout.map(|d| request_started + d);
    loop {
        check_cancel(opts.cancel_token)?;
        let hop_started = Instant::now();
        let header_deadline = {
            let d = hop_started + opts.header_timeout;
            Some(total_deadline.map(|t| t.min(d)).unwrap_or(d))
        };
        if let Some(d) = header_deadline {
            if Instant::now() >= d {
                return Err("读取响应头超时（deadline）".into());
            }
        }
        let pool_key = current.pool_key(opts.proxy);
        let mut reused = true;
        let mut conn = match pool_take(&pool_key) {
            Some(r) => r,
            None => {
                reused = false;
                let c = open_conn_ex(
                    &current,
                    opts.proxy,
                    opts.connect_timeout,
                    opts.read_timeout,
                    opts.bypass_dns,
                )?;
                BufReader::new(c)
            }
        };
        let _ = conn
            .get_ref()
            .set_timeouts(opts.read_timeout, opts.connect_timeout);
        let target = if opts.proxy.map(|p| p.kind == ProxyKind::Http).unwrap_or(false)
            && current.scheme == "http"
        {
            format!("http://{}{}", current.host_header(), current.path)
        } else {
            current.path.clone()
        };

        let mut headers: Vec<(String, String)> = Vec::new();
        headers.push(("Host".into(), current.host_header()));
        if !header_has(&user_headers, "User-Agent") {
            headers.push(("User-Agent".into(), "zdhttp/1.0".into()));
        }
        if !header_has(&user_headers, "Accept") {
            headers.push(("Accept".into(), "*/*".into()));
        }
        if !header_has(&user_headers, "Accept-Encoding") {
            let enc = if opts.identity_encoding { "identity" } else { "gzip, deflate" };
            headers.push(("Accept-Encoding".into(), enc.into()));
        }
        if !header_has(&user_headers, "Connection") {
            headers.push(("Connection".into(), "keep-alive".into()));
        }
        if let Some((start, end)) = opts.range {
            headers.push(("Range".into(), format!("bytes={start}-{end}")));
        }
        let body_len = if body.is_empty() { None } else { body.len() };
        if let Some(len) = body_len {
            headers.push(("Content-Length".into(), len.to_string()));
        }
        for (k, v) in &user_headers {
            headers.push((k.clone(), v.clone()));
        }

        let mut head = format!("{method} {target} HTTP/1.1\r\n");
        for (k, v) in &headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");

        let send_res = (|| -> Result<(String, u16, HashMap<String, String>, Vec<(String, String)>), String> {
            conn.get_mut()
                .write_all(head.as_bytes())
                .and_then(|_| if !body.is_empty() { body.write_to(conn.get_mut()) } else { Ok(()) })
                .and_then(|_| conn.get_mut().flush())
                .map_err(|e| format!("发送请求失败: {e}"))?;
            let (version, status, headers, raw_headers, _head_len) = read_response_head(&mut conn, header_deadline)?;
            let _ = conn.get_ref().set_timeouts(opts.read_timeout, opts.connect_timeout);
            Ok((version, status, headers, raw_headers))
        })();
        let (version, status, headers, raw_headers) = match send_res {
            Ok(v) => v,
            Err(e) => {
                // 池中旧连接可能已被对端关闭。只有当请求可证明幂等（GET/HEAD/PUT/DELETE/
                // OPTIONS/TRACE）时才允许丢弃旧连接后恢复重发；POST/PATCH 等非幂等请求
                // 可能已被服务器执行（例如 OAuth code exchange / refresh / 远程写入），
                // 即使只是读响应失败也绝不自动重放。
                if reused && is_idempotent_method(&method) {
                    drop(conn);
                    let c = open_conn_ex(
                        &current,
                        opts.proxy,
                        opts.connect_timeout,
                        opts.read_timeout,
                        opts.bypass_dns,
                    )?;
                    conn = BufReader::new(c);
                    let _ = conn.get_ref().set_timeouts(opts.read_timeout, opts.connect_timeout);
                    conn.get_mut()
                        .write_all(head.as_bytes())
                        .and_then(|_| if !body.is_empty() { body.write_to(conn.get_mut()) } else { Ok(()) })
                        .and_then(|_| conn.get_mut().flush())
                        .map_err(|e| format!("发送请求失败: {e}"))?;
                    let (v, s, h, r, _) = read_response_head(&mut conn, header_deadline)?;
                    let _ = conn.get_ref().set_timeouts(opts.read_timeout, opts.connect_timeout);
                    (v, s, h, r)
                } else {
                    return Err(e);
                }
            }
        };

        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = headers
                .get("location")
                .ok_or_else(|| format!("HTTP {status} 缺少 Location"))?;
            if !opts.follow_redirects {
                trace.push(HopTrace {
                    attempt: 1,
                    url: sanitized_url(&current),
                    status,
                    elapsed_ms: hop_started.elapsed().as_millis() as u64,
                    action: "redirect_not_followed".into(),
                });
                let keep_alive = false;
                let mut resp = HttpResponse {
                    status,
                    final_url: format!("{}://{}{}", current.scheme, current.authority(), current.path),
                    headers,
                    raw_headers,
                    trace,
                    reader: Some(conn),
                    mode: BodyMode::Length(0),
                    chunk_remaining: 0,
                    keep_alive,
                    pool_key,
                    finished: false,
                    raw_done: false,
                    decoder: None,
                    deadline: total_deadline,
                };
                resp.finish();
                return Ok(resp);
            }
            redirects += 1;
            if redirects > MAX_REDIRECTS {
                return Err("重定向次数过多".into());
            }
            let next = Url::parse(&resolve_location(&current, location)?)?;
            if current.scheme == "https" && next.scheme == "http" {
                return Err("拒绝 https→http 降级重定向".into());
            }
            let cross = !same_origin(&current, &next);
            trace.push(HopTrace {
                attempt: 1,
                url: sanitized_url(&current),
                status,
                elapsed_ms: hop_started.elapsed().as_millis() as u64,
                action: if cross { "redirect_cross_origin".into() } else { "redirect".into() },
            });
            if status == 303 || ((status == 301 || status == 302) && method != "GET" && method != "HEAD") {
                method = "GET".into();
                body = Body::Empty;
                user_headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-length") && !k.eq_ignore_ascii_case("content-type"));
            } else if cross && !body.is_empty() {
                return Err("拒绝跨域重放带请求体的重定向".into());
            }
            if cross {
                strip_cross_origin_headers(&mut user_headers);
            }
            // 丢弃当前响应连接，跟随重定向（不把未读 body 的连接回池）。
            drop(conn);
            current = next;
            continue;
        }

        let keep_alive = {
            let conn_hdr = headers
                .get("connection")
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if conn_hdr.split(',').any(|s| s.trim() == "close") {
                false
            } else if version == "HTTP/1.0" {
                conn_hdr.split(',').any(|s| s.trim() == "keep-alive")
            } else {
                true
            }
        };

        let no_body = status == 204 || status == 304 || (100..200).contains(&status);
        let mode = if no_body {
            BodyMode::Length(0)
        } else if headers
            .get("transfer-encoding")
            .map(|v| v.to_ascii_lowercase().contains("chunked"))
            .unwrap_or(false)
        {
            BodyMode::Chunked
        } else if let Some(len) = headers.get("content-length") {
            let n = len
                .split(',')
                .next()
                .unwrap_or("")
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("Content-Length 非法：{len}"))?;
            BodyMode::Length(n)
        } else {
            BodyMode::Eof
        };
        let decoder = if matches!(mode, BodyMode::Length(0)) {
            None
        } else {
            BodyDecoder::from_headers(&headers)?
        };
        let final_keep_alive = keep_alive && !matches!(mode, BodyMode::Eof) && decoder.is_none();
        trace.push(HopTrace {
            attempt: 1,
            url: sanitized_url(&current),
            status,
            elapsed_ms: hop_started.elapsed().as_millis() as u64,
            action: "response".into(),
        });
        let mut resp = HttpResponse {
            status,
            final_url: format!("{}://{}{}", current.scheme, current.authority(), current.path),
            headers,
            raw_headers,
            trace,
            reader: Some(conn),
            mode,
            chunk_remaining: 0,
            keep_alive: final_keep_alive,
            pool_key,
            finished: false,
            raw_done: false,
            decoder,
            deadline: total_deadline,
        };
        if matches!(mode, BodyMode::Length(0)) {
            resp.finish();
        }
        return Ok(resp);
    }
}

fn request_open(url_str: &str, opts: &RequestOpts<'_>) -> Result<HttpResponse, String> {
    let mut req = HttpRequest::new(opts.method, url_str);
    req.headers = opts.headers.to_vec();
    if !opts.body.is_empty() {
        req.body = opts.body.clone();
    }
    request_send(&req, opts)
}

// ───────────────────────────── 重试 / 熔断 / jitter ─────────────────────────────

#[derive(Debug, Clone)]
pub struct RetryPolicy {
    pub max_attempts: usize,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub use_circuit_breaker: bool,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay_ms: 300,
            max_delay_ms: 5_000,
            use_circuit_breaker: true,
        }
    }
}

pub fn is_idempotent_method(method: &str) -> bool {
    matches!(
        method.to_ascii_uppercase().as_str(),
        "GET" | "HEAD" | "PUT" | "DELETE" | "OPTIONS" | "TRACE"
    )
}

/// 退避 + 抖动：返回 [base/2, base] 区间内的毫秒数（确定性 seed 便于单测）。
pub fn jittered_delay_ms(base: u64, attempt: usize, seed: u64) -> u64 {
    if base == 0 {
        return 0;
    }
    let exp = base.saturating_mul(1u64 << attempt.min(10));
    let lo = exp / 2;
    let span = exp.saturating_sub(lo).max(1);
    let x = seed.wrapping_add(attempt as u64).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    lo + (x % span)
}

struct BreakerState {
    consecutive_failures: u32,
    open_until_ms: u64,
}

pub struct CircuitBreaker {
    threshold: u32,
    cooldown_ms: u64,
    map: Mutex<HashMap<String, BreakerState>>,
}

impl CircuitBreaker {
    pub fn new(threshold: u32, cooldown_ms: u64) -> Self {
        Self { threshold: threshold.max(1), cooldown_ms, map: Mutex::new(HashMap::new()) }
    }
    pub fn allow_at(&self, key: &str, now_ms: u64) -> bool {
        let guard = self.map.lock().unwrap_or_else(|p| p.into_inner());
        match guard.get(key) {
            Some(st) if st.open_until_ms > now_ms => false,
            _ => true,
        }
    }
    pub fn record_at(&self, key: &str, ok: bool, now_ms: u64) {
        let mut guard = self.map.lock().unwrap_or_else(|p| p.into_inner());
        if ok {
            guard.remove(key);
            return;
        }
        let st = guard.entry(key.to_string()).or_insert(BreakerState { consecutive_failures: 0, open_until_ms: 0 });
        if st.open_until_ms > 0 && st.open_until_ms <= now_ms {
            // 冷却结束后的半开探测失败：重新计数并立即进入下一轮冷却。
            st.open_until_ms = 0;
            st.consecutive_failures = self.threshold.saturating_sub(1);
        }
        st.consecutive_failures += 1;
        if st.consecutive_failures >= self.threshold {
            st.open_until_ms = now_ms.saturating_add(self.cooldown_ms);
        }
    }
    pub fn reset(&self) {
        self.map.lock().unwrap_or_else(|p| p.into_inner()).clear();
    }
}

fn global_breaker() -> &'static CircuitBreaker {
    static B: OnceLock<CircuitBreaker> = OnceLock::new();
    B.get_or_init(|| CircuitBreaker::new(3, 60_000))
}

fn origin_key(u: &Url) -> String {
    format!("{}://{}:{}", u.scheme, u.host.to_ascii_lowercase(), u.port)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn retryable_status(status: u16) -> bool {
    matches!(status, 408 | 429 | 500 | 502 | 503 | 504)
}

#[derive(Debug, Clone, Default)]
pub struct SendOptions {
    pub proxy: Option<String>,
    pub connect_timeout_ms: u64,
    pub read_timeout_ms: u64,
    /// 响应头 deadline（毫秒）；0 表示使用默认 60s。
    pub header_timeout_ms: u64,
    /// 整次请求（含响应体）总 deadline（毫秒）；0 表示不设总时限（SSE/大下载）。
    pub total_timeout_ms: u64,
    pub cancel_token: Option<String>,
    pub follow_redirects: bool,
    pub use_dns_config: bool,
}

impl SendOptions {
    pub fn new() -> Self {
        Self {
            proxy: None,
            connect_timeout_ms: CONNECT_TIMEOUT_MS,
            read_timeout_ms: READ_TIMEOUT_MS,
            header_timeout_ms: 60_000,
            total_timeout_ms: 0,
            cancel_token: None,
            follow_redirects: true,
            use_dns_config: true,
        }
    }
}

pub fn send(req: &HttpRequest, opts: &SendOptions) -> Result<HttpResponse, String> {
    let proxy = parse_proxy_for_request(opts.proxy.as_deref())?;
    let ro = RequestOpts {
        proxy: proxy.as_ref(),
        connect_timeout: Duration::from_millis(if opts.connect_timeout_ms == 0 { CONNECT_TIMEOUT_MS } else { opts.connect_timeout_ms }),
        read_timeout: Duration::from_millis(if opts.read_timeout_ms == 0 { READ_TIMEOUT_MS } else { opts.read_timeout_ms }),
        range: None,
        cancel_token: opts.cancel_token.as_deref(),
        method: &req.method,
        headers: &req.headers,
        body: &req.body,
        follow_redirects: opts.follow_redirects,
        bypass_dns: !opts.use_dns_config,
        identity_encoding: false,
        header_timeout: Duration::from_millis(if opts.header_timeout_ms == 0 { 60_000 } else { opts.header_timeout_ms }),
        total_timeout: if opts.total_timeout_ms == 0 { None } else { Some(Duration::from_millis(opts.total_timeout_ms)) },
    };
    request_send(req, &ro)
}

/// 带退避+jitter+熔断的请求：只重放幂等方法；POST/PATCH 等非幂等请求绝不自动重放。
pub fn send_with_retry(req: &HttpRequest, opts: &SendOptions, policy: &RetryPolicy) -> Result<HttpResponse, String> {
    let proxy = parse_proxy_for_request(opts.proxy.as_deref())?;
    let parsed = Url::parse(&req.url)?;
    let key = origin_key(&parsed);
    let idem = is_idempotent_method(&req.method);
    let attempts = if idem { policy.max_attempts.max(1) } else { 1 };
    let mut last_err = String::new();
    for attempt in 0..attempts {
        if policy.use_circuit_breaker && !idem {
            // 非幂等请求也检查熔断（只读保护，不重放）。
            if !global_breaker().allow_at(&key, now_ms()) {
                return Err(format!("源 {key} 已熔断冷却中"));
            }
        } else if policy.use_circuit_breaker && !global_breaker().allow_at(&key, now_ms()) {
            return Err(format!("源 {key} 已熔断冷却中"));
        }
        let ro = RequestOpts {
            proxy: proxy.as_ref(),
            connect_timeout: Duration::from_millis(if opts.connect_timeout_ms == 0 { CONNECT_TIMEOUT_MS } else { opts.connect_timeout_ms }),
            read_timeout: Duration::from_millis(if opts.read_timeout_ms == 0 { READ_TIMEOUT_MS } else { opts.read_timeout_ms }),
            range: None,
            cancel_token: opts.cancel_token.as_deref(),
            method: &req.method,
            headers: &req.headers,
            body: &req.body,
            follow_redirects: opts.follow_redirects,
            bypass_dns: !opts.use_dns_config,
            identity_encoding: false,
            header_timeout: Duration::from_millis(if opts.header_timeout_ms == 0 { 60_000 } else { opts.header_timeout_ms }),
            total_timeout: if opts.total_timeout_ms == 0 { None } else { Some(Duration::from_millis(opts.total_timeout_ms)) },
        };
        match request_send(req, &ro) {
            Ok(mut resp) => {
                if retryable_status(resp.status) && attempt + 1 < attempts {
                    if policy.use_circuit_breaker {
                        global_breaker().record_at(&key, false, now_ms());
                    }
                    last_err = format!("HTTP {}", resp.status);
                    let retry_after = resp
                        .header("retry-after")
                        .and_then(|v| v.trim().parse::<u64>().ok())
                        .map(|s| s.saturating_mul(1000).min(policy.max_delay_ms));
                    let delay = retry_after.unwrap_or_else(|| {
                        jittered_delay_ms(policy.base_delay_ms.min(policy.max_delay_ms), attempt, now_ms())
                    });
                    if delay > 0 {
                        thread::sleep(Duration::from_millis(delay));
                    }
                    continue;
                }
                if policy.use_circuit_breaker {
                    global_breaker().record_at(&key, !retryable_status(resp.status) && resp.status < 500, now_ms());
                }
                for hop in &mut resp.trace {
                    hop.attempt = attempt + 1;
                }
                return Ok(resp);
            }
            Err(e) => {
                if policy.use_circuit_breaker {
                    global_breaker().record_at(&key, false, now_ms());
                }
                last_err = e;
                if attempt + 1 < attempts {
                    let delay = jittered_delay_ms(policy.base_delay_ms.min(policy.max_delay_ms), attempt, now_ms());
                    if delay > 0 {
                        thread::sleep(Duration::from_millis(delay));
                    }
                }
            }
        }
    }
    Err(last_err)
}

/// 返回当前全局熔断器中某 origin 是否放行（供测试与诊断）。
pub fn circuit_allows(origin: &str) -> bool {
    global_breaker().allow_at(origin, now_ms())
}

pub fn circuit_reset_for_test() {
    global_breaker().reset();
}

// ───────────────────────────── 子模块与内部工具 ─────────────────────────────

pub mod dns;
pub mod hf;
pub mod netstate;
pub mod multipart;
pub mod oauth;
pub mod sse;

/// DoT（RFC 7858）交换一个 DNS 报文：TLS 到解析器 853，2 字节长度前缀。仅供 dns 模块调用。
pub(crate) fn dot_exchange(host: &str, port: u16, packet: &[u8], timeout: Duration) -> Result<Vec<u8>, String> {
    dot_exchange_with_tls(host, port, packet, timeout, None)
}

fn dot_exchange_with_tls(
    host: &str,
    port: u16,
    packet: &[u8],
    timeout: Duration,
    tls_override: Option<Arc<ClientConfig>>,
) -> Result<Vec<u8>, String> {
    if packet.len() > u16::MAX as usize {
        return Err("DoT 查询报文过长".into());
    }
    let url = Url { scheme: "https".into(), host: host.to_string(), port, path: "/".into() };
    let mut conn = open_conn_ex_tls(&url, None, timeout, timeout, true, tls_override)?;
    let mut framed = Vec::with_capacity(packet.len() + 2);
    framed.extend_from_slice(&(packet.len() as u16).to_be_bytes());
    framed.extend_from_slice(packet);
    conn.write_all(&framed)
        .and_then(|_| conn.flush())
        .map_err(|e| format!("DoT 写失败: {e}"))?;
    let mut len_buf = [0u8; 2];
    conn.read_exact(&mut len_buf)
        .map_err(|e| format!("DoT 读取长度失败: {e}"))?;
    let len = u16::from_be_bytes(len_buf) as usize;
    if len == 0 || len > 65_535 {
        return Err(format!("DoT 响应长度非法：{len}"));
    }
    let mut out = vec![0u8; len];
    conn.read_exact(&mut out)
        .map_err(|e| format!("DoT 读取响应失败: {e}"))?;
    Ok(out)
}

pub(crate) fn read_all_limited(resp: &mut HttpResponse, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = resp.read_body(&mut buf).map_err(|e| {
            if is_timeout_io(&e) { "读取超时（timeout）".to_string() } else { format!("读取响应失败: {e}") }
        })?;
        if n == 0 {
            break;
        }
        if out.len() + n > limit {
            return Err(format!("响应超过上限 {limit}B"));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

// ───────────────────────────── 取消 ─────────────────────────────

fn cancel_set() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn cancel(token: &str) {
    if token.trim().is_empty() {
        return;
    }
    let mut guard = cancel_set().lock().unwrap_or_else(|p| p.into_inner());
    guard.insert(token.to_string());
}

pub fn reset_cancel(token: &str) {
    if token.trim().is_empty() {
        return;
    }
    // 取消状态与检查共用同一个集合，重置必须真正移除，避免 token 永久滞留/无法复用。
    let mut guard = cancel_set().lock().unwrap_or_else(|p| p.into_inner());
    guard.remove(token);
}

fn check_cancel(token: Option<&str>) -> Result<(), String> {
    let Some(t) = token.filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let guard = cancel_set().lock().unwrap_or_else(|p| p.into_inner());
    if guard.contains(t) {
        Err("已取消".into())
    } else {
        Ok(())
    }
}

// ───────────────────────────── 小文件抓取 ─────────────────────────────

/// 无取消令牌的短等待：切网瞬间离线时给系统几秒选网，而不是马上把失败甩给调用方。
fn wait_for_online(timeout: Duration) -> Result<(), String> {
    if netstate::is_online() {
        return Ok(());
    }
    let began = Instant::now();
    loop {
        if netstate::is_online() {
            return Ok(());
        }
        if began.elapsed() >= timeout {
            return Err("当前无可用网络（等待网络恢复超时）".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn fetch_bytes_once(
    url: &str,
    max_bytes: usize,
    proxy: Option<&Proxy>,
    read_timeout: Duration,
) -> Result<Vec<u8>, String> {
    let stall_timeout = read_timeout.min(Duration::from_millis(FETCH_STALL_TIMEOUT_MS));
    let connect_timeout = read_timeout.min(Duration::from_millis(CONNECT_TIMEOUT_MS));
    let opts = RequestOpts {
        proxy,
        connect_timeout,
        read_timeout: stall_timeout,
        range: None,
        cancel_token: None,
        method: "GET",
        headers: &[],
        body: &EMPTY_BODY,
        follow_redirects: true,
        bypass_dns: false,
        identity_encoding: true,
        header_timeout: stall_timeout,
        total_timeout: Some(read_timeout),
    };
    let mut resp = request_open(url, &opts)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("HTTP {}", resp.status));
    }
    if let Some(cl) = resp.header("content-length") {
        if let Ok(n) = cl.trim().parse::<u64>() {
            if n > max_bytes as u64 {
                return Err(format!("小文件响应过大（Content-Length={n}），拒绝读入内存"));
            }
        }
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = resp.read_body(&mut buf).map_err(|e| {
            if is_timeout_io(&e) {
                "读取超时（timeout）".to_string()
            } else {
                format!("读取响应失败: {e}")
            }
        })?;
        if n == 0 {
            break;
        }
        if out.len() + n > max_bytes {
            return Err(format!("小文件响应超过上限 {max_bytes}B，丢弃"));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

/// 抓取小文件。`proxy = Some("@system")` 表示跟随系统代理：
/// 每次尝试都实时解析最新代理，网络代际变化时立即换新连接重试（避免把切网失败误判为源不可达）。
pub fn fetch_bytes(
    url: &str,
    max_bytes: usize,
    proxy: Option<&str>,
    timeout_ms: u64,
) -> Result<Vec<u8>, String> {
    let dynamic = proxy_is_dynamic(proxy);
    let read_timeout = Duration::from_millis(if timeout_ms == 0 { READ_TIMEOUT_MS } else { timeout_ms });
    let mut attempt = 0usize;
    let mut network_retries = 0usize;
    loop {
        attempt += 1;
        if dynamic {
            wait_for_online(Duration::from_millis(8_000))?;
        }
        let baseline = netstate::generation();
        let resolved = parse_proxy_for_request(proxy)?;
        let result = fetch_bytes_once(url, max_bytes, resolved.as_ref(), read_timeout);
        let gen_changed = netstate::generation() != baseline;
        match result {
            Ok(bytes) => return Ok(bytes),
            Err(err) => {
                let retry_after_switch = gen_changed && network_retries < 2;
                if gen_changed {
                    network_retries += 1;
                }
                // HTTP 状态/响应超限是确定性错误，切网或动态代理都不应重试。
                let deterministic = err.starts_with("HTTP ") || err.contains("过大") || err.contains("超过上限");
                let retry_dynamic = dynamic && attempt < 3 && !deterministic;
                if !(retry_after_switch || retry_dynamic) {
                    return Err(err);
                }
                if !gen_changed {
                    thread::sleep(Duration::from_millis(150));
                }
            }
        }
    }
}

// ───────────────────────────── 下载 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DlErrKind {
    ShaMismatch,
    SlowTransfer,
    Timeout,
    Http,
    Unauthorized,
    Forbidden,
    RateLimited,
    Io,
    /// 传输途中默认网络代际变化（Wi-Fi/蜂窝/VPN 切换）：保留已落盘进度，立即用新代理/DNS 重连。
    NetworkChanged,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone)]
pub struct DlErr {
    pub kind: DlErrKind,
    pub message: String,
    pub retry_after_ms: Option<u64>,
}

impl DlErr {
    fn new(kind: DlErrKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after_ms: None,
        }
    }
    pub fn kind_str(&self) -> &'static str {
        match self.kind {
            DlErrKind::ShaMismatch => "sha_mismatch",
            DlErrKind::SlowTransfer => "slow_transfer",
            DlErrKind::Timeout => "timeout",
            DlErrKind::Http => "http",
            DlErrKind::Unauthorized => "unauthorized",
            DlErrKind::Forbidden => "forbidden",
            DlErrKind::RateLimited => "rate_limited",
            DlErrKind::Io => "io",
            DlErrKind::NetworkChanged => "network_changed",
            DlErrKind::Cancelled => "cancelled",
            DlErrKind::Failed => "failed",
        }
    }
}

pub fn parse_retry_after_ms(raw: Option<&str>) -> Option<u64> {
    let v = raw?.trim();
    if v.is_empty() {
        return None;
    }
    if let Ok(secs) = v.parse::<u64>() {
        return Some(secs.saturating_mul(1000).min(60_000));
    }
    // HTTP-date：不引入日历库，保守给 1s 退避。
    Some(1_000)
}

pub fn classify_http_status(status: u16, retry_after: Option<&str>) -> DlErr {
    match status {
        401 => DlErr::new(DlErrKind::Unauthorized, "HTTP 401：未授权（检查 HF_TOKEN/凭证）"),
        403 => DlErr::new(DlErrKind::Forbidden, "HTTP 403：禁止访问（权限/风控）"),
        429 => {
            let mut e = DlErr::new(DlErrKind::RateLimited, "HTTP 429：请求过于频繁");
            e.retry_after_ms = parse_retry_after_ms(retry_after).or(Some(1_000));
            e
        }
        _ => DlErr::new(DlErrKind::Http, format!("HTTP {status}")),
    }
}

fn classify_transport_err(msg: String) -> DlErr {
    let lower = msg.to_ascii_lowercase();
    let kind = if lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("wouldblock")
        || lower.contains("try again")
        || lower.contains("would block")
        || lower.contains("os error 11")
        || lower.contains("os error 110")
    {
        DlErrKind::Timeout
    } else if lower.contains("http ") {
        DlErrKind::Http
    } else if lower.contains("取消") {
        DlErrKind::Cancelled
    } else {
        DlErrKind::Io
    };
    DlErr::new(kind, msg)
}

fn is_timeout_io(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    ) || matches!(e.raw_os_error(), Some(11) | Some(110))
}

#[derive(Debug, Clone)]
pub struct DownloadCfg {
    pub proxy: Option<String>,
    pub cancel_token: Option<String>,
    pub connect_timeout_ms: u64,
    pub read_timeout_ms: u64,
    pub attempts_per_url: usize,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub speed_min_bps: u64,
    pub speed_grace_ms: u64,
    pub segment_min_bytes: u64,
    pub segment_parts: usize,
    /// 追加到每个下载请求的自定义请求头（如 HF Authorization / If-Modified-Since）。
    /// 跨域重定向时 `request_send` 会去掉 Authorization/Cookie，避免凭证外泄。
    pub extra_headers: Vec<(String, String)>,
    /// 全部源失败时是否保留 `.part`/分片，便于下次断点续传（HF 等大文件用 true）。
    pub retain_part_on_failure: bool,
}

impl Default for DownloadCfg {
    fn default() -> Self {
        Self {
            proxy: None,
            cancel_token: None,
            connect_timeout_ms: DOWNLOAD_CONNECT_TIMEOUT_MS,
            read_timeout_ms: DOWNLOAD_READ_TIMEOUT_MS,
            attempts_per_url: MAX_ATTEMPTS_PER_URL,
            base_delay_ms: RETRY_BASE_DELAY_MS,
            max_delay_ms: RETRY_MAX_DELAY_MS,
            speed_min_bps: SPEED_MIN_BYTES_PER_SEC,
            speed_grace_ms: SPEED_GRACE_MS,
            segment_min_bytes: SEGMENT_MIN_BYTES,
            segment_parts: SEGMENT_PARTS,
            extra_headers: Vec::new(),
            retain_part_on_failure: false,
        }
    }
}

fn dl_request_opts_with<'a>(
    cfg: &'a DownloadCfg,
    proxy: Option<&'a Proxy>,
    range: Option<(u64, u64)>,
    headers: &'a [(String, String)],
) -> RequestOpts<'a> {
    RequestOpts {
        proxy,
        connect_timeout: Duration::from_millis(cfg.connect_timeout_ms),
        read_timeout: Duration::from_millis(cfg.read_timeout_ms),
        range,
        cancel_token: cfg.cancel_token.as_deref(),
        method: "GET",
        headers,
        body: &EMPTY_BODY,
        follow_redirects: true,
        bypass_dns: false,
        identity_encoding: true,
        header_timeout: Duration::from_millis(DOWNLOAD_HEADER_TIMEOUT_MS.min(cfg.read_timeout_ms)),
        total_timeout: None,
    }
}

fn dl_request_opts<'a>(
    cfg: &'a DownloadCfg,
    proxy: Option<&'a Proxy>,
    range: Option<(u64, u64)>,
) -> RequestOpts<'a> {
    dl_request_opts_with(cfg, proxy, range, &cfg.extra_headers)
}

fn without_conditional_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(k, _)| {
            !k.eq_ignore_ascii_case("if-modified-since") && !k.eq_ignore_ascii_case("if-none-match")
        })
        .cloned()
        .collect()
}

fn backoff_delay_ms(cfg: &DownloadCfg, retry_index: usize) -> u64 {
    let mut delay = cfg.base_delay_ms;
    for _ in 0..retry_index {
        delay = (delay.saturating_mul(2)).min(cfg.max_delay_ms);
    }
    delay.min(cfg.max_delay_ms)
}

fn should_abort_speed(
    elapsed_ms: u64,
    transferred: u64,
    has_fallback: bool,
    min_bps: u64,
    grace_ms: u64,
) -> bool {
    if !has_fallback || elapsed_ms < grace_ms {
        return false;
    }
    let bps = transferred.saturating_mul(1000) / elapsed_ms.max(1);
    bps < min_bps
}

/// 下载尝试期间登记活跃 socket 的副本；切网、取消或分片失败时统一 `shutdown`，
/// 让阻塞中的 `read` 立即返回。只登记本轮尝试的连接，不会误伤池中其他请求。
struct NetInterrupts {
    sockets: Mutex<Vec<TcpStream>>,
}

impl NetInterrupts {
    fn new() -> Self {
        Self { sockets: Mutex::new(Vec::new()) }
    }

    fn register(&self, resp: &HttpResponse) {
        if let Some(sock) = resp.interrupt_handle() {
            if let Ok(mut guard) = self.sockets.lock() {
                guard.push(sock);
            }
        }
    }

    fn fire_all(&self) {
        if let Ok(guard) = self.sockets.lock() {
            for sock in guard.iter() {
                let _ = sock.shutdown(Shutdown::Both);
            }
        }
    }
}

/// 约 40ms 轮询一次网络代际 / 取消 / 分片停止标志，变化即唤醒本轮所有阻塞读。
struct NetWatch {
    done: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl NetWatch {
    fn spawn(
        baseline_gen: u64,
        cancel_token: Option<String>,
        stop: Option<Arc<AtomicBool>>,
        interrupts: Arc<NetInterrupts>,
    ) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let done_bg = done.clone();
        let handle = thread::spawn(move || {
            while !done_bg.load(Ordering::Acquire) {
                let gen_changed = netstate::generation() != baseline_gen;
                let cancelled = cancel_token
                    .as_deref()
                    .map(|t| check_cancel(Some(t)).is_err())
                    .unwrap_or(false);
                let stopped = stop
                    .as_ref()
                    .map(|s| s.load(Ordering::SeqCst))
                    .unwrap_or(false);
                if gen_changed || cancelled || stopped {
                    interrupts.fire_all();
                }
                thread::sleep(Duration::from_millis(40));
            }
        });
        Self { done, handle: Some(handle) }
    }
}

impl Drop for NetWatch {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// 单个源的短标签，用于失败摘要（不带查询串，避免把签名 URL 写进运行日志）。
fn source_label(url: &str) -> String {
    match Url::parse(url) {
        Ok(u) => {
            let lower = u.host.to_ascii_lowercase();
            if lower == "github.com" || lower == "objects.githubusercontent.com" {
                "直链".to_string()
            } else if lower.contains("ghfast") {
                "ghfast.top".to_string()
            } else if lower.contains("gh-proxy.org") {
                "gh-proxy.org".to_string()
            } else if lower.contains("gh-proxy") {
                "gh-proxy.com".to_string()
            } else {
                u.host
            }
        }
        Err(_) => "非法地址".to_string(),
    }
}

/// 当前已落盘的可续传字节数：有分片按分片之和，否则按 `.part` 长度。
fn progress_bytes(dest: &Path, parts: usize) -> u64 {
    let part = part_path(dest);
    let mut seg_sum = 0u64;
    let mut has_seg = false;
    for i in 0..parts.max(SEGMENT_PARTS) {
        if let Ok(m) = fs::metadata(segment_file(&part, i)) {
            if m.is_file() {
                seg_sum = seg_sum.saturating_add(m.len());
                has_seg = true;
            }
        }
    }
    if has_seg {
        return seg_sum;
    }
    fs::metadata(&part).map(|m| m.len()).unwrap_or(0)
}

fn marker_total(part: &Path) -> Option<u64> {
    fs::read_to_string(total_marker(part))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|n| *n > 0)
}

fn any_segment_exists(part: &Path, parts: usize) -> bool {
    (0..parts.max(SEGMENT_PARTS)).any(|i| segment_file(part, i).is_file())
}

fn part_path(dest: &Path) -> PathBuf {
    let name = format!(
        "{}{}",
        dest.file_name().and_then(|s| s.to_str()).unwrap_or("download"),
        ".part"
    );
    dest.with_file_name(name)
}

fn total_marker(part: &Path) -> PathBuf {
    let name = format!(
        "{}.total",
        part.file_name().and_then(|s| s.to_str()).unwrap_or("part")
    );
    part.with_file_name(name)
}

fn segment_file(part: &Path, idx: usize) -> PathBuf {
    let name = format!(
        "{}.s{}",
        part.file_name().and_then(|s| s.to_str()).unwrap_or("part"),
        idx
    );
    part.with_file_name(name)
}

fn delete_segments(part: &Path, parts: usize) {
    for i in 0..parts.max(SEGMENT_PARTS) {
        let _ = fs::remove_file(segment_file(part, i));
    }
}

fn cleanup_all(dest: &Path, parts: usize, remove_dest: bool) {
    let part = part_path(dest);
    if remove_dest {
        let _ = fs::remove_file(dest);
    }
    let _ = fs::remove_file(&part);
    let _ = fs::remove_file(total_marker(&part));
    delete_segments(&part, parts);
}

fn write_total_marker(part: &Path, total: u64) {
    if total > 0 {
        let _ = fs::write(total_marker(part), total.to_string());
    }
}

fn rename_part_to_dest(part: &Path, dest: &Path) -> Result<(), DlErr> {
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    match fs::rename(part, dest) {
        Ok(()) => Ok(()),
        Err(e) => {
            // 某些文件系统 rename 失败：退化为复制后删除残片
            fs::copy(part, dest)
                .map_err(|e2| DlErr::new(DlErrKind::Io, format!("保存下载文件失败: {e} / {e2}")))?;
            let _ = fs::remove_file(part);
            Ok(())
        }
    }
}

fn probe_range(url: &str, cfg: &DownloadCfg) -> Option<u64> {
    let proxy = match parse_proxy_for_request(cfg.proxy.as_deref()) {
        Ok(p) => p,
        Err(_) => return None,
    };
    let clean = without_conditional_headers(&cfg.extra_headers);
    let opts = dl_request_opts_with(cfg, proxy.as_ref(), Some((0, 0)), &clean);
    let resp = request_open(url, &opts).ok()?;
    if resp.status != 206 {
        return None;
    }
    let total = resp
        .header("content-range")
        .and_then(|v| v.rsplit('/').next())
        .and_then(|s| s.trim().parse::<u64>().ok())?;
    if total == 0 {
        None
    } else {
        Some(total)
    }
}

fn segment_ranges(total: u64, parts: usize) -> Vec<(u64, u64)> {
    if total == 0 || parts == 0 {
        return Vec::new();
    }
    let size = total / parts as u64;
    if size == 0 {
        return vec![(0, total)];
    }
    (0..parts as u64)
        .map(|i| {
            let start = i * size;
            let end = if i as usize == parts - 1 {
                total
            } else {
                start + size
            };
            (start, end)
        })
        .collect()
}

fn download_segment_once(
    url: &str,
    part: &Path,
    idx: usize,
    start: u64,
    end: u64,
    cfg: &DownloadCfg,
    proxy: Option<&Proxy>,
    has_fallback: bool,
    seg_min_bps: u64,
    attempt_gen: u64,
    interrupts: &Arc<NetInterrupts>,
    stop: &Arc<AtomicBool>,
) -> Result<(), DlErr> {
    let seg_path = segment_file(part, idx);
    let expected_len = end - start;
    let already = match fs::metadata(&seg_path) {
        Ok(m) if m.is_file() => m.len(),
        _ => 0,
    };
    let mut already = already;
    if already > expected_len {
        let _ = fs::remove_file(&seg_path);
        already = 0;
    }
    if already >= expected_len {
        return Ok(());
    }
    let from = start + already;
    let to = end - 1;
    let clean = without_conditional_headers(&cfg.extra_headers);
    let opts = dl_request_opts_with(cfg, proxy, Some((from, to)), &clean);
    let net_gen = attempt_gen;
    let mut resp = request_open(url, &opts).map_err(|e| {
        if stop.load(Ordering::SeqCst) {
            DlErr::new(DlErrKind::Io, format!("分片 {} 已停止", idx + 1))
        } else if netstate::generation() != net_gen {
            DlErr::new(
                DlErrKind::NetworkChanged,
                format!("分片 {}：网络已切换，重建连接续传", idx + 1),
            )
        } else {
            classify_transport_err(e)
        }
    })?;
    if netstate::generation() != net_gen {
        return Err(DlErr::new(
            DlErrKind::NetworkChanged,
            format!("分片 {}：网络已切换，重建连接续传", idx + 1),
        ));
    }
    if resp.status == 416 {
        let _ = fs::remove_file(&seg_path);
        return Err(DlErr::new(
            DlErrKind::Http,
            format!("分片 {} HTTP 416，残片已清理", idx + 1),
        ));
    }
    if matches!(resp.status, 401 | 403 | 429) {
        return Err(classify_http_status(resp.status, resp.header("retry-after")));
    }
    if resp.status != 206 {
        return Err(DlErr::new(
            DlErrKind::Http,
            format!("分片 {} 未获 206（HTTP {}）", idx + 1, resp.status),
        ));
    }
    interrupts.register(&resp);
    let mut out = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&seg_path)
        .map_err(|e| DlErr::new(DlErrKind::Io, format!("打开分片文件失败: {e}")))?;
    let mut written = already;
    let mut win_start = Instant::now();
    let mut win_bytes = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        if stop.load(Ordering::SeqCst) {
            let _ = out.flush();
            return Err(DlErr::new(DlErrKind::Io, format!("分片 {} 已停止", idx + 1)));
        }
        check_cancel(cfg.cancel_token.as_deref())
            .map_err(|m| DlErr::new(DlErrKind::Cancelled, m))?;
        if netstate::generation() != net_gen {
            let _ = out.flush();
            return Err(DlErr::new(
                DlErrKind::NetworkChanged,
                format!("分片 {}：网络已切换，重建连接续传", idx + 1),
            ));
        }
        let n = match resp.read_body(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                let _ = out.flush();
                if stop.load(Ordering::SeqCst) {
                    return Err(DlErr::new(DlErrKind::Io, format!("分片 {} 已停止", idx + 1)));
                }
                if let Err(m) = check_cancel(cfg.cancel_token.as_deref()) {
                    return Err(DlErr::new(DlErrKind::Cancelled, m));
                }
                if netstate::generation() != net_gen {
                    return Err(DlErr::new(
                        DlErrKind::NetworkChanged,
                        format!("分片 {}：网络已切换，重建连接续传", idx + 1),
                    ));
                }
                if is_timeout_io(&e) {
                    return Err(DlErr::new(
                        DlErrKind::Timeout,
                        format!(
                            "分片 {} 读取超时（已存 {}KB，保留续传）",
                            idx + 1,
                            written / 1024
                        ),
                    ));
                }
                return Err(DlErr::new(
                    DlErrKind::Io,
                    format!(
                        "分片 {} 读取失败（已存 {}KB，保留续传）: {e}",
                        idx + 1,
                        written / 1024
                    ),
                ));
            }
        };
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])
            .map_err(|e| DlErr::new(DlErrKind::Io, format!("写分片失败: {e}")))?;
        written += n as u64;
        win_bytes = win_bytes.saturating_add(n as u64);
        // 按时间窗而不是"连接开始以来的累计均值"判断慢速：快后停住也能在一个窗口内发现。
        let win_elapsed_ms = win_start.elapsed().as_millis() as u64;
        let grace_ms = cfg.speed_grace_ms.max(1);
        if win_elapsed_ms >= grace_ms {
            let abort_min_bps = if has_fallback {
                seg_min_bps
            } else {
                seg_min_bps.min(SLOW_RECYCLE_MIN_BPS)
            };
            if should_abort_speed(win_elapsed_ms, win_bytes, true, abort_min_bps, grace_ms) {
                let _ = out.flush();
                return Err(DlErr::new(
                    DlErrKind::SlowTransfer,
                    format!(
                        "分片 {} 近 {}s 只收到 {}KB（低于阈值 {}KB/s），保留已下 {}KB {}续传",
                        idx + 1,
                        win_elapsed_ms / 1000,
                        win_bytes / 1024,
                        abort_min_bps / 1024,
                        written / 1024,
                        if has_fallback { "换源" } else { "重建连接" }
                    ),
                ));
            }
            win_start = Instant::now();
            win_bytes = 0;
        }
    }
    let _ = out.flush();
    if stop.load(Ordering::SeqCst) {
        return Err(DlErr::new(DlErrKind::Io, format!("分片 {} 已停止", idx + 1)));
    }
    if let Err(m) = check_cancel(cfg.cancel_token.as_deref()) {
        return Err(DlErr::new(DlErrKind::Cancelled, m));
    }
    if netstate::generation() != net_gen {
        return Err(DlErr::new(
            DlErrKind::NetworkChanged,
            format!("分片 {}：网络已切换，重建连接续传", idx + 1),
        ));
    }
    if written != expected_len {
        return Err(DlErr::new(
            DlErrKind::Io,
            format!(
                "分片 {} 长度不符（{written}/{expected_len}），保留续传",
                idx + 1
            ),
        ));
    }
    Ok(())
}

fn download_segmented(
    url: &str,
    dest: &Path,
    total: u64,
    cfg: &DownloadCfg,
    proxy: Option<&Proxy>,
    has_fallback: bool,
    workers: usize,
) -> Result<(), DlErr> {
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let part = part_path(dest);
    if part.is_file() {
        // 旧版单连接 `.part` 与分片布局不兼容；进入分片前清掉，避免进度统计混淆。
        let _ = fs::remove_file(&part);
    }
    let ranges = segment_ranges(total, cfg.segment_parts);
    if ranges.len() <= 1 {
        return Err(DlErr::new(DlErrKind::Failed, "分片数不足"));
    }
    // 换源/重启后若总长度已变化，旧分片作废；否则沿用分片做断点续传。
    if let Some(old_total) = marker_total(&part) {
        if old_total != total {
            delete_segments(&part, cfg.segment_parts);
        }
    }
    write_total_marker(&part, total);
    let parts = ranges.len();
    // 总阈值按分片数均摊；多个连接合计仍受约束。镜像源用 1 个 worker 串行续传，避免被镜像并发限流 403/挂起。
    let seg_min_bps = (cfg.speed_min_bps / parts as u64).max(1);
    let worker_count = workers.clamp(1, parts);
    let next_idx = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let first_err: Arc<Mutex<Option<DlErr>>> = Arc::new(Mutex::new(None));
    let attempt_gen = netstate::generation();
    let interrupts = Arc::new(NetInterrupts::new());
    let watch = NetWatch::spawn(
        attempt_gen,
        cfg.cancel_token.clone(),
        Some(stop.clone()),
        interrupts.clone(),
    );
    let mut handles = Vec::new();
    for worker in 0..worker_count {
        let url = url.to_string();
        let cfg = cfg.clone();
        let proxy = proxy.cloned();
        let part = part.clone();
        let next_idx = Arc::clone(&next_idx);
        let stop = Arc::clone(&stop);
        let first_err = Arc::clone(&first_err);
        let ranges = ranges.clone();
        let interrupts = interrupts.clone();
        let handle = thread::Builder::new()
            .name(format!("zd-http-seg-w{worker}"))
            .spawn(move || loop {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                if netstate::generation() != attempt_gen {
                    let mut guard = match first_err.lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    if guard.is_none() {
                        *guard = Some(DlErr::new(
                            DlErrKind::NetworkChanged,
                            "网络已切换，重建连接续传",
                        ));
                    }
                    stop.store(true, Ordering::SeqCst);
                    break;
                }
                let idx = next_idx.fetch_add(1, Ordering::SeqCst);
                if idx >= ranges.len() {
                    break;
                }
                let (start, end) = ranges[idx];
                if let Err(e) = download_segment_once(
                    &url,
                    &part,
                    idx,
                    start,
                    end,
                    &cfg,
                    proxy.as_ref(),
                    has_fallback,
                    seg_min_bps,
                    attempt_gen,
                    &interrupts,
                    &stop,
                ) {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let mut guard = match first_err.lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    let replace = match guard.as_ref() {
                        None => true,
                        Some(old) => {
                            old.kind != DlErrKind::NetworkChanged
                                && e.kind == DlErrKind::NetworkChanged
                        }
                    };
                    if replace {
                        *guard = Some(e);
                    }
                    stop.store(true, Ordering::SeqCst);
                    break;
                }
            })
            .map_err(|e| DlErr::new(DlErrKind::Io, format!("启动分片线程失败: {e}")))?;
        handles.push(handle);
    }
    for handle in handles {
        let _ = handle.join();
    }
    drop(watch);
    let err = match first_err.lock() {
        Ok(mut g) => g.take(),
        Err(p) => p.into_inner().take(),
    };
    if let Some(e) = err {
        // 关键：失败时保留分片和 `.part.total`，下一次尝试或下一个源从已有字节续传。
        return Err(e);
    }
    // 合并分片到 .part
    let mut merged = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&part)
        .map_err(|e| DlErr::new(DlErrKind::Io, format!("创建 .part 失败: {e}")))?;
    for idx in 0..parts {
        let seg = segment_file(&part, idx);
        let mut f = File::open(&seg)
            .map_err(|e| DlErr::new(DlErrKind::Io, format!("打开分片 {} 失败: {e}", idx + 1)))?;
        io::copy(&mut f, &mut merged)
            .map_err(|e| DlErr::new(DlErrKind::Io, format!("合并分片失败: {e}")))?;
    }
    let _ = merged.flush();
    drop(merged);
    let len = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if len != total {
        let _ = fs::remove_file(&part);
        return Err(DlErr::new(
            DlErrKind::Io,
            format!("分片合并后长度不符（{len}/{total}）"),
        ));
    }
    delete_segments(&part, cfg.segment_parts);
    let _ = fs::remove_file(total_marker(&part));
    rename_part_to_dest(&part, dest)?;
    Ok(())
}
fn download_single(
    url: &str,
    dest: &Path,
    has_fallback: bool,
    cfg: &DownloadCfg,
    proxy: Option<&Proxy>,
) -> Result<(), DlErr> {
    let part = part_path(dest);
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let already = match fs::metadata(&part) {
        Ok(m) if m.is_file() => m.len(),
        _ => 0,
    };
    let resume_from = already;
    let clean;
    let headers_ref: &[(String, String)] = if resume_from > 0 {
        clean = without_conditional_headers(&cfg.extra_headers);
        &clean
    } else {
        &cfg.extra_headers
    };
    let opts = dl_request_opts_with(
        cfg,
        proxy,
        if resume_from > 0 {
            Some((resume_from, u64::MAX))
        } else {
            None
        },
        headers_ref,
    );
    let net_gen = netstate::generation();
    let map_open_err = |e: String| {
        if netstate::generation() != net_gen {
            DlErr::new(DlErrKind::NetworkChanged, "网络已切换，重建连接续传")
        } else {
            classify_transport_err(e)
        }
    };
    let mut resp = request_open(url, &opts).map_err(map_open_err)?;
    if netstate::generation() != net_gen {
        return Err(DlErr::new(DlErrKind::NetworkChanged, "网络已切换，重建连接续传"));
    }
    if resp.status == 304 && !dest.is_file() {
        // 本地没有可复用的文件，304 不可用：去掉条件请求头重新拉取一次。
        drop(resp);
        let clean2 = without_conditional_headers(&cfg.extra_headers);
        let opts2 = dl_request_opts_with(
            cfg,
            proxy,
            if resume_from > 0 {
                Some((resume_from, u64::MAX))
            } else {
                None
            },
            &clean2,
        );
        resp = request_open(url, &opts2).map_err(map_open_err)?;
        if netstate::generation() != net_gen {
            return Err(DlErr::new(DlErrKind::NetworkChanged, "网络已切换，重建连接续传"));
        }
    }
    if resp.status == 416 {
        let _ = fs::remove_file(&part);
        return Err(DlErr::new(DlErrKind::Http, "HTTP 416：本地断点失效，需重新下载"));
    }
    if resp.status == 304 && dest.is_file() {
        return Ok(());
    }
    if !(200..300).contains(&resp.status) {
        return Err(classify_http_status(resp.status, resp.header("retry-after")));
    }
    let interrupts = Arc::new(NetInterrupts::new());
    let _watch = NetWatch::spawn(
        net_gen,
        cfg.cancel_token.clone(),
        None,
        interrupts.clone(),
    );
    interrupts.register(&resp);
    let resumed = resume_from > 0 && resp.status == 206;
    let content_length = resp
        .header("content-length")
        .and_then(|v| v.trim().parse::<u64>().ok());
    let total = match (resumed, content_length) {
        (true, Some(n)) => resume_from + n,
        (false, Some(n)) => n,
        _ => 0,
    };
    if resumed {
        write_total_marker(&part, total);
    } else {
        let _ = fs::remove_file(&part);
        write_total_marker(&part, total);
    }
    let mut out = if resumed {
        let mut f = OpenOptions::new()
            .write(true)
            .open(&part)
            .map_err(|e| DlErr::new(DlErrKind::Io, format!("打开 .part 失败: {e}")))?;
        f.seek(SeekFrom::Start(resume_from))
            .map_err(|e| DlErr::new(DlErrKind::Io, format!("定位 .part 失败: {e}")))?;
        f
    } else {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part)
            .map_err(|e| DlErr::new(DlErrKind::Io, format!("创建 .part 失败: {e}")))?
    };
    let mut done = if resumed { resume_from } else { 0 };
    let started = Instant::now();
    let start_bytes = done;
    let mut last_checked_ms = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        check_cancel(cfg.cancel_token.as_deref()).map_err(|m| DlErr::new(DlErrKind::Cancelled, m))?;
        if netstate::generation() != net_gen {
            let _ = out.flush();
            return Err(DlErr::new(
                DlErrKind::NetworkChanged,
                "网络已切换，重建连接续传",
            ));
        }
        let n = match resp.read_body(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                let _ = out.flush();
                if let Err(m) = check_cancel(cfg.cancel_token.as_deref()) {
                    return Err(DlErr::new(DlErrKind::Cancelled, m));
                }
                if netstate::generation() != net_gen {
                    return Err(DlErr::new(
                        DlErrKind::NetworkChanged,
                        "网络已切换，重建连接续传",
                    ));
                }
                if is_timeout_io(&e) {
                    let kb = done.saturating_sub(start_bytes) / 1024;
                    return Err(DlErr::new(
                        DlErrKind::Timeout,
                        format!(
                            "读取超时（{}s 无数据，已收到 {}KB，残件保留待续传）：{e}",
                            cfg.read_timeout_ms / 1000,
                            kb
                        ),
                    ));
                }
                return Err(DlErr::new(DlErrKind::Io, format!("读取响应失败: {e}")));
            }
        };
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])
            .map_err(|e| DlErr::new(DlErrKind::Io, format!("写 .part 失败: {e}")))?;
        done += n as u64;
        let elapsed_ms = started.elapsed().as_millis() as u64;
        if elapsed_ms.saturating_sub(last_checked_ms) >= 1000 {
            last_checked_ms = elapsed_ms;
            if should_abort_speed(
                elapsed_ms,
                done.saturating_sub(start_bytes),
                has_fallback,
                cfg.speed_min_bps,
                cfg.speed_grace_ms,
            ) {
                let kb = done.saturating_sub(start_bytes) / 1024;
                let _ = out.flush();
                return Err(DlErr::new(
                    DlErrKind::SlowTransfer,
                    format!(
                        "本次连接 {}s 只收到 {}KB（低于 {}KB/s），残件保留待续传",
                        elapsed_ms / 1000,
                        kb,
                        cfg.speed_min_bps / 1024
                    ),
                ));
            }
        }
    }
    let _ = out.flush();
    drop(out);
    if let Err(m) = check_cancel(cfg.cancel_token.as_deref()) {
        return Err(DlErr::new(DlErrKind::Cancelled, m));
    }
    if netstate::generation() != net_gen {
        return Err(DlErr::new(
            DlErrKind::NetworkChanged,
            "网络已切换，重建连接续传",
        ));
    }
    if total > 0 && done < total {
        return Err(DlErr::new(
            DlErrKind::Io,
            format!("连接提前中断（{done}/{total}）"),
        ));
    }
    rename_part_to_dest(&part, dest)?;
    Ok(())
}

fn download_one(
    url: &str,
    dest: &Path,
    has_fallback: bool,
    workers: usize,
    cfg: &DownloadCfg,
) -> Result<(), DlErr> {
    let proxy = parse_proxy_for_request(cfg.proxy.as_deref()).map_err(|m| DlErr::new(DlErrKind::Io, m))?;
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // 条件请求预检：调用方给了 If-Modified-Since / If-None-Match 时先问一次是否未修改。
    // 已有目标文件且收到 304 → 直接复用；没有本地文件时的 304 不可用，忽略并继续正常下载。
    let has_conditional = cfg.extra_headers.iter().any(|(k, _)| {
        k.eq_ignore_ascii_case("if-modified-since") || k.eq_ignore_ascii_case("if-none-match")
    });
    if has_conditional {
        let opts = dl_request_opts_with(cfg, proxy.as_ref(), None, &cfg.extra_headers);
        if let Ok(resp) = request_open(url, &opts) {
            if resp.status == 304 && dest.is_file() {
                return Ok(());
            }
            drop(resp);
        }
    }
    let part = part_path(dest);
    let has_segments = any_segment_exists(&part, cfg.segment_parts);
    // 已启动过的分片任务：直接沿用 `.part.total` 与各分片续传，不再重复 probe。
    if has_segments {
        if let Some(total) = marker_total(&part) {
            if total >= cfg.segment_min_bytes {
                return download_segmented(
                    url,
                    dest,
                    total,
                    cfg,
                    proxy.as_ref(),
                    has_fallback,
                    workers,
                );
            }
        }
        // 没有有效长度标记的残留分片无法校验，清掉重新开始。
        delete_segments(&part, cfg.segment_parts);
        let _ = fs::remove_file(total_marker(&part));
    }
    let already = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if already == 0 {
        if let Some(total) = probe_range(url, cfg) {
            if total >= cfg.segment_min_bytes {
                return download_segmented(
                    url,
                    dest,
                    total,
                    cfg,
                    proxy.as_ref(),
                    has_fallback,
                    workers,
                );
            }
        }
    }
    download_single(url, dest, has_fallback, cfg, proxy.as_ref())
}

/// 下载期间断网/切换：最多等 30s 让系统选出新默认网络；有取消令牌时 100ms 内响应取消。
fn wait_until_online(token: Option<&str>, max_wait: Duration) -> Result<(), DlErr> {
    if netstate::is_online() {
        return Ok(());
    }
    let began = Instant::now();
    loop {
        if let Err(e) = check_cancel(token) {
            return Err(DlErr::new(DlErrKind::Cancelled, e));
        }
        if netstate::is_online() {
            return Ok(());
        }
        if began.elapsed() >= max_wait {
            return Err(DlErr::new(
                DlErrKind::Io,
                "当前无可用网络（等待网络恢复超时）",
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// 可被取消或切网唤醒的退避等待；返回 true 表示期间网络代际变化（应立即用新代理重试）。
fn sleep_until_or_network_change(
    ms: u64,
    baseline_gen: u64,
    token: Option<&str>,
) -> Result<bool, DlErr> {
    let deadline = Instant::now() + Duration::from_millis(ms);
    loop {
        if let Err(e) = check_cancel(token) {
            return Err(DlErr::new(DlErrKind::Cancelled, e));
        }
        if netstate::generation() != baseline_gen {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(false);
        }
        let remain = deadline.saturating_duration_since(now);
        thread::sleep(remain.min(Duration::from_millis(80)));
    }
}

/// 单源连续无进展重试上限；只要某次尝试有字节落盘就重置连续计数（大文件弱网续传）。
const MAX_ATTEMPTS_PER_SOURCE_HARD: usize = 300;

pub fn download(
    urls: &[String],
    dest: &Path,
    expected_sha: Option<&str>,
    cfg: &DownloadCfg,
) -> Result<String, DlErr> {
    if urls.is_empty() {
        return Err(DlErr::new(DlErrKind::Failed, "没有可用的下载地址"));
    }
    let expected = expected_sha
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let mut last: Option<DlErr> = None;
    let mut summaries: Vec<String> = Vec::new();
    let mut offline_abort = false;
    for (index, url) in urls.iter().enumerate() {
        let has_fallback = index + 1 < urls.len();
        // 主源（通常为 GitHub 直链）可分片并发；镜像源只开 1 路串行续传，避免被镜像并发限流/挂起。
        let workers = if index == 0 { cfg.segment_parts } else { 1 };
        let label = source_label(url);
        let mut consecutive_no_progress = 0usize;
        let mut total_attempts = 0usize;
        let mut network_resets = 0usize;
        let mut source_last: Option<DlErr> = None;
        while total_attempts < MAX_ATTEMPTS_PER_SOURCE_HARD {
            if consecutive_no_progress >= cfg.attempts_per_url.max(1) {
                break;
            }
            if total_attempts > 0 && consecutive_no_progress > 0 {
                let wait = backoff_delay_ms(cfg, consecutive_no_progress - 1);
                if wait > 0 {
                    // 切网会唤醒退避：不让 8s 退避吃掉网络刚恢复的窗口。
                    sleep_until_or_network_change(wait, netstate::generation(), cfg.cancel_token.as_deref())
                        .map_err(|e| {
                            cleanup_all(dest, cfg.segment_parts, true);
                            e
                        })?;
                }
            }
            if let Err(e) = check_cancel(cfg.cancel_token.as_deref()) {
                cleanup_all(dest, cfg.segment_parts, true);
                return Err(DlErr::new(DlErrKind::Cancelled, e));
            }
            if let Err(e) = wait_until_online(cfg.cancel_token.as_deref(), Duration::from_secs(30)) {
                if matches!(e.kind, DlErrKind::Cancelled) {
                    cleanup_all(dest, cfg.segment_parts, true);
                } else {
                    // 等网超时：所有源都在同一张离线网络上，不必逐个源再等一遍。
                    offline_abort = true;
                    source_last = Some(e.clone());
                    last = Some(e);
                }
                break;
            }
            let attempt_gen = netstate::generation();
            total_attempts += 1;
            let before = progress_bytes(dest, cfg.segment_parts);
            match download_one(url, dest, has_fallback, workers, cfg) {
                Ok(()) => {
                    let actual = crate::sha256::sha256_file_hex(dest)
                        .map_err(|e| DlErr::new(DlErrKind::Io, format!("计算 SHA256 失败: {e}")))?;
                    if let Some(exp) = expected.as_deref() {
                        if actual != exp {
                            cleanup_all(dest, cfg.segment_parts, true);
                            return Err(DlErr::new(
                                DlErrKind::ShaMismatch,
                                format!("SHA256 校验失败：actual={actual} expected={exp}"),
                            ));
                        }
                    }
                    let part = part_path(dest);
                    let _ = fs::remove_file(total_marker(&part));
                    reset_cancel(cfg.cancel_token.as_deref().unwrap_or(""));
                    return Ok(actual);
                }
                Err(e) => {
                    let after = progress_bytes(dest, cfg.segment_parts);
                    let progressed = after > before;
                    // 失败/中断的连接可能已回到池里成为半死连接，下次重试前先清掉，避免复用后再次卡满一个读超时。
                    release_idle_resources();
                    if matches!(e.kind, DlErrKind::Cancelled) {
                        cleanup_all(dest, cfg.segment_parts, true);
                        return Err(e);
                    }
                    let gen_changed = netstate::generation() != attempt_gen;
                    if matches!(e.kind, DlErrKind::NetworkChanged) || gen_changed {
                        // 切网不是源故障：不计失败、不换源，保留已落盘字节，立即用新代理/DNS 续传。
                        network_resets += 1;
                        if network_resets <= 30 {
                            if progressed {
                                consecutive_no_progress = 0;
                            }
                            let retry_err = DlErr::new(
                                DlErrKind::NetworkChanged,
                                format!("网络已切换，重建连接续传（{}）", label),
                            );
                            source_last = Some(retry_err.clone());
                            last = Some(retry_err);
                            continue;
                        }
                    }
                    source_last = Some(e.clone());
                    last = Some(e.clone());
                    if progressed {
                        // 有落盘进度就重置连续失败计数：弱网下读超时/中断后继续续传，而不是放弃整包。
                        consecutive_no_progress = 0;
                        thread::sleep(Duration::from_millis(150));
                    } else {
                        consecutive_no_progress += 1;
                    }
                    match e.kind {
                        // 有备源且主源慢：换源；无备源的分片慢速：重建连接续传，不算源失败。
                        DlErrKind::SlowTransfer if has_fallback => break,
                        DlErrKind::SlowTransfer => {}
                        DlErrKind::Unauthorized | DlErrKind::Forbidden => break,
                        DlErrKind::RateLimited => {
                            if consecutive_no_progress < cfg.attempts_per_url.max(1) {
                                let wait = e.retry_after_ms.unwrap_or(1_000).min(60_000);
                                if wait > 0 {
                                    // 429 等待期间也可被切网/取消提前唤醒，随后立即重试。
                                    sleep_until_or_network_change(wait, netstate::generation(), cfg.cancel_token.as_deref())
                                        .map_err(|err| {
                                            cleanup_all(dest, cfg.segment_parts, true);
                                            err
                                        })?;
                                }
                                continue;
                            }
                            break;
                        }
                        // 超时但已有落盘进度时先同源续传；完全没进展才换源，避免主源偶发卡顿被过早放弃。
                        DlErrKind::Timeout if has_fallback && !progressed => break,
                        _ => {}
                    }
                }
            }
        }
        let tail = source_last
            .map(|e| e.message)
            .unwrap_or_else(|| "未尝试".to_string());
        summaries.push(format!("{label} 尝试{total_attempts}次：{tail}"));
        if offline_abort {
            break;
        }
    }
    if cfg.retain_part_on_failure {
        // 保留 .part / 分片 / .total，供下次断点续传（只清理未完成的目标文件）。
        let _ = fs::remove_file(dest);
    } else {
        cleanup_all(dest, cfg.segment_parts, true);
    }
    let base = last.unwrap_or_else(|| DlErr::new(DlErrKind::Failed, "全部下载通道失败"));
    let detail = if summaries.is_empty() {
        base.message
    } else {
        format!("{}（{}）", base.message, summaries.join("；"))
    };
    Err(DlErr::new(base.kind, detail))
}

// ───────────────────────────── op / JSON 入口 ─────────────────────────────

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn parse_options(raw: Option<&str>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some(raw) = raw {
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

pub fn download_json(
    urls_joined: &str,
    dest: &str,
    expected_sha: Option<&str>,
    options: Option<&str>,
) -> String {
    let opts = parse_options(options);
    let mut cfg = DownloadCfg::default();
    if let Some(p) = opts.get("proxy").filter(|s| !s.is_empty()) {
        cfg.proxy = Some(p.clone());
    }
    if let Some(t) = opts.get("token").filter(|s| !s.is_empty()) {
        cfg.cancel_token = Some(t.clone());
        // 新任务开始前清掉同名取消标记
        reset_cancel(t);
    }
    let urls: Vec<String> = urls_joined
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    match download(&urls, Path::new(dest), expected_sha, &cfg) {
        Ok(sha) => format!("{{\"ok\":true,\"sha256\":\"{}\"}}", json_escape(&sha)),
        Err(e) => format!(
            "{{\"ok\":false,\"kind\":\"{}\",\"error\":\"{}\"}}",
            e.kind_str(),
            json_escape(&e.message)
        ),
    }
}

/// 供 `nativeOp` 调度：`http.fetch_text` / `http.download` / `http.release_idle` / `http.cancel`。
pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    match op {
        "net.update" => {
            let online = a.map(|s| s.trim() == "1").unwrap_or(true);
            let outcome = netstate::update(
                online,
                b.unwrap_or(""),
                c.unwrap_or(""),
                d.unwrap_or(""),
            );
            Some(Ok(netstate::outcome_to_line(&outcome)))
        }
        "net.snapshot" => Some(Ok(netstate::snapshot_json())),
        "http.release_idle" => {
            release_idle_resources();
            Some(Ok("1".to_string()))
        }
        "http.cancel" => {
            cancel(a.unwrap_or(""));
            Some(Ok("1".to_string()))
        }
        "http.backoff_delay_ms" => {
            let idx = a.and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
            let cfg = DownloadCfg::default();
            Some(Ok(backoff_delay_ms(&cfg, idx).to_string()))
        }
        "http.speed_abort" => {
            let elapsed = a.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let bytes = b.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let fallback = c.map(|s| s == "1").unwrap_or(false);
            let (min_bps, grace_ms) = match d {
                Some(raw) => match raw.split_once(',') {
                    Some((m, g)) => (
                        m.trim().parse::<u64>().unwrap_or(SPEED_MIN_BYTES_PER_SEC),
                        g.trim().parse::<u64>().unwrap_or(SPEED_GRACE_MS),
                    ),
                    None => (SPEED_MIN_BYTES_PER_SEC, SPEED_GRACE_MS),
                },
                None => (SPEED_MIN_BYTES_PER_SEC, SPEED_GRACE_MS),
            };
            Some(Ok(if should_abort_speed(
                elapsed,
                bytes,
                fallback,
                min_bps,
                grace_ms,
            ) {
                "1".to_string()
            } else {
                "0".to_string()
            }))
        }
        _ => None,
    }
}

// ───────────────────────────── 测试 ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zd-http-test-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn read_request(stream: &mut TcpStream) -> Option<String> {
        let mut buf = Vec::new();
        let mut b = [0u8; 1];
        loop {
            match stream.read(&mut b) {
                Ok(1) => {
                    buf.push(b[0]);
                    if buf.ends_with(b"\r\n\r\n") {
                        return String::from_utf8(buf).ok();
                    }
                }
                _ => return None,
            }
        }
    }

    fn spawn_server<F>(handler: F) -> (String, Arc<AtomicUsize>)
    where
        F: Fn(&str, &mut TcpStream, &AtomicUsize) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits2 = hits.clone();
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut stream) = conn else { break };
                let handler = handler.clone();
                let hits = hits2.clone();
                thread::spawn(move || {
                    if let Some(req) = read_request(&mut stream) {
                        hits.fetch_add(1, Ordering::SeqCst);
                        handler(&req, &mut stream, &hits);
                    }
                });
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), hits)
    }

    #[test]
    fn parse_and_location_rules() {
        let u = Url::parse("https://example.com/a/b?x=1").unwrap();
        assert_eq!(u.scheme, "https");
        assert_eq!(u.host, "example.com");
        assert_eq!(u.port, 443);
        assert_eq!(u.path, "/a/b?x=1");
        assert_eq!(
            resolve_location(&u, "../c").unwrap(),
            "https://example.com:443/c"
        );
        assert!(parse_proxy(Some("127.0.0.1:8080")).unwrap().is_some());
        assert!(parse_proxy(Some("bad")).is_err());
    }

    #[test]
    fn redirects_follow_and_chunked_decodes() {
        let (base, _hits) = spawn_server(|req, stream, _| {
            if req.starts_with("GET /start ") {
                stream
                    .write_all(
                        b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n",
                    )
                    .unwrap();
            } else {
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: keep-alive\r\n\r\n5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\nX-Trailer: 1\r\n\r\n",
                    )
                    .unwrap();
            }
        });
        let body = fetch_bytes(&format!("{base}/start"), 1024, None, 5000).unwrap();
        assert_eq!(body, b"hello world");
    }

    #[test]
    fn fetch_limit_and_http_status() {
        let (base, _) = spawn_server(|req, stream, _| {
            if req.contains("/big") {
                let body = vec![b'a'; 2048];
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&body).unwrap();
            } else if req.contains("/chunked-big") {
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n10\r\n0123456789abcdef\r\n10\r\n0123456789abcdef\r\n0\r\n\r\n")
                    .unwrap();
            } else {
                stream
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .unwrap();
            }
        });
        // Content-Length 超限
        assert!(fetch_bytes(&format!("{base}/big"), 1024, None, 5000)
            .unwrap_err()
            .contains("过大"));
        // chunked 不信任长度，按流式累计拦
        assert!(fetch_bytes(&format!("{base}/chunked-big"), 20, None, 5000)
            .unwrap_err()
            .contains("超过上限"));
        // 非 2xx
        assert!(fetch_bytes(&format!("{base}/missing"), 1024, None, 5000).is_err());
    }

    #[test]
    fn keep_alive_reuses_connection_and_release_clears() {
        let _net_guard = netstate::NETSTATE_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let (base, hits) = spawn_server(|_req, stream, _| {
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\nok")
                .unwrap();
            let _ = stream.flush();
        });
        // 同一 keep-alive 连接上连续两次请求应只命中一次 accept/handler（读请求循环）
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let accepts = Arc::new(AtomicUsize::new(0));
        let accepts2 = accepts.clone();
        thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut stream) = conn else { break };
                accepts2.fetch_add(1, Ordering::SeqCst);
                thread::spawn(move || loop {
                    let Some(_req) = read_request(&mut stream) else { break };
                    if stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\nok")
                        .and_then(|_| stream.flush())
                        .is_err()
                    {
                        break;
                    }
                });
            }
        });
        let u = format!("http://127.0.0.1:{}", addr.port());
        release_idle_resources();
        assert_eq!(fetch_bytes(&u, 16, None, 5000).unwrap(), b"ok");
        assert_eq!(fetch_bytes(&u, 16, None, 5000).unwrap(), b"ok");
        assert_eq!(accepts.load(Ordering::SeqCst), 1);
        release_idle_resources();
        let _ = fetch_bytes(&u, 16, None, 5000).unwrap();
        assert_eq!(accepts.load(Ordering::SeqCst), 2);
        let _ = (base, hits);
    }

    #[test]
    fn plain_http_proxy_uses_absolute_form() {
        let (proxy_base, proxy_hits) = spawn_server(|req, stream, _| {
            assert!(req.starts_with("GET http://example.test/path "), "req={req}");
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nproxy")
                .unwrap();
        });
        let proxy = proxy_base.trim_start_matches("http://").to_string();
        let body = fetch_bytes("http://example.test/path", 64, Some(&proxy), 5000).unwrap();
        assert_eq!(body, b"proxy");
        assert_eq!(proxy_hits.load(Ordering::SeqCst), 1);
    }

    struct NetStateReset;
    impl Drop for NetStateReset {
        fn drop(&mut self) {
            netstate::reset_for_test();
        }
    }

    #[test]
    fn netstate_dedups_callbacks_and_tracks_proxy_dns_vpn() {
        let _guard = netstate::NETSTATE_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _reset = NetStateReset;
        netstate::reset_for_test();
        let g0 = netstate::generation();
        let first = netstate::update(
            true,
            "wifi:10",
            "wifi|vpn=0|metered=0|validated=1",
            "proxy=10.0.0.1:8080\ndns=192.168.1.1\ndns=127.0.0.1\ndns=192.168.1.1\n",
        );
        assert!(first.changed);
        assert_eq!(first.generation, g0 + 1);
        assert_eq!(first.proxy.as_deref(), Some("10.0.0.1:8080"));
        assert_eq!(first.dns_servers, vec!["192.168.1.1"], "DNS 去重并过滤回环");
        assert!(!first.vpn && !first.metered && first.validated);
        // 同一语义快照（例如仅信号强度变化）不得重复代际/清连接池。
        let dup = netstate::update(
            true,
            "wifi:10",
            "wifi|vpn=0|metered=0|validated=1",
            "proxy=10.0.0.1:8080\ndns=192.168.1.1\n",
        );
        assert!(!dup.changed);
        assert_eq!(dup.generation, first.generation);
        // 切到蜂窝：代理清空、DNS/传输/VPN 更新、代际 +1。
        let cell = netstate::update(
            true,
            "cell:20",
            "cellular|vpn=0|metered=1|validated=1",
            "proxy=\ndns=10.1.2.3\n",
        );
        assert!(cell.changed);
        assert_eq!(cell.generation, first.generation + 1);
        assert!(cell.proxy.is_none());
        assert_eq!(cell.dns_servers, vec!["10.1.2.3"]);
        assert!(cell.metered);
        // VPN 开启：即使 key 不变也要触发（transport/vpn 变化）。
        let vpn = netstate::update(true, "cell:20", "cellular|vpn=1|metered=1|validated=1", "proxy=\ndns=10.1.2.3\n");
        assert!(vpn.changed && vpn.vpn);
        // 离线/恢复
        let off = netstate::update(false, "", "none|vpn=0|metered=1|validated=0", "proxy=\ndns=\n");
        assert!(off.changed && !off.online && !netstate::is_online());
        let back = dispatch(
            "net.update",
            Some("1"),
            Some("wifi:30"),
            Some("wifi|vpn=0|metered=0|validated=1"),
            Some("proxy=\ndns=192.168.1.1\n"),
        )
        .unwrap()
        .unwrap();
        assert!(back.contains("changed=1"), "back={back}");
        assert!(netstate::is_online());
        let snap = dispatch("net.snapshot", None, None, None, None).unwrap().unwrap();
        assert!(snap.contains("\"dns\":[\"192.168.1.1\"]"), "snap={snap}");
    }

    #[test]
    fn dynamic_proxy_follows_latest_system_proxy() {
        let _guard = netstate::NETSTATE_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _reset = NetStateReset;
        netstate::reset_for_test();
        let (pa, ha) = spawn_server(|req, stream, _| {
            assert!(req.starts_with("GET http://example.test/path "), "req={req}");
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\nA")
                .unwrap();
        });
        let (pb, hb) = spawn_server(|req, stream, _| {
            assert!(req.starts_with("GET http://example.test/path "), "req={req}");
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\nB")
                .unwrap();
        });
        let a = pa.trim_start_matches("http://");
        let b = pb.trim_start_matches("http://");
        assert!(netstate::update(
            true,
            "wifi:1",
            "wifi|vpn=0|metered=0|validated=1",
            &format!("proxy={a}\ndns=192.168.1.1\n"),
        )
        .changed);
        let body = fetch_bytes("http://example.test/path", 16, Some(netstate::DYNAMIC_PROXY), 5000).unwrap();
        assert_eq!(body, b"A");
        assert_eq!(ha.load(Ordering::SeqCst), 1);
        // 切网后系统代理变为 B；哨兵请求必须重新解析并使用 B（旧连接池已清）。
        assert!(netstate::update(
            true,
            "wifi:2",
            "wifi|vpn=0|metered=0|validated=1",
            &format!("proxy={b}\ndns=192.168.2.1\n"),
        )
        .changed);
        let body = fetch_bytes("http://example.test/path", 16, Some(netstate::DYNAMIC_PROXY), 5000).unwrap();
        assert_eq!(body, b"B");
        assert_eq!(hb.load(Ordering::SeqCst), 1);
        assert_eq!(ha.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn download_keeps_progress_and_retries_after_network_switch() {
        let _guard = netstate::NETSTATE_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _reset = NetStateReset;
        netstate::reset_for_test();
        let dir = temp_dir("net-switch");
        let dest = dir.join("file.bin");
        let data: Vec<u8> = (0..240_000u32).map(|i| (i % 239) as u8).collect();
        let total = data.len();
        let data_b = Arc::new(data.clone());
        // 新网络上的代理 B：按 Range 返回剩余字节（206）。
        let b_resumed = Arc::new(AtomicUsize::new(0));
        let b_resumed2 = b_resumed.clone();
        let (pb, hb) = spawn_server(move |req, stream, _| {
            let start = req
                .lines()
                .find_map(|l| l.strip_prefix("Range: bytes=").map(|r| {
                    r.split('-').next().unwrap().parse::<usize>().unwrap_or(0)
                }))
                .unwrap_or(0);
            if start > 0 {
                b_resumed2.fetch_add(1, Ordering::SeqCst);
            }
            let slice = &data_b[start..];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                data_b.len() - 1,
                data_b.len(),
                slice.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(slice).unwrap();
        });
        let b = pb.trim_start_matches("http://").to_string();
        let data_a = Arc::new(data.clone());
        let a_first = Arc::new(AtomicUsize::new(0));
        let a_first2 = a_first.clone();
        // 旧网络代理 A：探针请求正常拒绝分片（200 空体），正式下载发 60KB 后模拟"网络切换"并断开，
        // 不把失败算作源故障。
        let (pa, ha) = spawn_server(move |req, stream, _| {
            let data = data_a.clone();
            if req.contains("Range: bytes=0-0") {
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                return;
            }
            if a_first2.fetch_add(1, Ordering::SeqCst) == 0 {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&data[..60_000]).unwrap();
                let _ = stream.flush();
                // 给客户端时间把已收到的 60KB 落盘，确保切网后真的走断点续传。
                thread::sleep(Duration::from_millis(150));
                // 切到"蜂窝"：系统代理清空/变更 -> Rust 清池并把代际 +1
                let _ = netstate::update(
                    true,
                    "cell:99",
                    "cellular|vpn=0|metered=1|validated=1",
                    &format!("proxy={b}\ndns=10.0.0.53\n"),
                );
            }
        });
        let a = pa.trim_start_matches("http://");
        assert!(netstate::update(
            true,
            "wifi:99",
            "wifi|vpn=0|metered=0|validated=1",
            &format!("proxy={a}\ndns=192.168.99.1\n"),
        )
        .changed);
        let mut cfg = DownloadCfg::default();
        cfg.proxy = Some(netstate::DYNAMIC_PROXY.to_string());
        cfg.attempts_per_url = 1;
        cfg.read_timeout_ms = 3_000;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 2;
        let sha = crate::sha256::sha256_hex(&data);
        let got = download(
            &["http://example.test/file.bin".to_string()],
            &dest,
            Some(&sha),
            &cfg,
        )
        .unwrap();
        assert_eq!(got, sha);
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(ha.load(Ordering::SeqCst) >= 2, "探针+首段都走旧代理，且切网后没有放弃该源");
        assert_eq!(a_first.load(Ordering::SeqCst), 1, "旧代理只应发一次正式下载");
        assert_eq!(hb.load(Ordering::SeqCst), 1, "切网后应用新代理续传");
        assert_eq!(b_resumed.load(Ordering::SeqCst), 1, "新代理必须携带 Range 续传而非从头下载");
        assert!(!part_path(&dest).exists(), "完成后清理 .part");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn network_change_interrupts_stalled_download_promptly() {
        let _guard = netstate::NETSTATE_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _reset = NetStateReset;
        netstate::reset_for_test();
        let dir = temp_dir("stall-switch");
        let dest = dir.join("file.bin");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 233) as u8).collect();
        let data_s = Arc::new(data.clone());
        let sent = Arc::new(AtomicBool::new(false));
        let sent2 = sent.clone();
        let formal = Arc::new(AtomicUsize::new(0));
        let formal2 = formal.clone();
        // 首连接：发 60KB 后故意不关连接、不再发数据（模拟弱网假死）；
        // 切网被看门狗 shutdown 后，第二次连接应从 Range 断点续传剩余字节。
        let (base, _hits) = spawn_server(move |req, stream, _| {
            if req.contains("Range: bytes=0-0") {
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                return;
            }
            let data = data_s.clone();
            if formal2.fetch_add(1, Ordering::SeqCst) == 0 {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&data[..60_000]).unwrap();
                let _ = stream.flush();
                sent2.store(true, Ordering::SeqCst);
                // 保持连接但不发更多数据，等看门狗在切网时打断；无看门狗则要等 30s 读超时。
                thread::sleep(Duration::from_secs(5));
                return;
            }
            let start = req
                .lines()
                .find_map(|l| {
                    l.strip_prefix("Range: bytes=").map(|r| {
                        r.split('-').next().unwrap().parse::<usize>().unwrap_or(0)
                    })
                })
                .unwrap_or(0);
            let slice = &data[start..];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                data.len() - 1,
                data.len(),
                slice.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(slice).unwrap();
        });
        let mut cfg = DownloadCfg::default();
                cfg.attempts_per_url = 1;
        cfg.read_timeout_ms = 30_000;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 2;
        let base2 = base.clone();
        let dest2 = dest.clone();
        let cfg2 = cfg.clone();
        let sha = crate::sha256::sha256_hex(&data);
        let sha2 = sha.clone();
        let handle = thread::spawn(move || {
            download(
                &[format!("{base2}/file.bin")],
                &dest2,
                Some(&sha2),
                &cfg2,
            )
        });
        let wait_deadline = Instant::now() + Duration::from_secs(3);
        while !sent.load(Ordering::SeqCst) && Instant::now() < wait_deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(sent.load(Ordering::SeqCst), "首连接未发出半截数据");
        thread::sleep(Duration::from_millis(120));
        let switched_at = Instant::now();
        let changed = netstate::update(
            true,
            "wifi:new",
            "wifi|vpn=0|metered=0|validated=1",
            "proxy=\ndns=192.168.50.1\n",
        );
        assert!(changed.changed);
        let got = handle.join().unwrap().unwrap();
        let elapsed = switched_at.elapsed();
        assert_eq!(got, sha);
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(
            elapsed < Duration::from_secs(2),
            "切网后应立刻打断阻塞读，实际耗时 {:?}",
            elapsed
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn segment_failure_wakes_stalled_workers_promptly() {
        let _guard = netstate::NETSTATE_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _reset = NetStateReset;
        netstate::reset_for_test();
        let dir = temp_dir("seg-wake");
        let dest = dir.join("file.bin");
        let data: Vec<u8> = (0..400_000u32).map(|i| (i % 197) as u8).collect();
        let data_s = Arc::new(data.clone());
        let total = data.len();
        let seg_failed_once = Arc::new(AtomicBool::new(false));
        let seg_failed_once2 = seg_failed_once.clone();
        let hung = Arc::new([AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false)]);
        let hung2 = hung.clone();
        // 首轮：分片 0 立刻返回 200（失败），分片 1-3 各发 1KB 后挂住不发不关；
        // 分片 0 失败后看门狗应 shutdown 其它分片 socket，让 join 立刻返回并重连续传。
        let (base, _hits) = spawn_server(move |req, stream, _| {
            if req.contains("Range: bytes=0-0") {
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                return;
            }
            let Some(range) = req.lines().find_map(|l| l.strip_prefix("Range: bytes=")) else {
                let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                return;
            };
            let mut parts = range.split('-');
            let start = parts.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
            let end = parts.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(total - 1).min(total - 1);
            let data = data_s.clone();
            let seg_size = total / 4;
            let base_idx = start / seg_size;
            let at_segment_start = start % seg_size == 0 && base_idx < 4;
            if at_segment_start && base_idx == 0 && !seg_failed_once2.swap(true, Ordering::SeqCst) {
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                return;
            }
            let is_first_for_seg = at_segment_start
                && base_idx > 0
                && base_idx < 4
                && !hung2[base_idx].swap(true, Ordering::SeqCst);
            if is_first_for_seg {
                let slice_len = end - start + 1;
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {slice_len}\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&data[start..start + 1024]).unwrap();
                let _ = stream.flush();
                thread::sleep(Duration::from_secs(5));
                return;
            }
            let slice = &data[start..=end];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                slice.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(slice).unwrap();
        });
        let mut cfg = DownloadCfg::default();
                cfg.attempts_per_url = 3;
        cfg.read_timeout_ms = 30_000;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 2;
        cfg.segment_min_bytes = 100_000;
        cfg.segment_parts = 4;
        let started = Instant::now();
        let sha = crate::sha256::sha256_hex(&data);
        let got = download(
            &[format!("{base}/file.bin")],
            &dest,
            Some(&sha),
            &cfg,
        )
        .unwrap();
        let elapsed = started.elapsed();
        assert_eq!(got, sha);
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(
            elapsed < Duration::from_secs(3),
            "分片失败后其它分片应立即被唤醒，实际耗时 {:?}",
            elapsed
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_resumes_part_and_retries_after_disconnect() {
        let dir = temp_dir("resume");
        let dest = dir.join("file.bin");
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let data2 = data.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls2 = calls.clone();
        // 第一次：只发一半就断开；第二次：206 从断点续传
        let (base, _) = spawn_server(move |req, stream, _| {
            let n = calls2.fetch_add(1, Ordering::SeqCst);
            let start = req
                .lines()
                .find_map(|l| {
                    l.strip_prefix("Range: bytes=").map(|r| {
                        r.split('-').next().unwrap().parse::<usize>().unwrap_or(0)
                    })
                })
                .unwrap_or(0);
            if n == 0 {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data2.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&data2[..100_000]).unwrap();
                // 不写剩余即关闭
            } else {
                let slice = &data2[start..];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    start,
                    data2.len() - 1,
                    data2.len(),
                    slice.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(slice).unwrap();
            }
        });
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 2;
        cfg.base_delay_ms = 1;
        cfg.max_delay_ms = 2;
        let url = format!("{base}/file.bin");
        let sha = download(&[url.clone()], &dest, None, &cfg).unwrap();
        assert_eq!(sha, crate::sha256::sha256_hex(&data));
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(calls.load(Ordering::SeqCst) >= 2);
        assert!(!part_path(&dest).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_sha_mismatch_deletes_artifact() {
        let dir = temp_dir("sha");
        let dest = dir.join("file.bin");
        let (base, _) = spawn_server(|_req, stream, _| {
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
                .unwrap();
        });
        let cfg = DownloadCfg::default();
        let err = download(
            &[format!("{base}/x")],
            &dest,
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
            &cfg,
        )
        .unwrap_err();
        assert_eq!(err.kind, DlErrKind::ShaMismatch);
        assert!(!dest.exists());
        assert!(!part_path(&dest).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_416_discards_part() {
        let dir = temp_dir("416");
        let dest = dir.join("file.bin");
        fs::write(part_path(&dest), b"stale").unwrap();
        let (base, _) = spawn_server(|_req, stream, _| {
            stream
                .write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 1;
        let err = download(&[format!("{base}/x")], &dest, None, &cfg).unwrap_err();
        assert_eq!(err.kind, DlErrKind::Http);
        assert!(!part_path(&dest).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn segmented_download_and_fallback() {
        let dir = temp_dir("seg");
        let dest = dir.join("big.bin");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 239) as u8).collect();
        let data2 = data.clone();
        let (base, hits) = spawn_server(move |req, stream, _| {
            let (start, end) = req
                .lines()
                .find_map(|l| {
                    l.strip_prefix("Range: bytes=").map(|r| {
                        let (a, b) = r.split_once('-').unwrap();
                        (
                            a.parse::<usize>().unwrap(),
                            b.parse::<usize>().unwrap_or(usize::MAX),
                        )
                    })
                })
                .unwrap_or((0, data2.len() - 1));
            let end = end.min(data2.len() - 1);
            let slice = &data2[start..=end];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                data2.len(),
                slice.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(slice).unwrap();
        });
        let mut cfg = DownloadCfg::default();
        cfg.segment_min_bytes = 100_000;
        cfg.segment_parts = 4;
        cfg.attempts_per_url = 1;
        let sha = download(&[format!("{base}/big.bin")], &dest, None, &cfg).unwrap();
        assert_eq!(sha, crate::sha256::sha256_hex(&data));
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(hits.load(Ordering::SeqCst) >= 5); // probe + 4 segments
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn segmented_slow_source_falls_back_to_mirror() {
        let dir = temp_dir("segslow");
        let dest = dir.join("big.bin");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 239) as u8).collect();
        let slow_data = data.clone();
        let (slow_base, slow_hits) = spawn_server(move |req, stream, _| {
            let (start, end) = req
                .lines()
                .find_map(|l| {
                    l.strip_prefix("Range: bytes=").map(|r| {
                        let (a, b) = r.split_once('-').unwrap();
                        (
                            a.parse::<usize>().unwrap(),
                            b.parse::<usize>().unwrap_or(usize::MAX),
                        )
                    })
                })
                .unwrap_or((0, slow_data.len() - 1));
            let end = end.min(slow_data.len() - 1);
            let slice = &slow_data[start..=end];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                slow_data.len(),
                slice.len()
            );
            if stream.write_all(head.as_bytes()).is_err() {
                return;
            }
            if slice.len() <= 1 {
                let _ = stream.write_all(slice);
                return;
            }
            for chunk in slice.chunks(1024) {
                if stream.write_all(chunk).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(40));
            }
        });

        let fast_data = data.clone();
        let (fast_base, fast_hits) = spawn_server(move |req, stream, _| {
            let (start, end) = req
                .lines()
                .find_map(|l| {
                    l.strip_prefix("Range: bytes=").map(|r| {
                        let (a, b) = r.split_once('-').unwrap();
                        (
                            a.parse::<usize>().unwrap(),
                            b.parse::<usize>().unwrap_or(usize::MAX),
                        )
                    })
                })
                .unwrap_or((0, fast_data.len() - 1));
            let end = end.min(fast_data.len() - 1);
            let slice = &fast_data[start..=end];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                fast_data.len(),
                slice.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(slice);
        });

        let mut cfg = DownloadCfg::default();
        cfg.segment_min_bytes = 100_000;
        cfg.segment_parts = 4;
        cfg.attempts_per_url = 1;
        cfg.speed_min_bps = 400 * 1024; // 每片阈值 100KB/s；慢源每片约 25KB/s
        cfg.speed_grace_ms = 100;
        let sha = download(
            &[format!("{slow_base}/big.bin"), format!("{fast_base}/big.bin")],
            &dest,
            None,
            &cfg,
        )
        .unwrap();
        assert_eq!(sha, crate::sha256::sha256_hex(&data));
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(slow_hits.load(Ordering::SeqCst) >= 5, "慢源应先走 probe + 4 分片"); // probe + 4 segments
        assert!(fast_hits.load(Ordering::SeqCst) >= 1, "慢速分片必须切到镜像源");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn segmented_progress_survives_source_switch_and_resumes() {
        let dir = temp_dir("segresume");
        let dest = dir.join("big.bin");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();

        fn parse_range(req: &str) -> (usize, usize) {
            req.lines()
                .find_map(|l| {
                    l.strip_prefix("Range: bytes=").map(|r| {
                        let (a, b) = r.split_once('-').unwrap();
                        (
                            a.parse::<usize>().unwrap(),
                            b.parse::<usize>().unwrap_or(usize::MAX),
                        )
                    })
                })
                .unwrap_or((0, 199_999))
        }

        let a_data = data.clone();
        let (a_base, _a_hits) = spawn_server(move |req, stream, _| {
            let (start, end) = parse_range(req);
            let end = end.min(a_data.len() - 1);
            if start == 0 && end > 0 {
                // 模拟第一个分片下到一半连接被掐断：声明整段长度但只写 5000 字节。
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    start,
                    end,
                    a_data.len(),
                    end - start + 1
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&a_data[start..start + 5000]);
                let _ = stream.flush();
                return;
            }
            if start > 0 && start < 50_000 {
                // 续传请求被源拒绝：验证部分分片不会因同源失败被清空，而是留到下一个源续传。
                let _ = stream.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                return;
            }
            let slice = &a_data[start..=end];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                a_data.len(),
                slice.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(slice);
        });

        let b_data = data.clone();
        let b_ranges = Arc::new(Mutex::new(Vec::<usize>::new()));
        let b_ranges_ref = Arc::clone(&b_ranges);
        let (b_base, b_hits) = spawn_server(move |req, stream, _| {
            let (start, end) = parse_range(req);
            b_ranges_ref.lock().unwrap().push(start);
            let end = end.min(b_data.len() - 1);
            let slice = &b_data[start..=end];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                start,
                end,
                b_data.len(),
                slice.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(slice);
        });

        let mut cfg = DownloadCfg::default();
        cfg.segment_min_bytes = 100_000;
        cfg.segment_parts = 4;
        cfg.attempts_per_url = 2;
        let sha = download(
            &[format!("{a_base}/big.bin"), format!("{b_base}/big.bin")],
            &dest,
            None,
            &cfg,
        )
        .unwrap();
        assert_eq!(sha, crate::sha256::sha256_hex(&data));
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(b_hits.load(Ordering::SeqCst) >= 1, "应切换到备用源");
        let starts = b_ranges.lock().unwrap().clone();
        assert!(starts.iter().any(|s| *s == 5000), "备用源应续传分片 0 的 5000 字节起点，实际 {starts:?}");
        assert!(!starts.iter().any(|s| *s == 0), "不应从 0 重下已完成部分，实际 {starts:?}");
        let part = part_path(&dest);
        assert!(!part.exists(), "成功后 .part 应已改名为目标文件");
        assert!(!any_segment_exists(&part, cfg.segment_parts), "成功后分片应清理");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn speed_guard_and_backoff_are_pure() {
        assert!(!should_abort_speed(10_000, 0, true, 1024, 15_000));
        assert!(should_abort_speed(16_000, 1024, true, 192 * 1024, 15_000));
        assert!(!should_abort_speed(16_000, 1024, false, 192 * 1024, 15_000));
        let cfg = DownloadCfg::default();
        assert_eq!(backoff_delay_ms(&cfg, 0), 800);
        assert_eq!(backoff_delay_ms(&cfg, 1), 1600);
        assert_eq!(backoff_delay_ms(&cfg, 10), 8000);
    }

    #[test]
    fn timeout_is_classified() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(stream) = conn else { break };
                // 接受连接但不回包，触发读取超时
                thread::sleep(Duration::from_millis(800));
                drop(stream);
            }
        });
        let err = fetch_bytes(&format!("http://127.0.0.1:{}/slow", addr.port()), 64, None, 100).unwrap_err();
        assert!(err.to_lowercase().contains("timeout") || err.to_lowercase().contains("would block") || err.to_lowercase().contains("timed out") || err.contains("读取响应失败"), "err={err}");
    }

    #[test]
    fn cancel_stops_download() {
        let dir = temp_dir("cancel");
        let dest = dir.join("file.bin");
        let (base, _) = spawn_server(|_req, stream, _| {
            let head = b"HTTP/1.1 200 OK\r\nContent-Length: 999999\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(head);
            for _ in 0..20 {
                if stream.write_all(&[b'x'; 1024]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        });
        let token = format!("test-cancel-{}", std::process::id());
        cancel(&token);
        let mut cfg = DownloadCfg::default();
        cfg.cancel_token = Some(token.clone());
        cfg.attempts_per_url = 1;
        let err = download(&[format!("{base}/x")], &dest, None, &cfg).unwrap_err();
        assert_eq!(err.kind, DlErrKind::Cancelled);
        reset_cancel(&token);
        let _ = fs::remove_dir_all(&dir);
    }

    fn read_full_request(stream: &mut TcpStream, head: &str) -> String {
        let cl = head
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
        let mut body = vec![0u8; cl];
        if cl > 0 {
            let _ = stream.read_exact(&mut body);
        }
        format!("{head}{}", String::from_utf8_lossy(&body))
    }

    #[test]
    fn post_put_delete_form_json_custom_and_duplicate_headers() {
        let captured = Arc::new(Mutex::new(Vec::<String>::new()));
        let cap2 = Arc::clone(&captured);
        let (base, _) = spawn_server(move |head, stream, _| {
            let full = read_full_request(stream, head);
            cap2.lock().unwrap().push(full.clone());
            if full.starts_with("POST /form ") {
                let body = "ok-form";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nSet-Cookie: a=1; Path=/\r\nSet-Cookie: b=2; Path=/\r\nX-Multi: one\r\nX-Multi: two\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            } else if full.starts_with("POST /json ") {
                stream.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
            } else if full.starts_with("PUT /put ") || full.starts_with("DELETE /del ") {
                stream.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else {
                stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            }
        });

        // application/x-www-form-urlencoded 编码 + 自定义/重复请求头
        let req = HttpRequest::post(&format!("{base}/form"))
            .form(&[("name", "a b&c=d"), ("token", "x+y")])
            .header("X-Custom", "v1")
            .header("X-Multi-Req", "first")
            .header("X-Multi-Req", "second");
        let mut resp = send(&req, &SendOptions::new()).unwrap();
        assert_eq!(resp.status, 200);
        let mut body = String::new();
        let mut buf = [0u8; 64];
        loop {
            let n = resp.read_body(&mut buf).unwrap();
            if n == 0 { break; }
            body.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        assert_eq!(body, "ok-form");
        // 重复响应头必须完整保留
        assert_eq!(resp.headers_all("set-cookie"), vec!["a=1; Path=/", "b=2; Path=/"]);
        assert_eq!(resp.headers_all("x-multi"), vec!["one", "two"]);

        // application/json
        let req_json = HttpRequest::post(&format!("{base}/json")).json(r#"{"k":"v"}"#);
        let resp_json = send(&req_json, &SendOptions::new()).unwrap();
        assert_eq!(resp_json.status, 201);

        // PUT / DELETE
        let put = HttpRequest::put(&format!("{base}/put")).body(b"put-data".to_vec());
        assert_eq!(send(&put, &SendOptions::new()).unwrap().status, 204);
        let del = HttpRequest::delete(&format!("{base}/del"));
        assert_eq!(send(&del, &SendOptions::new()).unwrap().status, 204);

        let all = captured.lock().unwrap().clone();
        let form_req = all.iter().find(|r| r.starts_with("POST /form ")).unwrap();
        assert!(form_req.contains("Content-Type: application/x-www-form-urlencoded"));
        assert!(form_req.contains("Content-Length: 28"), "form body: {form_req}");
        assert!(form_req.ends_with("name=a+b%26c%3Dd&token=x%2By"));
        assert!(form_req.contains("X-Custom: v1"));
        // 两个同名请求头都要发出，不能被合并/吞掉
        assert_eq!(form_req.matches("X-Multi-Req:").count(), 2);
        let json_req = all.iter().find(|r| r.starts_with("POST /json ")).unwrap();
        assert!(json_req.contains("Content-Type: application/json"));
        assert!(json_req.ends_with("{\"k\":\"v\"}"));
        let put_req = all.iter().find(|r| r.starts_with("PUT /put ")).unwrap();
        assert!(put_req.contains("Content-Length: 8"));
        assert!(put_req.ends_with("put-data"));
        assert!(all.iter().any(|r| r.starts_with("DELETE /del ")));
        // form 编码纯函数
        assert_eq!(form_urlencoded(&[("a b", "c&d=e")]), "a+b=c%26d%3De");
        assert_eq!(percent_encode("ok-_.~ /", false), "ok-_.~%20%2F");
    }

    #[test]
    fn gzip_and_deflate_decode_streaming_and_unsupported_encoding_fails() {
        use flate2::write::{GzEncoder, ZlibEncoder};
        use flate2::Compression;
        let plain: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&plain).unwrap();
        let gz_bytes = gz.finish().unwrap();
        let mut zl = ZlibEncoder::new(Vec::new(), Compression::default());
        zl.write_all(&plain).unwrap();
        let zl_bytes = zl.finish().unwrap();
        let gz_body = gz_bytes.clone();
        let zl_body = zl_bytes.clone();
        let (base, _) = spawn_server(move |req, stream, _| {
            let (enc, body): (&str, &[u8]) = if req.starts_with("GET /gzip ") {
                ("gzip", &gz_body)
            } else if req.starts_with("GET /deflate ") {
                ("deflate", &zl_body)
            } else if req.starts_with("GET /br ") {
                ("br", b"xxx")
            } else {
                ("identity", b"plain")
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Encoding: {enc}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            // 分多次写，验证解压器处理任意分块边界
            for chunk in body.chunks(997) {
                let _ = stream.write_all(chunk);
                let _ = stream.flush();
            }
        });
        for path in ["/gzip", "/deflate"] {
            let mut resp = send(&HttpRequest::get(&format!("{base}{path}")), &SendOptions::new()).unwrap();
            assert_eq!(resp.status, 200);
            let mut got = Vec::new();
            let mut b = [0u8; 4096];
            loop {
                let n = resp.read_body(&mut b).unwrap();
                if n == 0 { break; }
                got.extend_from_slice(&b[..n]);
            }
            assert_eq!(got.len(), plain.len(), "{path} 解压长度");
            assert_eq!(got, plain, "{path} 解压内容");
        }
        let err = send(&HttpRequest::get(&format!("{base}/br")), &SendOptions::new()).unwrap_err();
        assert!(err.contains("不支持"), "err={err}");
    }

    fn gzip_with_optional_header(plain: &[u8]) -> (Vec<u8>, usize) {
        use flate2::write::DeflateEncoder;
        use flate2::Compression;
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(plain).unwrap();
        let deflated = enc.finish().unwrap();
        // FTEXT | FHCRC | FEXTRA | FNAME | FCOMMENT 全部启用，验证可选头字段边界。
        let mut hdr = vec![0x1f, 0x8b, 8, 0x01 | 0x02 | 0x04 | 0x08 | 0x10, 0, 0, 0, 0, 0, 3];
        let extra = b"ZD-EXTRA-FIELD";
        hdr.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        hdr.extend_from_slice(extra);
        hdr.extend_from_slice(b"sample.txt\0");
        hdr.extend_from_slice(b"gzip split header test\0");
        let hcrc = (crc32_update(0, &hdr) & 0xFFFF) as u16;
        hdr.extend_from_slice(&hcrc.to_le_bytes());
        let header_len = hdr.len();
        let mut out = hdr;
        out.extend_from_slice(&deflated);
        out.extend_from_slice(&crc32_update(0, plain).to_le_bytes());
        out.extend_from_slice(&(plain.len() as u32).to_le_bytes());
        (out, header_len)
    }

    fn decode_gzip_chunks(gz: &[u8], chunk: usize, out_cap: usize) -> io::Result<(Vec<u8>, bool)> {
        let mut headers = HashMap::new();
        headers.insert("content-encoding".to_string(), "gzip".to_string());
        let mut dec = BodyDecoder::from_headers(&headers)
            .map_err(|m| io::Error::new(io::ErrorKind::InvalidData, m))?
            .unwrap();
        let mut got = Vec::new();
        let mut out = vec![0u8; out_cap];
        for part in gz.chunks(chunk) {
            let n = dec.pump(part, &mut out)?;
            got.extend_from_slice(&out[..n]);
            loop {
                let n = dec.pump(&[], &mut out)?;
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&out[..n]);
            }
        }
        let ended = dec.stream_end || dec.at_gzip_member_boundary();
        Ok((got, ended))
    }

    #[test]
    fn crc32_matches_standard_vector_across_chunks() {
        assert_eq!(crc32_update(0, b""), 0);
        assert_eq!(crc32_update(0, b"123456789"), 0xCBF4_3926);
        let partial = crc32_update(0, b"1234");
        assert_eq!(crc32_update(partial, b"56789"), 0xCBF4_3926);
    }

    #[test]
    fn gzip_header_and_trailer_split_at_every_byte_decode_and_validate() {
        let plain: Vec<u8> = (0..1500u32)
            .flat_map(|i| format!("line-{i:04}-中文数据\n").into_bytes())
            .collect();
        let (gz, header_len) = gzip_with_optional_header(&plain);
        for chunk in [1usize, 2, 3, 5, 13] {
            let (got, ended) = decode_gzip_chunks(&gz, chunk, 11).unwrap();
            assert_eq!(got, plain, "chunk={chunk}");
            assert!(ended, "chunk={chunk} 应消费完 gzip trailer");
        }
        // 损坏 gzip 尾部的 CRC32 / ISIZE，以及可选头里的 FHCRC。
        let trailer = gz.len() - 8;
        let mut bad_crc = gz.clone();
        bad_crc[trailer] ^= 0x01;
        let err = decode_gzip_chunks(&bad_crc, 1, 64).unwrap_err();
        assert!(err.to_string().contains("CRC32"), "err={err}");
        let mut bad_isize = gz.clone();
        bad_isize[trailer + 4] ^= 0x01;
        let err = decode_gzip_chunks(&bad_isize, 1, 64).unwrap_err();
        assert!(err.to_string().contains("ISIZE"), "err={err}");
        let mut bad_hcrc = gz.clone();
        bad_hcrc[header_len - 1] ^= 0x01;
        let err = decode_gzip_chunks(&bad_hcrc, 1, 64).unwrap_err();
        assert!(err.to_string().contains("CRC16"), "err={err}");
    }

    #[test]
    fn gzip_multi_member_decodes_all_and_rejects_trailing_garbage() {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        let part1 = b"first member: hello\n".repeat(300);
        let part2 = "第二个 member：中文内容\n".repeat(400).into_bytes();
        let mut gz1 = GzEncoder::new(Vec::new(), Compression::default());
        gz1.write_all(&part1).unwrap();
        let gz1 = gz1.finish().unwrap();
        let mut gz2 = GzEncoder::new(Vec::new(), Compression::default());
        gz2.write_all(&part2).unwrap();
        let gz2 = gz2.finish().unwrap();
        let mut both = gz1.clone();
        both.extend_from_slice(&gz2);
        let mut expected = part1.clone();
        expected.extend_from_slice(&part2);
        for chunk in [1usize, 2, 5, 17, 257] {
            let (got, ended) = decode_gzip_chunks(&both, chunk, 23).unwrap();
            assert_eq!(got, expected, "chunk={chunk}");
            assert!(ended, "chunk={chunk} 多 member 应全部解码到边界");
        }
        let mut trailing = both.clone();
        trailing.extend_from_slice(b"NOT-A-GZIP-MEMBER");
        let err = decode_gzip_chunks(&trailing, 7, 64).unwrap_err();
        assert!(err.to_string().contains("gzip 头非法"), "err={err}");

        let body = both.clone();
        let (base, _) = spawn_server(move |_req, stream, _| {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            for c in body.chunks(11) {
                stream.write_all(c).unwrap();
                stream.flush().unwrap();
            }
        });
        let mut resp = send(&HttpRequest::get(&format!("{base}/multi")), &SendOptions::new()).unwrap();
        let mut got = Vec::new();
        let mut b = [0u8; 37];
        loop {
            let n = resp.read_body(&mut b).unwrap();
            if n == 0 { break; }
            got.extend_from_slice(&b[..n]);
        }
        assert_eq!(got, expected);
    }

    #[test]
    fn gzip_http_split_packets_decode_and_bad_trailer_fails() {
        let plain: Vec<u8> = (0..2048u32).map(|i| (i % 211) as u8).collect();
        let (gz, _) = gzip_with_optional_header(&plain);
        let good = gz.clone();
        let bad_crc_body = {
            let mut b = gz.clone();
            let t = b.len() - 8;
            b[t] ^= 0x01;
            b
        };
        let truncated_body = gz[..gz.len() - 4].to_vec();
        let (base, _) = spawn_server(move |req, stream, _| {
            let (path, body, trickle) = if req.starts_with("GET /split ") {
                ("split", &good, true)
            } else if req.starts_with("GET /badcrc ") {
                ("badcrc", &bad_crc_body, false)
            } else {
                ("truncated", &truncated_body, false)
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            if trickle {
                // 逐字节写入，强制 gzip 头/尾跨多次 read 到达。
                for b in body {
                    stream.write_all(&[*b]).unwrap();
                    stream.flush().unwrap();
                    thread::sleep(Duration::from_millis(1));
                }
            } else {
                stream.write_all(body).unwrap();
            }
            let _ = path;
        });
        let read_all = |path: &str| -> (Vec<u8>, Option<io::Error>) {
            let mut resp = send(&HttpRequest::get(&format!("{base}{path}")), &SendOptions::new()).unwrap();
            let mut got = Vec::new();
            let mut b = [0u8; 13];
            loop {
                match resp.read_body(&mut b) {
                    Ok(0) => return (got, None),
                    Ok(n) => got.extend_from_slice(&b[..n]),
                    Err(e) => return (got, Some(e)),
                }
            }
        };
        let (got, err) = read_all("/split");
        assert!(err.is_none(), "分片 gzip 头尾误报: {err:?}");
        assert_eq!(got, plain);
        let (_, err) = read_all("/badcrc");
        let err = err.expect("损坏 CRC32 必须报错");
        assert!(err.to_string().contains("CRC32"), "err={err}");
        let (_, err) = read_all("/truncated");
        let err = err.expect("截断 trailer 必须报错");
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof, "err={err}");
    }

    #[test]
    fn large_response_streams_without_buffering_and_honors_cancel_and_timeout() {
        let (base, _) = spawn_server(|_req, stream, _| {
            let total = 4 * 1024 * 1024usize;
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n");
            stream.write_all(head.as_bytes()).unwrap();
            let chunk = vec![b'z'; 64 * 1024];
            stream.write_all(&chunk[..1024]).unwrap();
            stream.flush().unwrap();
            thread::sleep(Duration::from_millis(250));
            let mut left = total - 1024;
            while left > 0 {
                let n = left.min(chunk.len());
                if stream.write_all(&chunk[..n]).is_err() { break; }
                left -= n;
            }
        });
        let started = Instant::now();
        let mut resp = send(&HttpRequest::get(&format!("{base}/big")), &SendOptions::new()).unwrap();
        let mut first = [0u8; 4096];
        let n = resp.read_body(&mut first).unwrap();
        let first_ms = started.elapsed().as_millis();
        assert!(n > 0);
        assert!(first_ms < 180, "首块应在剩余响应写完前到达（streaming），耗时 {first_ms}ms");
        // 取消令牌在流式读取中生效
        let tok = format!("stream-cancel-{}-{}", std::process::id(), now_ms());
        cancel(&tok);
        let err = resp.read_body_cancellable(&mut first, Some(&tok)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
        reset_cancel(&tok);
        drop(resp);
        // 读超时生效：服务器发完头后挂起
        let (slow_base, _) = spawn_server(|_req, stream, _| {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nabc");
            let _ = stream.flush();
            thread::sleep(Duration::from_millis(600));
        });
        let opts = SendOptions { read_timeout_ms: 120, ..SendOptions::new() };
        let mut resp = send(&HttpRequest::get(&format!("{slow_base}/slow")), &opts).unwrap();
        let mut buf = [0u8; 16];
        // 第一次可能读到 'abc'，继续读到超时
        let mut timed_out = false;
        for _ in 0..4 {
            match resp.read_body(&mut buf) {
                Ok(0) => break,
                Ok(_) => continue,
                Err(e) => {
                    if is_timeout_io(&e) { timed_out = true; break; }
                    panic!("unexpected error: {e}");
                }
            }
        }
        assert!(timed_out, "read_timeout 应触发");
    }

    #[test]
    fn multipart_upload_over_http_streams_file_and_fields() {
        let captured = Arc::new(Mutex::new(String::new()));
        let cap2 = Arc::clone(&captured);
        let (base, _) = spawn_server(move |head, stream, _| {
            let full = read_full_request(stream, head);
            *cap2.lock().unwrap() = full;
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
        });
        let dir = temp_dir("mp-upload");
        let file = dir.join("payload.bin");
        let data: Vec<u8> = (0..1024 * 1024u32).map(|i| (i % 90 + 33) as u8).collect();
        fs::write(&file, &data).unwrap();
        let mut mp = multipart::Multipart::new();
        mp.text("note", "hello world");
        mp.file("file", Some("payload \"x\".bin"), Some("application/octet-stream"), &file).unwrap();
        let ct = mp.content_type();
        let mut req = HttpRequest::post(&format!("{base}/upload")).header_set("Content-Type", &ct);
        req.body = Body::Multipart(mp);
        let mut resp = send(&req, &SendOptions::new()).unwrap();
        assert_eq!(resp.status, 200);
        let all = captured.lock().unwrap().clone();
        assert!(all.starts_with("POST /upload HTTP/1.1"));
        assert!(all.contains(&format!("Content-Type: {ct}")));
        let boundary = ct.split("boundary=").nth(1).unwrap();
        assert!(all.contains(&format!("--{boundary}\r\n")));
        assert!(all.contains("name=\"note\"\r\n\r\nhello world\r\n"));
        assert!(all.contains("filename=\"payload \\\"x\\\".bin\""));
        assert!(all.contains("Content-Length: "));
        // 文件内容完整且分块写出
        let body_start = all.find("\r\n\r\n").unwrap() + 4;
        let raw_body = &all.as_bytes()[body_start..];
        let needle = &data[..4096];
        assert!(raw_body.windows(needle.len()).any(|w| w == needle));
        assert!(all.contains(&format!("--{boundary}--\r\n")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn redirect_cross_origin_strips_auth_keeps_trace_clean_and_method_rules() {
        let b_cap = Arc::new(Mutex::new(Vec::<String>::new()));
        let b_cap2 = Arc::clone(&b_cap);
        let (base_b, _) = spawn_server(move |head, stream, _| {
            let full = read_full_request(stream, head);
            b_cap2.lock().unwrap().push(full);
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
        });
        let b_port = Url::parse(&base_b).unwrap().port;
        let b_url = format!("http://127.0.0.1:{b_port}/landing?secret=querysecret");
        let b_url_a = b_url.clone();
        let (base_a, _) = spawn_server(move |head, stream, _| {
            if head.starts_with("GET /redir") {
                let resp = format!("HTTP/1.1 302 Found\r\nLocation: {b_url_a}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                stream.write_all(resp.as_bytes()).unwrap();
            } else if head.starts_with("POST /see-other ") {
                let resp = format!("HTTP/1.1 303 See Other\r\nLocation: {b_url_a}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                stream.write_all(resp.as_bytes()).unwrap();
            } else if head.starts_with("POST /temp ") {
                // 同源 307：保留方法与请求体
                stream.write_all(b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /echo307\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else if head.starts_with("POST /echo307 ") {
                let full = read_full_request(stream, head);
                let out = format!("ECHO:{}:{}", full.contains("post-body"), full.len());
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
                stream.write_all(resp.as_bytes()).unwrap();
            } else {
                stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            }
        });
        let req = HttpRequest::get(&format!("{base_a}/redir?token=topsecret"))
            .header("Authorization", "Bearer topsecret")
            .header("Cookie", "sid=topsecret")
            .header("X-Keep", "yes");
        let resp = send(&req, &SendOptions::new()).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.trace.len(), 2);
        assert_eq!(resp.trace[0].status, 302);
        assert!(resp.trace[0].action.contains("cross_origin"));
        assert_eq!(resp.trace[1].status, 200);
        assert_eq!(resp.trace[1].attempt, 1);
        for hop in &resp.trace {
            assert!(!hop.url.contains("secret"), "trace 不应记录查询串/令牌: {:?}", hop.url);
        }
        let reqs = b_cap.lock().unwrap().clone();
        assert_eq!(reqs.len(), 1);
        let low = reqs[0].to_ascii_lowercase();
        assert!(!low.contains("authorization:"), "跨域重定向不得带 Authorization");
        assert!(!low.contains("cookie:"), "跨域重定向不得带 Cookie");
        assert!(low.contains("x-keep: yes"));
        assert!(reqs[0].starts_with("GET /landing?secret=querysecret HTTP/1.1"));

        // 303：POST 变 GET 且丢 body
        let post = HttpRequest::post(&format!("{base_a}/see-other")).body(b"body-data".to_vec());
        let resp303 = send(&post, &SendOptions::new()).unwrap();
        assert_eq!(resp303.status, 200);
        let reqs2 = b_cap.lock().unwrap().clone();
        assert!(reqs2[1].starts_with("GET /landing"), "303 后应 GET: {}", reqs2[1].lines().next().unwrap_or(""));
        // 307 同源保留 POST + body
        let post307 = HttpRequest::post(&format!("{base_a}/temp")).body(b"post-body".to_vec());
        let mut r307 = send(&post307, &SendOptions::new()).unwrap();
        assert_eq!(r307.status, 200);
        let mut out = String::new();
        let mut buf = [0u8; 64];
        loop {
            let n = r307.read_body(&mut buf).unwrap();
            if n == 0 { break; }
            out.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        assert!(out.starts_with("ECHO:true"), "307 应保留 body: {out}");
        // https→http 降级拒绝（直接构造 Url 检查逻辑，避免真实 TLS 证书依赖）
        assert_eq!(resolve_location(&Url::parse("https://a.test/x").unwrap(), "http://b.test/y").unwrap(), "http://b.test/y");
        // 跨域 307 带 body 拒绝在 request_send 中；用两个本地端口验证
        let (cross_a, _) = spawn_server(move |_head, stream, _| {
            let resp = format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {b_url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(resp.as_bytes());
        });
        let post_cross = HttpRequest::post(&format!("{cross_a}/cross307")).body(b"secret-body".to_vec());
        let err = send(&post_cross, &SendOptions::new()).unwrap_err();
        assert!(err.contains("跨域重放"), "err={err}");
    }

    #[test]
    fn socks5_proxy_uses_domain_connect_and_happy_eyeballs_fallback() {
        // 本地假 SOCKS5 服务器：协商无认证，接收域名 CONNECT 后直接扮演 HTTP 源站
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy_port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(String::new()));
        let seen2 = Arc::clone(&seen);
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut greet = [0u8; 3];
            s.read_exact(&mut greet).unwrap();
            assert_eq!(greet, [0x05, 0x01, 0x00]);
            s.write_all(&[0x05, 0x00]).unwrap();
            let mut hdr = [0u8; 5];
            s.read_exact(&mut hdr).unwrap();
            assert_eq!(hdr[3], 0x03, "应走 SOCKS5 域名地址类型");
            let mut host = vec![0u8; hdr[4] as usize];
            s.read_exact(&mut host).unwrap();
            let mut port = [0u8; 2];
            s.read_exact(&mut port).unwrap();
            *seen2.lock().unwrap() = format!("{}:{}", String::from_utf8_lossy(&host), u16::from_be_bytes(port));
            s.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0]).unwrap();
            let head = read_request(&mut s).unwrap();
            *seen2.lock().unwrap() += &format!(" | {}", head.lines().next().unwrap_or(""));
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nproxy").unwrap();
            s.flush().unwrap();
        });
        let opts = SendOptions { proxy: Some(format!("socks5://127.0.0.1:{proxy_port}")), ..SendOptions::new() };
        let mut resp = send(&HttpRequest::get("http://example.invalid/via-socks"), &opts).unwrap();
        assert_eq!(resp.status, 200);
        let mut body = String::new();
        let mut b = [0u8; 32];
        loop {
            let n = resp.read_body(&mut b).unwrap();
            if n == 0 { break; }
            body.push_str(&String::from_utf8_lossy(&b[..n]));
        }
        assert_eq!(body, "proxy");
        let s = seen.lock().unwrap().clone();
        assert!(s.starts_with("example.invalid:80 | GET /via-socks HTTP/1.1"), "seen={s}");
        assert!(parse_proxy(Some("socks5h://127.0.0.1:1080")).unwrap().unwrap().kind == ProxyKind::Socks5);
        assert!(parse_proxy(Some("ftp://127.0.0.1:21")).is_err());

        // Happy Eyeballs：地址交错 + 首个地址不可用时回退到可用 IPv4
        let a6: SocketAddr = "[2001:db8::1]:443".parse().unwrap();
        let a4: SocketAddr = "1.2.3.4:443".parse().unwrap();
        let inter = interleave_addrs(vec![a6, a6, a4]);
        assert!(inter[0].is_ipv6() && inter[1].is_ipv4());
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        let target_port = target.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut s, _)) = target.accept() {
                let _ = s.write_all(b"hi");
            }
        });
        // 一个未监听的回环 IPv6 端口（立即 refused）+ 可用 IPv4
        let dead6 = TcpListener::bind("[::1]:0").ok().map(|l| l.local_addr().unwrap().port());
        let mut addrs = Vec::new();
        if let Some(p) = dead6 {
            addrs.push(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], p)));
        }
        addrs.push(SocketAddr::from(([127, 0, 0, 1], target_port)));
        let mut stream = connect_tcp_addrs(addrs, Duration::from_millis(800)).unwrap();
        let mut two = [0u8; 2];
        stream.read_exact(&mut two).unwrap();
        assert_eq!(&two, b"hi");
    }

    #[test]
    fn retry_with_jitter_only_idempotent_and_retry_after_and_breaker() {
        let hits = Arc::new(AtomicUsize::new(0));
        let h2 = Arc::clone(&hits);
        let flaky_hits = Arc::new(AtomicUsize::new(0));
        let fh2 = Arc::clone(&flaky_hits);
        let retry_after_hits = Arc::new(AtomicUsize::new(0));
        let rh2 = Arc::clone(&retry_after_hits);
        let captured = Arc::new(Mutex::new(Vec::<String>::new()));
        let c2 = Arc::clone(&captured);
        let (base, _) = spawn_server(move |head, stream, _| {
            let full = read_full_request(stream, head);
            c2.lock().unwrap().push(full);
            h2.fetch_add(1, Ordering::SeqCst);
            if head.starts_with("GET /flaky ") && fh2.fetch_add(1, Ordering::SeqCst) < 2 {
                stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else if head.starts_with("GET /retry-after ") && rh2.fetch_add(1, Ordering::SeqCst) == 0 {
                stream.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else if head.starts_with("POST /flaky ") {
                stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else {
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
            }
        });
        circuit_reset_for_test();
        let policy = RetryPolicy { max_attempts: 3, base_delay_ms: 1, max_delay_ms: 5, use_circuit_breaker: false };
        let resp = send_with_retry(&HttpRequest::get(&format!("{base}/flaky")), &SendOptions::new(), &policy).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.trace.last().unwrap().attempt, 3);
        assert_eq!(hits.load(Ordering::SeqCst), 3);

        // 非幂等 POST 503：不自动重放，直接返回第一次的 503
        let post = HttpRequest::post(&format!("{base}/flaky")).body(b"once".to_vec());
        let before = hits.load(Ordering::SeqCst);
        let resp = send_with_retry(&post, &SendOptions::new(), &policy).unwrap();
        assert_eq!(resp.status, 503);
        assert_eq!(hits.load(Ordering::SeqCst), before + 1, "POST 不得重放");

        // 429 Retry-After 尊重（0s）+ 重试成功
        let resp = send_with_retry(&HttpRequest::get(&format!("{base}/retry-after")), &SendOptions::new(), &policy).unwrap();
        assert_eq!(resp.status, 200);
        // 纯函数：jitter 在 [base/2, base*2^attempt] 内，且不同 seed 有抖动
        let vals: Vec<u64> = (0..16).map(|s| jittered_delay_ms(100, 0, s)).collect();
        assert!(vals.iter().all(|v| (50..=100).contains(v)), "vals={vals:?}");
        assert!(vals.iter().any(|v| *v != vals[0]));
        assert!(jittered_delay_ms(0, 5, 1) == 0);
        assert!(is_idempotent_method("GET") && is_idempotent_method("put") && !is_idempotent_method("POST") && !is_idempotent_method("PATCH"));

        // 熔断：连续失败 3 次后打开，冷却前拒绝，冷却后放行
        let cb = CircuitBreaker::new(3, 10_000);
        let k = "https://bad.example:443";
        assert!(cb.allow_at(k, 0));
        cb.record_at(k, false, 0);
        cb.record_at(k, false, 1);
        assert!(cb.allow_at(k, 2));
        cb.record_at(k, false, 2);
        assert!(!cb.allow_at(k, 5_000));
        assert!(cb.allow_at(k, 10_003));
        cb.record_at(k, false, 10_004); // 半开探测失败 -> 重新冷却
        assert!(!cb.allow_at(k, 15_000));
        cb.record_at(k, true, 20_005);
        assert!(cb.allow_at(k, 20_005));
        // 全局熔断 + send_with_retry 集成
        circuit_reset_for_test();
        let fails = Arc::new(AtomicUsize::new(0));
        let f2 = Arc::clone(&fails);
        let (bad_base, _) = spawn_server(move |_req, stream, _| {
            f2.fetch_add(1, Ordering::SeqCst);
            stream.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let pol = RetryPolicy { max_attempts: 1, base_delay_ms: 1, max_delay_ms: 2, use_circuit_breaker: true };
        for _ in 0..3 {
            let _ = send_with_retry(&HttpRequest::get(&format!("{bad_base}/x")), &SendOptions::new(), &pol);
        }
        let origin = Url::parse(&bad_base).unwrap();
        assert!(!circuit_allows(&origin_key(&origin)));
        let before = fails.load(Ordering::SeqCst);
        let err = send_with_retry(&HttpRequest::get(&format!("{bad_base}/x")), &SendOptions::new(), &pol).unwrap_err();
        assert!(err.contains("熔断"), "err={err}");
        assert_eq!(fails.load(Ordering::SeqCst), before, "熔断打开后不应再发请求");
        circuit_reset_for_test();
        let _ = captured;
    }

    #[test]
    fn conditional_request_headers_and_304_returned() {
        let capture = Arc::new(Mutex::new(String::new()));
        let c2 = Arc::clone(&capture);
        let (base, _) = spawn_server(move |head, stream, _| {
            *c2.lock().unwrap() = head.to_string();
            let low = head.to_ascii_lowercase();
            if low.contains("if-none-match: \"v1\"") && low.contains("if-modified-since: wed, 21 oct 2015 07:28:00 gmt") {
                stream.write_all(b"HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else {
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno").unwrap();
            }
        });
        let req = HttpRequest::get(&format!("{base}/file"))
            .header("If-None-Match", "\"v1\"")
            .header("If-Modified-Since", "Wed, 21 Oct 2015 07:28:00 GMT");
        let resp = send(&req, &SendOptions::new()).unwrap();
        assert_eq!(resp.status, 304);
        assert_eq!(resp.header("etag"), Some("\"v1\""));
        let head = capture.lock().unwrap().clone();
        assert!(head.contains("If-None-Match: \"v1\""));
        assert!(head.contains("If-Modified-Since: Wed, 21 Oct 2015 07:28:00 GMT"));
    }

    #[test]
    fn rejects_injected_headers_url_method_and_protocol_overrides_before_network() {
        // CRLF 注入 header 值 / header 名 / URL path，以及非法 method。
        assert!(HttpRequest::post("http://127.0.0.1:1/x")
            .header("X-Test", "ok\r\nInjected: 1")
            .validate()
            .is_err());
        assert!(HttpRequest::post("http://127.0.0.1:1/x")
            .header("Bad Name", "v")
            .validate()
            .is_err());
        assert!(HttpRequest::get("http://127.0.0.1:1/a\r\nInjected: 1").validate().is_err());
        assert!(HttpRequest::new("GE T", "http://127.0.0.1:1/").validate().is_err());
        assert!(HttpRequest::new("POST\n", "http://127.0.0.1:1/").validate().is_err());
        // 关键协议头不允许调用方覆盖，避免 Content-Length/TE 歧义与 Host 伪造。
        for k in ["Host", "Content-Length", "Transfer-Encoding", "Connection"] {
            let req = HttpRequest::post("http://127.0.0.1:1/x").header(k, "1");
            assert!(req.validate().is_err(), "应拒绝覆盖 {k}");
        }
        // 普通自定义头与重复头（如 Set-Cookie / 业务头）仍允许。
        let ok = HttpRequest::post("http://127.0.0.1:1/x")
            .header("X-Dup", "a")
            .header("X-Dup", "b")
            .body(b"payload".to_vec());
        ok.validate().unwrap();
        // 建连前就拒绝（端口 1 没有监听，错误应是校验错误而不是连接失败）。
        let err = send(
            &HttpRequest::post("http://127.0.0.1:1/x").header("X-Test", "a\nb"),
            &SendOptions::new(),
        )
        .unwrap_err();
        assert!(err.contains("请求头") || err.contains("非法"), "err={err}");
    }

    #[test]
    fn reused_connection_never_replays_non_idempotent_post() {
        release_idle_resources();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let posts = Arc::new(AtomicUsize::new(0));
        let posts_srv = posts.clone();
        let srv = thread::spawn(move || {
            let (mut s1, _) = listener.accept().unwrap();
            s1.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let h1 = read_request(&mut s1).unwrap_or_default();
            assert!(h1.starts_with("GET "), "h1={h1}");
            s1.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\nok")
                .unwrap();
            // 同一条复用连接上收到完整 POST 后故意不回响应并断开。
            if let Some(h2) = read_request(&mut s1) {
                let cl = h2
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
                let mut body = vec![0u8; cl];
                let _ = s1.read_exact(&mut body);
                if h2.starts_with("POST ") {
                    posts_srv.fetch_add(1, Ordering::SeqCst);
                }
            }
            drop(s1);
            // 观察窗口：若客户端错误重连重放 POST，这里会收到第二个连接。
            listener.set_nonblocking(true).unwrap();
            let deadline = Instant::now() + Duration::from_millis(500);
            while Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut s2, _)) => {
                        s2.set_nonblocking(false).ok();
                        s2.set_read_timeout(Some(Duration::from_millis(200))).ok();
                        if let Some(h) = read_request(&mut s2) {
                            if h.starts_with("POST ") {
                                posts_srv.fetch_add(1, Ordering::SeqCst);
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        let base = format!("http://127.0.0.1:{port}");
        let mut first = send(&HttpRequest::get(&format!("{base}/one")), &SendOptions::new()).unwrap();
        let mut b = [0u8; 8];
        let _ = first.read_body(&mut b).unwrap();
        drop(first);
        let opts = SendOptions { read_timeout_ms: 2_000, ..SendOptions::new() };
        let err = send(
            &HttpRequest::post(&format!("{base}/pay")).body(b"charge-once".to_vec()),
            &opts,
        )
        .unwrap_err();
        assert!(!err.is_empty());
        srv.join().unwrap();
        assert_eq!(posts.load(Ordering::SeqCst), 1, "非幂等 POST 被复用连接恢复路径重放了");
    }

    #[test]
    fn response_framing_ambiguity_and_trailer_limit_are_rejected() {
        let (base, _) = spawn_server(|req, stream, _| {
            if req.contains("/dup-cl") {
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc")
                    .unwrap();
            } else if req.contains("/te-cl") {
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 4\r\nConnection: close\r\n\r\n0\r\n\r\n")
                    .unwrap();
            } else {
                let mut out =
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n0\r\n"
                        .to_vec();
                for i in 0..40 {
                    out.extend_from_slice(format!("X-T{i}: v\r\n").as_bytes());
                }
                out.extend_from_slice(b"\r\n");
                stream.write_all(&out).unwrap();
            }
        });
        let e1 = fetch_bytes(&format!("{base}/dup-cl"), 1024, None, 3000).unwrap_err();
        assert!(e1.contains("Content-Length"), "e1={e1}");
        let e2 = fetch_bytes(&format!("{base}/te-cl"), 1024, None, 3000).unwrap_err();
        assert!(e2.contains("Transfer-Encoding"), "e2={e2}");
        let e3 = fetch_bytes(&format!("{base}/trailers"), 1024, None, 3000).unwrap_err();
        assert!(e3.contains("trailer"), "e3={e3}");
    }

    #[test]
    fn header_timeout_and_total_deadline_bound_trickle_servers() {
        let (base, _) = spawn_server(|_req, stream, _| {
            // 响应头永久停在一半，单次读超时设很大，验证 header deadline 生效。
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nX-Slow: a");
            thread::sleep(Duration::from_millis(600));
        });
        let opts = SendOptions {
            read_timeout_ms: 3_000,
            header_timeout_ms: 120,
            ..SendOptions::new()
        };
        let started = Instant::now();
        let err = send(&HttpRequest::get(&format!("{base}/slow-head")), &opts).unwrap_err();
        assert!(started.elapsed() < Duration::from_millis(550), "elapsed={:?}", started.elapsed());
        assert!(err.contains("超时") || err.contains("timeout") || err.contains("deadline"), "err={err}");

        let (base2, _) = spawn_server(|_req, stream, _| {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n");
            for _ in 0..10 {
                if stream.write_all(b"x").is_err() {
                    break;
                }
                let _ = stream.flush();
                thread::sleep(Duration::from_millis(40));
            }
        });
        let opts2 = SendOptions {
            read_timeout_ms: 2_000,
            header_timeout_ms: 2_000,
            total_timeout_ms: 150,
            ..SendOptions::new()
        };
        let started2 = Instant::now();
        let mut resp = send(&HttpRequest::get(&format!("{base2}/trickle")), &opts2).unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 64];
        let mut got_err = false;
        loop {
            match resp.read_body(&mut buf) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
                Err(e) => {
                    got_err = true;
                    assert!(is_timeout_io(&e) || e.to_string().contains("超时"), "e={e}");
                    break;
                }
            }
        }
        assert!(got_err, "trickle body 应在总 deadline 被截断，out={}", out.len());
        assert!(started2.elapsed() < Duration::from_millis(700), "elapsed={:?}", started2.elapsed());
    }

    #[test]
    fn cancel_reset_removes_token_and_is_concurrency_safe() {
        let tok = format!("zdtest-cancel-{}", std::process::id());
        reset_cancel(&tok);
        cancel(&tok);
        assert!(check_cancel(Some(&tok)).is_err());
        reset_cancel(&tok);
        assert!(check_cancel(Some(&tok)).is_ok(), "reset_cancel 必须真正移除取消状态");
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let t = format!("{tok}-{i}");
                thread::spawn(move || {
                    for _ in 0..200 {
                        cancel(&t);
                        assert!(check_cancel(Some(&t)).is_err());
                        reset_cancel(&t);
                        assert!(check_cancel(Some(&t)).is_ok());
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    }

    #[test]
    fn happy_eyeballs_success_releases_losing_connect_attempts() {
        use std::net::{IpAddr, Ipv4Addr, TcpListener};
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        // 两个不可路由测试网地址 + 本地可用地址；本地地址在 ~500ms 被启动并胜出。
        let addrs = vec![
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 9),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1)), 9),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
        ];
        let active = Arc::new(AtomicUsize::new(0));
        let started = Instant::now();
        let stream = connect_tcp_addrs_impl(addrs, Duration::from_secs(5), Some(Arc::clone(&active))).unwrap();
        assert!(started.elapsed() < Duration::from_secs(2), "本地地址应及时胜出");
        let deadline = Instant::now() + Duration::from_millis(800);
        while active.load(Ordering::SeqCst) != 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(active.load(Ordering::SeqCst), 0, "胜出后失败尝试线程必须在切片内退出");
        drop(stream);
        drop(listener);
    }
}

/// 真机外网实测（默认 `#[ignore]`，用 `./zd_core_tests zdhttp::live_tests --ignored --nocapture` 手动运行）。
#[cfg(test)]
mod live_tests {
    use super::*;
    use crate::zdhttp::hf::{hf_download, HfConfig, HfDownloadRequest, HfEndpoint};
    use crate::zdhttp::sse::{stream_sse, SseClientOptions};
    use std::fs;
    use std::time::Instant;

    fn live_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("zdhttp_live_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    #[ignore = "live network: GitHub raw download"]
    fn live_github_download_readings() {
        let dir = live_dir("gh");
        let dest = dir.join("README.md");
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 2;
        cfg.base_delay_ms = 500;
        cfg.max_delay_ms = 3_000;
        cfg.speed_min_bps = 1;
        cfg.speed_grace_ms = 60_000;
        let urls = vec!["https://raw.githubusercontent.com/octocat/Hello-World/master/README".to_string()];
        let started = Instant::now();
        let sha = download(&urls, &dest, None, &cfg).expect("GitHub 下载失败");
        let bytes = fs::read(&dest).unwrap();
        println!(
            "LIVE_GITHUB ok bytes={} sha={} elapsed_ms={} preview={:?}",
            bytes.len(),
            sha,
            started.elapsed().as_millis(),
            String::from_utf8_lossy(&bytes[..bytes.len().min(48)])
        );
        assert!(!bytes.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "live network: public SSE stream"]
    fn live_sse_readings() {
        let mut opts = SseClientOptions::default();
        opts.max_reconnects = 0;
        opts.send.connect_timeout_ms = 15_000;
        opts.send.read_timeout_ms = 20_000;
        let mut events = 0usize;
        let mut first_len = 0usize;
        let started = Instant::now();
        let stats = stream_sse("https://postman-echo.com/server-events/2", &[], &opts, |ev| {
            events += 1;
            if events == 1 {
                first_len = ev.data.len();
                println!(
                    "LIVE_SSE_FIRST event={:?} id={:?} data_len={} sample={:?}",
                    ev.event,
                    ev.id,
                    ev.data.len(),
                    &ev.data[..ev.data.len().min(96)]
                );
            }
            events < 2
        })
        .expect("SSE 流失败");
        println!(
            "LIVE_SSE ok events={} bytes_read={} reconnect={} elapsed_ms={} first_len={}",
            stats.events,
            stats.bytes_read,
            stats.reconnects,
            started.elapsed().as_millis(),
            first_len
        );
        assert!(events >= 1);
    }

    #[test]
    #[ignore = "live network: Hugging Face direct + hf-mirror download"]
    fn live_hf_direct_and_mirror_readings() {
        let dir = live_dir("hf");
        let mut cfg = DownloadCfg::default();
        cfg.attempts_per_url = 2;
        cfg.base_delay_ms = 500;
        cfg.max_delay_ms = 3_000;
        cfg.speed_min_bps = 1;
        cfg.speed_grace_ms = 60_000;
        cfg.segment_min_bytes = 4 * 1024 * 1024;
        let hf_url = "https://huggingface.co/hf-internal-testing/tiny-random-BertModel/resolve/main/config.json";
        for (tag, ep) in [("direct", HfEndpoint::HuggingFace), ("mirror", HfEndpoint::HfMirror)] {
            let dest = dir.join(format!("config_{tag}.json"));
            let hf_cfg = HfConfig { endpoints: vec![ep] };
            let started = Instant::now();
            match hf_download(&HfDownloadRequest {
                hf_url,
                dest: &dest,
                expected_oid: None,
                token_input: None,
                if_modified_since: None,
                etag: None,
                config: &cfg,
                hf_config: &hf_cfg,
            }) {
                Ok(report) => {
                    let bytes = fs::read(&dest).unwrap_or_default();
                    println!(
                        "LIVE_HF {tag} ok selected={} sha256={} bytes={} elapsed_ms={} health={:?}",
                        report.selected_url,
                        report.sha256,
                        bytes.len(),
                        started.elapsed().as_millis(),
                        report.health
                    );
                    assert!(!bytes.is_empty());
                }
                Err(e) => {
                    println!(
                        "LIVE_HF {tag} FAILED kind={} elapsed_ms={} msg={}",
                        e.kind_str(),
                        started.elapsed().as_millis(),
                        e.message
                    );
                    panic!("HF {tag} 下载失败: {}", e.message);
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    fn pem_fixture_der(pem: &str) -> Vec<u8> {
        let body: String = pem
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .map(str::trim)
            .collect();
        crate::acpfs::b64_decode(&body, 1 << 20).expect("测试证书 PEM base64 解码失败")
    }

    #[test]
    fn dot_exchange_local_tls_framing_and_bad_length() {
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
        use rustls::{RootCertStore, ServerConfig, ServerConnection};
        use std::net::{IpAddr, Ipv4Addr, TcpListener};

        let _ = rustls::crypto::ring::default_provider().install_default();
        let cert = CertificateDer::from(pem_fixture_der(include_str!(
            "../../tests/fixtures/dot-localhost-cert.pem"
        )));
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pem_fixture_der(include_str!(
            "../../tests/fixtures/dot-localhost-key.pem"
        ))));
        let server_cfg = Arc::new(
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![cert.clone()], key)
                .unwrap(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            // 保持连接直到测试客户端读完并断言结束，避免服务端先 close 触发 RST。
            let mut held = Vec::new();
            for i in 0..2 {
                let (tcp, _) = listener.accept().unwrap();
                let conn = ServerConnection::new(server_cfg.clone()).unwrap();
                let mut tls = StreamOwned::new(conn, tcp);
                if i == 0 {
                    let mut len_buf = [0u8; 2];
                    tls.read_exact(&mut len_buf).unwrap();
                    let mut query = vec![0u8; u16::from_be_bytes(len_buf) as usize];
                    tls.read_exact(&mut query).unwrap();
                    let mut resp = query.clone();
                    resp[2] = 0x81;
                    resp[3] = 0x80;
                    resp[6] = 0;
                    resp[7] = 1;
                    resp.extend_from_slice(&[
                        0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, 0, 0, 0, 60, 0, 4, 203, 0, 113, 9,
                    ]);
                    tls.write_all(&(resp.len() as u16).to_be_bytes()).unwrap();
                    tls.write_all(&resp).unwrap();
                    tls.flush().unwrap();
                } else {
                    tls.write_all(&[0, 0]).unwrap();
                    tls.flush().unwrap();
                }
                held.push(tls);
            }
            let _ = release_rx.recv();
            drop(held);
        });
        let mut roots = RootCertStore::empty();
        roots.add(cert).unwrap();
        let client_cfg = Arc::new(
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        );
        let query = dns::build_query(0x4242, "dns.test", 1).unwrap();
        let resp = dot_exchange_with_tls(
            "127.0.0.1",
            port,
            &query,
            Duration::from_secs(5),
            Some(client_cfg.clone()),
        )
        .unwrap();
        let (ips, ttl) = dns::parse_response(&resp, 0x4242).unwrap();
        assert_eq!(ips, vec![IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9))]);
        assert_eq!(ttl, 60);
        let err = dot_exchange_with_tls(
            "127.0.0.1",
            port,
            &query,
            Duration::from_secs(5),
            Some(client_cfg),
        )
        .unwrap_err();
        assert!(err.contains("DoT 响应长度非法：0"), "err={err}");
        release_tx.send(()).unwrap();
        server.join().unwrap();
    }

}
