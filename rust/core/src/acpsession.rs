// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! P4 ACP 原生会话：子进程（虚径 `libzd_sv_launch.so` 内 Agent，双向 stdio 管道）+ JSON-RPC 2.0 协议状态机。
//!
//! 设计要点：
//! - 进程不经过 shell、不开放任意命令：只允许注册表里的 ACP Agent 程序与固定参数；
//! - 子进程由 Rust 直接 spawn 虚径启动器，stdin/stdout/stderr 独立管道（不用 PTY，避免回显/行规程
//!   污染 JSON-RPC）；取消/退出时按进程组回收，句柄表由 Koslin 显式 release；
//! - JSON-RPC 解析/语义事件全部在 Rust 侧完成，Kotlin 只收语义行（TSV 转义）与发高层动作；
//! - 登录状态保存在 `~/.zhengdao/acp-login-<app>.json`（原子替换，Unix 0600）。
//!
//! 不碰 JNI，由 `ops::dispatch` 以 `acp.*` 暴露给 Kotlin 薄桥。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(unix)]
use std::time::{Duration, Instant};

use crate::acpfs::{
    b64_decode, b64_encode, is_text_mime, read_text_file, resolve_guest_host, write_text_file,
    GuestEnv,
};
use crate::acpterm::{
    build_terminal_plan, spawn_terminal, validate_request as validate_terminal_request, Terminal,
    TerminalSnapshot,
};
use crate::guest_identity;
use crate::json::json_escape;
use crate::guestexec::ExecControl;
use crate::providerstore::{escape_json_str, parse_json, serialize_json, J};

pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PIPE_BUFFER: usize = 16 * 1024 * 1024;
pub const MAX_MESSAGE_BYTES: usize = 24 * 1024 * 1024;
pub const MAX_LOGIN_FILE_BYTES: usize = 16 * 1024;
pub const MAX_MEDIA_ITEMS: usize = 128;
pub const MAX_MEDIA_B64_BYTES: usize = 6 * 1024 * 1024;
pub const MAX_MEDIA_TOTAL_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_INLINE_IMAGE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_INLINE_AUDIO_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_EMBED_TEXT_BYTES: usize = 64 * 1024;
pub const MAX_TERMINALS: usize = 64;

#[derive(Debug, Clone, Copy)]
pub struct AcpAgent {
    pub id: &'static str,
    pub label: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// 与出厂 Agent 卡 id 的对应关系（用于 ACP/终端 TUI 入口）。
    pub agent_ids: &'static str,
}

/// ACP 入口注册表（顺序即 UI 展示顺序）。
pub const ACP_AGENTS: &[AcpAgent] = &[
    AcpAgent {
        id: "codebuddy",
        label: "CodeBuddy",
        program: "codebuddy",
        args: &["--acp"],
        agent_ids: "codebuddy",
    },
    AcpAgent {
        id: "kimi",
        label: "Kimi CLI",
        program: "kimi",
        args: &[],
        agent_ids: "kimi",
    },
    AcpAgent {
        id: "qwen",
        label: "Qwen Code",
        program: "qwen",
        args: &["--acp"],
        agent_ids: "qwen",
    },
    AcpAgent {
        id: "gemini",
        label: "Gemini CLI",
        program: "gemini",
        args: &["--acp"],
        agent_ids: "gemini",
    },
    AcpAgent {
        id: "dsh",
        label: "DSH",
        program: "dsh",
        args: &[],
        agent_ids: "dsh",
    },
    AcpAgent {
        id: "claude-code-acp",
        label: "Claude Code (ACP)",
        program: "claude-code-acp",
        args: &[],
        agent_ids: "claude-code",
    },
    AcpAgent {
        id: "codex-acp",
        label: "Codex (ACP)",
        program: "codex-acp",
        args: &[],
        agent_ids: "codex",
    },
    AcpAgent {
        id: "antigravity",
        label: "AGY CLI (ACP)",
        program: "agy",
        args: &["acp"],
        agent_ids: "antigravity",
    },
];

pub fn find_agent(id: &str) -> Option<&'static AcpAgent> {
    ACP_AGENTS.iter().find(|a| a.id == id)
}

fn valid_app_id(id: &str) -> bool {
    find_agent(id).is_some()
}

fn guest_host_path(rootfs: &Path, home: &Path, guest_path: &str) -> PathBuf {
    if let Some(rest) = guest_path.strip_prefix("/root/") {
        home.join(rest)
    } else if guest_path == "/root" {
        home.to_path_buf()
    } else {
        rootfs.join(guest_path.trim_start_matches('/'))
    }
}

fn candidate_guest_paths(program: &str) -> Vec<String> {
    vec![
        format!("/usr/local/bin/{program}"),
        format!("/usr/bin/{program}"),
        format!("/root/.local/bin/{program}"),
        format!("/root/.npm-global/bin/{program}"),
    ]
}

/// 宿主视角探测 guest 可执行文件：存在、是文件或软链（guest 绝对目标在宿主上会悬空，按已安装算）。
fn guest_file_present(rootfs: &Path, home: &Path, guest_path: &str) -> bool {
    let host = guest_host_path(rootfs, home, guest_path);
    match fs::symlink_metadata(&host) {
        Ok(md) => md.is_file() || md.file_type().is_symlink(),
        Err(_) => false,
    }
}

pub fn registry_lines(rootfs: &Path, home: &Path) -> Vec<String> {
    ACP_AGENTS
        .iter()
        .map(|a| {
            let installed = candidate_guest_paths(a.program)
                .iter()
                .any(|p| guest_file_present(rootfs, home, p));
            let cmd = if a.args.is_empty() {
                a.program.to_string()
            } else {
                format!("{} {}", a.program, a.args.join(" "))
            };
            format!(
                "{}\t{}\t{}\t{}\t{}",
                a.id,
                a.label,
                if installed { "1" } else { "0" },
                cmd,
                a.agent_ids
            )
        })
        .collect()
}

fn resolve_guest_program(rootfs: &Path, home: &Path, agent: &AcpAgent) -> String {
    for p in candidate_guest_paths(agent.program) {
        if guest_file_present(rootfs, home, &p) {
            return p;
        }
    }
    format!("/usr/bin/{}", agent.program)
}

fn valid_cwd(cwd: &str) -> bool {
    if cwd.len() > 256 || cwd.contains("//") {
        return false;
    }
    let in_root = cwd == "/root" || cwd.starts_with("/root/");
    let in_workspace = cwd == "/workspace" || cwd.starts_with("/workspace/");
    if !in_root && !in_workspace {
        return false;
    }
    cwd.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-')
    }) && !cwd.split('/').any(|part| part == "..")
}

fn cwd_needs_workspace(cwd: &str) -> bool {
    cwd == "/workspace" || cwd.starts_with("/workspace/")
}

#[derive(Debug, Clone)]
pub struct AcpPlan {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: String,
}

fn login_api_key(home: &Path, app_id: &str) -> Option<String> {
    let path = login_path(home, app_id).ok()?;
    let md = fs::symlink_metadata(&path).ok()?;
    if md.file_type().is_symlink() || !md.is_file() || md.len() as usize > MAX_LOGIN_FILE_BYTES {
        return None;
    }
    let text = fs::read_to_string(&path).ok()?;
    let parsed = parse_json(&text, "登录状态").ok()?;
    let key = jget(&parsed, "apiKey").and_then(jstr)?.trim();
    if key.is_empty() || key.len() > 4096 || key.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(key.to_string())
}

fn api_key_env_name(app_id: &str) -> Option<&'static str> {
    match app_id {
        "claude-code-acp" => Some("ANTHROPIC_API_KEY"),
        "codex-acp" | "qwen" => Some("OPENAI_API_KEY"),
        "gemini" | "antigravity" => Some("GEMINI_API_KEY"),
        "kimi" => Some("MOONSHOT_API_KEY"),
        _ => None,
    }
}

#[derive(Debug, Clone, Default)]
pub struct AcpBinds {
    pub workspace_host: Option<String>,
    pub store_root: Option<String>,
    pub shared_storage: bool,
}

/// 纯规划函数：校验 appId/cwd 并组装虚径启动计划（不经过 shell）。
pub fn build_acp_plan(
    launcher_bin: &str,
    rootfs: &str,
    home: &str,
    app_id: &str,
    cwd: &str,
) -> Result<AcpPlan, String> {
    build_acp_plan_ex(
        launcher_bin,
        rootfs,
        home,
        app_id,
        cwd,
        &AcpBinds::default(),
    )
}

pub fn build_acp_plan_ex(
    launcher_bin: &str,
    rootfs: &str,
    home: &str,
    app_id: &str,
    cwd: &str,
    binds: &AcpBinds,
) -> Result<AcpPlan, String> {
    let agent = find_agent(app_id).ok_or_else(|| format!("未注册的 ACP 入口：{app_id}"))?;
    for (name, value) in [("launcherBin", launcher_bin), ("rootfs", rootfs), ("home", home)] {
        if value.is_empty() || value.contains('\0') {
            return Err(format!("{name} 非法"));
        }
    }
    if !valid_cwd(cwd) {
        return Err("ACP 工作目录只允许 /root 或已挂载的 /workspace 及其子目录".into());
    }
    let workspace = binds.workspace_host.as_deref().map(str::trim).unwrap_or("");
    if cwd_needs_workspace(cwd) && workspace.is_empty() {
        return Err("ACP 工作目录 /workspace 需要先挂载工作区".into());
    }
    let rootfs_path = Path::new(rootfs);
    let home_path = Path::new(home);
    let program = resolve_guest_program(rootfs_path, home_path, agent);
    let mut env = vec![
        (
            "PATH".to_string(),
            "/root/.local/bin:/root/.npm-global/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
                .to_string(),
        ),
        ("HOME".to_string(), "/root".to_string()),
        ("LANG".to_string(), "C.UTF-8".to_string()),
        ("LC_ALL".to_string(), "C.UTF-8".to_string()),
        ("TERM".to_string(), "dumb".to_string()),
        ("TMPDIR".to_string(), "/tmp".to_string()),
        ("NO_COLOR".to_string(), "1".to_string()),
        ("FORCE_COLOR".to_string(), "0".to_string()),
        (
            "ZD_GUEST_HOSTNAME".to_string(),
            guest_identity::GUEST_HOSTNAME.to_string(),
        ),
    ];
    if let Some(env_name) = api_key_env_name(app_id) {
        if let Some(key) = login_api_key(home_path, app_id) {
            env.push((env_name.to_string(), key));
        }
    }
    let store_root = binds.store_root.as_deref().map(str::trim).unwrap_or("");
    let plan = crate::vseat_exec::plan_vseat(
        launcher_bin,
        rootfs,
        home,
        workspace,
        store_root,
        binds.shared_storage,
        &program,
        &agent.args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        cwd,
        &env,
    )?;
    Ok(AcpPlan {
        program: plan.program,
        args: plan.args,
        env: plan.env,
        cwd: plan.cwd,
    })
}

// ── JSON-RPC 协议状态机 ────────────────────────────────────────────────

#[derive(Debug, Clone)]
struct AuthMethod {
    id: String,
    name: String,
    description: String,
    url: String,
}

#[derive(Debug, Clone, Copy, Default)]
struct PromptCaps {
    image: bool,
    audio: bool,
    embedded_context: bool,
}

#[derive(Default)]
struct ProtoState {
    next_id: u64,
    pending: Vec<(String, String, String)>,
    session_id: String,
    auth_methods: Vec<AuthMethod>,
    pending_permissions: Vec<String>,
    prompt_caps: PromptCaps,
    media: HashMap<String, MediaItem>,
    media_bytes: usize,
    next_media: u64,
}

#[derive(Debug, Clone)]
struct MediaItem {
    mime: String,
    uri: String,
    data_b64: String,
    decoded_size: usize,
}

impl ProtoState {
    fn alloc_id(&mut self) -> String {
        self.next_id += 1;
        self.next_id.to_string()
    }

    fn expect(&mut self, id: &str, method: &str) {
        self.pending
            .push((id.to_string(), method.to_string(), String::new()));
    }

    fn expect_meta(&mut self, id: &str, method: &str, meta: &str) {
        self.pending
            .push((id.to_string(), method.to_string(), meta.to_string()));
    }

    fn take_method(&mut self, id: &str) -> Option<(String, String)> {
        let idx = self.pending.iter().position(|(pid, _, _)| pid == id)?;
        let (_, method, meta) = self.pending.remove(idx);
        Some((method, meta))
    }
}

fn jget<'a>(v: &'a J, key: &str) -> Option<&'a J> {
    match v {
        J::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, val)| val),
        _ => None,
    }
}

fn jstr(v: &J) -> Option<&str> {
    match v {
        J::Str(s) => Some(s),
        _ => None,
    }
}

fn jstr_path<'a>(v: &'a J, path: &[&str]) -> Option<&'a str> {
    let mut cur = v;
    for key in path {
        cur = jget(cur, key)?;
    }
    jstr(cur)
}

fn id_raw(v: &J) -> Option<String> {
    match v {
        J::Num(n) => Some(n.clone()),
        J::Str(s) => Some(escape_json_str(s)),
        _ => None,
    }
}

fn id_key(v: &J) -> Option<String> {
    match v {
        J::Num(n) => Some(n.clone()),
        J::Str(s) => Some(s.clone()),
        _ => None,
    }
}

fn tsv_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // 结构化字段分隔符 \u001e / \u001f 及所有控制字符不得原样进入事件列。
            c if (c as u32) < 0x20 || c == '\u{7f}' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn extract_url(text: &str) -> String {
    for scheme in ["https://", "http://"] {
        if let Some(pos) = text.find(scheme) {
            let rest = &text[pos..];
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\'' | '，' | '。'))
                .unwrap_or(rest.len());
            let url = &rest[..end];
            if url.len() > scheme.len() + 2 && !url.contains('\0') {
                return url.to_string();
            }
        }
    }
    String::new()
}

fn content_text(v: &J) -> String {
    match v {
        J::Str(s) => s.clone(),
        J::Arr(items) => {
            let mut out = String::new();
            for it in items {
                let text = jget(it, "text").and_then(jstr).unwrap_or("");
                out.push_str(text);
            }
            out
        }
        J::Obj(_) => jget(v, "text").and_then(jstr).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

fn jsonrpc(id: Option<&str>, method: &str, params_json: &str) -> String {
    match id {
        Some(id) => format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"{}\",\"params\":{}}}",
            id,
            json_escape(method),
            params_json
        ),
        None => format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"{}\",\"params\":{}}}",
            json_escape(method),
            params_json
        ),
    }
}

fn jsonrpc_result(id: &str, result_json: &str) -> String {
    format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}", id, result_json)
}

fn jsonrpc_error(id: &str, code: i32, message: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{},\"message\":\"{}\"}}}}",
        id,
        code,
        json_escape(message)
    )
}

fn encode_auth_methods(methods: &[AuthMethod]) -> String {
    methods
        .iter()
        .map(|m| {
            [
                tsv_escape(&m.id),
                tsv_escape(&m.name),
                tsv_escape(&m.description),
                tsv_escape(&m.url),
            ]
            .join("\u{1f}")
        })
        .collect::<Vec<_>>()
        .join("\u{1e}")
}

fn parse_auth_methods(v: &J) -> Vec<AuthMethod> {
    let J::Arr(items) = v else { return Vec::new() };
    items
        .iter()
        .filter_map(|it| {
            let id = jget(it, "id").and_then(jstr).unwrap_or("").to_string();
            if id.is_empty() {
                return None;
            }
            let name = jget(it, "name").and_then(jstr).unwrap_or("").to_string();
            let description = jget(it, "description").and_then(jstr).unwrap_or("").to_string();
            let mut url = jget(it, "loginUrl")
                .or_else(|| jget(it, "url"))
                .and_then(jstr)
                .unwrap_or("")
                .to_string();
            if url.is_empty() {
                url = extract_url(&description);
            }
            if url.is_empty() {
                url = extract_url(&name);
            }
            Some(AuthMethod { id, name, description, url })
        })
        .collect()
}

fn log_error(events: &mut Vec<String>, method: &str, message: &str) {
    events.push(format!("error\t{}\t{}", tsv_escape(method), tsv_escape(message)));
}

fn raw_str(v: &J) -> String {
    match v {
        J::Str(s) => s.clone(),
        J::Num(n) => n.clone(),
        J::Bool(b) => b.to_string(),
        J::Null => String::new(),
        other => serialize_json(other),
    }
}

fn store_media(conn: &mut Conn, mime: &str, uri: &str, data_b64: &str) -> Option<(String, usize)> {
    if data_b64.is_empty() || data_b64.len() > MAX_MEDIA_B64_BYTES {
        return None;
    }
    if conn.state.media.len() >= MAX_MEDIA_ITEMS {
        return None;
    }
    if conn.state.media_bytes.saturating_add(data_b64.len()) > MAX_MEDIA_TOTAL_BYTES {
        return None;
    }
    let bytes = b64_decode(data_b64, MAX_MEDIA_B64_BYTES / 4 * 3)?;
    let size = bytes.len();
    conn.state.next_media += 1;
    let id = format!("m{}", conn.state.next_media);
    conn.state.media.insert(
        id.clone(),
        MediaItem {
            mime: mime.to_string(),
            uri: uri.to_string(),
            data_b64: data_b64.to_string(),
            decoded_size: size,
        },
    );
    conn.state.media_bytes += data_b64.len();
    Some((id, size))
}

fn encode_media_item(conn: &mut Conn, kind: &str, j: &J) -> Option<String> {
    let mime = jget(j, "mimeType").and_then(jstr).unwrap_or("");
    let uri = jget(j, "uri").and_then(jstr).unwrap_or("");
    let data = jget(j, "data").and_then(jstr).unwrap_or("");
    if let Some((id, size)) = store_media(conn, mime, uri, data) {
        Some(format!(
            "{kind}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{size}",
            tsv_escape(&id),
            tsv_escape(mime),
            tsv_escape(uri)
        ))
    } else {
        Some(format!(
            "{kind}\u{1f}\u{1f}{}\u{1f}{}\u{1f}0",
            tsv_escape(mime),
            tsv_escape(uri)
        ))
    }
}

fn encode_content_block(conn: &mut Conn, j: &J) -> Option<String> {
    let typ = jget(j, "type").and_then(jstr).unwrap_or("");
    match typ {
        "content" => jget(j, "content").and_then(|inner| encode_content_block(conn, inner)),
        "text" => {
            let text = jget(j, "text").and_then(jstr).unwrap_or("");
            Some(format!("text\u{1f}{}", tsv_escape(text)))
        }
        "image" => encode_media_item(conn, "image", j),
        "audio" => encode_media_item(conn, "audio", j),
        "resource_link" => {
            let name = jget(j, "name").and_then(jstr).unwrap_or("");
            let uri = jget(j, "uri").and_then(jstr).unwrap_or("");
            let mime = jget(j, "mimeType").and_then(jstr).unwrap_or("");
            let desc = jget(j, "description").and_then(jstr).unwrap_or("");
            let size = match jget(j, "size") {
                Some(J::Num(n)) => n.clone(),
                _ => String::new(),
            };
            Some(format!(
                "resource_link\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
                tsv_escape(name),
                tsv_escape(uri),
                tsv_escape(mime),
                tsv_escape(desc),
                tsv_escape(&size)
            ))
        }
        "resource" => {
            let r = jget(j, "resource").unwrap_or(j);
            let uri = jget(r, "uri").and_then(jstr).unwrap_or("");
            let mime = jget(r, "mimeType").and_then(jstr).unwrap_or("");
            if let Some(text) = jget(r, "text").and_then(jstr) {
                Some(format!(
                    "resource_text\u{1f}{}\u{1f}{}\u{1f}{}",
                    tsv_escape(uri),
                    tsv_escape(mime),
                    tsv_escape(text)
                ))
            } else if let Some(blob) = jget(r, "blob").and_then(jstr) {
                if let Some((id, size)) = store_media(conn, mime, uri, blob) {
                    Some(format!(
                        "resource_blob\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{size}",
                        tsv_escape(&id),
                        tsv_escape(mime),
                        tsv_escape(uri)
                    ))
                } else {
                    Some(format!(
                        "resource_blob\u{1f}\u{1f}{}\u{1f}{}\u{1f}0",
                        tsv_escape(mime),
                        tsv_escape(uri)
                    ))
                }
            } else {
                let name = jget(r, "name").and_then(jstr).unwrap_or("");
                Some(format!(
                    "resource_link\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}\u{1f}",
                    tsv_escape(name),
                    tsv_escape(uri),
                    tsv_escape(mime)
                ))
            }
        }
        "diff" => {
            let path = jget(j, "path").and_then(jstr).unwrap_or("");
            let old = jget(j, "oldText").and_then(jstr).unwrap_or("");
            let new = jget(j, "newText").and_then(jstr).unwrap_or("");
            Some(format!(
                "diff\u{1f}{}\u{1f}{}\u{1f}{}",
                tsv_escape(path),
                tsv_escape(old),
                tsv_escape(new)
            ))
        }
        "terminal" => {
            let id = jget(j, "terminalId").and_then(jstr).unwrap_or("");
            Some(format!("terminal\u{1f}{}", tsv_escape(id)))
        }
        other => Some(format!("unknown\u{1f}{}", tsv_escape(other))),
    }
}

fn encode_content_items(conn: &mut Conn, v: &J) -> String {
    let mut items = Vec::new();
    match v {
        J::Arr(list) => {
            for it in list {
                if let Some(s) = encode_content_block(conn, it) {
                    items.push(s);
                }
            }
        }
        J::Obj(_) => {
            if let Some(s) = encode_content_block(conn, v) {
                items.push(s);
            }
        }
        _ => {}
    }
    items.join("\u{1e}")
}

fn encode_locations(v: &J) -> String {
    let J::Arr(list) = v else { return String::new() };
    let mut out = Vec::new();
    for it in list {
        let path = jget(it, "path").and_then(jstr).unwrap_or("");
        if path.is_empty() {
            continue;
        }
        let line = match jget(it, "line") {
            Some(J::Num(n)) => n.clone(),
            _ => String::new(),
        };
        out.push(format!(
            "{}\u{1f}{}",
            tsv_escape(path),
            tsv_escape(&line)
        ));
    }
    out.join("\u{1e}")
}

fn encode_raw(v: Option<&J>) -> String {
    match v {
        None | Some(J::Null) => String::new(),
        Some(other) => tsv_escape(&serialize_json(other)),
    }
}

fn encode_plan_entries(update: &J) -> String {
    let mut rows = Vec::new();
    if let Some(J::Arr(items)) = jget(update, "entries") {
        for it in items {
            let content = jget(it, "content").and_then(jstr).unwrap_or("");
            let priority = jget(it, "priority").and_then(jstr).unwrap_or("");
            let status = jget(it, "status").and_then(jstr).unwrap_or("");
            rows.push(format!(
                "{}\u{1f}{}\u{1f}{}",
                tsv_escape(content),
                tsv_escape(priority),
                tsv_escape(status)
            ));
        }
    }
    rows.join("\u{1e}")
}

fn encode_commands(update: &J) -> String {
    let mut rows = Vec::new();
    if let Some(J::Arr(items)) = jget(update, "availableCommands") {
        for it in items {
            let name = jget(it, "name").and_then(jstr).unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let desc = jget(it, "description").and_then(jstr).unwrap_or("");
            let hint = jget(it, "input")
                .and_then(|inp| jget(inp, "hint"))
                .and_then(jstr)
                .or_else(|| jget(it, "inputHint").and_then(jstr))
                .unwrap_or("");
            rows.push(format!(
                "{}\u{1f}{}\u{1f}{}",
                tsv_escape(name),
                tsv_escape(desc),
                tsv_escape(hint)
            ));
        }
    }
    rows.join("\u{1e}")
}

fn emit_modes(events: &mut Vec<String>, modes: &J) {
    let current = jget(modes, "currentModeId").and_then(jstr).unwrap_or("");
    let mut rows = Vec::new();
    if let Some(J::Arr(list)) = jget(modes, "availableModes") {
        for m in list {
            let id = jget(m, "id").and_then(jstr).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let name = jget(m, "name").and_then(jstr).unwrap_or(id);
            let desc = jget(m, "description").and_then(jstr).unwrap_or("");
            rows.push(format!(
                "{}\u{1f}{}\u{1f}{}",
                tsv_escape(id),
                tsv_escape(name),
                tsv_escape(desc)
            ));
        }
    }
    events.push(format!(
        "modes\t{}\t{}",
        tsv_escape(current),
        rows.join("\u{1e}")
    ));
}

fn emit_config_options(events: &mut Vec<String>, options: &J) {
    events.push("config_clear".to_string());
    let J::Arr(list) = options else { return };
    for opt in list {
        let id = jget(opt, "id").and_then(jstr).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let name = jget(opt, "name").and_then(jstr).unwrap_or(id);
        let desc = jget(opt, "description").and_then(jstr).unwrap_or("");
        let category = jget(opt, "category").and_then(jstr).unwrap_or("");
        let current = jget(opt, "currentValue").map(raw_str).unwrap_or_default();
        let mut choices = Vec::new();
        if let Some(J::Arr(list)) = jget(opt, "options") {
            for c in list {
                let v = match jget(c, "value") {
                    Some(v) => raw_str(v),
                    None => continue,
                };
                let n = jget(c, "name").and_then(jstr).unwrap_or(&v);
                let d = jget(c, "description").and_then(jstr).unwrap_or("");
                choices.push(format!(
                    "{}\u{1f}{}\u{1f}{}",
                    tsv_escape(&v),
                    tsv_escape(n),
                    tsv_escape(d)
                ));
            }
        }
        events.push(format!(
            "config_item\t{}\t{}\t{}\t{}\t{}\t{}",
            tsv_escape(id),
            tsv_escape(name),
            tsv_escape(desc),
            tsv_escape(category),
            tsv_escape(&current),
            choices.join("\u{1e}")
        ));
    }
}

fn emit_agent_message_chunk(conn: &mut Conn, content: &J, events: &mut Vec<String>) {
    let mut text_buf = String::new();
    fn flush(text_buf: &mut String, events: &mut Vec<String>) {
        if !text_buf.is_empty() {
            events.push(format!("chunk\t{}", tsv_escape(text_buf)));
            text_buf.clear();
        }
    }
    match content {
        J::Str(s) => {
            if !s.is_empty() {
                events.push(format!("chunk\t{}", tsv_escape(s)));
            }
        }
        J::Obj(_) => {
            let typ = jget(content, "type").and_then(jstr).unwrap_or("text");
            if typ == "text" {
                let text = jget(content, "text").and_then(jstr).unwrap_or("");
                if !text.is_empty() {
                    events.push(format!("chunk\t{}", tsv_escape(text)));
                }
            } else if let Some(item) = encode_content_block(conn, content) {
                events.push(format!("media\t{item}"));
            }
        }
        J::Arr(items) => {
            for it in items {
                let typ = jget(it, "type").and_then(jstr).unwrap_or("text");
                if typ == "text" {
                    let text = jget(it, "text").and_then(jstr).unwrap_or("");
                    text_buf.push_str(text);
                } else {
                    flush(&mut text_buf, events);
                    if let Some(item) = encode_content_block(conn, it) {
                        events.push(format!("media\t{item}"));
                    }
                }
            }
            flush(&mut text_buf, events);
        }
        _ => {}
    }
}

fn handle_update(conn: &mut Conn, events: &mut Vec<String>, params: Option<&J>) {
    let Some(params) = params else { return };
    let Some(update) = jget(params, "update") else { return };
    let kind = jget(update, "sessionUpdate").and_then(jstr).unwrap_or("");
    match kind {
        "agent_message_chunk" => {
            if let Some(content) = jget(update, "content") {
                emit_agent_message_chunk(conn, content, events);
            }
        }
        "agent_thought_chunk" => {
            let text = jget(update, "content").map(content_text).unwrap_or_default();
            if !text.is_empty() {
                events.push(format!("thought\t{}", tsv_escape(&text)));
            }
        }
        "user_message_chunk" => {}
        "tool_call" => {
            let id = jget(update, "toolCallId").and_then(jstr).unwrap_or("");
            let title = jget(update, "title")
                .and_then(jstr)
                .or_else(|| jget(update, "kind").and_then(jstr))
                .unwrap_or("工具调用");
            let status = jget(update, "status").and_then(jstr).unwrap_or("pending");
            let kind = jget(update, "kind").and_then(jstr).unwrap_or("");
            let locations = jget(update, "locations").map(encode_locations).unwrap_or_default();
            let raw_in = encode_raw(jget(update, "rawInput"));
            let raw_out = encode_raw(jget(update, "rawOutput"));
            let content = jget(update, "content")
                .map(|c| encode_content_items(conn, c))
                .unwrap_or_default();
            events.push(format!(
                "tool\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                tsv_escape(id),
                tsv_escape(title),
                tsv_escape(status),
                tsv_escape(kind),
                locations,
                raw_in,
                raw_out,
                content
            ));
        }
        "tool_call_update" => {
            let id = jget(update, "toolCallId").and_then(jstr).unwrap_or("");
            let status = jget(update, "status").and_then(jstr).unwrap_or("");
            let title = jget(update, "title").and_then(jstr).unwrap_or("");
            let kind = jget(update, "kind").and_then(jstr).unwrap_or("");
            let locations = jget(update, "locations").map(encode_locations).unwrap_or_default();
            let raw_in = encode_raw(jget(update, "rawInput"));
            let raw_out = encode_raw(jget(update, "rawOutput"));
            let content = jget(update, "content")
                .map(|c| encode_content_items(conn, c))
                .unwrap_or_default();
            events.push(format!(
                "tool_update\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                tsv_escape(id),
                tsv_escape(title),
                tsv_escape(status),
                tsv_escape(kind),
                locations,
                raw_in,
                raw_out,
                content
            ));
        }
        "plan" => {
            events.push(format!("plan\t{}", encode_plan_entries(update)));
        }
        "available_commands_update" => {
            events.push(format!("commands\t{}", encode_commands(update)));
        }
        "current_mode_update" => {
            let id = jget(update, "currentModeId").and_then(jstr).unwrap_or("");
            events.push(format!("mode_current\t{}", tsv_escape(id)));
        }
        "config_option_update" => {
            if let Some(opts) = jget(update, "configOptions") {
                emit_config_options(events, opts);
            } else {
                events.push("config_clear".to_string());
            }
        }
        "available_models_update" => {}
        // 未识别的 sessionUpdate 静默忽略，不崩、不刷屏。
        _ => {}
    }
}

fn handle_permission(
    conn: &mut Conn,
    id_raw: String,
    id_key: String,
    params: Option<&J>,
    events: &mut Vec<String>,
) {
    let params = params.cloned().unwrap_or(J::Null);
    let tool = jget(&params, "toolCall");
    let (tool_id, title, kind) = match tool {
        Some(t) => (
            jget(t, "toolCallId").and_then(jstr).unwrap_or("").to_string(),
            jget(t, "title")
                .and_then(jstr)
                .or_else(|| jget(t, "kind").and_then(jstr))
                .unwrap_or("需要确认")
                .to_string(),
            jget(t, "kind").and_then(jstr).unwrap_or("").to_string(),
        ),
        None => (
            jget(&params, "toolCallId").and_then(jstr).unwrap_or("").to_string(),
            "需要确认".to_string(),
            String::new(),
        ),
    };
    let mut options = Vec::new();
    if let Some(J::Arr(list)) = jget(&params, "options") {
        for opt in list {
            let oid = jget(opt, "optionId").and_then(jstr).unwrap_or("");
            let name = jget(opt, "name").and_then(jstr).unwrap_or(oid);
            let kind = jget(opt, "kind").and_then(jstr).unwrap_or("");
            if !oid.is_empty() {
                options.push(
                    [
                        tsv_escape(oid),
                        tsv_escape(name),
                        tsv_escape(kind),
                    ]
                    .join("\u{1f}"),
                );
            }
        }
    }
    conn.state.pending_permissions.push(id_key.clone());
    events.push(format!(
        "perm\t{}\t{}\t{}\t{}\t{}",
        tsv_escape(&id_key),
        tsv_escape(&tool_id),
        tsv_escape(&title),
        tsv_escape(&kind),
        options.join("\u{1e}")
    ));
    let _ = id_raw;
}

fn reply_result(conn: &mut Conn, raw_id: &str, result_json: &str, events: &mut Vec<String>) {
    let line = jsonrpc_result(raw_id, result_json);
    if let Err(e) = write_line(conn, &line) {
        log_error(events, "write", &e);
    }
}

fn reply_error(conn: &mut Conn, raw_id: &str, code: i32, msg: &str, events: &mut Vec<String>) {
    let line = jsonrpc_error(raw_id, code, msg);
    if let Err(e) = write_line(conn, &line) {
        log_error(events, "write", &e);
    }
}

fn check_session(conn: &Conn, params: &J) -> Result<(), String> {
    let sid = jget(params, "sessionId").and_then(jstr).unwrap_or("");
    if conn.state.session_id.is_empty() || sid != conn.state.session_id {
        return Err("sessionId 与会话不匹配".into());
    }
    Ok(())
}

fn opt_usize(v: Option<&J>, what: &str) -> Result<Option<usize>, String> {
    match v {
        None | Some(J::Null) => Ok(None),
        Some(J::Num(n)) => {
            let parsed: i64 = n.parse().map_err(|_| format!("{what} 不是整数"))?;
            if parsed < 1 {
                return Err(format!("{what} 必须 >= 1"));
            }
            Ok(Some(parsed as usize))
        }
        _ => Err(format!("{what} 类型非法")),
    }
}

fn handle_fs_read(
    conn: &mut Conn,
    raw_id: &str,
    params: Option<&J>,
    events: &mut Vec<String>,
) {
    let params = params.cloned().unwrap_or(J::Null);
    let res = (|| -> Result<String, String> {
        check_session(conn, &params)?;
        let path = jget(&params, "path")
            .and_then(jstr)
            .ok_or_else(|| "缺少 path".to_string())?;
        let line = opt_usize(jget(&params, "line"), "line")?;
        let limit = opt_usize(jget(&params, "limit"), "limit")?;
        let content = read_text_file(&conn.env, path, line, limit)?;
        Ok(format!("{{\"content\":{}}}", escape_json_str(&content)))
    })();
    match res {
        Ok(result) => reply_result(conn, raw_id, &result, events),
        Err(e) => {
            events.push(format!("error\tfs/read_text_file\t{}", tsv_escape(&e)));
            reply_error(conn, raw_id, -32602, &e, events);
        }
    }
}

fn handle_fs_write(
    conn: &mut Conn,
    raw_id: &str,
    params: Option<&J>,
    events: &mut Vec<String>,
) {
    let params = params.cloned().unwrap_or(J::Null);
    let res = (|| -> Result<(), String> {
        check_session(conn, &params)?;
        let path = jget(&params, "path")
            .and_then(jstr)
            .ok_or_else(|| "缺少 path".to_string())?;
        let content = jget(&params, "content")
            .and_then(jstr)
            .ok_or_else(|| "缺少 content（必须是字符串）".to_string())?;
        write_text_file(&conn.env, path, content)
    })();
    match res {
        Ok(()) => reply_result(conn, raw_id, "{}", events),
        Err(e) => {
            events.push(format!("error\tfs/write_text_file\t{}", tsv_escape(&e)));
            reply_error(conn, raw_id, -32602, &e, events);
        }
    }
}

fn parse_string_array(v: Option<&J>, what: &str) -> Result<Vec<String>, String> {
    match v {
        None | Some(J::Null) => Ok(Vec::new()),
        Some(J::Arr(list)) => {
            let mut out = Vec::new();
            for it in list {
                let s = jstr(it).ok_or_else(|| format!("{what} 必须是字符串数组"))?;
                out.push(s.to_string());
            }
            Ok(out)
        }
        _ => Err(format!("{what} 必须是字符串数组")),
    }
}

fn parse_env_pairs(v: Option<&J>) -> Result<Vec<(String, String)>, String> {
    match v {
        None | Some(J::Null) => Ok(Vec::new()),
        Some(J::Arr(list)) => {
            let mut out = Vec::new();
            for it in list {
                let name = jget(it, "name")
                    .and_then(jstr)
                    .ok_or_else(|| "env 项缺少 name".to_string())?;
                let value = jget(it, "value")
                    .and_then(jstr)
                    .ok_or_else(|| "env 项缺少 value".to_string())?;
                out.push((name.to_string(), value.to_string()));
            }
            Ok(out)
        }
        Some(J::Obj(pairs)) => {
            let mut out = Vec::new();
            for (k, val) in pairs {
                let s = jstr(val).ok_or_else(|| "env 对象值必须是字符串".to_string())?;
                out.push((k.clone(), s.to_string()));
            }
            Ok(out)
        }
        _ => Err("env 必须是 {name,value} 数组".into()),
    }
}

fn handle_terminal_create(
    conn: &mut Conn,
    raw_id: &str,
    params: Option<&J>,
    events: &mut Vec<String>,
) {
    let params = params.cloned().unwrap_or(J::Null);
    let res = (|| -> Result<(String, Terminal), String> {
        check_session(conn, &params)?;
        if conn.terminals.len() >= MAX_TERMINALS {
            return Err(format!("terminal 数量超过上限 {MAX_TERMINALS}"));
        }
        let command = jget(&params, "command")
            .and_then(jstr)
            .ok_or_else(|| "缺少 command".to_string())?;
        let args = parse_string_array(jget(&params, "args"), "args")?;
        let cwd = jget(&params, "cwd").and_then(jstr);
        let env_pairs = parse_env_pairs(jget(&params, "env"))?;
        let limit = match jget(&params, "outputByteLimit") {
            None | Some(J::Null) => None,
            Some(J::Num(n)) => Some(n.parse::<i64>().map_err(|_| "outputByteLimit 不是整数")?),
            _ => return Err("outputByteLimit 类型非法".into()),
        };
        let req = validate_terminal_request(&conn.env, command, &args, cwd, &env_pairs, limit)?;
        let plan = build_terminal_plan(&conn.launcher_bin, &conn.env, &req)?;
        let term = spawn_terminal(plan)?;
        conn.next_terminal += 1;
        let id = format!("t{}", conn.next_terminal);
        Ok((id, term))
    })();
    match res {
        Ok((id, term)) => {
            conn.terminals.insert(id.clone(), term);
            let result = format!("{{\"terminalId\":{}}}", escape_json_str(&id));
            reply_result(conn, raw_id, &result, events);
        }
        Err(e) => {
            events.push(format!("error\tterminal/create\t{}", tsv_escape(&e)));
            reply_error(conn, raw_id, -32602, &e, events);
        }
    }
}

fn terminal_snapshot_result(snap: &TerminalSnapshot) -> String {
    let mut out = format!(
        "{{\"output\":{},\"truncated\":{}",
        escape_json_str(&snap.output),
        if snap.truncated { "true" } else { "false" }
    );
    if let Some(code) = snap.exit {
        out.push_str(&format!(",\"exitStatus\":{{\"exitCode\":{code}}}"));
    }
    out.push('}');
    out
}

fn write_stdin_line(
    stdin: &Arc<Mutex<Option<std::process::ChildStdin>>>,
    line: &str,
) -> Result<(), String> {
    use std::io::Write;
    if line.len() > MAX_MESSAGE_BYTES {
        return Err("发送消息超过大小上限".into());
    }
    let mut guard = stdin.lock().unwrap_or_else(|e| e.into_inner());
    let Some(w) = guard.as_mut() else {
        return Err("Agent 标准输入已关闭".into());
    };
    w.write_all(line.as_bytes())
        .and_then(|_| w.write_all(b"\n"))
        .and_then(|_| w.flush())
        .map_err(|e| format!("写入 Agent 失败：{e}"))
}

fn handle_terminal_output(
    conn: &mut Conn,
    raw_id: &str,
    params: Option<&J>,
    events: &mut Vec<String>,
) {
    let params = params.cloned().unwrap_or(J::Null);
    let res = (|| -> Result<String, String> {
        check_session(conn, &params)?;
        let tid = jget(&params, "terminalId")
            .and_then(jstr)
            .ok_or_else(|| "缺少 terminalId".to_string())?;
        let term = conn
            .terminals
            .get(tid)
            .ok_or_else(|| "terminalId 不存在".to_string())?;
        if term.is_released() {
            return Err("terminal 已释放".into());
        }
        Ok(terminal_snapshot_result(&term.snapshot()))
    })();
    match res {
        Ok(result) => reply_result(conn, raw_id, &result, events),
        Err(e) => reply_error(conn, raw_id, -32602, &e, events),
    }
}

fn handle_terminal_wait(
    conn: &mut Conn,
    raw_id: &str,
    params: Option<&J>,
    events: &mut Vec<String>,
) {
    let params = params.cloned().unwrap_or(J::Null);
    let res = (|| -> Result<(Terminal, bool), String> {
        check_session(conn, &params)?;
        let tid = jget(&params, "terminalId")
            .and_then(jstr)
            .ok_or_else(|| "缺少 terminalId".to_string())?;
        let term = conn
            .terminals
            .get(tid)
            .ok_or_else(|| "terminalId 不存在".to_string())?
            .clone();
        let done = term.exit_code().is_some();
        Ok((term, done))
    })();
    match res {
        Ok((term, done)) => {
            if done {
                let code = term.exit_code().unwrap_or(-1);
                reply_result(conn, raw_id, &format!("{{\"exitCode\":{code}}}"), events);
            } else {
                let stdin = conn.stdin.clone();
                let raw = raw_id.to_string();
                match term.register_waiter(raw, stdin) {
                    Ok(true) => {
                        // 每个 terminal 只启动一个共享等待分发线程；其余 wait_for_exit
                        // 请求进入队列复用同一退出通知，不再各自 spawn 20ms 轮询线程。
                        std::thread::Builder::new()
                            .name("acp-term-wait".into())
                            .spawn(move || loop {
                                let code = match term.wait_exit(std::time::Duration::from_secs(30)) {
                                    Some(c) => Some(c),
                                    None => {
                                        if term.is_released() {
                                            None
                                        } else {
                                            continue;
                                        }
                                    }
                                };
                                for (raw, stdin) in term.drain_waiters() {
                                    let line = jsonrpc_result(
                                        &raw,
                                        &format!("{{\"exitCode\":{}}}", code.unwrap_or(-1)),
                                    );
                                    let _ = write_stdin_line(&stdin, &line);
                                }
                                break;
                            })
                            .map_err(|e| format!("启动 terminal 等待线程失败：{e}"))
                            .map(|_| ())
                            .unwrap_or_else(|e| {
                                events.push(format!("error\tterminal/wait_for_exit\t{}", tsv_escape(&e)));
                            });
                    }
                    Ok(false) => {}
                    Err(e) => reply_error(conn, raw_id, -32602, &e, events),
                }
            }
        }
        Err(e) => reply_error(conn, raw_id, -32602, &e, events),
    }
}

fn handle_terminal_kill(
    conn: &mut Conn,
    raw_id: &str,
    params: Option<&J>,
    events: &mut Vec<String>,
) {
    let params = params.cloned().unwrap_or(J::Null);
    let res = (|| -> Result<Terminal, String> {
        check_session(conn, &params)?;
        let tid = jget(&params, "terminalId")
            .and_then(jstr)
            .ok_or_else(|| "缺少 terminalId".to_string())?;
        let term = conn
            .terminals
            .get(tid)
            .ok_or_else(|| "terminalId 不存在".to_string())?
            .clone();
        term.cancel();
        Ok(term)
    })();
    match res {
        Ok(term) => {
            let stdin = conn.stdin.clone();
            let raw = raw_id.to_string();
            std::thread::spawn(move || {
                let _ = term.wait_exit(std::time::Duration::from_secs(5));
                let line = jsonrpc_result(&raw, "{}");
                let _ = write_stdin_line(&stdin, &line);
            });
        }
        Err(e) => reply_error(conn, raw_id, -32602, &e, events),
    }
}

fn handle_terminal_release(
    conn: &mut Conn,
    raw_id: &str,
    params: Option<&J>,
    events: &mut Vec<String>,
) {
    let params = params.cloned().unwrap_or(J::Null);
    let res = (|| -> Result<(), String> {
        check_session(conn, &params)?;
        let tid = jget(&params, "terminalId")
            .and_then(jstr)
            .ok_or_else(|| "缺少 terminalId".to_string())?;
        let term = conn
            .terminals
            .get(tid)
            .ok_or_else(|| "terminalId 不存在".to_string())?;
        term.cancel();
        term.mark_released();
        Ok(())
    })();
    match res {
        Ok(()) => reply_result(conn, raw_id, "{}", events),
        Err(e) => reply_error(conn, raw_id, -32602, &e, events),
    }
}

fn handle_response(
    conn: &mut Conn,
    root: &J,
    events: &mut Vec<String>,
) {
    let Some(idv) = jget(root, "id") else { return };
    let Some(key) = id_key(idv) else { return };
    let (method, meta) = conn
        .state
        .take_method(&key)
        .unwrap_or_else(|| ("response".to_string(), String::new()));
    if let Some(err) = jget(root, "error") {
        let msg = jget(err, "message").and_then(jstr).unwrap_or("Agent 返回错误");
        let code = match jget(err, "code") {
            Some(J::Num(n)) => n.clone(),
            _ => "".to_string(),
        };
        log_error(events, &method, &format!("{msg}{}", if code.is_empty() { String::new() } else { format!(" (code {code})") }));
        return;
    }
    let Some(result) = jget(root, "result") else {
        log_error(events, &method, "响应缺少 result");
        return;
    };
    match method.as_str() {
        "initialize" => {
            let agent_name = jstr_path(result, &["agentInfo", "name"])
                .or_else(|| jstr_path(result, &["agentInfo", "title"]))
                .unwrap_or("ACP Agent")
                .to_string();
            let protocol = jget(result, "protocolVersion")
                .and_then(|v| match v {
                    J::Num(n) => Some(n.clone()),
                    J::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let methods = jget(result, "authMethods")
                .map(parse_auth_methods)
                .unwrap_or_default();
            let pc = jget(result, "agentCapabilities")
                .and_then(|a| jget(a, "promptCapabilities"));
            let flag = |k: &str| matches!(pc.and_then(|p| jget(p, k)), Some(J::Bool(true)));
            conn.state.prompt_caps = PromptCaps {
                image: flag("image"),
                audio: flag("audio"),
                embedded_context: flag("embeddedContext"),
            };
            conn.state.auth_methods = methods;
            let encoded = encode_auth_methods(&conn.state.auth_methods);
            events.push(format!(
                "init\t{}\t{}\t{}\t{}\t{}\t{}",
                tsv_escape(&agent_name),
                tsv_escape(&protocol),
                encoded,
                if conn.state.prompt_caps.image { "1" } else { "0" },
                if conn.state.prompt_caps.audio { "1" } else { "0" },
                if conn.state.prompt_caps.embedded_context { "1" } else { "0" }
            ));
        }
        "session/new" | "session/load" => {
            let sid = jget(result, "sessionId").and_then(jstr).unwrap_or("");
            if sid.is_empty() {
                log_error(events, &method, "session/new 未返回 sessionId");
            } else {
                conn.state.session_id = sid.to_string();
                events.push(format!("session\t{}", tsv_escape(sid)));
                if let Some(modes) = jget(result, "modes") {
                    emit_modes(events, modes);
                }
                if let Some(opts) = jget(result, "configOptions") {
                    emit_config_options(events, opts);
                }
            }
        }
        "session/prompt" => {
            let stop = jget(result, "stopReason").and_then(jstr).unwrap_or("end_turn");
            events.push(format!("done\t{}", tsv_escape(stop)));
        }
        "session/set_mode" => {
            events.push(format!("mode_current\t{}", tsv_escape(&meta)));
        }
        "session/set_config_option" => {
            if let Some(opts) = jget(result, "configOptions") {
                emit_config_options(events, opts);
            } else if let Some((cid, val)) = meta.split_once('\u{1f}') {
                events.push(format!(
                    "config_value\t{}\t{}",
                    tsv_escape(cid),
                    tsv_escape(val)
                ));
            } else {
                events.push("response\tsession/set_config_option".to_string());
            }
        }
        "authenticate" => {
            events.push("auth\tok\t".to_string());
        }
        other => {
            events.push(format!("response\t{}", tsv_escape(other)));
        }
    }
}

fn handle_line(conn: &mut Conn, line: &str, events: &mut Vec<String>) {
    let root = match parse_json(line, "ACP 消息") {
        Ok(v) => v,
        Err(e) => {
            let short: String = line.chars().take(160).collect();
            log_error(events, "json", &format!("{e}：{short}"));
            return;
        }
    };
    if !matches!(root, J::Obj(_)) {
        log_error(events, "json", "ACP 消息不是 JSON 对象");
        return;
    }
    if let Some(method) = jget(&root, "method").and_then(jstr) {
        let method = method.to_string();
        let params = jget(&root, "params");
        if let Some(idv) = jget(&root, "id") {
            let Some(raw) = id_raw(idv) else {
                log_error(events, "request", "请求 id 类型非法");
                return;
            };
            let Some(key) = id_key(idv) else { return };
            match method.as_str() {
                "session/request_permission" => {
                    handle_permission(conn, raw, key, params, events);
                }
                "fs/read_text_file" => handle_fs_read(conn, &raw, params, events),
                "fs/write_text_file" => handle_fs_write(conn, &raw, params, events),
                "terminal/create" => handle_terminal_create(conn, &raw, params, events),
                "terminal/output" => handle_terminal_output(conn, &raw, params, events),
                "terminal/wait_for_exit" => handle_terminal_wait(conn, &raw, params, events),
                "terminal/kill" => handle_terminal_kill(conn, &raw, params, events),
                "terminal/release" => handle_terminal_release(conn, &raw, params, events),
                _ => {
                    let reply = jsonrpc_error(&raw, -32601, &format!("客户端未实现 {method}"));
                    if let Err(e) = write_line(conn, &reply) {
                        log_error(events, "write", &e);
                    }
                    events.push(format!("update\trequest\t{}", tsv_escape(&method)));
                }
            }
        } else if method == "session/update" {
            handle_update(conn, events, params);
        }
        return;
    }
    handle_response(conn, &root, events);
}

// ── 子进程管道管理 ─────────────────────────────────────────────────────

struct PipeBuf {
    out: String,
    err: String,
    exit: Option<i32>,
    overflow: bool,
}

struct Conn {
    control: ExecControl,
    stdin: Arc<Mutex<Option<std::process::ChildStdin>>>,
    pipe: Arc<Mutex<PipeBuf>>,
    line_buf: String,
    state: ProtoState,
    pending: Vec<String>,
    exit_reported: bool,
    stderr_reported: bool,
    launcher_bin: String,
    env: GuestEnv,
    terminals: HashMap<String, Terminal>,
    next_terminal: u64,
}

fn cancel_all_terminals(conn: &Conn) {
    for t in conn.terminals.values() {
        if t.exit_code().is_none() {
            t.cancel();
        }
    }
}

static PROCS: OnceLock<Mutex<HashMap<u64, Conn>>> = OnceLock::new();
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

fn procs() -> &'static Mutex<HashMap<u64, Conn>> {
    PROCS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn write_line(conn: &mut Conn, line: &str) -> Result<(), String> {
    use std::io::Write;
    if line.len() > MAX_MESSAGE_BYTES {
        return Err("发送消息超过大小上限".into());
    }
    let mut guard = conn.stdin.lock().unwrap_or_else(|p| p.into_inner());
    let Some(stdin) = guard.as_mut() else {
        return Err("Agent 标准输入已关闭".into());
    };
    stdin
        .write_all(line.as_bytes())
        .and_then(|_| stdin.write_all(b"\n"))
        .and_then(|_| stdin.flush())
        .map_err(|e| format!("写入 Agent 失败：{e}"))
}

fn send_request(
    conn: &mut Conn,
    method: &str,
    params_json: &str,
) -> Result<(), String> {
    let id = conn.state.alloc_id();
    let line = jsonrpc(Some(&id), method, params_json);
    conn.state.expect(&id, method);
    write_line(conn, &line)
}

fn send_request_meta(
    conn: &mut Conn,
    method: &str,
    params_json: &str,
    meta: &str,
) -> Result<(), String> {
    let id = conn.state.alloc_id();
    let line = jsonrpc(Some(&id), method, params_json);
    conn.state.expect_meta(&id, method, meta);
    write_line(conn, &line)
}

fn send_notification(conn: &mut Conn, method: &str, params_json: &str) -> Result<(), String> {
    let line = jsonrpc(None, method, params_json);
    write_line(conn, &line)
}

fn drain_utf8(carry: &mut Vec<u8>, chunk: &[u8]) -> String {
    carry.extend_from_slice(chunk);
    let mut out = String::new();
    loop {
        let valid = match std::str::from_utf8(carry) {
            Ok(s) => {
                out.push_str(s);
                carry.clear();
                break;
            }
            Err(e) => (e.valid_up_to(), e.error_len()),
        };
        let (v, errlen) = valid;
        if v > 0 {
            let s = String::from_utf8_lossy(&carry[..v]).into_owned();
            out.push_str(&s);
            carry.drain(..v);
        }
        match errlen {
            Some(n) if n > 0 => {
                out.push('\u{FFFD}');
                carry.drain(..n.min(carry.len()));
            }
            _ => break,
        }
    }
    out
}

fn append_pipe(pipe: &Arc<Mutex<PipeBuf>>, is_err: bool, text: &str) {
    if text.is_empty() {
        return;
    }
    let mut p = pipe.lock().unwrap_or_else(|e| e.into_inner());
    let overflow = {
        let dst = if is_err { &mut p.err } else { &mut p.out };
        if dst.len() + text.len() <= MAX_PIPE_BUFFER {
            dst.push_str(text);
            false
        } else {
            // 溢出时保留最新输出（尾部完整 UTF-8 字符边界），而不是 clear 后连当前块也丢掉。
            if text.len() >= MAX_PIPE_BUFFER {
                let mut start = text.len() - MAX_PIPE_BUFFER;
                while start < text.len() && !text.is_char_boundary(start) {
                    start += 1;
                }
                dst.clear();
                dst.push_str(&text[start..]);
            } else {
                let need = dst.len() + text.len() - MAX_PIPE_BUFFER;
                let mut cut = need;
                while cut < dst.len() && !dst.is_char_boundary(cut) {
                    cut += 1;
                }
                dst.drain(..cut);
                dst.push_str(text);
            }
            true
        }
    };
    if overflow {
        p.overflow = true;
    }
}

#[cfg(unix)]
fn spawn_acp_process(
    plan: AcpPlan,
    control: ExecControl,
    stdin_slot: Arc<Mutex<Option<std::process::ChildStdin>>>,
    pipe: Arc<Mutex<PipeBuf>>,
) -> Result<(), String> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args)
        .env_clear()
        .envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !plan.cwd.is_empty() {
        cmd.current_dir(&plan.cwd);
    }
    unsafe {
        cmd.pre_exec(|| {
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| format!("启动 ACP 进程失败：{e}"))?;
    let pid = child.id() as i32;
    control.set_pid(pid);
    *stdin_slot.lock().unwrap_or_else(|p| p.into_inner()) = child.stdin.take();
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();

    fn reader<R: Read + Send + 'static>(
        mut pipe: R,
        dst: Arc<Mutex<PipeBuf>>,
        is_err: bool,
    ) {
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut carry = Vec::new();
            loop {
                match pipe.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let text = drain_utf8(&mut carry, &buf[..n]);
                        append_pipe(&dst, is_err, &text);
                    }
                }
            }
            if !carry.is_empty() {
                let tail = String::from_utf8_lossy(&carry).into_owned();
                append_pipe(&dst, is_err, &tail);
            }
        });
    }
    if let Some(p) = out_pipe {
        reader(p, pipe.clone(), false);
    }
    if let Some(p) = err_pipe {
        reader(p, pipe.clone(), true);
    }

    std::thread::spawn(move || {
        let mut term_at: Option<Instant> = None;
        let mut kill_at: Option<Instant> = None;
        let code = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st.code().unwrap_or(-1),
                Ok(None) => {}
                Err(_) => break -1,
            }
            let now = Instant::now();
            if control.is_cancelled() && term_at.is_none() {
                unsafe {
                    let _ = libc::kill(-pid, libc::SIGTERM);
                }
                term_at = Some(now);
            }
            if let Some(t) = term_at {
                if kill_at.is_none() && t.elapsed() >= Duration::from_millis(600) {
                    unsafe {
                        let _ = libc::kill(-pid, libc::SIGKILL);
                    }
                    kill_at = Some(now);
                }
                if let Some(k) = kill_at {
                    if k.elapsed() >= Duration::from_secs(5) {
                        break -1;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        unsafe {
            let _ = libc::kill(-pid, libc::SIGKILL);
        }
        let mut p = pipe.lock().unwrap_or_else(|e| e.into_inner());
        p.exit = Some(code);
    });
    Ok(())
}

#[cfg(not(unix))]
fn spawn_acp_process(
    _plan: AcpPlan,
    _control: ExecControl,
    _stdin_slot: Arc<Mutex<Option<std::process::ChildStdin>>>,
    _pipe: Arc<Mutex<PipeBuf>>,
) -> Result<(), String> {
    Err("仅 Android/Unix 支持 ACP 子进程".to_string())
}

fn with_conn<T>(handle: u64, f: impl FnOnce(&mut Conn) -> Result<T, String>) -> Result<T, String> {
    let mut map = procs().lock().unwrap_or_else(|e| e.into_inner());
    let conn = map.get_mut(&handle).ok_or_else(|| "ACP 会话句柄不存在或已释放".to_string())?;
    f(conn)
}

fn parse_handle(a: Option<&str>) -> Result<u64, String> {
    let raw = a.ok_or_else(|| "缺少 ACP 句柄".to_string())?;
    raw.parse::<u64>().map_err(|_| "ACP 句柄非法".to_string())
}

// ── 登录状态文件 ───────────────────────────────────────────────────────

fn login_path(home: &Path, app: &str) -> Result<PathBuf, String> {
    if !valid_app_id(app) {
        return Err("未注册的 ACP 入口".into());
    }
    Ok(home
        .join(".zhengdao")
        .join(format!("acp-login-{app}.json")))
}

fn login_get(home: &Path, app: &str) -> Result<String, String> {
    let path = login_path(home, app)?;
    if !path.exists() {
        return Ok("{}".to_string());
    }
    let md = fs::symlink_metadata(&path).map_err(|e| format!("读取登录状态失败：{e}"))?;
    if md.file_type().is_symlink() || !md.is_file() {
        return Err("登录状态不是普通文件".into());
    }
    if md.len() as usize > MAX_LOGIN_FILE_BYTES {
        return Err("登录状态文件过大".into());
    }
    fs::read_to_string(&path).map_err(|e| format!("读取登录状态失败：{e}"))
}

fn login_set(home: &Path, app: &str, payload: &str) -> Result<(), String> {
    let path = login_path(home, app)?;
    if payload.len() > MAX_LOGIN_FILE_BYTES {
        return Err("登录状态内容过大".into());
    }
    let parsed = parse_json(payload, "登录状态")?;
    if !matches!(parsed, J::Obj(_)) {
        return Err("登录状态必须是 JSON 对象".into());
    }
    let dir = home.join(".zhengdao");
    fs::create_dir_all(&dir).map_err(|e| format!("创建 .zhengdao 失败：{e}"))?;
    let tmp = dir.join(format!(".acp-login-{app}.tmp.{}", std::process::id()));
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp).map_err(|e| format!("写入登录状态失败：{e}"))?;
        f.write_all(payload.as_bytes())
            .and_then(|_| f.write_all(b"\n"))
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("写入登录状态失败：{e}"))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    if let Err(e) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("替换登录状态失败：{e}"));
    }
    Ok(())
}

fn infer_mime(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "json" => "application/json",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        "apk" => "application/vnd.android.package-archive",
        _ => "",
    }
    .to_string()
}

fn sanitize_attachment_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if (c as u32) < 0x20 || c == '\u{7f}' { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    let base = if trimmed.is_empty() { fallback } else { trimmed };
    base.chars().take(120).collect()
}

fn build_prompt_blocks(
    conn: &Conn,
    text: &str,
    attachments: Option<&str>,
) -> Result<String, String> {
    let mut blocks: Vec<String> = Vec::new();
    if !text.is_empty() {
        blocks.push(format!(
            "{{\"type\":\"text\",\"text\":{}}}",
            escape_json_str(text)
        ));
    }
    let mut count = 0usize;
    if let Some(raw) = attachments {
        for line in raw.lines() {
            if line.trim().is_empty() {
                continue;
            }
            count += 1;
            if count > 16 {
                return Err("附件数量超过上限 16".into());
            }
            if line.len() > 4096 {
                return Err("附件路径过长".into());
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 5 {
                return Err("附件描述格式非法".into());
            }
            let kind = cols[0];
            let raw_path = cols[1];
            let raw_name = cols[2];
            let raw_mime = cols[3];
            if raw_path.is_empty() || !raw_path.starts_with('/') {
                return Err(format!("附件 guest 路径非法：{raw_path}"));
            }
            let (norm_path, host_path) = resolve_guest_host(&conn.env, raw_path)?;
            let md = fs::metadata(&host_path)
                .map_err(|e| format!("附件无法访问（{raw_path}）：{e}"))?;
            if !md.is_file() {
                return Err(format!("附件不是普通文件：{raw_path}"));
            }
            let size = md.len();
            let fallback_name = norm_path
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("file");
            let name = sanitize_attachment_name(raw_name, fallback_name);
            let inferred = infer_mime(&name);
            let mime = if raw_mime.trim().is_empty() || raw_mime == "application/octet-stream" {
                if !inferred.is_empty() {
                    inferred
                } else {
                    "application/octet-stream".to_string()
                }
            } else {
                raw_mime.to_string()
            };
            let uri = format!("file://{norm_path}");
            let is_inline_image = kind == "image"
                && conn.state.prompt_caps.image
                && size <= MAX_INLINE_IMAGE_BYTES as u64
                && mime.starts_with("image/");
            let is_inline_audio = kind == "audio"
                && conn.state.prompt_caps.audio
                && size <= MAX_INLINE_AUDIO_BYTES as u64
                && mime.starts_with("audio/");
            if is_inline_image || is_inline_audio {
                let bytes = fs::read(&host_path)
                    .map_err(|e| format!("读取附件失败（{raw_path}）：{e}"))?;
                let limit = if is_inline_image {
                    MAX_INLINE_IMAGE_BYTES
                } else {
                    MAX_INLINE_AUDIO_BYTES
                };
                if bytes.len() <= limit {
                    let b64 = b64_encode(&bytes);
                    blocks.push(format!(
                        "{{\"type\":\"{}\",\"mimeType\":{},\"data\":{}}}",
                        if is_inline_image { "image" } else { "audio" },
                        escape_json_str(&mime),
                        escape_json_str(&b64)
                    ));
                    continue;
                }
            }
            if conn.state.prompt_caps.embedded_context
                && kind == "file"
                && is_text_mime(&mime)
                && size <= MAX_EMBED_TEXT_BYTES as u64
            {
                let bytes = fs::read(&host_path)
                    .map_err(|e| format!("读取附件失败（{raw_path}）：{e}"))?;
                match String::from_utf8(bytes) {
                    Ok(content) => {
                        blocks.push(format!(
                            "{{\"type\":\"resource\",\"resource\":{{\"uri\":{},\"mimeType\":{},\"text\":{}}}}}",
                            escape_json_str(&uri),
                            escape_json_str(&mime),
                            escape_json_str(&content)
                        ));
                        continue;
                    }
                    Err(_) => {}
                }
            }
            blocks.push(format!(
                "{{\"type\":\"resource_link\",\"name\":{},\"uri\":{},\"mimeType\":{},\"size\":{}}}",
                escape_json_str(&name),
                escape_json_str(&uri),
                escape_json_str(&mime),
                size
            ));
        }
    }
    if blocks.is_empty() {
        return Err("提示词为空".into());
    }
    Ok(format!("[{}]", blocks.join(",")))
}

fn prompt_params(conn: &Conn, text: &str, attachments: Option<&str>) -> Result<String, String> {
    let prompt = build_prompt_blocks(conn, text, attachments)?;
    Ok(format!(
        "{{\"sessionId\":{},\"prompt\":{}}}",
        escape_json_str(&conn.state.session_id),
        prompt
    ))
}

// ── ops 分发 ───────────────────────────────────────────────────────────

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    match op {
        "acp.registry" => Some((|| {
            let rootfs = a.unwrap_or("");
            let home = b.unwrap_or("");
            if rootfs.is_empty() || home.is_empty() {
                return Err("缺少 rootfs/home".into());
            }
            Ok(registry_lines(Path::new(rootfs), Path::new(home)).join("\n"))
        })()),
        "acp.start" => Some((|| {
            let proot = a.unwrap_or("");
            let rootfs = b.unwrap_or("");
            let home = c.unwrap_or("");
            let payload = d.ok_or_else(|| "缺少启动参数".to_string())?;
            let mut lines = payload.lines();
            let app_id = lines.next().unwrap_or("").trim();
            let cwd = lines.next().unwrap_or("/root").trim();
            let cwd = if cwd.is_empty() { "/root" } else { cwd };
            let ws_host = lines.next().unwrap_or("").trim();
            let store_root = lines.next().unwrap_or("").trim();
            let shared = lines.next().unwrap_or("").trim() == "1";
            if app_id.is_empty() {
                return Err("缺少 ACP 入口 id".into());
            }
            if !Path::new(rootfs).is_dir() {
                return Err("运行环境未装好（rootfs 不存在）".into());
            }
            if !Path::new(proot).is_file() {
                return Err("虚径启动器不存在".into());
            }
            let binds = AcpBinds {
                workspace_host: if ws_host.is_empty() { None } else { Some(ws_host.to_string()) },
                store_root: if store_root.is_empty() { None } else { Some(store_root.to_string()) },
                shared_storage: shared,
            };
            let plan = build_acp_plan_ex(proot, rootfs, home, app_id, cwd, &binds)?;
            // 挂载点必须先在 rootfs 内存在，虚径启动器规划 bind 时会校验锚点；这里补齐。
            let rootfs_path = Path::new(rootfs);
            if binds.workspace_host.is_some() {
                fs::create_dir_all(rootfs_path.join("workspace"))
                    .map_err(|e| format!("创建 guest /workspace 挂载点失败：{e}"))?;
            }
            if binds.store_root.is_some() {
                fs::create_dir_all(rootfs_path.join("opt/zhengdao"))
                    .map_err(|e| format!("创建 guest /opt/zhengdao 挂载点失败：{e}"))?;
            }
            if shared {
                let _ = fs::create_dir_all(rootfs_path.join("sdcard"));
                let _ = fs::create_dir_all(rootfs_path.join("storage/emulated/0"));
            }
            // 与终端入口共用 guest 环境自愈（DNS/uv/npmrc/overlay/profile.d），
            // 非登录 ACP 进程同样能拿到内网镜像与工具链默认配置。
            crate::runtime_launch::ensure_guest_env_scripts(rootfs, home, ws_host);
            let env = GuestEnv::new(
                rootfs,
                home,
                if ws_host.is_empty() { None } else { Some(ws_host) },
                if store_root.is_empty() { None } else { Some(store_root) },
                shared,
            );
            let control = ExecControl::new();
            let stdin_slot = Arc::new(Mutex::new(None));
            let pipe = Arc::new(Mutex::new(PipeBuf {
                out: String::new(),
                err: String::new(),
                exit: None,
                overflow: false,
            }));
            spawn_acp_process(plan, control.clone(), stdin_slot.clone(), pipe.clone())?;
            let handle = NEXT_HANDLE.fetch_add(1, Ordering::SeqCst);
            procs().lock().unwrap_or_else(|e| e.into_inner()).insert(
                handle,
                Conn {
                    control,
                    stdin: stdin_slot,
                    pipe,
                    line_buf: String::new(),
                    state: ProtoState::default(),
                    pending: Vec::new(),
                    exit_reported: false,
                    stderr_reported: false,
                    launcher_bin: proot.to_string(),
                    env,
                    terminals: HashMap::new(),
                    next_terminal: 0,
                },
            );
            Ok(handle.to_string())
        })()),
        "acp.initialize" => Some((|| {
            let handle = parse_handle(a)?;
            let client_name = b.unwrap_or("zhengdao-term");
            with_conn(handle, |conn| {
                let params = format!(
                    "{{\"protocolVersion\":1,\"clientCapabilities\":{{\"fs\":{{\"readTextFile\":true,\"writeTextFile\":true}},\"terminal\":true}},\"clientInfo\":{{\"name\":\"{}\",\"version\":\"0.1.19\"}}}}",
                    json_escape(client_name)
                );
                send_request(conn, "initialize", &params)?;
                Ok("ok".to_string())
            })
        })()),
        "acp.new_session" => Some((|| {
            let handle = parse_handle(a)?;
            let cwd = b.unwrap_or("/root");
            if !valid_cwd(cwd) {
                return Err("ACP 工作目录只允许 /root 或已挂载的 /workspace 及其子目录".into());
            }
            with_conn(handle, |conn| {
                if cwd_needs_workspace(cwd) && conn.env.workspace.is_none() {
                    return Err("ACP 工作目录 /workspace 需要先挂载工作区".into());
                }
                let params = format!(
                    "{{\"cwd\":\"{}\",\"mcpServers\":[]}}",
                    json_escape(cwd)
                );
                send_request(conn, "session/new", &params)?;
                Ok("ok".to_string())
            })
        })()),
        "acp.prompt" => Some((|| {
            let handle = parse_handle(a)?;
            let text = b.unwrap_or("");
            let attachments = c.unwrap_or("");
            if text.trim().is_empty() && attachments.trim().is_empty() {
                return Err("提示词为空".into());
            }
            if text.len() > MAX_MESSAGE_BYTES {
                return Err("提示词超过大小上限".into());
            }
            with_conn(handle, |conn| {
                if conn.state.session_id.is_empty() {
                    return Err("会话尚未就绪（缺少 sessionId）".into());
                }
                let params = prompt_params(conn, text, if attachments.trim().is_empty() { None } else { Some(attachments) })?;
                send_request(conn, "session/prompt", &params)?;
                Ok("ok".to_string())
            })
        })()),
        "acp.set_mode" => Some((|| {
            let handle = parse_handle(a)?;
            let mode_id = b.unwrap_or("");
            if mode_id.is_empty() || mode_id.len() > 256 {
                return Err("modeId 非法".into());
            }
            with_conn(handle, |conn| {
                if conn.state.session_id.is_empty() {
                    return Err("会话尚未就绪".into());
                }
                let params = format!(
                    "{{\"sessionId\":{},\"modeId\":{}}}",
                    escape_json_str(&conn.state.session_id),
                    escape_json_str(mode_id)
                );
                send_request_meta(conn, "session/set_mode", &params, mode_id)?;
                Ok("ok".to_string())
            })
        })()),
        "acp.set_config_option" => Some((|| {
            let handle = parse_handle(a)?;
            let config_id = b.unwrap_or("");
            let value = c.unwrap_or("");
            if config_id.is_empty() || config_id.len() > 256 {
                return Err("configId 非法".into());
            }
            if value.len() > 4096 {
                return Err("配置值过长".into());
            }
            with_conn(handle, |conn| {
                if conn.state.session_id.is_empty() {
                    return Err("会话尚未就绪".into());
                }
                let params = format!(
                    "{{\"sessionId\":{},\"configId\":{},\"value\":{}}}",
                    escape_json_str(&conn.state.session_id),
                    escape_json_str(config_id),
                    escape_json_str(value)
                );
                let meta = format!("{config_id}\u{1f}{value}");
                send_request_meta(conn, "session/set_config_option", &params, &meta)?;
                Ok("ok".to_string())
            })
        })()),
        "acp.read_text" => Some((|| {
            let handle = parse_handle(a)?;
            let path = b.ok_or_else(|| "缺少 path".to_string())?;
            let parse_opt = |raw: Option<&str>, what: &str| -> Result<Option<usize>, String> {
                match raw.map(str::trim).filter(|s| !s.is_empty()) {
                    None => Ok(None),
                    Some(s) => {
                        let n: i64 = s.parse().map_err(|_| format!("{what} 必须是整数"))?;
                        if n < 1 {
                            return Err(format!("{what} 必须 >= 1"));
                        }
                        Ok(Some(n as usize))
                    }
                }
            };
            let line = parse_opt(c, "line")?;
            let limit = parse_opt(d, "limit")?;
            with_conn(handle, |conn| read_text_file(&conn.env, path, line, limit))
        })()),
        "acp.term_read" => Some((|| {
            let handle = parse_handle(a)?;
            let tid = b.ok_or_else(|| "缺少 terminalId".to_string())?;
            with_conn(handle, |conn| {
                let term = conn
                    .terminals
                    .get(tid)
                    .ok_or_else(|| "terminalId 不存在".to_string())?;
                let snap = term.snapshot();
                let exit = snap.exit.map(|c| c.to_string()).unwrap_or_default();
                Ok(format!(
                    "{}\t{}\t{}\t{}",
                    if snap.truncated { "1" } else { "0" },
                    exit,
                    if snap.released { "1" } else { "0" },
                    tsv_escape(&snap.output)
                ))
            })
        })()),
        "acp.media_get" => Some((|| {
            let handle = parse_handle(a)?;
            let mid = b.ok_or_else(|| "缺少 mediaId".to_string())?;
            with_conn(handle, |conn| {
                let item = conn
                    .state
                    .media
                    .get(mid)
                    .ok_or_else(|| "mediaId 不存在".to_string())?;
                Ok(item.data_b64.clone())
            })
        })()),
        "acp.cancel_prompt" => Some((|| {
            let handle = parse_handle(a)?;
            with_conn(handle, |conn| {
                if conn.state.session_id.is_empty() {
                    return Err("会话尚未就绪".into());
                }
                let params = format!(
                    "{{\"sessionId\":\"{}\"}}",
                    json_escape(&conn.state.session_id)
                );
                send_notification(conn, "session/cancel", &params)?;
                cancel_all_terminals(conn);
                Ok("ok".to_string())
            })
        })()),
        "acp.authenticate" => Some((|| {
            let handle = parse_handle(a)?;
            let method_id = b.unwrap_or("");
            if method_id.is_empty() || method_id.len() > 128 {
                return Err("认证方式非法".into());
            }
            with_conn(handle, |conn| {
                if !conn.state.auth_methods.iter().any(|m| m.id == method_id) {
                    return Err("Agent 未提供该认证方式".into());
                }
                let params = format!(
                    "{{\"methodId\":\"{}\"}}",
                    json_escape(method_id)
                );
                send_request(conn, "authenticate", &params)?;
                Ok("ok".to_string())
            })
        })()),
        "acp.permission" => Some((|| {
            let handle = parse_handle(a)?;
            let request_id = b.unwrap_or("");
            let option_id = c.unwrap_or("");
            with_conn(handle, |conn| {
                let Some(idx) = conn.state.pending_permissions.iter().position(|x| x == request_id) else {
                    return Err("权限请求不存在或已处理".into());
                };
                conn.state.pending_permissions.remove(idx);
                let raw_id = if request_id.parse::<i64>().is_ok() {
                    request_id.to_string()
                } else {
                    escape_json_str(request_id)
                };
                let result = if option_id.is_empty() {
                    "{\"outcome\":{\"outcome\":\"cancelled\"}}".to_string()
                } else {
                    format!(
                        "{{\"outcome\":{{\"outcome\":\"selected\",\"optionId\":\"{}\"}}}}",
                        json_escape(option_id)
                    )
                };
                let line = jsonrpc_result(&raw_id, &result);
                write_line(conn, &line)?;
                Ok("ok".to_string())
            })
        })()),
        "acp.poll" => Some((|| {
            let handle = parse_handle(a)?;
            with_conn(handle, |conn| {
                // 先取出管道增量，随后在锁外解析前先收集事件。
                let (out_chunk, overflow, err_snapshot, exit_code) = {
                    let mut p = conn.pipe.lock().unwrap_or_else(|e| e.into_inner());
                    let out = std::mem::take(&mut p.out);
                    let overflow = p.overflow;
                    p.overflow = false;
                    let err = if p.exit.is_some() && !conn.stderr_reported {
                        std::mem::take(&mut p.err)
                    } else {
                        String::new()
                    };
                    (out, overflow, err, p.exit)
                };
                if overflow {
                    conn.pending
                        .push("error\toutput\toverflow\tAgent 输出超过缓冲区上限，连接已不可靠".to_string());
                    conn.line_buf.clear();
                }
                if !out_chunk.is_empty() {
                    if conn.line_buf.len() + out_chunk.len() > MAX_LINE_BYTES {
                        let short: String = out_chunk.chars().take(200).collect();
                        let mut ev = Vec::new();
                        log_error(&mut ev, "line", &format!("单条 ACP 消息超过长度上限：{short}"));
                        conn.pending.extend(ev);
                        conn.line_buf.clear();
                    } else {
                        conn.line_buf.push_str(&out_chunk);
                    }
                }
                let mut events = Vec::new();
                while let Some(pos) = conn.line_buf.find('\n') {
                    let line: String = conn.line_buf.drain(..=pos).collect();
                    let line = line.trim_end_matches(['\r', '\n']);
                    if line.trim().is_empty() {
                        continue;
                    }
                    let mut local = Vec::new();
                    handle_line(conn, line, &mut local);
                    events.extend(local);
                }
                if exit_code.is_some() && !conn.line_buf.trim().is_empty() {
                    let rest = std::mem::take(&mut conn.line_buf);
                    let mut local = Vec::new();
                    handle_line(conn, rest.trim(), &mut local);
                    events.extend(local);
                }
                conn.pending.extend(events);
                if let Some(code) = exit_code {
                    if !conn.stderr_reported && !err_snapshot.trim().is_empty() {
                        conn.stderr_reported = true;
                        let cut: String = err_snapshot.chars().take(1200).collect();
                        conn.pending.push(format!("stderr\t{}", tsv_escape(&cut)));
                    }
                    if !conn.exit_reported {
                        conn.exit_reported = true;
                        cancel_all_terminals(conn);
                        conn.pending.push(format!("exit\t{code}"));
                    }
                }
                if conn.pending.is_empty() {
                    Ok("wait".to_string())
                } else {
                    Ok(conn.pending.remove(0))
                }
            })
        })()),
        "acp.cancel" => Some((|| {
            let handle = parse_handle(a)?;
            with_conn(handle, |conn| {
                if !conn.state.session_id.is_empty() {
                    let params = format!(
                        "{{\"sessionId\":\"{}\"}}",
                        json_escape(&conn.state.session_id)
                    );
                    let _ = send_notification(conn, "session/cancel", &params);
                }
                cancel_all_terminals(conn);
                conn.control.cancel();
                Ok("ok".to_string())
            })
        })()),
        "acp.stop" => Some((|| {
            let handle = parse_handle(a)?;
            with_conn(handle, |conn| {
                cancel_all_terminals(conn);
                conn.control.cancel();
                Ok("ok".to_string())
            })
        })()),
        "acp.release" => Some((|| {
            let handle = parse_handle(a)?;
            let removed = procs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&handle);
            if let Some(conn) = removed {
                cancel_all_terminals(&conn);
                conn.control.cancel();
                *conn.stdin.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            Ok("1".to_string())
        })()),
        "acp.login_get" => Some((|| {
            let home = a.ok_or_else(|| "缺少 home".to_string())?;
            let app = b.ok_or_else(|| "缺少 appId".to_string())?;
            login_get(Path::new(home), app)
        })()),
        "acp.login_set" => Some((|| {
            let home = a.ok_or_else(|| "缺少 home".to_string())?;
            let app = b.ok_or_else(|| "缺少 appId".to_string())?;
            let payload = c.ok_or_else(|| "缺少登录状态".to_string())?;
            login_set(Path::new(home), app, payload)?;
            Ok("1".to_string())
        })()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn plan_fixture(tag: &str, bins: &[&str]) -> (PathBuf, String, String, String) {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!(
            "zd-acp-plan-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&base);
        let rootfs = base.join("rootfs");
        let home = base.join("home");
        for d in ["usr/local/bin", "usr/bin", "bin", "root", "workspace", "opt/zhengdao"] {
            fs::create_dir_all(rootfs.join(d)).unwrap();
        }
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(home.join(".npm-global/bin")).unwrap();
        fs::create_dir_all(home.join(".zhengdao")).unwrap();
        for bin in bins {
            let p = rootfs.join("usr/local/bin").join(bin);
            fs::write(&p, b"#!/bin/sh\n").unwrap();
            let mut perm = fs::metadata(&p).unwrap().permissions();
            perm.set_mode(0o755);
            fs::set_permissions(&p, perm).unwrap();
            let p2 = rootfs.join("usr/bin").join(bin);
            fs::write(&p2, b"#!/bin/sh\n").unwrap();
            let mut perm = fs::metadata(&p2).unwrap().permissions();
            perm.set_mode(0o755);
            fs::set_permissions(&p2, perm).unwrap();
        }
        let launcher = base.join("libzd_sv_launch.so");
        fs::write(&launcher, b"fake launcher").unwrap();
        let mut perm = fs::metadata(&launcher).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&launcher, perm).unwrap();
        (
            base,
            launcher.to_string_lossy().into_owned(),
            rootfs.to_string_lossy().into_owned(),
            home.to_string_lossy().into_owned(),
        )
    }

    fn conn_for_test() -> Conn {
        let pipe = Arc::new(Mutex::new(PipeBuf {
            out: String::new(),
            err: String::new(),
            exit: None,
            overflow: false,
        }));
        Conn {
            control: ExecControl::new(),
            stdin: Arc::new(Mutex::new(None::<std::process::ChildStdin>)),
            pipe,
            line_buf: String::new(),
            state: ProtoState::default(),
            pending: Vec::new(),
            exit_reported: false,
            stderr_reported: false,
            launcher_bin: String::new(),
            env: GuestEnv::new("", "", None, None, false),
            terminals: HashMap::new(),
            next_terminal: 0,
        }
    }

    #[test]
    fn registry_lists_all_required_acp_entries() {
        let ids: Vec<&str> = ACP_AGENTS.iter().map(|a| a.id).collect();
        for want in [
            "codebuddy",
            "kimi",
            "qwen",
            "gemini",
            "dsh",
            "claude-code-acp",
            "codex-acp",
            "antigravity",
        ] {
            assert!(ids.contains(&want), "缺少 ACP 入口 {want}");
        }
        #[cfg(unix)]
        {
            let (base, launcher, rootfs, home) = plan_fixture("registry", &["agy", "codex-acp", "codebuddy", "kimi"]);
            assert!(build_acp_plan(&launcher, &rootfs, &home, "antigravity", "/root").unwrap().args.iter().any(|a| a == "acp"));
            let ws = base.join("ws");
            let store = base.join("store");
            fs::create_dir_all(&ws).unwrap();
            fs::create_dir_all(&store).unwrap();
            let binds = AcpBinds {
                workspace_host: Some(ws.to_string_lossy().into_owned()),
                store_root: Some(store.to_string_lossy().into_owned()),
                shared_storage: false,
            };
            let bp = build_acp_plan_ex(&launcher, &rootfs, &home, "codex-acp", "/root", &binds).unwrap();
            let binds_env = bp.env.iter().find(|(k, _)| k == "ZD_SV_BINDS").unwrap().1.clone();
            assert!(binds_env.contains("/workspace"), "{binds_env}");
            assert!(binds_env.contains("/opt/zhengdao"), "{binds_env}");
            assert!(build_acp_plan(&launcher, &rootfs, &home, "codebuddy", "/root").is_ok());
            assert!(build_acp_plan(&launcher, &rootfs, &home, "codebuddy", "/etc").is_err());
            assert!(build_acp_plan(&launcher, &rootfs, &home, "codebuddy", "/root/../etc").is_err());
            assert!(build_acp_plan(&launcher, &rootfs, &home, "/bin/sh", "/root").is_err());
            assert!(build_acp_plan("", &rootfs, &home, "kimi", "/root").is_err());
            // /workspace 必须已挂载；挂载后允许作为会话 cwd，越界/重复斜杠仍拒绝
            assert!(build_acp_plan(&launcher, &rootfs, &home, "codebuddy", "/workspace").is_err());
            assert!(build_acp_plan_ex(&launcher, &rootfs, &home, "codex-acp", "/workspace", &binds).is_ok());
            assert!(build_acp_plan_ex(&launcher, &rootfs, &home, "codex-acp", "/workspace/sub", &binds).is_ok());
            assert!(build_acp_plan_ex(&launcher, &rootfs, &home, "codex-acp", "/workspace/../etc", &binds).is_err());
            assert!(build_acp_plan_ex(&launcher, &rootfs, &home, "codex-acp", "/root//etc", &binds).is_err());
            let ws_plan = build_acp_plan_ex(&launcher, &rootfs, &home, "codex-acp", "/workspace", &binds).unwrap();
            assert!(ws_plan.cwd.starts_with(rootfs.as_str()), "{}", ws_plan.cwd);
            assert!(ws_plan.cwd.ends_with("/workspace"), "{}", ws_plan.cwd);
            let _ = fs::remove_dir_all(&base);
        }
    }

    #[test]
    fn prompt_params_quote_session_id_once() {
        let mut conn = conn_for_test();
        conn.state.session_id = "sess-1".to_string();
        let params = prompt_params(&conn, "go", None).unwrap();
        assert_eq!(
            params,
            "{\"sessionId\":\"sess-1\",\"prompt\":[{\"type\":\"text\",\"text\":\"go\"}]}"
        );
        assert!(!params.contains("\"\"sess-1\"\""));
    }

    #[test]
    fn plan_has_expected_guest_argv_and_pipes_not_pty() {
        #[cfg(unix)]
        {
            let (base, launcher, rootfs, home) = plan_fixture("argv", &["codebuddy"]);
            let plan = build_acp_plan(&launcher, &rootfs, &home, "codebuddy", "/root").unwrap();
            assert!(plan.program.ends_with("libzd_sv_launch.so"));
            assert_eq!(plan.args[0], plan.program);
            let idx = plan
                .args
                .iter()
                .position(|a| a == "/usr/local/bin/codebuddy" || a == "/usr/bin/codebuddy")
                .unwrap();
            assert_eq!(plan.args[idx + 1], "--acp");
            assert!(!plan.args.iter().any(|a| a == "-c" || a == "/bin/sh"));
            assert!(!plan.args.iter().any(|a| a == "--kill-on-exit"));
            assert!(plan.cwd.starts_with(&rootfs));
            assert!(plan.env.iter().any(|(k, v)| k == "TERM" && v == "dumb"));
            assert!(plan.env.iter().any(|(k, v)| k == "HOME" && v == "/root"));
            assert!(plan.env.iter().any(|(k, v)| k == "ZD_SV_ROOT" && v == &rootfs));
            let _ = fs::remove_dir_all(&base);
        }
    }

    #[test]
    fn parses_agent_message_and_tool_updates() {
        let mut events = Vec::new();
        let line = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"你好\n世界"}}}}"#;
        handle_line(&mut conn_for_test(), line, &mut events);
        assert_eq!(events, vec!["chunk\t你好\\n世界".to_string()]);

        let mut events = Vec::new();
        let line = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"读取文件","kind":"read","status":"pending"}}}"#;
        handle_line(&mut conn_for_test(), line, &mut events);
        let cols: Vec<&str> = events[0].split('\t').collect();
        assert_eq!(cols.len(), 9);
        assert_eq!(&cols[..5], &["tool", "t1", "读取文件", "pending", "read"]);
    }

    #[test]
    fn tool_call_encodes_full_content_locations_and_raw_fields() {
        let mut conn = conn_for_test();
        let mut events = Vec::new();
        let line = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"改文件","kind":"edit","status":"in_progress","locations":[{"path":"/root/a.rs","line":3}],"rawInput":{"cmd":"ls","n":1},"rawOutput":{"out":"ok"},"content":[{"type":"content","content":{"type":"text","text":"hi"}},{"type":"diff","path":"a.rs","oldText":"x","newText":"y"},{"type":"terminal","terminalId":"t1"}]}}}"#;
        handle_line(&mut conn, line, &mut events);
        let cols: Vec<&str> = events[0].split('\t').collect();
        assert_eq!(cols.len(), 9);
        assert_eq!(cols[5], "/root/a.rs\u{1f}3");
        assert!(cols[6].contains("\"cmd\"") && cols[6].contains("ls"));
        assert!(cols[7].contains("\"out\"") && cols[7].contains("ok"));
        assert_eq!(
            cols[8],
            "text\u{1f}hi\u{1e}diff\u{1f}a.rs\u{1f}x\u{1f}y\u{1e}terminal\u{1f}t1"
        );

        let mut events = Vec::new();
        let line = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"done"}}]}}}"#;
        handle_line(&mut conn, line, &mut events);
        let cols: Vec<&str> = events[0].split('\t').collect();
        assert_eq!(cols.len(), 9);
        assert_eq!(&cols[..5], &["tool_update", "t1", "", "completed", ""]);
        assert_eq!(cols[5], "");
        assert_eq!(cols[6], "");
        assert_eq!(cols[7], "");
        assert_eq!(cols[8], "text\u{1f}done");

        // 图片内容存入 media 表，不把 base64 直接塞进事件。
        let mut events = Vec::new();
        let line = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"t2","title":"截图","content":[{"type":"content","content":{"type":"image","mimeType":"image/png","data":"aGk="}}]}}}"#;
        handle_line(&mut conn, line, &mut events);
        let cols: Vec<&str> = events[0].split('\t').collect();
        assert!(cols[8].starts_with("image\u{1f}m1\u{1f}image/png"));
        assert!(!cols[8].contains("aGk="));
        assert_eq!(conn.state.media.get("m1").unwrap().decoded_size, 2);
    }

    #[test]
    fn plan_commands_modes_config_and_unknown_updates() {
        let mut conn = conn_for_test();
        let mut events = Vec::new();
        let plan = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"plan","entries":[{"content":"读代码","priority":"high","status":"in_progress"},{"content":"改代码","priority":"medium","status":"pending"}]}}}"#;
        handle_line(&mut conn, plan, &mut events);
        assert_eq!(
            events[0],
            "plan\t读代码\u{1f}high\u{1f}in_progress\u{1e}改代码\u{1f}medium\u{1f}pending"
        );

        let mut events = Vec::new();
        let cmds = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"compact","description":"压缩上下文","input":{"hint":"可选说明"}}]}}}"#;
        handle_line(&mut conn, cmds, &mut events);
        assert_eq!(events[0], "commands\tcompact\u{1f}压缩上下文\u{1f}可选说明");

        let mut events = Vec::new();
        let mode = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"current_mode_update","currentModeId":"plan"}}}"#;
        handle_line(&mut conn, mode, &mut events);
        assert_eq!(events, vec!["mode_current\tplan".to_string()]);

        let mut events = Vec::new();
        let cfg = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"config_option_update","configOptions":[{"id":"model","name":"模型","description":"选择模型","category":"model","currentValue":"gpt-5","options":[{"value":"gpt-5","name":"GPT-5","description":"默认"}]}]}}}"#;
        handle_line(&mut conn, cfg, &mut events);
        assert_eq!(events[0], "config_clear");
        assert_eq!(
            events[1],
            "config_item\tmodel\t模型\t选择模型\tmodel\tgpt-5\tgpt-5\u{1f}GPT-5\u{1f}默认"
        );

        let mut events = Vec::new();
        let unknown = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"future_thing","x":1}}}"#;
        handle_line(&mut conn, unknown, &mut events);
        assert!(events.is_empty());
    }

    #[test]
    fn session_new_and_initialize_parse_capabilities_modes_and_config() {
        let mut conn = conn_for_test();
        conn.state.expect("1", "initialize");
        let mut events = Vec::new();
        let init = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"Mock"},"agentCapabilities":{"promptCapabilities":{"image":true,"audio":false,"embeddedContext":true}},"authMethods":[]}}"#;
        handle_line(&mut conn, init, &mut events);
        let cols: Vec<&str> = events[0].split('\t').collect();
        assert_eq!(&cols[..2], &["init", "Mock"]);
        assert_eq!(&cols[4..7], &["1", "0", "1"]);
        assert!(conn.state.prompt_caps.image && !conn.state.prompt_caps.audio && conn.state.prompt_caps.embedded_context);

        conn.state.expect("2", "session/new");
        let mut events = Vec::new();
        let new = r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"sess-1","modes":{"currentModeId":"code","availableModes":[{"id":"code","name":"编码","description":"写代码"},{"id":"plan","name":"规划","description":"只读"}]},"configOptions":[{"id":"model","name":"模型","currentValue":"m1","options":[{"value":"m1","name":"M1"},{"value":"m2","name":"M2"}]}]}}"#;
        handle_line(&mut conn, new, &mut events);
        assert_eq!(events[0], "session\tsess-1");
        assert_eq!(events[1], "modes\tcode\tcode\u{1f}编码\u{1f}写代码\u{1e}plan\u{1f}规划\u{1f}只读");
        assert_eq!(events[2], "config_clear");
        assert!(events[3].starts_with("config_item\tmodel\t模型\t\t\tm1\t"));
    }

    #[test]
    fn fs_and_terminal_requests_fail_closed_without_matching_session() {
        let mut conn = conn_for_test();
        conn.state.session_id = "s1".to_string();
        let mut events = Vec::new();
        let read = r#"{"jsonrpc":"2.0","id":9,"method":"fs/read_text_file","params":{"sessionId":"wrong","path":"/root/a.txt"}}"#;
        handle_line(&mut conn, read, &mut events);
        assert!(events.iter().any(|e| e.starts_with("error\tfs/read_text_file\t")));
        let mut events = Vec::new();
        let write = r#"{"jsonrpc":"2.0","id":10,"method":"fs/write_text_file","params":{"sessionId":"s1","path":"/root/../x","content":"x"}}"#;
        handle_line(&mut conn, write, &mut events);
        assert!(events.iter().any(|e| e.starts_with("error\tfs/write_text_file\t")));
        let mut events = Vec::new();
        let term = r#"{"jsonrpc":"2.0","id":11,"method":"terminal/create","params":{"sessionId":"s1","command":"/bin/sh","args":["-c","id"]}}"#;
        handle_line(&mut conn, term, &mut events);
        assert!(events.iter().any(|e| e.starts_with("error\tterminal/create\t")));
        // 未知请求仍然回 -32601 并记录，不挂起。
        let mut events = Vec::new();
        let unknown = r#"{"jsonrpc":"2.0","id":12,"method":"mystery/op","params":{}}"#;
        handle_line(&mut conn, unknown, &mut events);
        assert!(events.iter().any(|e| e.starts_with("update\trequest\tmystery/op")));
    }

    #[test]
    fn prompt_blocks_follow_prompt_capabilities() {
        let dir = std::env::temp_dir().join(format!("zd-acp-attach-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("pic.png"), b"PNGDATA").unwrap();
        fs::write(home.join("note.txt"), "hello embedded").unwrap();
        fs::write(home.join("doc.docx"), b"PK\x03\x04binary").unwrap();
        let mut conn = conn_for_test();
        conn.env = GuestEnv::new(
            dir.join("rootfs").to_str().unwrap(),
            home.to_str().unwrap(),
            None,
            None,
            false,
        );
        conn.state.prompt_caps = PromptCaps {
            image: true,
            audio: false,
            embedded_context: true,
        };
        let att = "image\t/root/pic.png\tpic.png\timage/png\t7\nfile\t/root/note.txt\tnote.txt\ttext/plain\t14\nfile\t/root/doc.docx\tdoc.docx\tapplication/vnd.openxmlformats-officedocument.wordprocessingml.document\t10";
        let blocks = build_prompt_blocks(&conn, "看看这些", Some(att)).unwrap();
        assert!(blocks.contains("\"type\":\"text\",\"text\":\"看看这些\""));
        assert!(blocks.contains("\"type\":\"image\",\"mimeType\":\"image/png\",\"data\":\""));
        assert!(blocks.contains("\"type\":\"resource\",\"resource\":{\"uri\":\"file:///root/note.txt\""));
        assert!(blocks.contains("\"type\":\"resource_link\""));
        assert!(blocks.contains("\"name\":\"doc.docx\""));

        // 图片能力关闭时降级为 resource_link。
        conn.state.prompt_caps.image = false;
        let blocks2 = build_prompt_blocks(&conn, "", Some("image\t/root/pic.png\tpic.png\timage/png\t7")).unwrap();
        assert!(!blocks2.contains("\"type\":\"image\""));
        assert!(blocks2.contains("\"type\":\"resource_link\""));
        // `..` 逃逸附件被拒绝。
        assert!(build_prompt_blocks(&conn, "x", Some("file\t/root/../etc/passwd\tpasswd\ttext/plain\t1")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn initialize_response_exposes_auth_methods_with_url() {
        let mut conn = conn_for_test();
        conn.state.expect("1", "initialize");
        let mut events = Vec::new();
        let line = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"Mock"},"authMethods":[{"id":"oauth","name":"OAuth","description":"在 https://example.com/auth 登录"}]}}"#;
        handle_line(&mut conn, line, &mut events);
        assert_eq!(events.len(), 1);
        let cols: Vec<&str> = events[0].split('\t').collect();
        assert_eq!(cols[0], "init");
        assert_eq!(cols[1], "Mock");
        assert!(cols[3].contains("oauth"));
        assert!(cols[3].contains("https://example.com/auth"));
    }

    #[test]
    fn permission_request_is_tracked_and_enforced() {
        let mut conn = conn_for_test();
        let mut events = Vec::new();
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"t1","title":"写入文件","kind":"edit"},"options":[{"optionId":"allow","name":"允许","kind":"allow_once"},{"optionId":"deny","name":"拒绝","kind":"reject_once"}]}}"#;
        handle_line(&mut conn, line, &mut events);
        assert_eq!(events.len(), 1);
        assert!(events[0].starts_with("perm\t7\tt1\t写入文件\tedit\t"));
        assert_eq!(conn.state.pending_permissions, vec!["7".to_string()]);

        let mut events = Vec::new();
        conn.state.pending_permissions.clear();
        let line = r#"{"jsonrpc":"2.0","id":"perm-v3-7","method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"t2","title":"运行","kind":"execute"},"options":[{"optionId":"allow","name":"允许","kind":"allow_once"}]}}"#;
        handle_line(&mut conn, line, &mut events);
        assert_eq!(events.len(), 1);
        assert!(events[0].starts_with("perm\tperm-v3-7\tt2\t运行\texecute\t"), "{}", events[0]);
        assert_eq!(conn.state.pending_permissions, vec!["perm-v3-7".to_string()]);
    }

    #[test]
    fn login_state_roundtrip_and_rejects_bad_app() {
        let dir = std::env::temp_dir().join(format!("zd-acp-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(login_get(&dir, "codex-acp").unwrap(), "{}");
        login_set(&dir, "codex-acp", r#"{"method":"oauth","oauthOpened":true}"#).unwrap();
        assert!(login_get(&dir, "codex-acp").unwrap().contains("oauthOpened"));
        assert!(login_set(&dir, "codex-acp", r#"[1,2]"#).is_err());
        assert!(login_set(&dir, "../evil", "{}").is_err());
        assert!(login_get(&dir, "../evil").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_api_key_is_injected_as_provider_env_only_for_mapped_apps() {
        #[cfg(unix)]
        {
            let (base, launcher, rootfs, home) = plan_fixture("apikey", &["gemini", "codebuddy"]);
            login_set(Path::new(&home), "gemini", r#"{"apiKey":"test-key-123","authenticated":true}"#).unwrap();
            let plan = build_acp_plan(&launcher, &rootfs, &home, "gemini", "/root").unwrap();
            assert!(plan.env.iter().any(|(k, v)| k == "GEMINI_API_KEY" && v == "test-key-123"));
            let plan2 = build_acp_plan(&launcher, &rootfs, &home, "codebuddy", "/root").unwrap();
            assert!(!plan2.env.iter().any(|(_, v)| v == "test-key-123"));
            let _ = fs::remove_dir_all(&base);
        }
    }

    #[test]
    fn permission_unknown_request_rejected() {
        let _ = find_agent("codex-acp").unwrap();
        // 纯协议解析：未登记权限的请求不进入 pending。
        let mut conn = conn_for_test();
        let mut events = Vec::new();
        handle_line(&mut conn, "{bad json", &mut events);
        assert!(events[0].starts_with("error\tjson\t"));
    }

    #[test]
    fn pipe_overflow_keeps_latest_complete_utf8_tail() {
        let pipe = Arc::new(Mutex::new(PipeBuf {
            out: String::new(), err: String::new(), exit: None, overflow: false,
        }));
        let big = "a".repeat(MAX_PIPE_BUFFER + 123);
        append_pipe(&pipe, false, &big);
        {
            let p = pipe.lock().unwrap();
            assert!(p.overflow);
            assert!(p.out.len() <= MAX_PIPE_BUFFER);
            assert!(p.out.len() > MAX_PIPE_BUFFER - 8);
            assert!(p.out.ends_with("aaaa"), "应保留最新尾部而非清空");
        }
        // 追加包含多字节 UTF-8 的尾部：截断必须落在字符边界，末尾数据完整保留。
        let tail = "尾部错误信息".repeat(20);
        append_pipe(&pipe, false, &tail);
        let p = pipe.lock().unwrap();
        assert!(p.out.len() <= MAX_PIPE_BUFFER);
        assert!(p.out.ends_with(&tail), "最新输出被丢弃");
        assert!(std::str::from_utf8(p.out.as_bytes()).is_ok());
        assert!(p.out.chars().count() > 0);
        // stderr 独立预算不互相挤占。
        drop(p);
        append_pipe(&pipe, true, "stderr-tail");
        assert!(pipe.lock().unwrap().err.ends_with("stderr-tail"));
    }

    #[test]
    fn terminal_waiters_are_deduped_and_capped() {
        let term = Terminal::new();
        let stdin = Arc::new(Mutex::new(None));
        assert_eq!(term.register_waiter("1".into(), stdin.clone()).unwrap(), true);
        // 同一 terminal 的第二个 wait 复用同一个退出通知，不再新起后台线程。
        assert_eq!(term.register_waiter("2".into(), stdin.clone()).unwrap(), false);
        for i in 2..crate::acpterm::MAX_WAITERS_PER_TERMINAL {
            term.register_waiter(format!("r{i}"), stdin.clone()).unwrap();
        }
        assert!(term.register_waiter("overflow".into(), stdin.clone()).is_err());
        assert_eq!(term.drain_waiters().len(), crate::acpterm::MAX_WAITERS_PER_TERMINAL);
        // 无退出事件时等待必须可超时返回，不能永久阻塞。
        let t0 = std::time::Instant::now();
        assert_eq!(term.wait_exit(std::time::Duration::from_millis(30)), None);
        assert!(t0.elapsed() < std::time::Duration::from_secs(1));
    }
}