// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! 终端/根文件系统/设置里的纯规则收口（2026-12-18）。
//!
//! 全部是「值进值出」的无副作用函数：Kotlin 侧优先经 `CoreNative.op` 调用，
//! native 不可用（JVM 单测）时回退到同口径 Kotlin 实现。每条规则都有 Rust 单测，
//! 与 Kotlin 原实现逐条对齐，防止行为漂移。

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    let r = match op {
        // ── 终端纯规则 ────────────────────────────────────────────────
        "term.pane_next_split" => int_arg(a, "current").map(|n| pane_next_split(n).to_string()),
        "term.pane_next_close" => int_arg(a, "current").map(|n| pane_next_close(n).to_string()),
        "term.progress_percent" => (|| {
            let done = i64_arg(a, "done")?;
            let total = i64_arg(b, "total")?;
            Ok(progress_percent(done, total).to_string())
        })(),
        "term.request_flags" => Ok(request_flags(a, b)),
        "session.route" => Ok(session_route(
            a.unwrap_or(""),
            b.unwrap_or(""),
            c.unwrap_or(""),
        )),
        // ── rootfs 下载/镜像纯规则 ────────────────────────────────────
        "rootfs.backoff_delay_ms" => int_arg(a, "retryIndex").map(|n| backoff_delay_ms(n).to_string()),
        "rootfs.speed_abort" => (|| {
            let elapsed = i64_arg(a, "elapsedMs")?;
            let bytes = i64_arg(b, "transferredBytes")?;
            let has_fallback = flag(c);
            let (min_bps, grace_ms) = match d.unwrap_or("") {
                "" => (192 * 1024, 15_000),
                raw => {
                    let mut it = raw.split(',');
                    let mb = it.next().and_then(|s| s.parse::<i64>().ok()).unwrap_or(192 * 1024);
                    let gm = it.next().and_then(|s| s.parse::<i64>().ok()).unwrap_or(15_000);
                    (mb, gm)
                }
            };
            Ok(if speed_should_abort(elapsed, bytes, has_fallback, min_bps, grace_ms) {
                "1"
            } else {
                "0"
            }
            .to_string())
        })(),
        "rootfs.object_storage_url" => Ok(object_storage_url(a.unwrap_or(""), b.unwrap_or(""))),
        "rootfs.github_candidates" => Ok(github_candidates(a.unwrap_or(""), b.unwrap_or(""))),
        // ── 设置页纯逻辑 ──────────────────────────────────────────────
        "settings.format_mb" => i64_arg(a, "bytes").map(format_mb),
        "settings.first_deb_uri" => Ok(first_deb_uri(a.unwrap_or("")).unwrap_or_default()),
        "settings.first_index_url" => Ok(first_index_url(a.unwrap_or("")).unwrap_or_default()),
        "settings.apt_sources_with_mirror" => {
            Ok(apt_sources_with_mirror(a.unwrap_or(""), b.unwrap_or("")))
        }
        "settings.upsert_managed_block" => {
            Ok(upsert_managed_block(a.unwrap_or(""), b.unwrap_or("")))
        }
        "settings.remove_managed_block" => Ok(remove_managed_block(a.unwrap_or(""))),
        "settings.env_body" => Ok(env_body(a, b)),
        "settings.shell_single_quote" => Ok(shell_single_quote(a.unwrap_or(""))),
        "settings.is_single_line_value" => {
            Ok(if is_single_line_value(a.unwrap_or("")) { "1" } else { "0" }.to_string())
        }
        "settings.reinstall_decision" => Ok(reinstall_decision(
            flag(a),
            b,
            flag(c),
        )),
        _ => return None,
    };
    Some(r)
}

fn int_arg(v: Option<&str>, what: &str) -> Result<i32, String> {
    let raw = v.unwrap_or("");
    raw.parse::<i32>().map_err(|_| format!("{what} 非整数"))
}

fn i64_arg(v: Option<&str>, what: &str) -> Result<i64, String> {
    let raw = v.unwrap_or("");
    raw.parse::<i64>().map_err(|_| format!("{what} 非整数"))
}

fn flag(v: Option<&str>) -> bool {
    matches!(v.unwrap_or("").trim(), "1" | "true" | "TRUE" | "True")
}

// ── 终端规则 ─────────────────────────────────────────────────────────

pub fn pane_next_split(current: i32) -> i32 {
    if current > 0 {
        current.saturating_add(1)
    } else {
        2
    }
}

pub fn pane_next_close(current: i32) -> i32 {
    if current > 1 {
        current - 1
    } else {
        1
    }
}

pub fn progress_percent(done: i64, total: i64) -> i64 {
    if total <= 0 {
        // Kotlin 侧前置条件 total > 0；这里给出安全值，绝不让 native 崩溃。
        return 0;
    }
    let v = (done as i128) * 100 / (total as i128);
    v.clamp(0, 100) as i64
}

/// 返回 `hasCmd\thasAgent`：autocmd 空白则两者都无效；agent 只在有命令时有效。
pub fn request_flags(autocmd: Option<&str>, agent_id: Option<&str>) -> String {
    let has_cmd = autocmd.map(|s| !is_blank(s)).unwrap_or(false);
    let has_agent = has_cmd && agent_id.map(|s| !is_blank(s)).unwrap_or(false);
    format!("{}\t{}", if has_cmd { "1" } else { "0" }, if has_agent { "1" } else { "0" })
}

fn is_blank(s: &str) -> bool {
    s.chars().all(|c| c.is_whitespace())
}

/// `a="hasCommand,isLaunch,hasSession"`，`b=requestAgentId`，`c=currentAgentId`。
pub fn session_route(flags_csv: &str, request_agent_id: &str, current_agent_id: &str) -> String {
    let mut it = flags_csv.split(',');
    let request_has_command = matches!(it.next().unwrap_or("").trim(), "1" | "true");
    let request_is_launch = matches!(it.next().unwrap_or("").trim(), "1" | "true");
    let has_session = matches!(it.next().unwrap_or("").trim(), "1" | "true");
    if !request_has_command {
        return "KEEP_SESSION".to_string();
    }
    let same_agent = !is_blank(request_agent_id) && request_agent_id == current_agent_id;
    if request_is_launch && same_agent && has_session {
        "ATTACH_CURRENT".to_string()
    } else {
        "REPLACE_SESSION".to_string()
    }
}

// ── rootfs 下载/镜像 ──────────────────────────────────────────────────

pub fn backoff_delay_ms(retry_index: i32) -> i64 {
    if retry_index < 0 {
        return 0;
    }
    let mut delay: i64 = 800;
    for _ in 0..retry_index.min(32) {
        delay = (delay * 2).min(8_000);
    }
    delay.min(8_000)
}

pub fn speed_should_abort(
    elapsed_ms: i64,
    transferred_bytes: i64,
    has_fallback: bool,
    min_bps: i64,
    grace_ms: i64,
) -> bool {
    if !has_fallback || elapsed_ms <= 0 || elapsed_ms < grace_ms {
        return false;
    }
    let bps = transferred_bytes * 1000 / elapsed_ms;
    bps < min_bps
}

pub fn object_storage_url(url: &str, object_store_base: &str) -> String {
    let base = object_store_base.trim().trim_end_matches('/');
    if base.is_empty() {
        return String::new();
    }
    let name = url.rsplit('/').next().unwrap_or("");
    format!("{base}/{name}")
}

pub fn github_candidates(url: &str, chain_nl: &str) -> String {
    const GITHUB_PREFIX: &str = "https://github.com/";
    if !url.starts_with(GITHUB_PREFIX) {
        return url.to_string();
    }
    let mut out = vec![url.to_string()];
    for m in chain_nl.split('\n').filter(|s| !s.is_empty()) {
        if !url.starts_with(m) {
            out.push(format!("{m}{url}"));
        }
    }
    out.join("\n")
}

// ── 设置页纯逻辑 ──────────────────────────────────────────────────────

pub fn format_mb(bytes: i64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    format!("{:.1} MB", mb)
}

/// 按 Kotlin `lineSequence()` 的口径拆行（`\r\n` / `\n` / `\r`，保留末尾空行）。
fn split_lines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                out.push(&s[start..i]);
                if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    i += 2;
                } else {
                    i += 1;
                }
                start = i;
            }
            b'\n' => {
                out.push(&s[start..i]);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    out.push(&s[start..]);
    out
}

fn split_ascii_ws(s: &str) -> Vec<&str> {
    s.split(|c: char| matches!(c, ' ' | '\t' | '\u{0B}' | '\u{0C}'))
        .filter(|t| !t.is_empty())
        .collect()
}

fn scheme_uri(t: &str) -> bool {
    t.starts_with("http://") || t.starts_with("https://") || t.starts_with("file://")
}

pub fn first_deb_uri(sources: &str) -> Option<String> {
    if is_blank(sources) {
        return None;
    }
    for raw in split_lines(sources) {
        let line = raw.split('#').next().unwrap_or("").trim();
        if !line.starts_with("deb ") {
            continue;
        }
        let tokens = split_ascii_ws(line);
        let uri = tokens
            .iter()
            .skip(1)
            .find(|t| !t.starts_with('[') && !t.ends_with(']'));
        if let Some(u) = uri {
            if !u.is_empty() && scheme_uri(u) {
                return Some((*u).to_string());
            }
        }
    }
    None
}

pub fn first_index_url(pip_conf: &str) -> Option<String> {
    if is_blank(pip_conf) {
        return None;
    }
    for raw in split_lines(pip_conf) {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some(i) = line.find('=') else { continue };
        if i == 0 {
            continue;
        }
        if !line[..i].trim().eq_ignore_ascii_case("index-url") {
            continue;
        }
        let value = line[i + 1..].trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

pub fn apt_sources_with_mirror(original: &str, mirror: &str) -> String {
    let m = mirror.trim().trim_end_matches('/');
    if m.is_empty() || !is_single_line_value(m) {
        return original.to_string();
    }
    split_lines(original)
        .into_iter()
        .map(|raw| {
            let (code, comment) = match raw.find('#') {
                Some(at) => (&raw[..at], &raw[at..]),
                None => (raw, ""),
            };
            if !code.trim().starts_with("deb ") {
                return raw.to_string();
            }
            let mut tokens: Vec<String> = split_ascii_ws(code.trim())
                .into_iter()
                .map(|s| s.to_string())
                .collect();
            let uri_at = (1..tokens.len()).find(|&i| {
                let t = &tokens[i];
                !t.starts_with('[') && !t.ends_with(']') && scheme_uri(t)
            });
            let Some(uri_at) = uri_at else {
                return raw.to_string();
            };
            tokens[uri_at] = m.to_string();
            let indent: String = code.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            format!("{}{}{}", indent, tokens.join(" "), comment)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const BLOCK_BEGIN: &str = "# >>> zhengdao term settings (managed) >>>";
const BLOCK_END: &str = "# <<< zhengdao term settings (managed) <<<";

pub fn remove_managed_block(profile: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in profile.split('\n') {
        match line.trim() {
            BLOCK_BEGIN => inside = true,
            BLOCK_END => inside = false,
            _ => {
                if !inside {
                    out.push(line);
                }
            }
        }
    }
    out.join("\n")
}

pub fn upsert_managed_block(profile: &str, body: &str) -> String {
    let block = format!("{BLOCK_BEGIN}\n{body}\n{BLOCK_END}");
    let without = remove_managed_block(profile);
    let without = without.trim_end_matches('\n');
    if without.is_empty() {
        format!("{block}\n")
    } else {
        format!("{without}\n{block}\n")
    }
}

pub fn env_body(apt_mirror: Option<&str>, pip_index: Option<&str>) -> String {
    let apt = apt_mirror.unwrap_or("").trim();
    let pip = pip_index.unwrap_or("").trim();
    let mut lines: Vec<String> = Vec::new();
    if !apt.is_empty() {
        lines.push("export APT_CONFIG=\"$HOME/.zhengdao/apt.conf\"".to_string());
    }
    if !pip.is_empty() && is_single_line_value(pip) {
        lines.push(format!("export PIP_INDEX_URL={}", shell_single_quote(pip)));
    }
    lines.join("\n")
}

pub fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn is_single_line_value(value: &str) -> bool {
    !value.is_empty()
        && !value
            .chars()
            .any(|c| c == '\n' || c == '\r' || (c as u32) < 0x20 || (c as u32) == 0x7F)
}

pub fn reinstall_decision(installing: bool, archive_bytes: Option<&str>, confirmed: bool) -> String {
    if installing {
        return "busy".to_string();
    }
    let bytes = archive_bytes.and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or(0);
    if bytes <= 0 {
        return "no_local".to_string();
    }
    if !confirmed {
        return "need_confirm".to_string();
    }
    "proceed".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_rules_match_kotlin() {
        assert_eq!(pane_next_split(1), 2);
        assert_eq!(pane_next_split(0), 2);
        assert_eq!(pane_next_split(-1), 2);
        assert_eq!(pane_next_close(3), 2);
        assert_eq!(pane_next_close(1), 1);
        assert_eq!(pane_next_close(0), 1);
    }

    #[test]
    fn progress_bucket_matches_kotlin() {
        assert_eq!(progress_percent(0, 100), 0);
        assert_eq!(progress_percent(199, 1000), 19);
        assert_eq!(progress_percent(99, 100), 99);
        assert_eq!(progress_percent(150, 100), 100);
        assert_eq!(progress_percent(0, 0), 0);
    }

    #[test]
    fn request_flags_and_route() {
        assert_eq!(request_flags(Some("  "), Some("hermes")), "0\t0");
        assert_eq!(request_flags(Some("hermes"), Some(" ")), "1\t0");
        assert_eq!(request_flags(Some("hermes"), Some("hermes")), "1\t1");
        assert_eq!(session_route("0,1,1", "hermes", "hermes"), "KEEP_SESSION");
        assert_eq!(session_route("1,1,1", "hermes", "hermes"), "ATTACH_CURRENT");
        assert_eq!(session_route("1,1,0", "hermes", "hermes"), "REPLACE_SESSION");
        assert_eq!(session_route("1,0,1", "hermes", "hermes"), "REPLACE_SESSION");
        assert_eq!(session_route("1,1,1", "", "hermes"), "REPLACE_SESSION");
    }

    #[test]
    fn download_rules_match_kotlin() {
        assert_eq!(backoff_delay_ms(-1), 0);
        assert_eq!(backoff_delay_ms(0), 800);
        assert_eq!(backoff_delay_ms(1), 1600);
        assert_eq!(backoff_delay_ms(2), 3200);
        assert_eq!(backoff_delay_ms(3), 6400);
        assert_eq!(backoff_delay_ms(4), 8000);
        assert_eq!(backoff_delay_ms(20), 8000);

        assert!(!speed_should_abort(1000, 0, false, 192 * 1024, 15_000));
        assert!(!speed_should_abort(14_999, 0, true, 192 * 1024, 15_000));
        assert!(speed_should_abort(16_000, 1000, true, 192 * 1024, 15_000));
        assert!(!speed_should_abort(16_000, 4_000_000, true, 192 * 1024, 15_000));

        assert_eq!(
            object_storage_url("https://x/a/rootfs.tar.zst", "https://cdn.example/zhengdao/"),
            "https://cdn.example/zhengdao/rootfs.tar.zst"
        );
        assert_eq!(object_storage_url("https://x/a", "  "), "");

        let out = github_candidates(
            "https://github.com/p/r/releases/download/t/a.tgz",
            "https://ghfast.top/\nhttps://gh-proxy.com/",
        );
        assert_eq!(
            out,
            "https://github.com/p/r/releases/download/t/a.tgz\n\
https://ghfast.top/https://github.com/p/r/releases/download/t/a.tgz\n\
https://gh-proxy.com/https://github.com/p/r/releases/download/t/a.tgz"
        );
        assert_eq!(github_candidates("https://example.com/a", "https://m/"), "https://example.com/a");
    }

    #[test]
    fn settings_rules_match_kotlin() {
        assert_eq!(format_mb(0), "0.0 MB");
        assert_eq!(format_mb(1024 * 1024), "1.0 MB");
        assert_eq!(format_mb(1024 * 1024 * 3 / 2), "1.5 MB");

        let src = "# Debian 13\ndeb [arch=arm64] http://deb.debian.org/debian trixie main # c\n";
        assert_eq!(first_deb_uri(src).as_deref(), Some("http://deb.debian.org/debian"));
        assert_eq!(first_deb_uri("deb cdrom:[x] x main"), None);
        assert_eq!(first_index_url("index-url = https://pypi.org/simple\n").as_deref(), Some("https://pypi.org/simple"));

        let out = apt_sources_with_mirror(src, "https://mirrors.tuna.tsinghua.edu.cn/debian/");
        assert!(out.contains("deb [arch=arm64] https://mirrors.tuna.tsinghua.edu.cn/debian trixie main"));
        assert_eq!(apt_sources_with_mirror(src, "http://evil/\ndeb http://evil/ x main"), src);

        assert_eq!(env_body(Some(""), Some("")), "");
        assert!(env_body(Some(""), Some("https://m/pypi"))
            .contains("export PIP_INDEX_URL='https://m/pypi'"));
        assert!(env_body(Some("https://m/debian"), Some("")).contains("export APT_CONFIG=\"$HOME/.zhengdao/apt.conf\""));
        assert_eq!(env_body(Some(""), Some("https://x\nrm -rf /")), "");

        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
        assert!(!is_single_line_value("a\nb"));
        assert!(!is_single_line_value("a\u{7f}b"));
        assert!(is_single_line_value("https://m/pypi"));

        let once = upsert_managed_block("export FOO=1\n", "export PIP_INDEX_URL='x'");
        let twice = upsert_managed_block(&once, "export PIP_INDEX_URL='x'");
        assert_eq!(once, twice);
        assert_eq!(remove_managed_block(&once).trim_end_matches('\n'), "export FOO=1");

        assert_eq!(reinstall_decision(true, Some("100"), true), "busy");
        assert_eq!(reinstall_decision(false, None, true), "no_local");
        assert_eq!(reinstall_decision(false, Some("0"), true), "no_local");
        assert_eq!(reinstall_decision(false, Some("100"), false), "need_confirm");
        assert_eq!(reinstall_decision(false, Some("100"), true), "proceed");
    }
}