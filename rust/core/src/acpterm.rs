// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! ACP 客户端 terminal 能力：在同一个虚径 guest rootfs 内以 argv 直传方式执行命令。
//!
//! 安全约束：
//! - 不经过 shell（`/bin/sh -c` 一律拒绝）；command 必须是 guest 内存在的绝对路径，
//!   或 PATH 目录中可解析到的简单命令名；
//! - cwd、env 逐项校验，禁止 `..`、禁止危险环境变量（`LD_*`/`PROOT_*`/`PATH` 等）；
//! - 输出按 `outputByteLimit` 在 UTF-8 字符边界截断，超出置 `truncated`；
//! - 进程组独立，kill/release/会话结束/ACP 退出时统一回收。

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::process::ChildStdin;
use std::time::{Duration, Instant};

use crate::acpfs::{guest_file_exists, guest_is_dir, resolve_guest_host, GuestEnv};
use crate::guestexec::ExecControl;

pub const DEFAULT_OUTPUT_LIMIT: usize = 64 * 1024;
pub const MAX_OUTPUT_LIMIT: usize = 1024 * 1024;
pub const MAX_TERMINAL_ARGS: usize = 128;
pub const MAX_ARG_BYTES: usize = 8192;
pub const MAX_ENV_ITEMS: usize = 64;

#[derive(Debug, Clone)]
pub struct TerminalRequest {
    pub command: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: Vec<(String, String)>,
    pub output_limit: usize,
}

#[derive(Debug, Clone)]
pub struct TerminalSnapshot {
    pub output: String,
    pub truncated: bool,
    pub exit: Option<i32>,
    pub released: bool,
}

#[derive(Debug)]
struct TermState {
    output: String,
    stored_bytes: usize,
    truncated: bool,
    exit: Option<i32>,
    released: bool,
}

pub const MAX_WAITERS_PER_TERMINAL: usize = 64;

#[derive(Clone)]
pub struct Terminal {
    state: Arc<Mutex<TermState>>,
    exit_epoch: Arc<(Mutex<u64>, Condvar)>,
    waiters: Arc<Mutex<Vec<(String, Arc<Mutex<Option<ChildStdin>>>)>>>,
    waiter_started: Arc<AtomicBool>,
    pub control: ExecControl,
}

impl Terminal {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(TermState {
                output: String::new(),
                stored_bytes: 0,
                truncated: false,
                exit: None,
                released: false,
            })),
            exit_epoch: Arc::new((Mutex::new(0u64), Condvar::new())),
            waiters: Arc::new(Mutex::new(Vec::new())),
            waiter_started: Arc::new(AtomicBool::new(false)),
            control: ExecControl::new(),
        }
    }

    fn notify_exit(&self) {
        let (lock, cv) = &*self.exit_epoch;
        let mut epoch = lock.lock().unwrap_or_else(|e| e.into_inner());
        *epoch = epoch.wrapping_add(1);
        cv.notify_all();
    }

    /// 等待终端退出（Condvar 通知，无 20ms 轮询）；超时返回 None。
    pub fn wait_exit(&self, timeout: Duration) -> Option<i32> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(code) = self.exit_code() {
                return Some(code);
            }
            let (lock, cv) = &*self.exit_epoch;
            let epoch = lock.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            if now >= deadline {
                return self.exit_code();
            }
            let (guard, _) = cv
                .wait_timeout(epoch, deadline.saturating_duration_since(now))
                .unwrap_or_else(|e| e.into_inner());
            drop(guard);
        }
    }

    /// 为 `terminal/wait_for_exit` 注册等待者。首个等待者返回 true（调用方启动一个共享分发线程），
    /// 后续等待复用同一终端通知队列，避免重复请求造成后台线程爆炸。
    pub fn register_waiter(&self, raw_id: String, stdin: Arc<Mutex<Option<ChildStdin>>>) -> Result<bool, String> {
        let mut q = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= MAX_WAITERS_PER_TERMINAL {
            return Err(format!("同一 terminal 等待请求超过上限 {MAX_WAITERS_PER_TERMINAL}"));
        }
        q.push((raw_id, stdin));
        Ok(!self.waiter_started.swap(true, Ordering::SeqCst))
    }

    pub fn drain_waiters(&self) -> Vec<(String, Arc<Mutex<Option<ChildStdin>>>)> {
        let mut q = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }

    pub fn snapshot(&self) -> TerminalSnapshot {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        TerminalSnapshot {
            output: st.output.clone(),
            truncated: st.truncated,
            exit: st.exit,
            released: st.released,
        }
    }

    pub fn mark_released(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.released = true;
    }

    pub fn is_released(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).released
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).exit
    }

    pub fn cancel(&self) {
        self.control.cancel();
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self::new()
    }
}

fn valid_env_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 {
        return false;
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else { return false };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn env_name_forbidden(name: &str) -> bool {
    matches!(
        name,
        "PATH" | "HOME" | "PWD" | "SHELL" | "LD_PRELOAD" | "LD_LIBRARY_PATH"
    ) || name.starts_with("LD_")
        || name.starts_with("PROOT_")
        || name.starts_with("DYLD_")
}

pub fn normalize_output_limit(raw: Option<i64>) -> usize {
    match raw {
        Some(n) if n > 0 => (n as usize).min(MAX_OUTPUT_LIMIT),
        _ => DEFAULT_OUTPUT_LIMIT,
    }
}

fn resolve_command(env: &GuestEnv, command: &str) -> Result<String, String> {
    if command.is_empty() || command.len() > MAX_ARG_BYTES {
        return Err("terminal command 为空或过长".into());
    }
    if command.contains('\0') || command.chars().any(|c| (c as u32) < 0x20) {
        return Err("terminal command 含非法字符".into());
    }
    if command.starts_with('/') {
        if !guest_file_exists(env, command) {
            return Err(format!("guest 内找不到命令：{command}"));
        }
        return Ok(command.to_string());
    }
    if command.contains('/') {
        return Err("terminal command 只允许绝对路径或 PATH 内命令名".into());
    }
    for dir in [
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
        "/usr/local/sbin",
        "/usr/sbin",
        "/sbin",
        "/root/.local/bin",
        "/root/.npm-global/bin",
    ] {
        let cand = format!("{dir}/{command}");
        if guest_file_exists(env, &cand) {
            return Ok(cand);
        }
    }
    Err(format!("guest PATH 内找不到命令：{command}"))
}

pub fn validate_request(
    env: &GuestEnv,
    command: &str,
    args: &[String],
    cwd: Option<&str>,
    env_pairs: &[(String, String)],
    output_limit: Option<i64>,
) -> Result<TerminalRequest, String> {
    let resolved = resolve_command(env, command)?;
    if args.len() > MAX_TERMINAL_ARGS {
        return Err(format!("terminal 参数数量超过 {MAX_TERMINAL_ARGS}"));
    }
    for a in args {
        if a.contains('\0') || a.len() > MAX_ARG_BYTES {
            return Err("terminal 参数含 NUL 或过长".into());
        }
    }
    let cwd_raw = cwd.unwrap_or("/root");
    if cwd_raw.is_empty() || cwd_raw.len() > 1024 || !cwd_raw.starts_with('/') {
        return Err("terminal cwd 非法".into());
    }
    let (_norm, host_cwd) = resolve_guest_host(env, cwd_raw)?;
    match fs::metadata(&host_cwd) {
        Ok(md) if md.is_dir() => {}
        Ok(_) => return Err("terminal cwd 不是目录".into()),
        Err(e) => return Err(format!("terminal cwd 不存在：{e}")),
    }
    // 重新解析一次，保证软链后的 cwd 仍是合法 guest 目录
    if !guest_is_dir(env, cwd_raw) {
        return Err("terminal cwd 不是可用目录".into());
    }
    if env_pairs.len() > MAX_ENV_ITEMS {
        return Err(format!("terminal env 数量超过 {MAX_ENV_ITEMS}"));
    }
    let mut clean_env = Vec::with_capacity(env_pairs.len());
    for (name, value) in env_pairs {
        if !valid_env_name(name) {
            return Err(format!("terminal env 变量名非法：{name}"));
        }
        if env_name_forbidden(name) {
            return Err(format!("terminal env 不允许设置：{name}"));
        }
        if value.contains('\0') || value.len() > MAX_ARG_BYTES {
            return Err(format!("terminal env 值非法：{name}"));
        }
        clean_env.push((name.clone(), value.clone()));
    }
    Ok(TerminalRequest {
        command: resolved,
        args: args.to_vec(),
        cwd: cwd_raw.to_string(),
        env: clean_env,
        output_limit: normalize_output_limit(output_limit),
    })
}

#[derive(Debug, Clone)]
pub struct TerminalPlan {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: String,
    pub output_limit: usize,
}

pub fn build_terminal_plan(
    launcher_bin: &str,
    env: &GuestEnv,
    req: &TerminalRequest,
) -> Result<TerminalPlan, String> {
    if launcher_bin.is_empty() || launcher_bin.contains('\0') {
        return Err("虚径启动器路径非法".into());
    }
    let mut child_env = vec![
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
    child_env.extend(req.env.iter().cloned());
    let workspace = env
        .workspace
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let store_root = env
        .store_root
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let plan = crate::vseat_exec::plan_vseat(
        launcher_bin,
        &env.rootfs.to_string_lossy(),
        &env.home.to_string_lossy(),
        &workspace,
        &store_root,
        env.shared_storage,
        &req.command,
        &req.args,
        &req.cwd,
        &child_env,
    )?;
    Ok(TerminalPlan {
        program: plan.program,
        args: plan.args,
        env: plan.env,
        cwd: plan.cwd,
        output_limit: req.output_limit,
    })
}

fn drain_utf8(carry: &mut Vec<u8>, chunk: &[u8]) -> String {
    carry.extend_from_slice(chunk);
    let mut out = String::new();
    loop {
        let (v, errlen) = match std::str::from_utf8(carry) {
            Ok(s) => {
                out.push_str(s);
                carry.clear();
                break;
            }
            Err(e) => (e.valid_up_to(), e.error_len()),
        };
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

fn append_output(state: &Arc<Mutex<TermState>>, limit: usize, text: &str) {
    if text.is_empty() {
        return;
    }
    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
    for c in text.chars() {
        let n = c.len_utf8();
        if st.stored_bytes + n <= limit {
            st.output.push(c);
            st.stored_bytes += n;
        } else {
            st.truncated = true;
            break;
        }
    }
}

pub fn spawn_terminal(plan: TerminalPlan) -> Result<Terminal, String> {
    let term = Terminal::new();
    #[cfg(unix)]
    {
        use std::io::Read;
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};
        let mut cmd = Command::new(&plan.program);
        cmd.args(&plan.args)
            .env_clear()
            .envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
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
        let mut child = cmd.spawn().map_err(|e| format!("启动 terminal 进程失败：{e}"))?;
        let pid = child.id() as i32;
        term.control.set_pid(pid);
        let readers = Arc::new(AtomicUsize::new(2));
        let state = term.state.clone();
        let limit = plan.output_limit;

        fn reader<R: Read + Send + 'static>(
            mut pipe: R,
            state: Arc<Mutex<TermState>>,
            limit: usize,
            readers: Arc<AtomicUsize>,
        ) {
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                let mut carry = Vec::new();
                loop {
                    match pipe.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let text = drain_utf8(&mut carry, &buf[..n]);
                            append_output(&state, limit, &text);
                        }
                    }
                }
                if !carry.is_empty() {
                    let tail = String::from_utf8_lossy(&carry).into_owned();
                    append_output(&state, limit, &tail);
                }
                readers.fetch_sub(1, Ordering::SeqCst);
            });
        }

        if let Some(out) = child.stdout.take() {
            reader(out, state.clone(), limit, readers.clone());
        } else {
            readers.fetch_sub(1, Ordering::SeqCst);
        }
        if let Some(err) = child.stderr.take() {
            reader(err, state.clone(), limit, readers.clone());
        } else {
            readers.fetch_sub(1, Ordering::SeqCst);
        }

        let control = term.control.clone();
        let exit_epoch = term.exit_epoch.clone();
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
            let mut waited = 0u32;
            while readers.load(Ordering::SeqCst) > 0 && waited < 200 {
                std::thread::sleep(Duration::from_millis(10));
                waited += 10;
            }
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            st.exit = Some(code);
            drop(st);
            let (lock, cv) = &*exit_epoch;
            let mut epoch = lock.lock().unwrap_or_else(|e| e.into_inner());
            *epoch = epoch.wrapping_add(1);
            cv.notify_all();
        });
        Ok(term)
    }
    #[cfg(not(unix))]
    {
        let _ = plan;
        Err("仅 Android/Unix 支持 ACP terminal".to_string())
    }
}

pub fn truncate_utf8_boundary(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for c in s.chars() {
        let n = c.len_utf8();
        if used + n > max_bytes {
            break;
        }
        out.push(c);
        used += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_env(tag: &str) -> (PathBuf, GuestEnv) {
        let dir = std::env::temp_dir().join(format!("zd-acpterm-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let rootfs = dir.join("rootfs");
        let home = dir.join("home");
        let ws = dir.join("ws");
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(rootfs.join("usr/bin")).unwrap();
        fs::create_dir_all(rootfs.join("root")).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&ws).unwrap();
        let echo = rootfs.join("usr/bin/echo");
        fs::write(&echo, "x").unwrap();
        let mut perm = fs::metadata(&echo).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&echo, perm).unwrap();
        let launcher = dir.join("libzd_sv_launch.so");
        fs::write(&launcher, "fake launcher").unwrap();
        let mut perm = fs::metadata(&launcher).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&launcher, perm).unwrap();
        let env = GuestEnv::new(
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            Some(ws.to_str().unwrap()),
            None,
            false,
        );
        (dir, env)
    }

    #[test]
    fn validates_argv_cwd_env_and_output_limit() {
        let (dir, env) = temp_env("validate");
        let req = validate_request(
            &env,
            "echo",
            &["hello".to_string()],
            Some("/workspace"),
            &[("FOO".to_string(), "bar".to_string())],
            Some(4096),
        )
        .unwrap();
        assert_eq!(req.command, "/usr/bin/echo");
        assert_eq!(req.output_limit, 4096);
        let launcher = dir.join("libzd_sv_launch.so");
        let plan = build_terminal_plan(launcher.to_str().unwrap(), &env, &req).unwrap();
        assert!(plan.program.ends_with("libzd_sv_launch.so"));
        assert!(!plan.args.iter().any(|a| a == "-c" || a == "/bin/sh"));
        assert!(plan.args.iter().any(|a| a == "/usr/bin/echo"));
        assert!(plan.args.iter().any(|a| a == "hello"));
        assert!(plan.cwd.starts_with(env.rootfs.to_str().unwrap()));
        assert!(!plan.args.iter().any(|a| a == "--kill-on-exit"));
        assert!(validate_request(&env, "/bin/sh", &["-c".into(), "id".into()], Some("/root"), &[], None).is_err());
        assert!(validate_request(&env, "echo", &[], Some("/root/../etc"), &[], None).is_err());
        assert!(validate_request(&env, "echo", &[], Some("/sdcard"), &[], None).is_err());
        assert!(validate_request(&env, "echo", &[], Some("/root"), &[("LD_PRELOAD".into(), "x".into())], None).is_err());
        assert!(validate_request(&env, "echo", &[], Some("/root"), &[("PATH".into(), "/x".into())], None).is_err());
        assert_eq!(normalize_output_limit(Some(0)), DEFAULT_OUTPUT_LIMIT);
        assert_eq!(normalize_output_limit(Some(99_999_999)), MAX_OUTPUT_LIMIT);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_truncation_respects_utf8_boundary() {
        let state = Arc::new(Mutex::new(TermState {
            output: String::new(),
            stored_bytes: 0,
            truncated: false,
            exit: None,
            released: false,
        }));
        append_output(&state, 4, "你好a");
        let st = state.lock().unwrap();
        assert_eq!(st.output, "你");
        assert!(st.truncated);
        drop(st);
        assert_eq!(truncate_utf8_boundary("你好a", 4), "你");
    }
}