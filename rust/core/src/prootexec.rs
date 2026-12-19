// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! ProotExec：面向管理面板的一次性 proot 命令通道。
//!
//! 与持久会话无关：独立进程、独立管道，argv 数组直接 execve（不拼 shell），
//! 只允许命令白名单；支持超时、取消、进程组清理与流式输出回调；apt 变更操作全局互斥。
//! 纯规划函数全平台可单测；实际 spawn 仅在 Unix/Android 上编译。

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MAX_ARGS: usize = 64;
pub const MAX_ARG_BYTES: usize = 4096;
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;
pub const MIN_TIMEOUT_MS: u64 = 500;
pub const MAX_TIMEOUT_MS: u64 = 300_000;

/// 管理面板允许直接执行的 guest 命令白名单（绝对路径，逐字节匹配）。
pub const ALLOWED_PROGRAMS: &[&str] = &[
    "/usr/bin/dpkg-query",
    "/usr/bin/apt-get",
    "/usr/bin/apt-cache",
    "/bin/echo",
];

pub fn normalize_timeout(timeout_ms: i64) -> u64 {
    if timeout_ms <= 0 {
        return DEFAULT_TIMEOUT_MS;
    }
    (timeout_ms as u64).clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS)
}

pub fn validate_guest_argv(argv: &[String]) -> Result<(), String> {
    if argv.is_empty() {
        return Err("命令为空".to_string());
    }
    if argv.len() > MAX_ARGS {
        return Err(format!("参数数量超过上限 {MAX_ARGS}"));
    }
    let mut total = 0usize;
    for arg in argv {
        if arg.contains('\0') {
            return Err("参数包含 NUL".to_string());
        }
        if arg.len() > MAX_ARG_BYTES {
            return Err(format!("单个参数超过 {MAX_ARG_BYTES} 字节"));
        }
        total = total.saturating_add(arg.len());
    }
    if total > MAX_ARGS * MAX_ARG_BYTES {
        return Err("参数总长度过大".to_string());
    }
    let program = argv[0].as_str();
    if !ALLOWED_PROGRAMS.contains(&program) {
        return Err(format!("命令不在白名单：{program}"));
    }
    validate_program_args(program, &argv[1..])?;
    Ok(())
}

fn valid_pkg_token(s: &str) -> bool {
    if s.is_empty() || s.len() > 160 || s.starts_with('-') {
        return false;
    }
    let mut chars = s.chars();
    let Some(first) = chars.next() else { return false };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '_' | '-' | ':' | '=' | '~'))
}

/// 逐命令收紧参数：只允许管理面板真正需要的子命令与开关，拒绝 `-o`/`-c` 等可注入配置的参数。
fn validate_program_args(program: &str, args: &[String]) -> Result<(), String> {
    match program {
        "/usr/bin/dpkg-query" => {
            if args.first().map(String::as_str) != Some("-W")
                && args.first().map(String::as_str) != Some("--show")
            {
                return Err("dpkg-query 仅允许 -W/--show".to_string());
            }
            for a in args.iter().skip(1) {
                if a.starts_with("-f=") {
                    continue;
                }
                if a.starts_with('-') || !valid_pkg_token(a) {
                    return Err("dpkg-query 参数非法".to_string());
                }
            }
            Ok(())
        }
        "/usr/bin/apt-cache" => {
            if args.first().map(String::as_str) != Some("search") {
                return Err("apt-cache 仅允许 search".to_string());
            }
            if args.len() != 2 || args[1].is_empty() || args[1].len() > 128 || args[1].starts_with('-') {
                return Err("apt-cache search 关键词非法".to_string());
            }
            Ok(())
        }
        "/usr/bin/apt-get" => {
            // 唯一允许的 -o 选项：沙箱用户固定 root（PRoot 下 _apt 的 setgroups 不可用）。
            // 其它 -o/配置注入一律拒绝。
            let rest = if args.len() >= 2
                && args[0] == "-o"
                && args[1] == "APT::Sandbox::User=root"
            {
                &args[2..]
            } else {
                args
            };
            let Some(sub) = rest.first() else { return Err("apt-get 缺少子命令".to_string()) };
            let rest = &rest[1..];
            let mut pkgs = Vec::new();
            match sub.as_str() {
                "update" => {
                    if !rest.is_empty() {
                        return Err("apt-get update 不接受参数".to_string());
                    }
                }
                "install" | "purge" | "remove" => {
                    let mut flags_done = false;
                    for a in rest {
                        if !flags_done && matches!(a.as_str(), "-y" | "--yes" | "--only-upgrade" | "--no-install-recommends") {
                            continue;
                        }
                        if a.starts_with('-') {
                            return Err(format!("apt-get 不允许的参数：{a}"));
                        }
                        flags_done = true;
                        if !valid_pkg_token(a) {
                            return Err("软件包名非法".to_string());
                        }
                        pkgs.push(a);
                    }
                    if pkgs.is_empty() || pkgs.len() > 32 {
                        return Err("apt-get 需要 1~32 个软件包".to_string());
                    }
                }
                "autoremove" => {
                    for a in rest {
                        if !matches!(a.as_str(), "-y" | "--yes" | "--purge") {
                            return Err("apt-get autoremove 仅允许 -y/--purge".to_string());
                        }
                    }
                }
                _ => return Err(format!("apt-get 不允许的子命令：{sub}")),
            }
            Ok(())
        }
        "/bin/echo" => Ok(()),
        _ => Err("命令不在白名单".to_string()),
    }
}

pub fn needs_apt_lock(program: &str) -> bool {
    program == "/usr/bin/apt-get"
}

pub struct ExecPlan {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: Vec<(String, String)>,
    pub timeout_ms: u64,
}

/// 组装 proot 命令行：所有 proot 选项在前，guest argv 原样追加，绝不经过 shell。
pub fn build_plan(
    proot_bin: &str,
    rootfs: &str,
    home: &str,
    guest_argv: &[String],
    timeout_ms: i64,
) -> Result<ExecPlan, String> {
    validate_guest_argv(guest_argv)?;
    for (name, value) in [("prootBin", proot_bin), ("rootfs", rootfs), ("home", home)] {
        if value.is_empty() || value.contains('\0') {
            return Err(format!("{name} 非法"));
        }
    }
    let mut args = vec![
        "--kill-on-exit".to_string(),
        "--link2symlink".to_string(),
        "-0".to_string(),
        "-r".to_string(),
        rootfs.to_string(),
        "-w".to_string(),
        "/root".to_string(),
        "-b".to_string(),
        "/dev".to_string(),
        "-b".to_string(),
        "/proc".to_string(),
        "-b".to_string(),
        "/sys".to_string(),
        "-b".to_string(),
        format!("{home}:/root"),
    ];
    args.extend(guest_argv.iter().cloned());
    let env = vec![
        (
            "PATH".to_string(),
            "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_string(),
        ),
        ("HOME".to_string(), "/root".to_string()),
        ("LANG".to_string(), "C.UTF-8".to_string()),
        ("LC_ALL".to_string(), "C.UTF-8".to_string()),
        ("TERM".to_string(), "dumb".to_string()),
        ("TMPDIR".to_string(), "/tmp".to_string()),
        ("DEBIAN_FRONTEND".to_string(), "noninteractive".to_string()),
    ];
    Ok(ExecPlan {
        program: proot_bin.to_string(),
        args,
        cwd: "/".to_string(),
        env,
        timeout_ms: normalize_timeout(timeout_ms),
    })
}

#[derive(Clone)]
pub struct ExecControl {
    cancel: Arc<AtomicBool>,
    pid: Arc<AtomicI32>,
}

impl ExecControl {
    pub fn new() -> Self {
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            pid: Arc::new(AtomicI32::new(0)),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn pid(&self) -> i32 {
        self.pid.load(Ordering::SeqCst)
    }

    pub fn set_pid(&self, pid: i32) {
        self.pid.store(pid, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

impl Default for ExecControl {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub struct ExecOutcome {
    pub code: i32,
    pub timed_out: bool,
    pub cancelled: bool,
}

/// apt 变更/安装全局互斥（单进程内 compare_exchange）；RAII 释放。
#[derive(Default)]
pub struct AptLease;

static APT_BUSY: AtomicBool = AtomicBool::new(false);

impl AptLease {
    pub fn acquire() -> Result<Self, String> {
        APT_BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| Self)
            .map_err(|_| "已有软件管理操作正在进行，请等待完成".to_string())
    }
}

impl Drop for AptLease {
    fn drop(&mut self) {
        APT_BUSY.store(false, Ordering::SeqCst);
    }
}

/// 运行计数，供观测与测试（不是业务必需）。
static RUN_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn next_run_id() -> u64 {
    RUN_SEQ.fetch_add(1, Ordering::Relaxed) + 1
}

#[cfg(unix)]
pub fn spawn_exec(
    plan: ExecPlan,
    control: ExecControl,
    output: Arc<dyn Fn(&str) + Send + Sync>,
    exit: impl FnOnce(ExecOutcome) + Send + 'static,
) -> Result<(), String> {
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
            // 自建进程组，超时/取消时整组回收（含 proot 拉起的子进程）。
            let _ = libc::setpgid(0, 0);
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| format!("启动命令失败: {e}"))?;
    let pid = child.id() as i32;
    control.pid.store(pid, Ordering::SeqCst);
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();

    fn reader<R: Read + Send + 'static>(
        mut pipe: R,
        cb: Arc<dyn Fn(&str) + Send + Sync>,
    ) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match pipe.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let text = String::from_utf8_lossy(&buf[..n]);
                        if !text.is_empty() {
                            cb(&text);
                        }
                    }
                }
            }
        })
    }
    let h_out = out_pipe.map(|p| reader(p, output.clone()));
    let h_err = err_pipe.map(|p| reader(p, output.clone()));

    let timeout_ms = plan.timeout_ms;
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut timed_out = false;
        let mut cancelled = false;
        let mut term_at: Option<Instant> = None;
        let mut kill_at: Option<Instant> = None;
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) => {}
                Err(_) => break None,
            }
            let now = Instant::now();
            let want_stop = control.cancel.load(Ordering::SeqCst)
                || start.elapsed() >= Duration::from_millis(timeout_ms);
            if want_stop && term_at.is_none() {
                cancelled = control.cancel.load(Ordering::SeqCst);
                timed_out = !cancelled;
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
                        break None;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // 主进程退出后回收同组残留，避免子进程继续持有管道或后台驻留。
        unsafe {
            let _ = libc::kill(-pid, libc::SIGKILL);
        }
        if let Some(h) = h_out {
            let _ = h.join();
        }
        if let Some(h) = h_err {
            let _ = h.join();
        }
        let code = status.and_then(|s| s.code()).unwrap_or(-1);
        exit(ExecOutcome {
            code,
            timed_out,
            cancelled,
        });
    });
    Ok(())
}

#[cfg(not(unix))]
pub fn spawn_exec(
    _plan: ExecPlan,
    _control: ExecControl,
    _output: Arc<dyn Fn(&str) + Send + Sync>,
    _exit: impl FnOnce(ExecOutcome) + Send + 'static,
) -> Result<(), String> {
    Err("仅 Android/Unix 支持 ProotExec".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: &str) -> String {
        x.to_string()
    }

    #[test]
    fn whitelist_rejects_shell_and_unknown_commands() {
        assert!(validate_guest_argv(&[s("/bin/sh"), s("-c"), s("id")]).is_err());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("update")]).is_ok());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("-o"), s("APT::Sandbox::User=root"), s("update")]).is_ok());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("-o"), s("APT::Sandbox::User=root"), s("install"), s("-y"), s("ripgrep")]).is_ok());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("-o"), s("APT::Sandbox::User=root"), s("-o"), s("DPkg::Pre-Invoke=x"), s("update")]).is_err());
        assert!(validate_guest_argv(&[s("/usr/bin/dpkg-query"), s("-W")]).is_ok());
        assert!(validate_guest_argv(&[]).is_err());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get\0")]).is_err());
        assert!(validate_guest_argv(&vec![s("/usr/bin/apt-get"); MAX_ARGS + 1]).is_err());
        // P2：apt-get 参数收紧，拒绝可注入配置/钩子的选项与未知子命令。
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("-o"), s("DPkg::Pre-Invoke=/bin/sh")]).is_err());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("install"), s("-y"), s("--option=x")]).is_err());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("install"), s("-y"), s("--no-install-recommends"), s("ripgrep")]).is_ok());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("purge"), s("-y"), s("ripgrep")]).is_ok());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-get"), s("install"), s("-y"), s("--")]).is_err());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-cache"), s("search"), s("ripgrep")]).is_ok());
        assert!(validate_guest_argv(&[s("/usr/bin/apt-cache"), s("dumpavail")]).is_err());
    }

    #[test]
    fn plan_puts_proot_options_before_guest_argv_and_no_shell() {
        let plan = build_plan(
            "/native/libzd_proot.so",
            "/files/rootfs",
            "/files/home",
            &[s("/usr/bin/apt-get"), s("install"), s("-y"), s("ripgrep")],
            15_000,
        )
        .unwrap();
        let idx = plan
            .args
            .iter()
            .position(|a| a == "/usr/bin/apt-get")
            .unwrap();
        assert!(idx > 0);
        assert_eq!(plan.args[idx..], ["/usr/bin/apt-get", "install", "-y", "ripgrep"]);
        assert!(!plan.args.iter().any(|a| a == "-c" || a == "/bin/sh"));
        assert!(!plan.args.iter().any(|a| a == "bash"));
        assert_eq!(plan.timeout_ms, 15_000);
        assert!(plan.env.iter().any(|(k, v)| k == "DEBIAN_FRONTEND" && v == "noninteractive"));
        assert!(plan.env.iter().any(|(k, v)| k == "HOME" && v == "/root"));
    }

    #[test]
    fn timeout_defaults_and_clamps() {
        assert_eq!(normalize_timeout(0), DEFAULT_TIMEOUT_MS);
        assert_eq!(normalize_timeout(-5), DEFAULT_TIMEOUT_MS);
        assert_eq!(normalize_timeout(1), MIN_TIMEOUT_MS);
        assert_eq!(normalize_timeout(10_000_000), MAX_TIMEOUT_MS);
    }

    #[test]
    fn apt_lock_is_global_and_released_on_drop() {
        let lease = AptLease::acquire().unwrap();
        assert!(AptLease::acquire().is_err());
        drop(lease);
        let again = AptLease::acquire().unwrap();
        drop(again);
        assert!(needs_apt_lock("/usr/bin/apt-get"));
        assert!(!needs_apt_lock("/usr/bin/dpkg-query"));
    }
}