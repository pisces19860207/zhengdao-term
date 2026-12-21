// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! 当前默认网络的快照与代际（generation）。
//!
//! Android 侧 `NetworkMonitor` 通过 `net.update` 把默认网络变化（Wi-Fi/蜂窝/VPN/
//! 代理/DNS）送进来；Rust 策略层只认这里的状态：
//! - `generation` 每次语义变化 +1，下载/小请求循环用它判断"切网了，立即用新代理/新 DNS
//!   重建连接并续传"，而不是等旧连接超时或把失败算到某个源头上；
//! - `proxy` 是最近的系统代理（`@system` 动态请求代理时实时读取，Wi-Fi 代理开关/切到
//!   蜂窝/全局代理变化都会自动生效）；
//! - `dns` 用于刷新 guest `/etc/resolv.conf`（Rust `env.ensure_dns` 读取）；
//! - 语义变化时清空 HTTP 连接池、DNS 缓存与熔断器，避免复用旧网络上的死连接。
//!
//! 指针/连接归系统所有：新连接由 Android 按当前默认网络（含 VPN TUN）选路，本模块不
//! 绑定网卡，也不绕过 VPN。非 Android 环境（cargo test / 桌面）默认视为在线、无代理、
//! 无动态 DNS，行为与旧版一致。

use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Kotlin 传入该哨兵表示"用当前系统代理"；每次尝试都重新读取最新快照。
pub const DYNAMIC_PROXY: &str = "@system";
const MAX_DNS_SERVERS: usize = 8;
const MAX_KEY_LEN: usize = 128;

#[derive(Debug, Clone)]
struct State {
    initialized: bool,
    generation: u64,
    online: bool,
    network_key: String,
    transports: String,
    vpn: bool,
    metered: bool,
    validated: bool,
    proxy: Option<String>,
    dns_servers: Vec<String>,
    fingerprint: String,
    updated_at_ms: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            initialized: false,
            generation: 0,
            // 未收到 Android 回调前保持旧行为（视为在线），避免拖慢/卡死非 Android 调用方。
            online: true,
            network_key: String::new(),
            transports: String::new(),
            vpn: false,
            metered: false,
            validated: false,
            proxy: None,
            dns_servers: Vec::new(),
            fingerprint: String::new(),
            updated_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UpdateOutcome {
    pub changed: bool,
    pub generation: u64,
    pub online: bool,
    pub network_key: String,
    pub transports: String,
    pub vpn: bool,
    pub metered: bool,
    pub validated: bool,
    pub proxy: Option<String>,
    pub dns_servers: Vec<String>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::default()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn normalize_proxy(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() || s.len() > 256 || s.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    Some(s.to_string())
}

fn normalize_dns(raw: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw {
        let Ok(ip) = item.trim().parse::<IpAddr>() else {
            continue;
        };
        // guest 的 loopback/网络地址语义与主机不同：回环、未指定、组播、链路本地都不适合写入 resolv.conf。
        if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || is_link_local(ip) {
            continue;
        }
        let canonical = ip.to_string();
        if !out.iter().any(|x| x == &canonical) {
            out.push(canonical);
        }
        if out.len() >= MAX_DNS_SERVERS {
            break;
        }
    }
    out
}

fn is_link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
    }
}

fn fingerprint(
    online: bool,
    network_key: &str,
    transports: &str,
    vpn: bool,
    proxy: Option<&str>,
    dns_servers: &[String],
) -> String {
    format!(
        "online={online}|key={network_key}|transports={transports}|vpn={vpn}|proxy={}|dns={}",
        proxy.unwrap_or(""),
        dns_servers.join(",")
    )
}

fn meta_flag(meta: &str, key: &str) -> bool {
    let needle = format!("{key}=1");
    meta.split('|').any(|part| part.trim() == needle)
}

/// 解析 Kotlin 送来的 key=value 行（`proxy=` 一行，`dns=` 可多行）。
fn parse_network_payload(payload: &str) -> (Option<String>, Vec<String>) {
    let mut proxy_raw: Option<&str> = None;
    let mut dns_raw = Vec::new();
    for line in payload.lines() {
        if let Some(v) = line.strip_prefix("proxy=") {
            proxy_raw = Some(v);
        } else if let Some(v) = line.strip_prefix("dns=") {
            if !v.trim().is_empty() {
                dns_raw.push(v.trim().to_string());
            }
        }
    }
    (normalize_proxy(proxy_raw), normalize_dns(&dns_raw))
}

/// 应用一份网络快照。字段未发生语义变化时不递增代际、不清连接池（Android 的
/// onCapabilitiesChanged 可能因信号强度等高频触发）。
pub fn update(
    online: bool,
    network_key: &str,
    meta: &str,
    payload: &str,
) -> UpdateOutcome {
    let key = network_key.trim();
    let key: String = key.chars().take(MAX_KEY_LEN).collect();
    let transports = meta.trim().to_string();
    // 只把传输类型与 VPN 纳入语义指纹：metered/validated/信号强度变化不代表换网，不清连接池。
    let transport_label = transports.split('|').next().unwrap_or("").trim();
    let vpn = meta_flag(&transports, "vpn");
    let metered = meta_flag(&transports, "metered");
    let validated = meta_flag(&transports, "validated");
    let (proxy, dns) = parse_network_payload(payload);

    let outcome = {
        let mut st = state().lock().unwrap_or_else(|p| p.into_inner());
        let fp = fingerprint(online, &key, transport_label, vpn, proxy.as_deref(), &dns);
        let changed = !st.initialized || st.fingerprint != fp;
        if changed {
            st.generation = st.generation.saturating_add(1);
            st.fingerprint = fp;
        }
        st.initialized = true;
        st.online = online;
        st.network_key = key.to_string();
        st.transports = transports.clone();
        st.vpn = vpn;
        st.metered = metered;
        st.validated = validated;
        st.proxy = proxy.clone();
        st.dns_servers = dns.clone();
        st.updated_at_ms = now_ms();
        UpdateOutcome {
            changed,
            generation: st.generation,
            online,
            network_key: key,
            transports,
            vpn,
            metered,
            validated,
            proxy,
            dns_servers: dns,
        }
    };
    if outcome.changed {
        // 先释放状态锁，再清池/缓存，避免与正在取连接的线程形成锁顺序反转。
        super::reset_network_caches();
    }
    outcome
}

pub fn generation() -> u64 {
    state().lock().unwrap_or_else(|p| p.into_inner()).generation
}

pub fn is_online() -> bool {
    state().lock().unwrap_or_else(|p| p.into_inner()).online
}

pub fn current_proxy() -> Option<String> {
    state().lock().unwrap_or_else(|p| p.into_inner()).proxy.clone()
}

pub fn dns_servers() -> Vec<String> {
    state().lock().unwrap_or_else(|p| p.into_inner()).dns_servers.clone()
}

pub fn snapshot_json() -> String {
    let st = state().lock().unwrap_or_else(|p| p.into_inner());
    let esc = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    };
    let dns: Vec<String> = st.dns_servers.iter().map(|s| format!("\"{}\"", esc(s))).collect();
    format!(
        "{{\"initialized\":{},\"generation\":{},\"online\":{},\"network\":\"{}\",\"meta\":\"{}\",\
\"vpn\":{},\"metered\":{},\"validated\":{},\"proxy\":{},\"dns\":[{}]}}",
        st.initialized,
        st.generation,
        st.online,
        esc(&st.network_key),
        esc(&st.transports),
        st.vpn,
        st.metered,
        st.validated,
        match st.proxy.as_deref() {
            Some(p) => format!("\"{}\"", esc(p)),
            None => "null".to_string(),
        },
        dns.join(",")
    )
}

pub fn outcome_to_line(o: &UpdateOutcome) -> String {
    format!(
        "changed={} gen={} online={} network={} meta={} proxy={} dns={}",
        if o.changed { 1 } else { 0 },
        o.generation,
        if o.online { 1 } else { 0 },
        if o.network_key.is_empty() { "-" } else { &o.network_key },
        o.transports,
        o.proxy.as_deref().unwrap_or("-"),
        o.dns_servers.len()
    )
}

/// 仅测试使用：恢复默认快照并清缓存，避免用例互相影响。
#[cfg(test)]
pub fn reset_for_test() {
    {
        let mut st = state().lock().unwrap_or_else(|p| p.into_inner());
        *st = State::default();
    }
    super::reset_network_caches();
}

/// 会改全局网络快照/清连接池的测试与"keep-alive 连接复用"测试共用，避免并发互相打断。
#[cfg(test)]
pub static NETSTATE_TEST_LOCK: Mutex<()> = Mutex::new(());