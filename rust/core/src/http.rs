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
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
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
pub const DOWNLOAD_READ_TIMEOUT_MS: u64 = 25_000;
pub const SPEED_MIN_BYTES_PER_SEC: u64 = 192 * 1024;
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

impl Url {
    pub fn parse(input: &str) -> Result<Self, String> {
        let s = input.trim();
        if s.is_empty() {
            return Err("URL 为空".into());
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
            Some(p) => format!("{}|{}:{}|proxy={}:{}", self.scheme, self.host, self.port, p.host, p.port),
            None => format!("{}|{}:{}", self.scheme, self.host, self.port),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Proxy {
    host: String,
    port: u16,
}

fn parse_proxy(raw: Option<&str>) -> Result<Option<Proxy>, String> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    // 只支持 HTTP 代理（http://host:port 或 host:port）；https/socks 不走此路。
    let rest = raw
        .strip_prefix("http://")
        .or_else(|| raw.strip_prefix("HTTP://"))
        .unwrap_or(raw);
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
    Ok(Some(Proxy { host, port }))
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

fn resolve_addrs(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("解析 {host} 失败: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("解析 {host} 无地址"));
    }
    Ok(addrs)
}

fn connect_tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let addrs = resolve_addrs(host, port)?;
    let mut last: Option<String> = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last = Some(format!("{addr}: {e}")),
        }
    }
    Err(format!(
        "连接 {host}:{port} 失败: {}",
        last.unwrap_or_else(|| "无可用地址".into())
    ))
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
        "CONNECT {} HTTP/1.1\r\nHost: {}\r\nProxy-Connection: keep-alive\r\nUser-Agent: zhengdao-http/1.0\r\n\r\n",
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
    let (host, port) = match proxy {
        Some(p) => (p.host.as_str(), p.port),
        None => (url.host.as_str(), url.port),
    };
    let mut tcp = connect_tcp(host, port, connect_timeout)?;
    tcp.set_read_timeout(Some(read_timeout))
        .and_then(|_| tcp.set_write_timeout(Some(connect_timeout)))
        .map_err(|e| format!("设置超时失败: {e}"))?;
    if let Some(p) = proxy {
        if url.scheme == "https" {
            let _ = p;
            proxy_connect(&mut tcp, url)?;
        }
    }
    if url.scheme == "https" {
        let config = tls_config()?;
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

// ───────────────────────────── 响应对象 ─────────────────────────────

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
    reader: Option<BufReader<Conn>>,
    mode: BodyMode,
    chunk_remaining: u64,
    keep_alive: bool,
    pool_key: String,
    finished: bool,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(&name.to_ascii_lowercase()).map(String::as_str)
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.mode = BodyMode::Done;
        if let Some(reader) = self.reader.take() {
            if self.keep_alive {
                pool_put(&self.pool_key, reader);
            }
        }
    }

    pub fn read_body(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.finished {
            return Ok(0);
        }
        match self.mode {
            BodyMode::Done => Ok(0),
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
                    self.finished = true;
                    self.mode = BodyMode::Done;
                    self.reader.take();
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "响应体提前中断",
                    ));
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

    fn read_chunked(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.chunk_remaining > 0 {
            let want = (buf.len() as u64).min(self.chunk_remaining) as usize;
            let n = {
                let reader = self.reader.as_mut().ok_or_else(|| io::Error::other("连接已关闭"))?;
                reader.read(&mut buf[..want])?
            };
            if n == 0 {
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
            // 读 trailers 直到空行
            loop {
                let trailer = {
                    let reader = self.reader.as_mut().ok_or_else(|| io::Error::other("连接已关闭"))?;
                    read_bounded_line(reader, 4096)?
                };
                if trailer.trim().is_empty() {
                    break;
                }
            }
            self.finish();
            return Ok(0);
        }
        self.chunk_remaining = size;
        self.read_chunked(buf)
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

fn read_response_head(reader: &mut BufReader<Conn>) -> Result<(String, u16, HashMap<String, String>, usize), String> {
    loop {
        let mut total = 0usize;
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
        loop {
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
                headers
                    .entry(key)
                    .and_modify(|old| {
                        old.push_str(", ");
                        old.push_str(&val);
                    })
                    .or_insert(val);
            }
        }
        if (100..200).contains(&code) {
            // 跳过 1xx 中间响应
            continue;
        }
        return Ok((version, code, headers, total));
    }
}

struct RequestOpts<'a> {
    proxy: Option<&'a Proxy>,
    connect_timeout: Duration,
    read_timeout: Duration,
    range: Option<(u64, u64)>,
    cancel_token: Option<&'a str>,
}

fn request_open(url_str: &str, opts: &RequestOpts<'_>) -> Result<HttpResponse, String> {
    let mut current = Url::parse(url_str)?;
    let mut redirects = 0usize;
    loop {
        check_cancel(opts.cancel_token)?;
        let pool_key = current.pool_key(opts.proxy);
        let mut conn = match pool_take(&pool_key) {
            Some(r) => r,
            None => {
                let c = open_conn(
                    &current,
                    opts.proxy,
                    opts.connect_timeout,
                    opts.read_timeout,
                )?;
                BufReader::new(c)
            }
        };
        let _ = conn
            .get_ref()
            .set_timeouts(opts.read_timeout, opts.connect_timeout);
        let target = if opts.proxy.is_some() && current.scheme == "http" {
            format!("http://{}{}", current.host_header(), current.path)
        } else {
            current.path.clone()
        };
        let mut req = format!(
            "GET {target} HTTP/1.1\r\nHost: {}\r\nUser-Agent: zhengdao-http/1.0\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: keep-alive\r\n",
            current.host_header()
        );
        if let Some((start, end)) = opts.range {
            req.push_str(&format!("Range: bytes={start}-{end}\r\n"));
        }
        req.push_str("\r\n");
        conn.get_mut()
            .write_all(req.as_bytes())
            .and_then(|_| conn.get_mut().flush())
            .map_err(|e| format!("发送请求失败: {e}"))?;

        let (version, status, headers, _head_len) = read_response_head(&mut conn)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = headers
                .get("location")
                .ok_or_else(|| format!("HTTP {status} 缺少 Location"))?;
            redirects += 1;
            if redirects > MAX_REDIRECTS {
                return Err("重定向次数过多".into());
            }
            let next = Url::parse(&resolve_location(&current, location)?)?;
            if current.scheme == "https" && next.scheme == "http" {
                return Err("拒绝 https→http 降级重定向".into());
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

        let no_body = status == 204
            || status == 304
            || (100..200).contains(&status);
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
        let final_keep_alive = keep_alive && !matches!(mode, BodyMode::Eof);
        let mut resp = HttpResponse {
            status,
            final_url: format!("{}://{}{}", current.scheme, current.authority(), current.path),
            headers,
            reader: Some(conn),
            mode,
            chunk_remaining: 0,
            keep_alive: final_keep_alive,
            pool_key,
            finished: false,
        };
        if matches!(mode, BodyMode::Length(0)) {
            resp.finish();
        }
        return Ok(resp);
    }
}

// ───────────────────────────── 取消 ─────────────────────────────

fn cancel_set() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

fn cancel_clear() -> &'static Mutex<HashSet<String>> {
    static CLEARED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    CLEARED.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn cancel(token: &str) {
    if token.trim().is_empty() {
        return;
    }
    let mut guard = cancel_set().lock().unwrap_or_else(|p| p.into_inner());
    guard.insert(token.to_string());
}

pub fn reset_cancel(token: &str) {
    let mut guard = cancel_clear().lock().unwrap_or_else(|p| p.into_inner());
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

pub fn fetch_bytes(
    url: &str,
    max_bytes: usize,
    proxy: Option<&str>,
    timeout_ms: u64,
) -> Result<Vec<u8>, String> {
    let proxy = parse_proxy(proxy)?;
    let read_timeout = Duration::from_millis(if timeout_ms == 0 { READ_TIMEOUT_MS } else { timeout_ms });
    let opts = RequestOpts {
        proxy: proxy.as_ref(),
        connect_timeout: Duration::from_millis(CONNECT_TIMEOUT_MS),
        read_timeout,
        range: None,
        cancel_token: None,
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

// ───────────────────────────── 下载 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum DlErrKind {
    ShaMismatch,
    SlowTransfer,
    Timeout,
    Http,
    Io,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone)]
struct DlErr {
    kind: DlErrKind,
    message: String,
}

impl DlErr {
    fn new(kind: DlErrKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    fn kind_str(&self) -> &'static str {
        match self.kind {
            DlErrKind::ShaMismatch => "sha_mismatch",
            DlErrKind::SlowTransfer => "slow_transfer",
            DlErrKind::Timeout => "timeout",
            DlErrKind::Http => "http",
            DlErrKind::Io => "io",
            DlErrKind::Cancelled => "cancelled",
            DlErrKind::Failed => "failed",
        }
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

#[derive(Clone)]
struct DownloadCfg {
    proxy: Option<String>,
    cancel_token: Option<String>,
    connect_timeout_ms: u64,
    read_timeout_ms: u64,
    attempts_per_url: usize,
    base_delay_ms: u64,
    max_delay_ms: u64,
    speed_min_bps: u64,
    speed_grace_ms: u64,
    segment_min_bytes: u64,
    segment_parts: usize,
}

impl Default for DownloadCfg {
    fn default() -> Self {
        Self {
            proxy: None,
            cancel_token: None,
            connect_timeout_ms: CONNECT_TIMEOUT_MS,
            read_timeout_ms: DOWNLOAD_READ_TIMEOUT_MS,
            attempts_per_url: MAX_ATTEMPTS_PER_URL,
            base_delay_ms: RETRY_BASE_DELAY_MS,
            max_delay_ms: RETRY_MAX_DELAY_MS,
            speed_min_bps: SPEED_MIN_BYTES_PER_SEC,
            speed_grace_ms: SPEED_GRACE_MS,
            segment_min_bytes: SEGMENT_MIN_BYTES,
            segment_parts: SEGMENT_PARTS,
        }
    }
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
    let proxy = match parse_proxy(cfg.proxy.as_deref()) {
        Ok(p) => p,
        Err(_) => return None,
    };
    let opts = RequestOpts {
        proxy: proxy.as_ref(),
        connect_timeout: Duration::from_millis(cfg.connect_timeout_ms),
        read_timeout: Duration::from_millis(cfg.read_timeout_ms),
        range: Some((0, 0)),
        cancel_token: cfg.cancel_token.as_deref(),
    };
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
    let opts = RequestOpts {
        proxy,
        connect_timeout: Duration::from_millis(cfg.connect_timeout_ms),
        read_timeout: Duration::from_millis(cfg.read_timeout_ms),
        range: Some((from, to)),
        cancel_token: cfg.cancel_token.as_deref(),
    };
    let mut resp = request_open(url, &opts).map_err(classify_transport_err)?;
    if resp.status == 416 {
        let _ = fs::remove_file(&seg_path);
        return Err(DlErr::new(
            DlErrKind::Http,
            format!("分片 {} HTTP 416，残片已清理", idx + 1),
        ));
    }
    if resp.status != 206 {
        return Err(DlErr::new(
            DlErrKind::Http,
            format!("分片 {} 未获 206（HTTP {}）", idx + 1, resp.status),
        ));
    }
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
        check_cancel(cfg.cancel_token.as_deref())
            .map_err(|m| DlErr::new(DlErrKind::Cancelled, m))?;
        let n = match resp.read_body(&mut buf) {
            Ok(n) => n,
            Err(e) if is_timeout_io(&e) => {
                let _ = out.flush();
                return Err(DlErr::new(
                    DlErrKind::Timeout,
                    format!(
                        "分片 {} 读取超时（已存 {}KB，保留续传）",
                        idx + 1,
                        written / 1024
                    ),
                ));
            }
            Err(e) => {
                let _ = out.flush();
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
            if should_abort_speed(
                win_elapsed_ms,
                win_bytes,
                has_fallback,
                seg_min_bps,
                grace_ms,
            ) {
                let _ = out.flush();
                return Err(DlErr::new(
                    DlErrKind::SlowTransfer,
                    format!(
                        "分片 {} 近 {}s 只收到 {}KB（低于分片阈值 {}KB/s），保留已下 {}KB 换源续传",
                        idx + 1,
                        win_elapsed_ms / 1000,
                        win_bytes / 1024,
                        seg_min_bps / 1024,
                        written / 1024
                    ),
                ));
            }
            win_start = Instant::now();
            win_bytes = 0;
        }
    }
    let _ = out.flush();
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
        let handle = thread::Builder::new()
            .name(format!("zd-http-seg-w{worker}"))
            .spawn(move || loop {
                if stop.load(Ordering::SeqCst) {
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
                ) {
                    let mut guard = match first_err.lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    if guard.is_none() {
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
    let opts = RequestOpts {
        proxy,
        connect_timeout: Duration::from_millis(cfg.connect_timeout_ms),
        read_timeout: Duration::from_millis(cfg.read_timeout_ms),
        range: if resume_from > 0 {
            Some((resume_from, u64::MAX))
        } else {
            None
        },
        cancel_token: cfg.cancel_token.as_deref(),
    };
    let mut resp = request_open(url, &opts).map_err(classify_transport_err)?;
    if resp.status == 416 {
        let _ = fs::remove_file(&part);
        return Err(DlErr::new(DlErrKind::Http, "HTTP 416：本地断点失效，需重新下载"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(DlErr::new(DlErrKind::Http, format!("HTTP {}", resp.status)));
    }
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
        let n = match resp.read_body(&mut buf) {
            Ok(n) => n,
            Err(e) if is_timeout_io(&e) => {
                return Err(DlErr::new(DlErrKind::Timeout, format!("读取超时，换源：{e}")))
            }
            Err(e) => return Err(DlErr::new(DlErrKind::Io, format!("读取响应失败: {e}"))),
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
    let proxy = parse_proxy(cfg.proxy.as_deref()).map_err(|m| DlErr::new(DlErrKind::Io, m))?;
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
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
    for (index, url) in urls.iter().enumerate() {
        let has_fallback = index + 1 < urls.len();
        // 主源（通常为 GitHub 直链）可分片并发；镜像源只开 1 路串行续传，避免被镜像并发限流/挂起。
        let workers = if index == 0 { cfg.segment_parts } else { 1 };
        let label = source_label(url);
        let mut consecutive_no_progress = 0usize;
        let mut total_attempts = 0usize;
        let mut source_last: Option<DlErr> = None;
        while total_attempts < MAX_ATTEMPTS_PER_SOURCE_HARD {
            if consecutive_no_progress >= cfg.attempts_per_url.max(1) {
                break;
            }
            if total_attempts > 0 && consecutive_no_progress > 0 {
                let wait = backoff_delay_ms(cfg, consecutive_no_progress - 1);
                if wait > 0 {
                    thread::sleep(Duration::from_millis(wait));
                }
            }
            if let Err(e) = check_cancel(cfg.cancel_token.as_deref()) {
                cleanup_all(dest, cfg.segment_parts, true);
                return Err(DlErr::new(DlErrKind::Cancelled, e));
            }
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
                    source_last = Some(e.clone());
                    last = Some(e.clone());
                    if matches!(e.kind, DlErrKind::Cancelled) {
                        cleanup_all(dest, cfg.segment_parts, true);
                        return Err(e);
                    }
                    if progressed {
                        // 有落盘进度就重置连续失败计数：弱网下 25s 超时/中断后继续续传，而不是放弃整包。
                        consecutive_no_progress = 0;
                        thread::sleep(Duration::from_millis(150));
                    } else {
                        consecutive_no_progress += 1;
                    }
                    match e.kind {
                        DlErrKind::SlowTransfer => break,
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
    }
    cleanup_all(dest, cfg.segment_parts, true);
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
}
