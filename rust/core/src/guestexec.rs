// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! GuestExec：面向管理面板 / ACP / AppImage 解包的一次性虚径命令通道。
//!
//! 与持久会话无关：由 `libzd_sv_launch.so`（静态内嵌 zd_sv 引擎）拉起独立进程与管道，
//! argv 数组直接 execve（不拼 shell），仅管理面板走命令白名单；支持超时、取消、
//! 进程组清理与流式输出回调；apt 变更操作全局互斥。
//! 纯规划函数全平台可单测；实际 spawn 仅在 Unix/Android 上编译。

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MAX_ARGS: usize = 64;
pub const MAX_ARG_BYTES: usize = 4096;
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;
pub const MIN_TIMEOUT_MS: u64 = 500;
// 安装/更新大包在弱网下可能超过 5 分钟；放宽到 15 分钟，避免迟到超时打断 dpkg 留半配置。
pub const MAX_TIMEOUT_MS: u64 = 900_000;

/// 管理面板允许直接执行的 guest 命令白名单（绝对路径，逐字节匹配）。
pub const ALLOWED_PROGRAMS: &[&str] = &[
    "/usr/bin/dpkg-query",
    "/usr/bin/dpkg",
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
        "/usr/bin/dpkg" => {
            // 只允许中断/超时后的未完成配置恢复入口；其它 dpkg 子命令一律拒绝。
            if args.len() == 2 && args[0] == "--configure" && args[1] == "-a" {
                Ok(())
            } else {
                Err("dpkg 仅允许 --configure -a".to_string())
            }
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
    program == "/usr/bin/apt-get" || program == "/usr/bin/dpkg"
}

pub struct ExecPlan {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: Vec<(String, String)>,
    pub timeout_ms: u64,
}

fn one_shot_env() -> Vec<(String, String)> {
    vec![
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
    ]
}

/// 组装虚径启动计划：规划完全复用 `zd_vpath_launch::plan_launch`，不再拼 proot 参数。
#[allow(clippy::too_many_arguments)]
pub fn build_plan(
    launcher_bin: &str,
    rootfs: &str,
    home: &str,
    workspace: &str,
    store_root: &str,
    shared_storage: bool,
    guest_argv: &[String],
    timeout_ms: i64,
) -> Result<ExecPlan, String> {
    validate_guest_argv(guest_argv)?;
    compose_plan(
        launcher_bin,
        rootfs,
        home,
        workspace,
        store_root,
        shared_storage,
        "/root",
        guest_argv,
        timeout_ms,
    )
}

#[allow(clippy::too_many_arguments)]
fn compose_plan(
    launcher_bin: &str,
    rootfs: &str,
    home: &str,
    workspace: &str,
    store_root: &str,
    shared_storage: bool,
    guest_cwd: &str,
    guest_argv: &[String],
    timeout_ms: i64,
) -> Result<ExecPlan, String> {
    if guest_argv.is_empty() {
        return Err("命令为空".to_string());
    }
    let plan = crate::vseat_exec::plan_vseat(
        launcher_bin,
        rootfs,
        home,
        workspace,
        store_root,
        shared_storage,
        &guest_argv[0],
        &guest_argv[1..],
        guest_cwd,
        &one_shot_env(),
    )?;
    Ok(ExecPlan {
        program: plan.program,
        args: plan.args,
        cwd: plan.cwd,
        env: plan.env,
        timeout_ms: normalize_timeout(timeout_ms),
    })
}

fn safe_agent_segments(rest: &str) -> bool {
    if rest.is_empty()
        || rest.len() > 512
        || rest.contains('\0')
        || rest.contains("//")
        || rest.ends_with('/')
    {
        return false;
    }
    rest.split('/').all(|seg| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

/// 校验直下包位于 guest 下载目录（只有该目录内的 AppImage 允许交给虚径启动器执行）。
pub(crate) fn validate_appimage_guest_path(guest: &str) -> Result<(), String> {
    const PREFIX: &str = "/root/.zhengdao/downloads/";
    let Some(rest) = guest.strip_prefix(PREFIX) else {
        return Err("AppImage 直下包不在 /root/.zhengdao/downloads/ 内".to_string());
    };
    if !safe_agent_segments(rest) || rest.contains('/') {
        return Err("AppImage 直下包路径非法".to_string());
    }
    Ok(())
}

/// 组装 Agent 直下 AppImage 的自解包计划：在 guest 内以目标安装目录为 cwd
/// 执行 `<archive> --appimage-extract`，产出自解包目录 `squashfs-root`。
/// 独立于管理面板白名单，只允许固定参数 `--appimage-extract`，不经过 shell。
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_appimage_extract_plan(
    launcher_bin: &str,
    rootfs: &str,
    home: &str,
    workspace: &str,
    store_root: &str,
    shared_storage: bool,
    guest_archive: &str,
    dest_guest: &str,
    timeout_ms: i64,
) -> Result<ExecPlan, String> {
    validate_appimage_guest_path(guest_archive)?;
    let Some(dest_rest) = dest_guest.strip_prefix("/root/") else {
        return Err("AppImage 目标安装目录非法".to_string());
    };
    if !safe_agent_segments(dest_rest) {
        return Err("AppImage 目标安装目录非法".to_string());
    }
    let guest_argv = vec![
        guest_archive.to_string(),
        "--appimage-extract".to_string(),
    ];
    compose_plan(
        launcher_bin,
        rootfs,
        home,
        workspace,
        store_root,
        shared_storage,
        dest_guest,
        &guest_argv,
        timeout_ms,
    )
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

#[cfg(all(unix, test))]
pub(crate) static TEST_FAIL_SETPGID: AtomicBool = AtomicBool::new(false);
#[cfg(all(unix, test))]
pub(crate) static TEST_FAIL_READER_THREAD: AtomicBool = AtomicBool::new(false);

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
// SAFETY: pid/pgid 仅来自本模块 spawn 的子进程；kill 只发同进程组信号，pre_exec 仅调用 async-signal-safe 的 setpgid。
    unsafe {
        cmd.pre_exec(|| {
            #[cfg(test)]
            if TEST_FAIL_SETPGID.load(Ordering::SeqCst) {
                return Err(std::io::Error::from_raw_os_error(libc::EPERM));
            }
            // 自建进程组，超时/取消时整组回收（含启动器派生的 guest 子进程）。
            // 进程组建立失败必须显式启动失败，否则后续 kill(-pid) 会漏清理。
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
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
    ) -> std::io::Result<std::thread::JoinHandle<()>> {
        std::thread::Builder::new().name("zd-guestexec-reader".into()).spawn(move || {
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
    #[cfg(test)]
    let reader_fail = TEST_FAIL_READER_THREAD.load(Ordering::SeqCst);
    #[cfg(not(test))]
    let reader_fail = false;
    if reader_fail {
        // 模拟 reader 线程创建失败：回收已启动子进程与另一条 reader，绝不返回半启动状态。
// SAFETY: pid/pgid 仅来自本模块 spawn 的子进程；kill 只发同进程组信号，pre_exec 仅调用 async-signal-safe 的 setpgid。
        unsafe {
            let _ = libc::kill(-pid, libc::SIGKILL);
        }
        let _ = child.kill();
        let _ = child.wait();
        return Err("创建输出读取线程失败：资源不足".to_string());
    }
    let h_out = match out_pipe {
        Some(p) => match reader(p, output.clone()) {
            Ok(h) => Some(h),
            Err(e) => {
// SAFETY: pid/pgid 仅来自本模块 spawn 的子进程；kill 只发同进程组信号，pre_exec 仅调用 async-signal-safe 的 setpgid。
                unsafe {
                    let _ = libc::kill(-pid, libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("创建 stdout 读取线程失败: {e}"));
            }
        },
        None => None,
    };
    let h_err = match err_pipe {
        Some(p) => match reader(p, output.clone()) {
            Ok(h) => Some(h),
            Err(e) => {
// SAFETY: pid/pgid 仅来自本模块 spawn 的子进程；kill 只发同进程组信号，pre_exec 仅调用 async-signal-safe 的 setpgid。
                unsafe {
                    let _ = libc::kill(-pid, libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = h_out {
                    let _ = h.join();
                }
                return Err(format!("创建 stderr 读取线程失败: {e}"));
            }
        },
        None => None,
    };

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
// SAFETY: pid/pgid 仅来自本模块 spawn 的子进程；kill 只发同进程组信号，pre_exec 仅调用 async-signal-safe 的 setpgid。
                unsafe {
                    let _ = libc::kill(-pid, libc::SIGTERM);
                }
                term_at = Some(now);
            }
            if let Some(t) = term_at {
                if kill_at.is_none() && t.elapsed() >= Duration::from_millis(600) {
// SAFETY: pid/pgid 仅来自本模块 spawn 的子进程；kill 只发同进程组信号，pre_exec 仅调用 async-signal-safe 的 setpgid。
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
// SAFETY: pid/pgid 仅来自本模块 spawn 的子进程；kill 只发同进程组信号，pre_exec 仅调用 async-signal-safe 的 setpgid。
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
    Err("仅 Android/Unix 支持 GuestExec".to_string())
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

    #[cfg(unix)]
    fn plan_fixture(tag: &str) -> (std::path::PathBuf, String, String, String, String, String) {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!(
            "zd_guestexec_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&base);
        let rootfs = base.join("rootfs");
        let home = base.join("home");
        let workspace = base.join("workspace");
        let store = base.join("store");
        fs::create_dir_all(rootfs.join("usr/bin")).unwrap();
        fs::create_dir_all(rootfs.join("bin")).unwrap();
        let apt_candidates = [
            rootfs.join("usr/bin/apt-get"),
            rootfs.join("usr/bin/dpkg-query"),
            rootfs.join("usr/bin/apt-cache"),
            rootfs.join("bin/echo"),
        ];
        for p in apt_candidates {
            fs::write(&p, b"#!/bin/sh\n").unwrap();
            let mut perm = fs::metadata(&p).unwrap().permissions();
            perm.set_mode(0o755);
            fs::set_permissions(&p, perm).unwrap();
        }
        fs::create_dir_all(rootfs.join("root/.zhengdao/agents/hermes")).unwrap();
        fs::create_dir_all(rootfs.join("root/.zhengdao/downloads")).unwrap();
        fs::create_dir_all(home.join(".zhengdao/downloads")).unwrap();
        fs::create_dir_all(home.join(".zhengdao/agents/hermes")).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        fs::create_dir_all(&store).unwrap();
        let launcher = base.join("libzd_sv_launch.so");
        fs::write(&launcher, b"fake launcher").unwrap();
        let mut perm = fs::metadata(&launcher).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&launcher, perm).unwrap();
        let archive = home.join(".zhengdao/downloads/hermes-hermes.AppImage");
        fs::write(&archive, b"fake appimage").unwrap();
        let mut perm = fs::metadata(&archive).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&archive, perm).unwrap();
        (
            base,
            launcher.to_string_lossy().into_owned(),
            rootfs.to_string_lossy().into_owned(),
            home.to_string_lossy().into_owned(),
            workspace.to_string_lossy().into_owned(),
            store.to_string_lossy().into_owned(),
        )
    }

    #[cfg(unix)]
    #[test]
    fn plan_uses_vseat_launcher_guest_argv_and_no_shell() {
        let (base, launcher, rootfs, home, workspace, store) = plan_fixture("plan");
        let plan = build_plan(
            &launcher,
            &rootfs,
            &home,
            &workspace,
            &store,
            false,
            &[s("/usr/bin/apt-get"), s("install"), s("-y"), s("ripgrep")],
            15_000,
        )
        .unwrap();
        let idx = plan
            .args
            .iter()
            .position(|a| a == "/usr/bin/apt-get")
            .unwrap();
        assert_eq!(plan.args[0], plan.program);
        assert!(plan.program.ends_with("libzd_sv_launch.so"));
        assert_eq!(idx, 1);
        assert_eq!(plan.args[idx..], ["/usr/bin/apt-get", "install", "-y", "ripgrep"]);
        assert!(!plan.args.iter().any(|a| a == "-c" || a == "/bin/sh"));
        assert!(!plan.args.iter().any(|a| a == "bash"));
        assert!(!plan.args.iter().any(|a| a == "--kill-on-exit"));
        assert_eq!(plan.timeout_ms, 15_000);
        assert!(plan.cwd.starts_with(&rootfs));
        assert!(plan.env.iter().any(|(k, v)| k == "DEBIAN_FRONTEND" && v == "noninteractive"));
        assert!(plan.env.iter().any(|(k, v)| k == "HOME" && v == "/root"));
        assert!(plan.env.iter().any(|(k, v)| k == "ZD_SV_ROOT" && v == &rootfs));
        assert!(plan.env.iter().any(|(k, v)| k == "ZD_SV_FAKE_ROOT" && v == "1"));
        assert!(plan.env.iter().any(|(k, v)| k == "ZD_SV_BINDS" && v.contains("/root")));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn appimage_extract_plan_is_fixed_and_path_validated() {
        let (base, launcher, rootfs, home, workspace, store) = plan_fixture("appimg");
        let plan = build_appimage_extract_plan(
            &launcher,
            &rootfs,
            &home,
            &workspace,
            &store,
            false,
            "/root/.zhengdao/downloads/hermes-hermes.AppImage",
            "/root/.zhengdao/agents/hermes",
            300_000,
        )
        .unwrap();
        let idx = plan
            .args
            .iter()
            .position(|a| a == "/root/.zhengdao/downloads/hermes-hermes.AppImage")
            .unwrap();
        assert_eq!(plan.args[idx..], [
            "/root/.zhengdao/downloads/hermes-hermes.AppImage",
            "--appimage-extract"
        ]);
        assert!(plan.cwd.starts_with(&rootfs));
        assert!(plan.cwd.ends_with("root/.zhengdao/agents/hermes"));
        assert!(!plan.args.iter().any(|a| a == "/bin/sh" || a == "-c"));
        // 管理面板白名单不因 AppImage 通道被放宽
        assert!(validate_guest_argv(&[s("/root/.zhengdao/downloads/hermes.AppImage"), s("--appimage-extract")]).is_err());
        for bad in [
            "/root/.zhengdao/downloads/../evil.AppImage",
            "/root/.zhengdao/downloads/sub/evil.AppImage",
            "/root/evil.AppImage",
            "/root/.zhengdao/downloads/a b.AppImage",
            "/root/.zhengdao/downloads/",
        ] {
            assert!(build_appimage_extract_plan(
                &launcher,
                &rootfs,
                &home,
                &workspace,
                &store,
                false,
                bad,
                "/root/.zhengdao/agents/hermes",
                300_000,
            )
            .is_err(), "应拒绝下载路径 {bad}");
        }
        for bad_dest in ["/root", "/root/../etc", "/root/a/../../b", "/usr/bin", "/root/a b"] {
            assert!(build_appimage_extract_plan(
                &launcher,
                &rootfs,
                &home,
                &workspace,
                &store,
                false,
                "/root/.zhengdao/downloads/hermes.AppImage",
                bad_dest,
                300_000,
            )
            .is_err(), "应拒绝目标目录 {bad_dest}");
        }
        let _ = std::fs::remove_dir_all(&base);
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
        assert!(needs_apt_lock("/usr/bin/dpkg"));
        assert!(!needs_apt_lock("/usr/bin/dpkg-query"));
        assert!(validate_guest_argv(&[s("/usr/bin/dpkg"), s("--configure"), s("-a")]).is_ok());
        assert!(validate_guest_argv(&[s("/usr/bin/dpkg"), s("--configure")]).is_err());
        assert!(validate_guest_argv(&[s("/usr/bin/dpkg"), s("-i"), s("/tmp/x.deb")]).is_err());
    }
    #[cfg(unix)]
    mod spawn_faults {
        use super::*;
        use std::sync::Mutex;

        static SERIAL: Mutex<()> = Mutex::new(());

        fn raw_plan(program: &str, args: &[&str], timeout_ms: u64) -> ExecPlan {
            ExecPlan {
                program: program.to_string(),
                args: args.iter().map(|s| s.to_string()).collect(),
                cwd: "/".into(),
                env: vec![("PATH".into(), "/usr/bin:/bin".into())],
                timeout_ms,
            }
        }

        fn run(plan: ExecPlan, control: ExecControl) -> (Result<(), String>, std::sync::mpsc::Receiver<ExecOutcome>, Arc<Mutex<String>>) {
            let out = Arc::new(Mutex::new(String::new()));
            let out2 = out.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let res = spawn_exec(
                plan,
                control,
                Arc::new(move |s: &str| out2.lock().unwrap().push_str(s)),
                move |o| { let _ = tx.send(o); },
            );
            (res, rx, out)
        }

        #[test]
        fn setpgid_failure_is_start_error_not_silent() {
            let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            TEST_FAIL_SETPGID.store(true, Ordering::SeqCst);
            let (res, rx, out) = run(raw_plan("/bin/echo", &["should-not-run"], 2000), ExecControl::new());
            TEST_FAIL_SETPGID.store(false, Ordering::SeqCst);
            assert!(res.is_err(), "setpgid 失败必须返回启动错误");
            assert!(rx.try_recv().is_err(), "失败时不得调用 exit 回调");
            assert!(out.lock().unwrap().is_empty());
        }

        #[test]
        fn reader_thread_failure_cleans_child_and_reports_error() {
            let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            TEST_FAIL_READER_THREAD.store(true, Ordering::SeqCst);
            let (res, rx, _) = run(raw_plan("/bin/sleep", &["30"], 1000), ExecControl::new());
            TEST_FAIL_READER_THREAD.store(false, Ordering::SeqCst);
            assert!(res.is_err());
            assert!(rx.try_recv().is_err());
        }

        #[test]
        fn timeout_and_cancel_race_kills_group_and_reclaims_readers() {
            let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            let t0 = Instant::now();
            let (res, rx, out) = run(raw_plan("/bin/sh", &["-c", "echo start; sleep 30 & wait"], 250), ExecControl::new());
            res.unwrap();
            let o = rx.recv_timeout(Duration::from_secs(4)).expect("超时后应回收并回调");
            assert!(o.timed_out && !o.cancelled);
            assert!(t0.elapsed() < Duration::from_secs(3), "耗时 {:?}", t0.elapsed());
            assert!(out.lock().unwrap().contains("start"));

            // 超时与取消同时发生：cancel 优先标记，但都必须杀组退出。
            let ctl = ExecControl::new();
            let c2 = ctl.clone();
            let h = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(220));
                c2.cancel();
            });
            let t1 = Instant::now();
            let (res, rx, _) = run(raw_plan("/bin/sleep", &["30"], 220), ctl);
            res.unwrap();
            let o = rx.recv_timeout(Duration::from_secs(4)).expect("竞态下也应回调");
            h.join().unwrap();
            assert!(o.cancelled || o.timed_out);
            assert!(t1.elapsed() < Duration::from_secs(3));
        }

        #[test]
        fn parent_exit_kills_background_grandchild_holding_pipe() {
            let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            let t0 = Instant::now();
            let (res, rx, out) = run(raw_plan("/bin/sh", &["-c", "echo parent; (sleep 30 &); exit 0"], 5000), ExecControl::new());
            res.unwrap();
            let o = rx.recv_timeout(Duration::from_secs(3)).expect("应快速回调，不被后台孙进程持管道卡住");
            assert_eq!(o.code, 0);
            assert!(!o.timed_out && !o.cancelled);
            assert!(out.lock().unwrap().contains("parent"));
            assert!(t0.elapsed() < Duration::from_secs(2), "后台孙进程持管道导致卡死：{:?}", t0.elapsed());
        }
    }

}
