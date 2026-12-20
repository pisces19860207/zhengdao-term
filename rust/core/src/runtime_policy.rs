// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! T13 阶段 1：rootfs 运行时纯策略（更新决策 / 安装准入 / 签名归一 / 镜像链 / 补丁基线）。
//!
//! 唯一真源在 Rust；Kotlin `EnvUpdatePolicy` / `IndexTrust` / `RootfsIndexFetcher` /
//! `GithubMirror` / `RootfsDelta.canApplyTo` 只经 `CoreNative.op` 转发与解码字段，
//! Rust 不可用一律 fail-closed。所有字符串字段走十六进制编码，避免分隔符/换行注入。

pub(crate) fn hex_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

pub(crate) fn hex_decode(raw: &str) -> Option<String> {
    if raw.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(raw.len() / 2);
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hi = (b[i] as char).to_digit(16)?;
        let lo = (b[i + 1] as char).to_digit(16)?;
        bytes.push((hi * 16 + lo) as u8);
        i += 2;
    }
    String::from_utf8(bytes).ok()
}

pub(crate) fn opt_hex(v: Option<&str>) -> String {
    match v {
        Some(s) => hex_encode(s),
        None => "-".to_string(),
    }
}

pub(crate) fn opt_hex_decode(raw: &str) -> Option<Option<String>> {
    if raw == "-" {
        Some(None)
    } else {
        hex_decode(raw).map(Some)
    }
}

pub(crate) fn is_env16(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_sha64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchInput {
    pub from: String,
    pub url: String,
    pub sha256: String,
    pub size: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexInput {
    pub schema: i64,
    pub distro: String,
    pub version: String,
    pub env: Option<String>,
    pub url: String,
    pub sha256: String,
    pub size: i64,
    pub manifest_url: Option<String>,
    pub patch: Option<PatchInput>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchInput {
    Ok(IndexInput),
    Unreachable,
    Unsigned(String),
    BadSignature(String),
    Malformed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerInput {
    pub distro: Option<String>,
    pub env: Option<String>,
    pub installed_at: Option<String>,
    pub archive_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvDecision {
    UpToDate {
        distro: String,
        env: String,
        backfill_env: Option<String>,
    },
    UpdateAvailable {
        distro: String,
        latest_env: String,
        installed_env: Option<String>,
        can_use_delta: bool,
        legacy_marker: bool,
        full_size: i64,
        patch_size: i64,
    },
    Unavailable {
        message: String,
        log: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    Allow {
        sha256: String,
        source: String,
        note: Option<String>,
        from_signed_index: bool,
        alternates: Vec<(String, String)>,
    },
    Deny {
        title: String,
        hint: String,
    },
}

/// 解析 Kotlin 传来的 fetch 载荷，返回 `(fetch, 游标)`，后续字段由调用者继续读。
fn parse_fetch_lines(lines: &[&str], start: usize) -> Option<(FetchInput, usize)> {
    let kind = *lines.get(start)?;
    let source = hex_decode(lines.get(start + 1)?)?;
    let mut pos = start + 2;
    let fetch = match kind {
        "ok" => {
            let schema = lines.get(pos)?.parse::<i64>().ok()?;
            pos += 1;
            let distro = hex_decode(lines.get(pos)?)?;
            pos += 1;
            let version = hex_decode(lines.get(pos)?)?;
            pos += 1;
            let env = opt_hex_decode(lines.get(pos)?)?;
            pos += 1;
            let url = hex_decode(lines.get(pos)?)?;
            pos += 1;
            let sha256 = hex_decode(lines.get(pos)?)?;
            pos += 1;
            let size = lines.get(pos)?.parse::<i64>().ok()?;
            pos += 1;
            let manifest_url = opt_hex_decode(lines.get(pos)?)?;
            pos += 1;
            let has_patch = *lines.get(pos)?;
            pos += 1;
            let patch = if has_patch == "1" {
                let from = hex_decode(lines.get(pos)?)?;
                pos += 1;
                let purl = hex_decode(lines.get(pos)?)?;
                pos += 1;
                let psha = hex_decode(lines.get(pos)?)?;
                pos += 1;
                let psize = lines.get(pos)?.parse::<i64>().ok()?;
                pos += 1;
                Some(PatchInput {
                    from,
                    url: purl,
                    sha256: psha,
                    size: psize,
                })
            } else {
                None
            };
            FetchInput::Ok(IndexInput {
                schema,
                distro,
                version,
                env,
                url,
                sha256,
                size,
                manifest_url,
                patch,
            })
        }
        "unreachable" => FetchInput::Unreachable,
        "unsigned" => FetchInput::Unsigned(source),
        "bad_signature" => FetchInput::BadSignature(source),
        "malformed" => FetchInput::Malformed(source),
        _ => return None,
    };
    Some((fetch, pos))
}

fn parse_opt_line(lines: &[&str], pos: &mut usize) -> Option<Option<String>> {
    let v = opt_hex_decode(*lines.get(*pos)?)?;
    *pos += 1;
    Some(v)
}

fn parse_marker_lines(lines: &[&str], pos: &mut usize) -> Option<Option<MarkerInput>> {
    let present = *lines.get(*pos)?;
    *pos += 1;
    if present != "1" {
        return Some(None);
    }
    let distro = parse_opt_line(lines, pos)?;
    let env = parse_opt_line(lines, pos)?;
    let installed_at = parse_opt_line(lines, pos)?;
    let archive_sha256 = parse_opt_line(lines, pos)?;
    Some(Some(MarkerInput {
        distro,
        env,
        installed_at,
        archive_sha256,
    }))
}

fn unavailable_for_fetch(fetch: &FetchInput) -> Option<EnvDecision> {
    match fetch {
        FetchInput::Unreachable => Some(EnvDecision::Unavailable {
            message: "取不到环境索引：请检查网络/代理后再试（当前环境未改动）".to_string(),
            log: "检查环境更新：索引不可达（网络/源不可达），保持现有环境".to_string(),
        }),
        FetchInput::Unsigned(source) => Some(EnvDecision::Unavailable {
            message: "环境索引没有签名，已拒绝判断更新（当前环境未改动）".to_string(),
            log: format!("检查环境更新：索引缺少合法签名（{source}），保持现有环境"),
        }),
        FetchInput::BadSignature(source) => Some(EnvDecision::Unavailable {
            message: "环境索引验签失败，已拒绝判断更新（当前环境未改动）".to_string(),
            log: format!("检查环境更新：索引验签失败（{source}），保持现有环境"),
        }),
        FetchInput::Malformed(source) => Some(EnvDecision::Unavailable {
            message: "环境索引内容损坏，无法判断更新（当前环境未改动）".to_string(),
            log: format!("检查环境更新：索引解析失败（{source}），保持现有环境"),
        }),
        FetchInput::Ok(_) => None,
    }
}

pub fn decide_env_update(
    fetch: &FetchInput,
    installed_env: Option<&str>,
    marker: Option<&MarkerInput>,
) -> EnvDecision {
    if let Some(u) = unavailable_for_fetch(fetch) {
        return u;
    }
    let FetchInput::Ok(idx) = fetch else { unreachable!() };
    let latest = idx
        .env
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !is_env16(&latest) {
        return EnvDecision::Unavailable {
            message: "环境索引缺少合法的版本指纹，无法判断更新（当前环境未改动）".to_string(),
            log: format!(
                "检查环境更新：索引 env={} 非法，保持现有环境",
                idx.env.as_deref().unwrap_or("-")
            ),
        };
    }
    let distro = {
        let from_idx = idx.distro.trim();
        if !from_idx.is_empty() {
            from_idx.to_string()
        } else {
            let from_marker = marker
                .and_then(|m| m.distro.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("");
            if from_marker.is_empty() {
                "debian".to_string()
            } else {
                from_marker.to_string()
            }
        }
    };
    let installed = installed_env
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| is_env16(s));
    if installed.as_deref() == Some(latest.as_str()) {
        return EnvDecision::UpToDate {
            distro,
            env: latest,
            backfill_env: None,
        };
    }
    let marker_sha = marker
        .and_then(|m| m.archive_sha256.as_deref())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| is_sha64(s));
    let index_sha = Some(idx.sha256.trim().to_ascii_lowercase()).filter(|s| is_sha64(s));
    if installed.is_none()
        && marker.is_some()
        && marker_sha.is_some()
        && marker_sha == index_sha
    {
        return EnvDecision::UpToDate {
            distro,
            env: latest.clone(),
            backfill_env: Some(latest),
        };
    }
    let patch_sha = idx
        .patch
        .as_ref()
        .map(|p| p.sha256.trim().to_ascii_lowercase());
    let can_use_delta = installed.is_some()
        && idx.patch.as_ref().map(|p| {
            p.from.trim().eq_ignore_ascii_case(installed.as_deref().unwrap_or(""))
                && !p.url.trim().is_empty()
                && patch_sha.as_deref().map(is_sha64).unwrap_or(false)
        }).unwrap_or(false);
    let legacy_marker = installed.is_none();
    EnvDecision::UpdateAvailable {
        distro,
        latest_env: latest,
        installed_env: installed,
        can_use_delta,
        legacy_marker,
        full_size: idx.size.max(0),
        patch_size: idx.patch.as_ref().map(|p| p.size.max(0)).unwrap_or(0),
    }
}

fn format_size(bytes: i64) -> String {
    if bytes <= 0 {
        return "大小未知".to_string();
    }
    let mb = bytes / (1024 * 1024);
    if mb > 0 {
        format!("{mb} MB")
    } else {
        format!("{} KB", bytes / 1024)
    }
}

pub fn env_update_message(
    distro: &str,
    latest_env: &str,
    installed_env: Option<&str>,
    can_use_delta: bool,
    legacy_marker: bool,
    full_size: i64,
    patch_size: i64,
) -> String {
    let size = format_size(full_size);
    let psize = format_size(patch_size);
    let mut out = String::new();
    out.push_str("发现新环境：");
    out.push_str(distro);
    out.push('（');
    out.push_str(latest_env);
    out.push_str("）\n");
    if legacy_marker {
        out.push_str("当前环境缺少版本指纹，无法确认是否已是最新；");
        out.push_str("继续将下载完整环境包（约 ");
        out.push_str(&size);
        out.push_str("）并重新安装，");
        out.push_str("现有环境会被替换。\n");
    } else if can_use_delta {
        out.push_str("当前环境：");
        out.push_str(installed_env.unwrap_or(""));
        out.push('\n');
        out.push_str("将优先下载增量补丁（约 ");
        out.push_str(&psize);
        out.push_str("）；");
        out.push_str("补丁不可用时回退完整环境包（约 ");
        out.push_str(&size);
        out.push_str("）。\n");
    } else {
        out.push_str("当前环境：");
        out.push_str(installed_env.unwrap_or("未记录"));
        out.push('\n');
        out.push_str("需要下载完整环境包（约 ");
        out.push_str(&size);
        out.push_str("）并重新安装。\n");
    }
    out.push_str("更新会重启终端，确定现在更新吗？");
    out
}

pub fn gate_for_download(fetch: &FetchInput) -> Gate {
    match fetch {
        FetchInput::Ok(idx) => {
            let sha = idx.sha256.trim().to_ascii_lowercase();
            if !is_sha64(&sha) {
                Gate::Deny {
                    title: "环境索引里没有可用的校验值".to_string(),
                    hint: "索引已经验签通过，但里面的 sha256 缺失或格式不对，无法确认下载到的安装包就是官方那一份。已停止安装；稍后重试，若一直如此属于发布方问题。".to_string(),
                }
            } else {
                Gate::Allow {
                    sha256: sha,
                    source: "签名索引".to_string(),
                    note: None,
                    from_signed_index: true,
                    alternates: Vec::new(),
                }
            }
        }
        FetchInput::Unsigned(_) => Gate::Deny {
            title: "环境索引没有签名，已拒绝使用".to_string(),
            hint: "索引下载到了，但发布源上没有配套的 .sig 签名文件（或镜像返回的不是签名）。没签名的索引证明不了它来自发布方，不能拿它当校验依据。\n这不是网络错误。可稍后重试；急用请用本地已有的安装包「从文件安装」。".to_string(),
        },
        FetchInput::BadSignature(_) => Gate::Deny {
            title: "环境索引验签失败，已拒绝使用".to_string(),
            hint: "索引内容与发布方签名不符：要么发布源被篡改，要么签名密钥已经更换。请先更新 App 再试（新密钥随新版 App 下发）；如果刚换过密钥，旧版 App 会一直拒绝。\n这不是网络错误，换网络不会好。".to_string(),
        },
        FetchInput::Malformed(_) => Gate::Deny {
            title: "环境索引内容损坏".to_string(),
            hint: "索引验签通过但读不出来（多半是半截文件或发布时写坏了）。稍后重试；若一直如此请用本地安装包。".to_string(),
        },
        FetchInput::Unreachable => Gate::Deny {
            title: "取不到环境索引".to_string(),
            hint: "网络不通或发布源不可达，一个字节都没拿到。没有索引就无法确认安装包的校验值，已停止联网安装（不校验就装 = 谁都能替换包）。\n可换网络/开代理后重试，或用本地已有的安装包「从文件安装」。".to_string(),
        },
    }
}

fn nonempty_trim(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_string())
}

pub fn pick_expected_sha(
    local_name: &str,
    local_size: i64,
    index_url: Option<&str>,
    index_size: i64,
    index_sha: Option<&str>,
    sidecar: Option<&str>,
    online_sha: Option<&str>,
    remembered_sha: Option<&str>,
) -> crate::rootfscache::ShaChoice {
    let idx_sha = nonempty_trim(index_sha);
    let side = nonempty_trim(sidecar);
    let online = nonempty_trim(online_sha);
    let remembered = nonempty_trim(remembered_sha);
    let index_name = index_url.map(|u| {
        let after = u.rsplit('/').next().unwrap_or("");
        after.split('?').next().unwrap_or("").to_string()
    });
    let same_as_index = idx_sha.is_some()
        && index_name.as_deref() == Some(local_name)
        && (local_size <= 0 || index_size <= 0 || local_size == index_size);

    let mut ordered: Vec<(String, String)> = Vec::new();
    if same_as_index {
        ordered.push((idx_sha.clone().unwrap(), "索引".to_string()));
    }
    if let Some(s) = side.clone() {
        ordered.push((s, "本地 .sha256".to_string()));
    }
    if let Some(s) = online.clone() {
        ordered.push((s, "线上 .sha256".to_string()));
    }
    if let Some(s) = remembered.clone() {
        ordered.push((s, "上次装过的包".to_string()));
    }
    let mut seen: Vec<String> = Vec::new();
    ordered.retain(|(sha, _)| {
        let key = sha.to_ascii_lowercase();
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });
    let Some(primary) = ordered.first().cloned() else {
        return crate::rootfscache::ShaChoice {
            sha: None,
            source: "无".to_string(),
            stale_sidecar: false,
            alternates: Vec::new(),
        };
    };
    let stale = same_as_index
        && side.is_some()
        && !side
            .as_deref()
            .zip(idx_sha.as_deref())
            .map(|(a, b)| a.eq_ignore_ascii_case(b))
            .unwrap_or(false);
    crate::rootfscache::ShaChoice {
        sha: Some(primary.0),
        source: primary.1,
        stale_sidecar: stale,
        alternates: ordered.into_iter().skip(1).collect(),
    }
}

pub fn gate_for_local(
    fetch: &FetchInput,
    local_name: &str,
    local_size: i64,
    sidecar: Option<&str>,
    remembered: Option<&str>,
) -> Gate {
    let idx = match fetch {
        FetchInput::Ok(i) => Some(i),
        _ => None,
    };
    let choice = pick_expected_sha(
        local_name,
        local_size,
        idx.map(|i| i.url.as_str()),
        idx.map(|i| i.size).unwrap_or(0),
        idx.map(|i| i.sha256.as_str()),
        sidecar,
        None,
        remembered,
    );
    let sha = choice
        .sha
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && is_sha64(s));
    let Some(sha) = sha else {
        return Gate::Deny {
            title: "拿不到这个安装包的校验值".to_string(),
            hint: "签名索引、本地同名 .sha256、本机上次装成的记录都没有可用值，无法确认这个包有没有被替换。为安全起见停止安装。\n若包是官方渠道拿到的，可以在它旁边放一份同名 .sha256 文件再装；或联网后改用「联网下载运行环境」。".to_string(),
        };
    };
    let note = match fetch {
        FetchInput::Ok(_) => None,
        FetchInput::BadSignature(_) => Some(format!(
            "环境索引验签失败，无法核对官方校验值，只能按{}校验",
            choice.source
        )),
        FetchInput::Unsigned(_) => Some(format!(
            "环境索引没有签名，无法核对官方校验值，只能按{}校验",
            choice.source
        )),
        FetchInput::Malformed(_) => Some(format!(
            "环境索引损坏，无法核对官方校验值，只能按{}校验",
            choice.source
        )),
        FetchInput::Unreachable => Some(format!(
            "取不到环境索引，无法核对官方校验值，只能按{}校验",
            choice.source
        )),
    };
    let alternates = choice
        .alternates
        .iter()
        .map(|(s, src)| (s.trim().to_ascii_lowercase(), src.clone()))
        .filter(|(s, _)| is_sha64(s))
        .collect();
    let from_signed_index = matches!(fetch, FetchInput::Ok(_)) && choice.source == "索引";
    Gate::Allow {
        sha256: sha,
        source: choice.source,
        note,
        from_signed_index,
        alternates,
    }
}

/// 严格标准 Base64 预检：去掉空白后解码，必须恰好 64 字节。
pub fn normalize_signature(raw: &str) -> Option<String> {
    let s: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() || s.len() > 128 {
        return None;
    }
    if decode_std_base64(&s).map(|v| v.len()) == Some(64) {
        Some(s)
    } else {
        None
    }
}

pub(crate) fn decode_std_base64(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    if bytes.len() % 4 == 1 {
        return None;
    }
    let pad = bytes.iter().rev().take_while(|&&b| b == b'=').count();
    if pad > 2 {
        return None;
    }
    let body = &bytes[..bytes.len() - pad];
    if body.iter().any(|&b| val(b).is_none()) {
        return None;
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 4];
    let mut n = 0usize;
    for &c in body {
        buf[n] = val(c)?;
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

pub const DOWNLOAD_CHAIN: [&str; 3] = [
    "https://ghfast.top/",
    "https://gh-proxy.org/",
    "https://gh-proxy.com/",
];
pub const GIT_CHAIN: [&str; 2] = ["https://gh-proxy.com/", "https://ghproxy.net/"];

pub fn mirror_chain(which: &str) -> Option<String> {
    match which {
        "download" => Some(DOWNLOAD_CHAIN.join("\n")),
        "git" => Some(GIT_CHAIN.join("\n")),
        _ => None,
    }
}

pub fn can_apply_to(installed_env: Option<&str>, patch_from: &str) -> bool {
    installed_env
        .map(|s| !s.trim().is_empty() && s.eq_ignore_ascii_case(patch_from))
        .unwrap_or(false)
}

/// 全量安装写 marker 的 env 信任锚：只有索引 env/sha 齐全且索引 sha == 实际校验 sha 才认索引 env。
pub fn env_for_marker(
    index_env: Option<&str>,
    index_sha256: Option<&str>,
    actual_sha256: Option<&str>,
) -> Option<String> {
    let env = index_env?.trim();
    let index_sha = index_sha256?.trim();
    let actual_sha = actual_sha256?.trim();
    if env.is_empty() || index_sha.is_empty() || actual_sha.is_empty() {
        return None;
    }
    if index_sha.eq_ignore_ascii_case(actual_sha) {
        Some(env.to_lowercase())
    } else {
        None
    }
}

/// 预解包整包校验策略：Rust 可用时由解包流水线对恰好被解压的字节流式对账，无需先另扫一遍；
/// Rust 不可用时调用方需自行校验（fail-closed，随后安装仍会被拒绝）。
pub fn needs_pre_extract_verify(rust_available: bool) -> bool {
    !rust_available
}

pub(crate) fn encode_decision(d: &EnvDecision) -> String {
    match d {
        EnvDecision::UpToDate {
            distro,
            env,
            backfill_env,
        } => format!(
            "UP_TO_DATE\n{}\n{}\n{}",
            hex_encode(distro),
            hex_encode(env),
            opt_hex(backfill_env.as_deref())
        ),
        EnvDecision::UpdateAvailable {
            distro,
            latest_env,
            installed_env,
            can_use_delta,
            legacy_marker,
            full_size,
            patch_size,
        } => format!(
            "UPDATE\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            hex_encode(distro),
            hex_encode(latest_env),
            opt_hex(installed_env.as_deref()),
            if *can_use_delta { "1" } else { "0" },
            if *legacy_marker { "1" } else { "0" },
            full_size,
            patch_size
        ),
        EnvDecision::Unavailable { message, log } => format!(
            "UNAVAILABLE\n{}\n{}",
            hex_encode(message),
            hex_encode(log)
        ),
    }
}

fn encode_gate(g: &Gate) -> String {
    match g {
        Gate::Deny { title, hint } => {
            format!("DENY\n{}\n{}", hex_encode(title), hex_encode(hint))
        }
        Gate::Allow {
            sha256,
            source,
            note,
            from_signed_index,
            alternates,
        } => {
            let mut out = String::new();
            out.push_str("ALLOW\n");
            out.push_str(&hex_encode(sha256));
            out.push('\n');
            out.push_str(&hex_encode(source));
            out.push('\n');
            out.push_str(&opt_hex(note.as_deref()));
            out.push('\n');
            out.push_str(if *from_signed_index { "1" } else { "0" });
            out.push('\n');
            out.push_str(&alternates.len().to_string());
            for (sha, src) in alternates {
                out.push('\n');
                out.push_str(&hex_encode(sha));
                out.push('\n');
                out.push_str(&hex_encode(src));
            }
            out
        }
    }
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    let _ = (c, d);
    Some(match op {
        "runtime.env_update_decide" => (|| {
            let payload = a.ok_or("payload 为空")?;
            let lines: Vec<&str> = payload.split('\n').collect();
            let (fetch, mut pos) = parse_fetch_lines(&lines, 0).ok_or("fetch 载荷非法")?;
            if pos >= lines.len() {
                return Err("缺少 installedEnv".to_string());
            }
            let installed = parse_opt_line(&lines, &mut pos).ok_or("installedEnv 非法")?;
            let marker = parse_marker_lines(&lines, &mut pos).ok_or("marker 非法")?;
            Ok(encode_decision(&decide_env_update(
                &fetch,
                installed.as_deref(),
                marker.as_ref(),
            )))
        })(),
        "runtime.env_update_message" => (|| {
            let payload = a.ok_or("payload 为空")?;
            let lines: Vec<&str> = payload.split('\n').collect();
            if lines.len() < 7 {
                return Err("message 字段数不足".to_string());
            }
            let distro = hex_decode(lines[0]).ok_or("distro 非法")?;
            let latest = hex_decode(lines[1]).ok_or("latestEnv 非法")?;
            let installed = opt_hex_decode(lines[2]).ok_or("installedEnv 非法")?;
            let can_delta = lines[3] == "1";
            let legacy = lines[4] == "1";
            let full: i64 = lines[5].parse().map_err(|_| "fullSize 非整数".to_string())?;
            let patch: i64 = lines[6].parse().map_err(|_| "patchSize 非整数".to_string())?;
            Ok(env_update_message(
                &distro,
                &latest,
                installed.as_deref(),
                can_delta,
                legacy,
                full,
                patch,
            ))
        })(),
        "runtime.index_gate_download" => (|| {
            let payload = a.ok_or("payload 为空")?;
            let lines: Vec<&str> = payload.split('\n').collect();
            let (fetch, _) = parse_fetch_lines(&lines, 0).ok_or("fetch 载荷非法")?;
            Ok(encode_gate(&gate_for_download(&fetch)))
        })(),
        "runtime.index_gate_local" => (|| {
            let payload = a.ok_or("payload 为空")?;
            let lines: Vec<&str> = payload.split('\n').collect();
            let (fetch, pos) = parse_fetch_lines(&lines, 0).ok_or("fetch 载荷非法")?;
            if lines.len() <= pos + 3 {
                return Err("local gate 字段数不足".to_string());
            }
            let local_name = hex_decode(lines[pos]).ok_or("localName 非法")?;
            let local_size: i64 = lines[pos + 1].parse().map_err(|_| "localSize 非整数".to_string())?;
            let sidecar = opt_hex_decode(lines[pos + 2]).ok_or("sidecar 非法")?;
            let remembered = opt_hex_decode(lines[pos + 3]).ok_or("remembered 非法")?;
            Ok(encode_gate(&gate_for_local(
                &fetch,
                &local_name,
                local_size,
                sidecar.as_deref(),
                remembered.as_deref(),
            )))
        })(),
        "runtime.index_normalize_signature" => Ok(normalize_signature(a.unwrap_or("")).unwrap_or_default()),
        "rootfs.mirror_chain" => mirror_chain(a.unwrap_or("")).ok_or_else(|| "未知镜像链".to_string()),
        "rootfsdelta.can_apply" => {
            let installed = a.filter(|s| !s.is_empty());
            let from = b.unwrap_or("");
            Ok(if can_apply_to(installed, from) { "1" } else { "0" }.to_string())
        }
        "runtime.rootfs_marker_env" => (|| {
            let payload = a.ok_or("payload 为空")?;
            let lines: Vec<&str> = payload.split('\n').collect();
            if lines.len() < 3 {
                return Err("marker env 字段数不足".to_string());
            }
            let index_env = opt_hex_decode(lines[0]).ok_or("indexEnv 非法")?;
            let index_sha = opt_hex_decode(lines[1]).ok_or("indexSha 非法")?;
            let actual_sha = opt_hex_decode(lines[2]).ok_or("actualSha 非法")?;
            Ok(env_for_marker(
                index_env.as_deref(),
                index_sha.as_deref(),
                actual_sha.as_deref(),
            )
            .unwrap_or_default())
        })(),
        "runtime.pre_extract_verify" => (|| {
            let flag = a.map(str::trim).ok_or("pre_extract_verify 参数为空")?;
            let rust_available = match flag {
                "1" => true,
                "0" => false,
                _ => return Err("pre_extract_verify 参数非法".to_string()),
            };
            Ok(if needs_pre_extract_verify(rust_available) { "1" } else { "0" }.to_string())
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx(env: Option<&str>, sha: &str, patch: Option<PatchInput>) -> IndexInput {
        IndexInput {
            schema: 2,
            distro: "debian-13.8".to_string(),
            version: "13.8".to_string(),
            env: env.map(|s| s.to_string()),
            url: "https://example.invalid/debian-13.8-base-arm64.tar.zst".to_string(),
            sha256: sha.to_string(),
            size: 201_999_860,
            manifest_url: None,
            patch,
        }
    }

    fn full_sha() -> String {
        "da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db".to_string()
    }

    fn patch_sha() -> String {
        "74585db384808d96ecd2982c9fb726ddf5db0cfe0d36fff2da53234ec5afb538".to_string()
    }

    #[test]
    fn env_update_decide_matrix() {
        let latest = "64e5e26d4fbe48f3";
        let old = "04c641b0f3ec4825";
        let ok = FetchInput::Ok(idx(Some(latest), &full_sha(), Some(PatchInput {
            from: old.to_string(),
            url: "https://example.invalid/p.tar.zst".to_string(),
            sha256: patch_sha(),
            size: 59_503_051,
        })));
        // 已最新（忽略大小写）
        assert_eq!(
            decide_env_update(&ok, Some("64E5E26D4FBE48F3"), None),
            EnvDecision::UpToDate {
                distro: "debian-13.8".to_string(),
                env: latest.to_string(),
                backfill_env: None,
            }
        );
        // 旧标记同包 backfill
        let marker = MarkerInput {
            distro: Some("debian-13.8".to_string()),
            env: None,
            installed_at: None,
            archive_sha256: Some(full_sha().to_uppercase()),
        };
        assert_eq!(
            decide_env_update(&ok, None, Some(&marker)),
            EnvDecision::UpToDate {
                distro: "debian-13.8".to_string(),
                env: latest.to_string(),
                backfill_env: Some(latest.to_string()),
            }
        );
        // 旧标记不同包 -> legacy 全量
        let marker_other = MarkerInput {
            distro: Some("debian-13.8".to_string()),
            env: None,
            installed_at: None,
            archive_sha256: Some("b".repeat(64)),
        };
        match decide_env_update(&ok, None, Some(&marker_other)) {
            EnvDecision::UpdateAvailable { legacy_marker, can_use_delta, full_size, .. } => {
                assert!(legacy_marker);
                assert!(!can_use_delta);
                assert_eq!(full_size, 201_999_860);
            }
            other => panic!("unexpected {other:?}"),
        }
        // 命中 patch.from -> delta
        match decide_env_update(&ok, Some(old), None) {
            EnvDecision::UpdateAvailable { can_use_delta, legacy_marker, patch_size, .. } => {
                assert!(can_use_delta);
                assert!(!legacy_marker);
                assert_eq!(patch_size, 59_503_051);
            }
            other => panic!("unexpected {other:?}"),
        }
        // 非法 env
        let bad = FetchInput::Ok(idx(Some("not-hex"), &full_sha(), None));
        assert_eq!(
            decide_env_update(&bad, Some(old), None),
            EnvDecision::Unavailable {
                message: "环境索引缺少合法的版本指纹，无法判断更新（当前环境未改动）".to_string(),
                log: "检查环境更新：索引 env=not-hex 非法，保持现有环境".to_string(),
            }
        );
        // 四类 fetch 失败文案互异
        let fails = [
            FetchInput::Unreachable,
            FetchInput::Unsigned("u".to_string()),
            FetchInput::BadSignature("s".to_string()),
            FetchInput::Malformed("m".to_string()),
        ];
        let mut msgs = std::collections::HashSet::new();
        for f in &fails {
            match decide_env_update(f, Some(old), None) {
                EnvDecision::Unavailable { message, .. } => {
                    msgs.insert(message);
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(msgs.len(), 4);
    }

    #[test]
    fn env_update_message_three_shapes() {
        let full = env_update_message("debian-13.8", "64e5e26d4fbe48f3", None, false, true, 201_999_860, 0);
        assert!(full.contains("缺少版本指纹"));
        assert!(full.contains("192 MB"));
        let plain = env_update_message("debian-13.8", "64e5e26d4fbe48f3", Some("04c641b0f3ec4825"), false, false, 201_999_860, 0);
        assert!(plain.contains("完整环境包"));
        assert!(plain.contains("04c641b0f3ec4825"));
        let delta = env_update_message("debian-13.8", "64e5e26d4fbe48f3", Some("04c641b0f3ec4825"), true, false, 201_999_860, 59_503_051);
        assert!(delta.contains("增量补丁"));
        assert!(delta.contains("回退完整环境包"));
    }

    #[test]
    fn gates_and_signature_and_mirror_and_can_apply() {
        let old = "04c641b0f3ec4825";
        let ok = FetchInput::Ok(idx(Some("64e5e26d4fbe48f3"), &full_sha(), Some(PatchInput {
            from: old.to_string(),
            url: "https://example.invalid/p.tar.zst".to_string(),
            sha256: patch_sha(),
            size: 59_503_051,
        })));
        match gate_for_download(&ok) {
            Gate::Allow { sha256, source, from_signed_index, .. } => {
                assert_eq!(sha256, full_sha());
                assert_eq!(source, "签名索引");
                assert!(from_signed_index);
            }
            other => panic!("unexpected {other:?}"),
        }
        match gate_for_download(&FetchInput::Unsigned("u".into())) {
            Gate::Deny { title, .. } => assert_eq!(title, "环境索引没有签名，已拒绝使用"),
            other => panic!("unexpected {other:?}"),
        }
        let side = "b".repeat(64);
        let rem = "a".repeat(64);
        match gate_for_local(
            &FetchInput::Unreachable,
            "debian-13.8-base-arm64.tar.zst",
            201_999_860,
            Some(&side),
            Some(&rem),
        ) {
            Gate::Allow { sha256, source, note, from_signed_index, alternates } => {
                assert_eq!(sha256, side);
                assert_eq!(source, "本地 .sha256");
                assert_eq!(note.as_deref(), Some("取不到环境索引，无法核对官方校验值，只能按本地 .sha256校验"));
                assert!(!from_signed_index);
                assert_eq!(alternates, vec![(rem, "上次装过的包".to_string())]);
            }
            other => panic!("unexpected {other:?}"),
        }
        // 64 字节 base64 合法，HTML 非法
        let sig64 = "A".repeat(86) + "==";
        assert!(normalize_signature(&format!(" {}\n", sig64)).is_some());
        assert!(normalize_signature("<html>404</html>").is_none());
        assert_eq!(mirror_chain("download").unwrap().lines().next(), Some("https://ghfast.top/"));
        assert_eq!(mirror_chain("git").unwrap().lines().count(), 2);
        assert!(can_apply_to(Some("ABCDEF0123456789"), "abcdef0123456789"));
        assert!(!can_apply_to(Some(" "), "abcdef0123456789"));
        assert!(!can_apply_to(None, "abcdef0123456789"));
    }

    #[test]
    fn env_for_marker_trust_anchor() {
        let sha = "da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db";
        assert_eq!(
            env_for_marker(
                Some("64E5E26D4FBE48F3"),
                Some(sha),
                Some(&sha.to_ascii_uppercase())
            )
            .as_deref(),
            Some("64e5e26d4fbe48f3")
        );
        assert_eq!(
            env_for_marker(
                Some(" 64e5e26d4fbe48f3 "),
                Some(&format!(" {sha} ")),
                Some(sha)
            )
            .as_deref(),
            Some("64e5e26d4fbe48f3")
        );
        assert_eq!(env_for_marker(Some("64e5e26d4fbe48f3"), Some(sha), Some(&"b".repeat(64))), None);
        assert_eq!(env_for_marker(Some("   "), Some(sha), Some(sha)), None);
        assert_eq!(env_for_marker(None, Some(sha), Some(sha)), None);
        assert_eq!(env_for_marker(Some("64e5e26d4fbe48f3"), None, Some(sha)), None);
        assert_eq!(env_for_marker(Some("64e5e26d4fbe48f3"), Some(sha), None), None);
    }

    #[test]
    fn pre_extract_verify_policy_and_dispatch() {
        assert!(!needs_pre_extract_verify(true));
        assert!(needs_pre_extract_verify(false));
        let call = |a: Option<&str>| dispatch("runtime.pre_extract_verify", a, None, None, None).unwrap();
        assert_eq!(call(Some("1")).unwrap(), "0");
        assert_eq!(call(Some("0")).unwrap(), "1");
        assert!(call(None).is_err());
        assert!(call(Some("x")).is_err());
        let payload = format!(
            "{}\n{}\n{}",
            opt_hex(Some("64E5E26D4FBE48F3")),
            opt_hex(Some("DA37BE1DC4D1388C4CE3AAE17CF98817E504712E23BA7B5415D918CBD0A341DB")),
            opt_hex(Some("da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db"))
        );
        let out = dispatch("runtime.rootfs_marker_env", Some(&payload), None, None, None)
            .unwrap()
            .unwrap();
        assert_eq!(out, "64e5e26d4fbe48f3");
        let payload = format!(
            "{}\n{}\n{}",
            opt_hex(None),
            opt_hex(Some("aa")),
            opt_hex(Some("aa"))
        );
        let out = dispatch("runtime.rootfs_marker_env", Some(&payload), None, None, None)
            .unwrap()
            .unwrap();
        assert_eq!(out, "");
    }
}