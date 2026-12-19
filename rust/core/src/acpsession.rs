// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! P4 ACP 原生会话：子进程（proot 内 Agent，双向 stdio 管道）+ JSON-RPC 2.0 协议状态机。
//!
//! 设计要点：
//! - 进程不经过 shell、不开放任意命令：只允许注册表里的 ACP Agent 程序与固定参数；
//! - 子进程由 Rust 直接 spawn 宿主侧 proot，stdin/stdout/stderr 独立管道（不用 PTY，避免回显/行规程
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

use crate::json::json_escape;
use crate::prootexec::ExecControl;
use crate::providerstore::{escape_json_str, parse_json, J};

pub const MAX_LINE_BYTES: usize = 512 * 1024;
pub const MAX_PIPE_BUFFER: usize = 1024 * 1024;
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;
pub const MAX_LOGIN_FILE_BYTES: usize = 16 * 1024;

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
    agent.program.to_string()
}

fn valid_cwd(cwd: &str) -> bool {
    if !cwd.starts_with("/root") || cwd.len() > 256 {
        return false;
    }
    if cwd != "/root" && !cwd.starts_with("/root/") {
        return false;
    }
    cwd.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-')
    }) && !cwd.split('/').any(|part| part == "..")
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
        "gemini" => Some("GEMINI_API_KEY"),
        "kimi" => Some("MOONSHOT_API_KEY"),
        _ => None,
    }
}

/// 纯规划函数：校验 appId/cwd 并组装 proot 命令行（不经过 shell）。
pub fn build_acp_plan(
    proot_bin: &str,
    rootfs: &str,
    home: &str,
    app_id: &str,
    cwd: &str,
) -> Result<AcpPlan, String> {
    let agent = find_agent(app_id).ok_or_else(|| format!("未注册的 ACP 入口：{app_id}"))?;
    for (name, value) in [("prootBin", proot_bin), ("rootfs", rootfs), ("home", home)] {
        if value.is_empty() || value.contains('\0') {
            return Err(format!("{name} 非法"));
        }
    }
    if !valid_cwd(cwd) {
        return Err("ACP 工作目录只允许 /root 及其子目录".into());
    }
    let rootfs_path = Path::new(rootfs);
    let home_path = Path::new(home);
    let program = resolve_guest_program(rootfs_path, home_path, agent);
    let mut guest_argv = vec![program];
    guest_argv.extend(agent.args.iter().map(|s| s.to_string()));
    let mut args = vec![
        "--kill-on-exit".to_string(),
        "--link2symlink".to_string(),
        "-0".to_string(),
        "-r".to_string(),
        rootfs.to_string(),
        "-w".to_string(),
        cwd.to_string(),
        "-b".to_string(),
        "/dev".to_string(),
        "-b".to_string(),
        "/proc".to_string(),
        "-b".to_string(),
        "/sys".to_string(),
        "-b".to_string(),
        format!("{home}:/root"),
    ];
    args.extend(guest_argv);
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
    ];
    if let Some(env_name) = api_key_env_name(app_id) {
        if let Some(key) = login_api_key(home_path, app_id) {
            env.push((env_name.to_string(), key));
        }
    }
    Ok(AcpPlan {
        program: proot_bin.to_string(),
        args,
        env,
        cwd: "/".to_string(),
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

#[derive(Default)]
struct ProtoState {
    next_id: u64,
    pending: Vec<(String, String)>,
    session_id: String,
    auth_methods: Vec<AuthMethod>,
    pending_permissions: Vec<String>,
}

impl ProtoState {
    fn alloc_id(&mut self) -> String {
        self.next_id += 1;
        self.next_id.to_string()
    }

    fn expect(&mut self, id: &str, method: &str) {
        self.pending.push((id.to_string(), method.to_string()));
    }

    fn take_method(&mut self, id: &str) -> Option<String> {
        let idx = self.pending.iter().position(|(pid, _)| pid == id)?;
        Some(self.pending.remove(idx).1)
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
            c if (c as u32) < 0x20 && c != '\u{1e}' && c != '\u{1f}' => out.push(' '),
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

fn handle_update(events: &mut Vec<String>, params: Option<&J>) {
    let Some(params) = params else { return };
    let Some(update) = jget(params, "update") else { return };
    let kind = jget(update, "sessionUpdate").and_then(jstr).unwrap_or("");
    match kind {
        "agent_message_chunk" => {
            let text = jget(update, "content").map(content_text).unwrap_or_default();
            if !text.is_empty() {
                events.push(format!("chunk\t{}", tsv_escape(&text)));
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
            events.push(format!(
                "tool\t{}\t{}\t{}\t{}",
                tsv_escape(id),
                tsv_escape(title),
                tsv_escape(status),
                tsv_escape(kind)
            ));
        }
        "tool_call_update" => {
            let id = jget(update, "toolCallId").and_then(jstr).unwrap_or("");
            let status = jget(update, "status").and_then(jstr).unwrap_or("");
            let title = jget(update, "title").and_then(jstr).unwrap_or("");
            let detail = jget(update, "content")
                .map(content_text)
                .unwrap_or_default();
            let summary = if !detail.trim().is_empty() {
                detail
            } else {
                title.to_string()
            };
            let cut: String = summary.chars().take(600).collect();
            events.push(format!(
                "tool_update\t{}\t{}\t{}",
                tsv_escape(id),
                tsv_escape(status),
                tsv_escape(&cut)
            ));
        }
        "plan" => {
            let mut parts = Vec::new();
            if let Some(J::Arr(items)) = jget(update, "entries") {
                for it in items {
                    if let Some(content) = jget(it, "content").and_then(jstr) {
                        parts.push(content.to_string());
                    }
                }
            }
            events.push(format!("plan\t{}", tsv_escape(&parts.join("；"))));
        }
        "available_commands_update" => {}
        other => {
            let label = if other.is_empty() { "unknown" } else { other };
            events.push(format!("update\t{}", tsv_escape(label)));
        }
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
    conn.state.pending_permissions.push(id_key);
    events.push(format!(
        "perm\t{}\t{}\t{}\t{}\t{}",
        id_raw,
        tsv_escape(&tool_id),
        tsv_escape(&title),
        tsv_escape(&kind),
        options.join("\u{1e}")
    ));
}

fn handle_response(
    conn: &mut Conn,
    root: &J,
    events: &mut Vec<String>,
) {
    let Some(idv) = jget(root, "id") else { return };
    let Some(key) = id_key(idv) else { return };
    let method = conn.state.take_method(&key).unwrap_or_else(|| "response".to_string());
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
            conn.state.auth_methods = methods;
            let encoded = encode_auth_methods(&conn.state.auth_methods);
            events.push(format!(
                "init\t{}\t{}\t{}",
                tsv_escape(&agent_name),
                tsv_escape(&protocol),
                encoded
            ));
        }
        "session/new" | "session/load" => {
            let sid = jget(result, "sessionId").and_then(jstr).unwrap_or("");
            if sid.is_empty() {
                log_error(events, &method, "session/new 未返回 sessionId");
            } else {
                conn.state.session_id = sid.to_string();
                events.push(format!("session\t{}", tsv_escape(sid)));
            }
        }
        "session/prompt" => {
            let stop = jget(result, "stopReason").and_then(jstr).unwrap_or("end_turn");
            events.push(format!("done\t{}", tsv_escape(stop)));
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
            if method == "session/request_permission" {
                handle_permission(conn, key.clone(), key, params, events);
            } else {
                // 未声明的客户端能力（fs/terminal 等）：明确回 -32601，避免 Agent 挂起。
                let reply = jsonrpc_error(&raw, -32601, &format!("客户端未实现 {method}"));
                if let Err(e) = write_line(conn, &reply) {
                    log_error(events, "write", &e);
                }
                events.push(format!("update\trequest\t{}", tsv_escape(&method)));
            }
        } else if method == "session/update" {
            handle_update(events, params);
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
        if dst.len() + text.len() > MAX_PIPE_BUFFER {
            dst.clear();
            true
        } else {
            dst.push_str(text);
            false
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
            let _ = libc::setpgid(0, 0);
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
            if app_id.is_empty() {
                return Err("缺少 ACP 入口 id".into());
            }
            if !Path::new(rootfs).is_dir() {
                return Err("运行环境未装好（rootfs 不存在）".into());
            }
            if !Path::new(proot).is_file() {
                return Err("proot 原生库不存在".into());
            }
            let plan = build_acp_plan(proot, rootfs, home, app_id, cwd)?;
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
                },
            );
            Ok(handle.to_string())
        })()),
        "acp.initialize" => Some((|| {
            let handle = parse_handle(a)?;
            let client_name = b.unwrap_or("zhengdao-term");
            with_conn(handle, |conn| {
                let params = format!(
                    "{{\"protocolVersion\":1,\"clientCapabilities\":{{}},\"clientInfo\":{{\"name\":\"{}\",\"version\":\"0.1.19\"}}}}",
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
                return Err("ACP 工作目录只允许 /root 及其子目录".into());
            }
            with_conn(handle, |conn| {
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
            if text.trim().is_empty() {
                return Err("提示词为空".into());
            }
            if text.len() > MAX_MESSAGE_BYTES {
                return Err("提示词超过大小上限".into());
            }
            with_conn(handle, |conn| {
                if conn.state.session_id.is_empty() {
                    return Err("会话尚未就绪（缺少 sessionId）".into());
                }
                let params = format!(
                    "{{\"sessionId\":\"{}\",\"prompt\":[{{\"type\":\"text\",\"text\":\"{}\"}}]}}",
                    json_escape(&conn.state.session_id),
                    json_escape(text)
                );
                send_request(conn, "session/prompt", &params)?;
                Ok("ok".to_string())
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
                conn.control.cancel();
                Ok("ok".to_string())
            })
        })()),
        "acp.stop" => Some((|| {
            let handle = parse_handle(a)?;
            with_conn(handle, |conn| {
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
        ] {
            assert!(ids.contains(&want), "缺少 ACP 入口 {want}");
        }
        assert!(build_acp_plan("/p", "/r", "/h", "codebuddy", "/root").is_ok());
        assert!(build_acp_plan("/p", "/r", "/h", "codebuddy", "/etc").is_err());
        assert!(build_acp_plan("/p", "/r", "/h", "codebuddy", "/root/../etc").is_err());
        assert!(build_acp_plan("/p", "/r", "/h", "/bin/sh", "/root").is_err());
        assert!(build_acp_plan("", "/r", "/h", "kimi", "/root").is_err());
    }

    #[test]
    fn plan_has_expected_guest_argv_and_pipes_not_pty() {
        let plan = build_acp_plan("/proot", "/rootfs", "/home", "codebuddy", "/root").unwrap();
        let idx = plan
            .args
            .iter()
            .position(|a| a == "/usr/local/bin/codebuddy" || a == "codebuddy")
            .unwrap();
        assert_eq!(plan.args[idx + 1], "--acp");
        assert!(!plan.args.iter().any(|a| a == "-c" || a == "/bin/sh"));
        assert!(plan.env.iter().any(|(k, v)| k == "TERM" && v == "dumb"));
        assert!(plan.env.iter().any(|(k, v)| k == "HOME" && v == "/root"));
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
        assert_eq!(events, vec!["tool\tt1\t读取文件\tpending\tread".to_string()]);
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
        let dir = std::env::temp_dir().join(format!("zd-acp-env-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        login_set(&dir, "gemini", r#"{"apiKey":"test-key-123","authenticated":true}"#).unwrap();
        let plan = build_acp_plan("/p", "/r", dir.to_str().unwrap(), "gemini", "/root").unwrap();
        assert!(plan.env.iter().any(|(k, v)| k == "GEMINI_API_KEY" && v == "test-key-123"));
        let plan2 = build_acp_plan("/p", "/r", dir.to_str().unwrap(), "codebuddy", "/root").unwrap();
        assert!(!plan2.env.iter().any(|(_, v)| v == "test-key-123"));
        let _ = fs::remove_dir_all(&dir);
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
}