// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开标准：DNS（RFC 1035）、DoH（RFC 8484）、DoT（RFC 7858）。
//
//! zdhttp DNS 抗污染层：系统解析 / DoH / DoT 可配置解析器、解析缓存 + TTL、
//! 多解析器回退、连接失败后强制重解析。默认配置保持系统解析（不改变既有行为）。

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{read_all_limited, HttpRequest, SendOptions};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolverEndpoint {
    System,
    Doh(String),
    Dot { host: String, port: u16 },
}

#[derive(Debug, Clone)]
pub struct DnsConfig {
    pub endpoints: Vec<ResolverEndpoint>,
    /// 缓存 TTL 上限（毫秒）；实际 TTL 取 min(响应 TTL, 此值)。
    pub cache_ttl_ms: u64,
    pub timeout_ms: u64,
    pub max_cache_entries: usize,
}

impl Default for DnsConfig {
    fn default() -> Self {
        Self {
            endpoints: vec![ResolverEndpoint::System],
            cache_ttl_ms: 300_000,
            timeout_ms: 5_000,
            max_cache_entries: 256,
        }
    }
}

struct CacheEntry {
    addrs: Vec<SocketAddr>,
    expires: Instant,
}

fn config_slot() -> &'static Mutex<DnsConfig> {
    static CFG: OnceLock<Mutex<DnsConfig>> = OnceLock::new();
    CFG.get_or_init(|| Mutex::new(DnsConfig::default()))
}

fn cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn set_config(cfg: DnsConfig) {
    *config_slot().lock().unwrap_or_else(|p| p.into_inner()) = cfg;
}

pub fn config() -> DnsConfig {
    config_slot().lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub fn reset_config() {
    set_config(DnsConfig::default());
    cache().lock().unwrap_or_else(|p| p.into_inner()).clear();
}

pub fn clear_cache() {
    cache().lock().unwrap_or_else(|p| p.into_inner()).clear();
}

fn base64url_nopad(bytes: &[u8]) -> String {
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
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = (bytes[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
    } else if rem == 2 {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
    }
    out
}

fn next_query_id() -> u16 {
    static ID: AtomicU16 = AtomicU16::new(0x1a2b);
    ID.fetch_add(1, Ordering::Relaxed)
}

/// 构造 DNS 查询报文（RD=1，单问题）。
pub fn build_query(id: u16, name: &str, qtype: u16) -> Result<Vec<u8>, String> {
    let name = name.trim_end_matches('.');
    if name.is_empty() || name.len() > 253 {
        return Err("DNS 查询域名非法".into());
    }
    let mut pkt = Vec::with_capacity(512);
    pkt.extend_from_slice(&id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // standard query, RD=1
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());
    for label in name.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(format!("DNS 标签非法：{name}"));
        }
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0);
    pkt.extend_from_slice(&qtype.to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes()); // IN
    Ok(pkt)
}

fn skip_name(pkt: &[u8], mut pos: usize) -> Result<usize, String> {
    let mut jumps = 0;
    loop {
        if pos >= pkt.len() {
            return Err("DNS 名称越界".into());
        }
        let len = pkt[pos];
        if len == 0 {
            return Ok(pos + 1);
        }
        if len & 0xC0 == 0xC0 {
            if pos + 1 >= pkt.len() {
                return Err("DNS 压缩指针越界".into());
            }
            return Ok(pos + 2);
        }
        if len & 0xC0 != 0 {
            return Err("DNS 标签类型非法".into());
        }
        pos += 1 + len as usize;
        jumps += 1;
        if jumps > 128 {
            return Err("DNS 名称过长".into());
        }
    }
}

/// 解析 DNS 响应；返回 (A/AAAA 地址列表, 最小 TTL 秒) 并校验查询 ID。
pub fn parse_response(pkt: &[u8], expected_id: u16) -> Result<(Vec<IpAddr>, u32), String> {
    if pkt.len() < 12 {
        return Err("DNS 响应过短".into());
    }
    let id = u16::from_be_bytes([pkt[0], pkt[1]]);
    if id != expected_id {
        return Err(format!("DNS 事务 ID 不匹配：{id} != {expected_id}"));
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if flags & 0x8000 == 0 {
        return Err("DNS 报文不是响应".into());
    }
    let rcode = flags & 0x000F;
    if rcode != 0 {
        return Err(format!("DNS 解析失败 rcode={rcode}"));
    }
    let qd = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let an = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let mut pos = 12usize;
    for _ in 0..qd {
        pos = skip_name(pkt, pos)?;
        pos += 4;
        if pos > pkt.len() {
            return Err("DNS 问题区截断".into());
        }
    }
    let mut ips = Vec::new();
    let mut min_ttl: Option<u32> = None;
    for _ in 0..an {
        pos = skip_name(pkt, pos)?;
        if pos + 10 > pkt.len() {
            return Err("DNS 回答区截断".into());
        }
        let rtype = u16::from_be_bytes([pkt[pos], pkt[pos + 1]]);
        let ttl = u32::from_be_bytes([pkt[pos + 4], pkt[pos + 5], pkt[pos + 6], pkt[pos + 7]]);
        let rdlen = u16::from_be_bytes([pkt[pos + 8], pkt[pos + 9]]) as usize;
        pos += 10;
        if pos + rdlen > pkt.len() {
            return Err("DNS 记录数据越界".into());
        }
        let rdata = &pkt[pos..pos + rdlen];
        match rtype {
            1 if rdlen == 4 => {
                ips.push(IpAddr::from([rdata[0], rdata[1], rdata[2], rdata[3]]));
                min_ttl = Some(min_ttl.map_or(ttl, |m: u32| m.min(ttl)));
            }
            28 if rdlen == 16 => {
                let mut b = [0u8; 16];
                b.copy_from_slice(rdata);
                ips.push(IpAddr::from(b));
                min_ttl = Some(min_ttl.map_or(ttl, |m: u32| m.min(ttl)));
            }
            _ => {}
        }
        pos += rdlen;
    }
    Ok((ips, min_ttl.unwrap_or(0)))
}

fn query_via_http(url: &str, packet: &[u8], timeout_ms: u64) -> Result<Vec<u8>, String> {
    let b64 = base64url_nopad(packet);
    let sep = if url.contains('?') { '&' } else { '?' };
    let full = format!("{url}{sep}dns={b64}");
    let req = HttpRequest::get(&full)
        .header("Accept", "application/dns-message")
        .header("Accept-Encoding", "identity");
    let opts = SendOptions {
        connect_timeout_ms: timeout_ms,
        read_timeout_ms: timeout_ms,
        use_dns_config: false,
        follow_redirects: true,
        ..SendOptions::new()
    };
    let mut resp = super::send(&req, &opts)?;
    if resp.status != 200 {
        return Err(format!("DoH HTTP {}", resp.status));
    }
    read_all_limited(&mut resp, 65_535)
}

fn resolve_endpoint(ep: &ResolverEndpoint, host: &str, timeout_ms: u64) -> Result<(Vec<IpAddr>, u32), String> {
    match ep {
        ResolverEndpoint::System => {
            let addrs: Vec<SocketAddr> = (host, 0u16)
                .to_socket_addrs()
                .map_err(|e| format!("系统 DNS 解析 {host} 失败: {e}"))?
                .collect();
            let ips: Vec<IpAddr> = addrs.into_iter().map(|a| a.ip()).collect();
            if ips.is_empty() {
                return Err(format!("系统 DNS 解析 {host} 无地址"));
            }
            Ok((ips, 300))
        }
        ResolverEndpoint::Doh(url) => {
            let timeout = Duration::from_millis(timeout_ms.max(1));
            let _ = timeout;
            // 先查 A；无结果再查 AAAA。
            for qtype in [1u16, 28u16] {
                let id = next_query_id();
                let pkt = build_query(id, host, qtype)?;
                let resp = query_via_http(url, &pkt, timeout_ms)?;
                let (ips, ttl) = parse_response(&resp, id)?;
                let want_v4 = qtype == 1;
                let filtered: Vec<IpAddr> = ips.into_iter().filter(|ip| ip.is_ipv4() == want_v4).collect();
                if !filtered.is_empty() {
                    return Ok((filtered, ttl));
                }
            }
            Err(format!("DoH 无 A/AAAA 记录：{host}"))
        }
        ResolverEndpoint::Dot { host: server, port } => {
            let timeout = Duration::from_millis(timeout_ms.max(1));
            for qtype in [1u16, 28u16] {
                let id = next_query_id();
                let pkt = build_query(id, host, qtype)?;
                let resp = super::dot_exchange(server, *port, &pkt, timeout)?;
                let (ips, ttl) = parse_response(&resp, id)?;
                let want_v4 = qtype == 1;
                let filtered: Vec<IpAddr> = ips.into_iter().filter(|ip| ip.is_ipv4() == want_v4).collect();
                if !filtered.is_empty() {
                    return Ok((filtered, ttl));
                }
            }
            Err(format!("DoT 无 A/AAAA 记录：{host}"))
        }
    }
}

pub(crate) fn resolve(host: &str, port: u16, force: bool) -> Result<Vec<SocketAddr>, String> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let key = format!("{}:{}", host.to_ascii_lowercase(), port);
    if !force {
        let mut guard = cache().lock().unwrap_or_else(|p| p.into_inner());
        if let Some(e) = guard.get(&key) {
            if e.expires > Instant::now() {
                return Ok(e.addrs.clone());
            }
            guard.remove(&key);
        }
    }
    let cfg = config();
    let mut errors = Vec::new();
    for ep in &cfg.endpoints {
        match resolve_endpoint(ep, host, cfg.timeout_ms) {
            Ok((ips, ttl_secs)) => {
                let addrs: Vec<SocketAddr> = ips.into_iter().map(|ip| SocketAddr::new(ip, port)).collect();
                if addrs.is_empty() {
                    errors.push(format!("{ep:?}: 空地址"));
                    continue;
                }
                let ttl_ms = (ttl_secs as u64)
                    .saturating_mul(1000)
                    .min(cfg.cache_ttl_ms);
                if ttl_ms > 0 {
                    let mut guard = cache().lock().unwrap_or_else(|p| p.into_inner());
                    if guard.len() >= cfg.max_cache_entries.max(1) {
                        guard.clear();
                    }
                    guard.insert(
                        key,
                        CacheEntry {
                            addrs: addrs.clone(),
                            expires: Instant::now() + Duration::from_millis(ttl_ms),
                        },
                    );
                }
                return Ok(addrs);
            }
            Err(e) => errors.push(format!("{ep:?}: {e}")),
        }
    }
    if errors.is_empty() {
        return Err(format!("DNS 未配置解析器：{host}"));
    }
    Err(format!("解析 {host} 失败（{}）", errors.join("；")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;
    use std::thread;

    /// DNS 配置/缓存是进程级全局状态，测试需串行避免互相覆盖。
    static DNS_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn dns_answer(id: u16, ip: [u8; 4], ttl: u32) -> Vec<u8> {
        let mut p = Vec::new();
        p.extend_from_slice(&id.to_be_bytes());
        p.extend_from_slice(&0x8180u16.to_be_bytes());
        p.extend_from_slice(&1u16.to_be_bytes());
        p.extend_from_slice(&1u16.to_be_bytes());
        p.extend_from_slice(&0u16.to_be_bytes());
        p.extend_from_slice(&0u16.to_be_bytes());
        p.extend_from_slice(&[7, b'd', b'n', b's', b't', b'e', b's', b't', 0]);
        p.extend_from_slice(&1u16.to_be_bytes());
        p.extend_from_slice(&1u16.to_be_bytes());
        // 指针指向问题区域名
        p.extend_from_slice(&[0xC0, 0x0C]);
        p.extend_from_slice(&1u16.to_be_bytes());
        p.extend_from_slice(&1u16.to_be_bytes());
        p.extend_from_slice(&ttl.to_be_bytes());
        p.extend_from_slice(&4u16.to_be_bytes());
        p.extend_from_slice(&ip);
        p
    }

    fn spawn_doh_server(ip: [u8; 4], ttl: u32, hits: Arc<AtomicUsize>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                hits.fetch_add(1, Ordering::SeqCst);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let path = first.split_whitespace().nth(1).unwrap_or("/");
                let q = path.split("dns=").nth(1).unwrap_or("");
                // 解出查询 ID（base64url 前 4 个字符对应前 3 字节；这里只取 ID 高字节即可，测试域名固定）。
                let id = decode_id(q);
                let body = dns_answer(id, ip, ttl);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/dns-message\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            }
        });
        port
    }

    fn decode_id(b64: &str) -> u16 {
        const TABLE: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut vals = Vec::new();
        for c in b64.chars().take(4) {
            if let Some(i) = TABLE.find(c) {
                vals.push(i as u32);
            }
        }
        if vals.len() < 3 {
            return 0;
        }
        let b0 = ((vals[0] << 2) | (vals[1] >> 4)) as u8;
        let b1 = (((vals[1] & 15) << 4) | (vals[2] >> 2)) as u8;
        u16::from_be_bytes([b0, b1])
    }

    #[test]
    fn query_and_parse_dns_wire_roundtrip() {
        let pkt = build_query(0x1234, "dns.test", 1).unwrap();
        let resp = dns_answer(0x1234, [1, 2, 3, 4], 60);
        let (ips, ttl) = parse_response(&resp, 0x1234).unwrap();
        assert_eq!(ips, vec![IpAddr::from([1, 2, 3, 4])]);
        assert_eq!(ttl, 60);
        assert!(parse_response(&resp, 0x9999).is_err());
        // 响应 RCODE=NXDOMAIN 必须拒绝
        let mut bad = resp.clone();
        bad[3] = 3;
        assert!(parse_response(&bad, 0x1234).is_err());
        let _ = pkt;
    }

    #[test]
    fn doh_multi_resolver_fallback_and_cache_ttl() {
        let _guard = DNS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let hits = Arc::new(AtomicUsize::new(0));
        let port = spawn_doh_server([10, 1, 2, 3], 0, Arc::clone(&hits));
        // 先用一个必失败的回环端口做第一解析器，验证回退到第二个 DoH。
        let dead = TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_port = dead.local_addr().unwrap().port();
        drop(dead);
        set_config(DnsConfig {
            endpoints: vec![
                ResolverEndpoint::Doh(format!("http://127.0.0.1:{dead_port}/dns-query")),
                ResolverEndpoint::Doh(format!("http://127.0.0.1:{port}/dns-query")),
            ],
            cache_ttl_ms: 60_000,
            timeout_ms: 2_000,
            max_cache_entries: 16,
        });
        clear_cache();
        let addrs = resolve("dns.test", 8443, false).unwrap();
        assert_eq!(addrs, vec![SocketAddr::from(([10, 1, 2, 3], 8443))]);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        // TTL=0 不缓存：第二次仍要查询
        let _ = resolve("dns.test", 8443, false).unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        // force 重解析也会重新查询
        let _ = resolve("dns.test", 8443, true).unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        clear_cache();
        reset_config();
    }

    #[test]
    fn cache_serves_within_ttl_and_ip_literal_bypasses_dns() {
        let _guard = DNS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let hits = Arc::new(AtomicUsize::new(0));
        let port = spawn_doh_server([10, 9, 8, 7], 120, Arc::clone(&hits));
        set_config(DnsConfig {
            endpoints: vec![ResolverEndpoint::Doh(format!("http://127.0.0.1:{port}/dns-query"))],
            cache_ttl_ms: 60_000,
            timeout_ms: 2_000,
            max_cache_entries: 16,
        });
        clear_cache();
        let _ = resolve("dns.test", 80, false).unwrap();
        let _ = resolve("dns.test", 80, false).unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let lit = resolve("127.0.0.1", 1234, false).unwrap();
        assert_eq!(lit, vec![SocketAddr::from(([127, 0, 0, 1], 1234))]);
        clear_cache();
        reset_config();
    }
}