// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 证道终端虚径（zd_sv）P0-3 会话宿主候选 CLI。
//!
//! 用法：
//!   zd_vpath_host run --rootfs DIR --home DIR --workspace DIR --store-root DIR \
//!     --launcher FILE --preload FILE [--guest-store-root /opt/zhengdao] \
//!     [--cols 80 --rows 24 --cell-w 10 --cell-h 20] [--mem-limit-mb N] \
//!     [--cwd /root] [--ws-shared 0|1] [--storage-granted 0|1] \
//!     [--fake-root 0|1] [--timeout-ms N] [--result FILE] [--env K=V]... \
//!     (--shell-login | -- PROGRAM [ARGS...])
//!
//! stdout 是 guest PTY 原始输出；宿主结果写到 --result 指定文件（key=value 行）。
//! 退出码：guest 正常退出原样返回 0..=255；被信号杀返回 128+sig；超时 124；宿主/规划错误 125。
//! 结果文件中的 WAIT_STATUS 保留生产口径（负信号号 / WAIT_FAILED 哨兵），WAIT_FAILED 不得当 0。

use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use zd_vpath_host::launch::{
    plan_diagnostics, plan_launch, LaunchConfig, LaunchRequest,
};
use zd_vpath_host::{shell_exit_code, signal_of, SessionSpec, VpathSession};
use zd_pty::winsize::WAIT_FAILED;

const DEFAULT_TIMEOUT_MS: u64 = 120_000;

#[derive(Debug, Clone)]
struct RunArgs {
    rootfs: PathBuf,
    home: PathBuf,
    workspace: PathBuf,
    store_root: PathBuf,
    guest_store_root: String,
    launcher: PathBuf,
    preload: PathBuf,
    ws_shared: bool,
    storage_granted: bool,
    fake_root: bool,
    cols: u16,
    rows: u16,
    cell_width: i32,
    cell_height: i32,
    mem_limit_mb: i32,
    cwd: String,
    timeout_ms: u64,
    result: Option<PathBuf>,
    input_file: Option<PathBuf>,
    env_overrides: Vec<String>,
    shell_login: bool,
    program_and_args: Vec<String>,
}

fn parse_bool(flag: &str, value: &str) -> Result<bool, String> {
    match value {
        "1" | "true" | "TRUE" | "yes" => Ok(true),
        "0" | "false" | "FALSE" | "no" => Ok(false),
        _ => Err(format!("{flag} 需要 0|1，实际 {value:?}")),
    }
}

fn take_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("{flag} 缺少参数值"))
}

fn parse_args(args: &[String]) -> Result<RunArgs, String> {
    if args.is_empty() || args[0] != "run" {
        return Err("用法: zd_vpath_host run <flags> (--shell-login | -- PROGRAM [ARGS...])".to_string());
    }
    let mut rootfs: Option<PathBuf> = None;
    let mut home: Option<PathBuf> = None;
    let mut workspace: Option<PathBuf> = None;
    let mut store_root: Option<PathBuf> = None;
    let mut guest_store_root = zd_vpath_host::launch::DEFAULT_GUEST_STORE_ROOT.to_string();
    let mut launcher: Option<PathBuf> = None;
    let mut preload: Option<PathBuf> = None;
    let mut ws_shared = false;
    let mut storage_granted = false;
    let mut fake_root = true;
    let mut cols: u16 = 80;
    let mut rows: u16 = 24;
    let mut cell_width: i32 = 10;
    let mut cell_height: i32 = 20;
    let mut mem_limit_mb: i32 = 0;
    let mut cwd = "/root".to_string();
    let mut timeout_ms = DEFAULT_TIMEOUT_MS;
    let mut result: Option<PathBuf> = None;
    let mut input_file: Option<PathBuf> = None;
    let mut env_overrides: Vec<String> = Vec::new();
    let mut shell_login = false;
    let mut positionals: Vec<String> = Vec::new();

    let mut i = 1usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            positionals.extend(args[i + 1..].iter().cloned());
            break;
        }
        if !a.starts_with("--") {
            positionals.extend(args[i..].iter().cloned());
            break;
        }
        match a.as_str() {
            "--rootfs" => rootfs = Some(PathBuf::from(take_value(args, &mut i, a)?)),
            "--home" => home = Some(PathBuf::from(take_value(args, &mut i, a)?)),
            "--workspace" => workspace = Some(PathBuf::from(take_value(args, &mut i, a)?)),
            "--store-root" => store_root = Some(PathBuf::from(take_value(args, &mut i, a)?)),
            "--guest-store-root" => guest_store_root = take_value(args, &mut i, a)?,
            "--launcher" => launcher = Some(PathBuf::from(take_value(args, &mut i, a)?)),
            "--preload" => preload = Some(PathBuf::from(take_value(args, &mut i, a)?)),
            "--ws-shared" => ws_shared = parse_bool(a, &take_value(args, &mut i, a)?)?,
            "--storage-granted" => {
                storage_granted = parse_bool(a, &take_value(args, &mut i, a)?)?
            }
            "--fake-root" => fake_root = parse_bool(a, &take_value(args, &mut i, a)?)?,
            "--cols" => {
                cols = take_value(args, &mut i, a)?
                    .parse::<u16>()
                    .map_err(|_| "--cols 必须为 u16".to_string())?
            }
            "--rows" => {
                rows = take_value(args, &mut i, a)?
                    .parse::<u16>()
                    .map_err(|_| "--rows 必须为 u16".to_string())?
            }
            "--cell-w" => {
                cell_width = take_value(args, &mut i, a)?
                    .parse::<i32>()
                    .map_err(|_| "--cell-w 必须为 i32".to_string())?
            }
            "--cell-h" => {
                cell_height = take_value(args, &mut i, a)?
                    .parse::<i32>()
                    .map_err(|_| "--cell-h 必须为 i32".to_string())?
            }
            "--mem-limit-mb" => {
                mem_limit_mb = take_value(args, &mut i, a)?
                    .parse::<i32>()
                    .map_err(|_| "--mem-limit-mb 必须为 i32".to_string())?
            }
            "--cwd" => cwd = take_value(args, &mut i, a)?,
            "--timeout-ms" => {
                timeout_ms = take_value(args, &mut i, a)?
                    .parse::<u64>()
                    .map_err(|_| "--timeout-ms 必须为正整数".to_string())?
            }
            "--result" => result = Some(PathBuf::from(take_value(args, &mut i, a)?)),
            "--input-file" => input_file = Some(PathBuf::from(take_value(args, &mut i, a)?)),
            "--env" => env_overrides.push(take_value(args, &mut i, a)?),
            "--shell-login" => shell_login = true,
            other => return Err(format!("未知参数: {other}")),
        }
        i += 1;
    }

    if shell_login {
        if !positionals.is_empty() {
            return Err("--shell-login 模式不接受 PROGRAM/ARGS 位置参数".to_string());
        }
    } else if positionals.is_empty() {
        return Err("非 --shell-login 模式必须通过 -- PROGRAM [ARGS...] 指定命令".to_string());
    }

    Ok(RunArgs {
        rootfs: rootfs.ok_or("缺少 --rootfs")?,
        home: home.ok_or("缺少 --home")?,
        workspace: workspace.ok_or("缺少 --workspace")?,
        store_root: store_root.ok_or("缺少 --store-root")?,
        guest_store_root,
        launcher: launcher.ok_or("缺少 --launcher")?,
        // M6a 生产链：省略 --preload（或传空）⇒ 启动器静态内嵌 Rust 引擎，不注入 LD_PRELOAD。
        preload: preload.unwrap_or_default(),
        ws_shared,
        storage_granted,
        fake_root,
        cols,
        rows,
        cell_width,
        cell_height,
        mem_limit_mb,
        cwd,
        timeout_ms,
        result,
        input_file,
        env_overrides,
        shell_login,
        program_and_args: positionals,
    })
}

fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

fn write_result(path: &Option<PathBuf>, lines: &[(String, String)]) -> Result<(), String> {
    let Some(path) = path else {
        return Ok(());
    };
    let mut text = String::new();
    for (k, v) in lines {
        if k.contains(['\n', '\r', '=']) || v.contains(['\n', '\r']) {
            return Err(format!("结果字段含换行/等号: {k}={v:?}"));
        }
        text.push_str(k);
        text.push('=');
        text.push_str(v);
        text.push('\n');
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建结果目录 {} 失败: {e}", parent.display()))?;
        }
    }
    fs::write(path, text).map_err(|e| format!("写结果文件 {} 失败: {e}", path.display()))
}

fn result_lines_base(ok: bool) -> Vec<(String, String)> {
    vec![
        ("ZD_VPATH_HOST_RESULT".to_string(), "1".to_string()),
        ("ZD_VPATH_HOST_OK".to_string(), if ok { "1" } else { "0" }.to_string()),
    ]
}

fn push_kv(lines: &mut Vec<(String, String)>, k: &str, v: impl ToString) {
    lines.push((k.to_string(), v.to_string()));
}

/// 输入完整性校验（评审阻断 1）：`--input-file` 的写入必须全量落账，
/// 不完整即报错并由调用方非零退出，不得静默截断后把 n 记入 input_bytes。
/// `write_input_until` 的契约是"只有全量写完才返回 Ok"，这里再拦一道，
/// 防止未来实现回归时输入被截断。
fn ensure_input_complete(written: usize, total: usize) -> Result<usize, String> {
    if written == total {
        Ok(written)
    } else {
        Err(format!(
            "输入写入不完整：{total} 字节仅写入 {written}，拒绝截断"
        ))
    }
}

#[cfg(test)]
mod input_complete_tests {
    use super::ensure_input_complete;

    #[test]
    fn full_write_is_ok() {
        assert_eq!(ensure_input_complete(5, 5), Ok(5));
        assert_eq!(ensure_input_complete(0, 0), Ok(0));
    }

    #[test]
    fn partial_write_is_rejected() {
        assert!(ensure_input_complete(3, 5).is_err());
        assert!(ensure_input_complete(0, 5).is_err());
    }
}

fn run() -> i32 {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let a = match parse_args(&raw_args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("ZD_VPATH_HOST_ERROR={}", one_line(&e));
            return 125;
        }
    };

    let mut cfg = LaunchConfig::new(
        a.rootfs.clone(),
        a.home.clone(),
        a.workspace.clone(),
        a.store_root.clone(),
        a.launcher.clone(),
        a.preload.clone(),
    );
    cfg.guest_store_root = a.guest_store_root.clone();
    cfg.ws_shared = a.ws_shared;
    cfg.storage_granted = a.storage_granted;
    cfg.fake_root = a.fake_root;

    let req = if a.shell_login {
        let mut r = LaunchRequest::login_shell(a.mem_limit_mb);
        r.cwd = a.cwd.clone();
        r.env_overrides = a.env_overrides.clone();
        r
    } else {
        let program = a.program_and_args[0].clone();
        let cmd_args = a.program_and_args[1..].to_vec();
        let mut r = LaunchRequest::command(program, cmd_args, a.cwd.clone());
        r.mem_limit_mb = a.mem_limit_mb;
        r.env_overrides = a.env_overrides.clone();
        r
    };

    let plan = match plan_launch(&cfg, &req) {
        Ok(p) => p,
        Err(e) => {
            let msg = one_line(&e.0);
            eprintln!("ZD_VPATH_HOST_ERROR=plan: {msg}");
            let mut lines = result_lines_base(false);
            push_kv(&mut lines, "ZD_VPATH_HOST_PLAN_OK", 0);
            push_kv(&mut lines, "ZD_VPATH_HOST_ERROR", &msg);
            if let Err(we) = write_result(&a.result, &lines) {
                eprintln!("ZD_VPATH_HOST_ERROR=result_write: {}", one_line(&we));
            }
            return 125;
        }
    };

    let plan_log = plan.clone();
    let spec = match SessionSpec::from_plan(plan, a.cols, a.rows, a.cell_width, a.cell_height) {
        Ok(s) => s,
        Err(e) => {
            let msg = one_line(&e.to_string());
            eprintln!("ZD_VPATH_HOST_ERROR=spec: {msg}");
            let mut lines = result_lines_base(false);
            push_kv(&mut lines, "ZD_VPATH_HOST_PLAN_OK", 0);
            push_kv(&mut lines, "ZD_VPATH_HOST_ERROR", &msg);
            if let Err(we) = write_result(&a.result, &lines) {
                eprintln!("ZD_VPATH_HOST_ERROR=result_write: {}", one_line(&we));
            }
            return 125;
        }
    };

    for d in plan_diagnostics(&plan_log) {
        eprintln!("ZD_VPATH_HOST_PLAN_{}", one_line(&d));
    }
    eprintln!(
        "ZD_VPATH_HOST_READY cmd={} cwd={} guest_cwd={} guest_program={} binds={} env={}",
        plan_log.cmd,
        plan_log.cwd,
        plan_log.guest_cwd,
        plan_log.guest_program,
        plan_log.binds.len(),
        plan_log.env.len()
    );

    let mut session = match VpathSession::start(spec) {
        Ok(s) => s,
        Err(e) => {
            let msg = one_line(&e.to_string());
            eprintln!("ZD_VPATH_HOST_ERROR=spawn: {msg}");
            let mut lines = result_lines_base(false);
            push_kv(&mut lines, "ZD_VPATH_HOST_PLAN_OK", 1);
            push_kv(&mut lines, "ZD_VPATH_HOST_SPAWN_OK", 0);
            push_kv(&mut lines, "ZD_VPATH_HOST_ERROR", &msg);
            push_kv(&mut lines, "ZD_VPATH_HOST_CMD", &plan_log.cmd);
            push_kv(&mut lines, "ZD_VPATH_HOST_CWD", &plan_log.cwd);
            push_kv(&mut lines, "ZD_VPATH_HOST_GUEST_CWD", &plan_log.guest_cwd);
            push_kv(&mut lines, "ZD_VPATH_HOST_GUEST_PROGRAM", &plan_log.guest_program);
            push_kv(&mut lines, "ZD_VPATH_HOST_BINDS_SPEC", &plan_log.binds_spec);
            if let Err(we) = write_result(&a.result, &lines) {
                eprintln!("ZD_VPATH_HOST_ERROR=result_write: {}", one_line(&we));
            }
            return 125;
        }
    };

    let pane_pid = session.pid();
    eprintln!("ZD_VPATH_HOST_SPAWNED pane_pid={pane_pid} cols={} rows={}", a.cols, a.rows);

    // P0-3 加固：超时计时起点前移到 --input-file 处理之前；输入写入改用
    // write_input_until（poll POLLOUT 限界），PTY 缓冲满且 guest 不消费时
    // 不再无限阻塞在计时之前。输入耗时计入同一 timeout 预算。
    let start = Instant::now();
    let timeout = Duration::from_millis(a.timeout_ms);
    let mut input_bytes: usize = 0;
    if let Some(path) = &a.input_file {
        let input_res: Result<usize, String> = (|| {
            // 先 stat 拒绝非普通文件（FIFO 等路径会让 fs::read 阻塞）。
            let md = fs::metadata(path)
                .map_err(|e| format!("读取 --input-file {} 失败: {e}", path.display()))?;
            if !md.is_file() {
                return Err(format!("--input-file 不是普通文件: {}", path.display()));
            }
            let bytes = fs::read(path)
                .map_err(|e| format!("读取 --input-file {} 失败: {e}", path.display()))?;
            if bytes.len() > 64 * 1024 {
                return Err(format!("--input-file 过大（{} > 65536）", bytes.len()));
            }
            let budget = timeout.saturating_sub(start.elapsed());
            let n = session
                .write_input_until(&bytes, budget)
                .map_err(|e| format!("写入 PTY 输入失败: {e}"))?;
            ensure_input_complete(n, bytes.len())
        })();
        match input_res {
            Ok(n) => input_bytes = n,
            Err(e) => {
                let msg = one_line(&e);
                session.shutdown();
                eprintln!("ZD_VPATH_HOST_ERROR=input: {msg}");
                let mut lines = result_lines_base(false);
                push_kv(&mut lines, "ZD_VPATH_HOST_PLAN_OK", 1);
                push_kv(&mut lines, "ZD_VPATH_HOST_SPAWN_OK", 1);
                push_kv(&mut lines, "ZD_VPATH_HOST_ERROR", &msg);
                if let Err(we) = write_result(&a.result, &lines) {
                    eprintln!("ZD_VPATH_HOST_ERROR=result_write: {}", one_line(&we));
                }
                return 125;
            }
        }
    }

    let mut total_bytes: u64 = 0;
    let mut timed_out = false;
    let mut io_error: Option<String> = None;
    let stdout = io::stdout();
    let mut out_lock = stdout.lock();
    let mut write_out = |chunk: &[u8]| -> Result<(), String> {
        if chunk.is_empty() {
            return Ok(());
        }
        out_lock
            .write_all(chunk)
            .map_err(|e| format!("stdout write: {e}"))?;
        out_lock.flush().map_err(|e| format!("stdout flush: {e}"))?;
        total_bytes = total_bytes.saturating_add(chunk.len() as u64);
        Ok(())
    };

    loop {
        let chunk = session.read_output(8192, 100);
        if let Err(e) = write_out(&chunk) {
            io_error = Some(e);
            session.shutdown();
            break;
        }
        if session.exit_status().is_some() {
            // leader 已回收；把 PTY 中剩余输出排空（最多 2s），不把正常退出误判超时。
            let drain_deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let c = session.read_output(8192, 50);
                if let Err(e) = write_out(&c) {
                    io_error = Some(e);
                    break;
                }
                if c.is_empty() && (session.output_eof() || Instant::now() >= drain_deadline) {
                    break;
                }
            }
            break;
        }
        if start.elapsed() >= timeout {
            timed_out = true;
            session.shutdown();
            break;
        }
    }

    let wait_status = session.exit_status().unwrap_or(WAIT_FAILED);
    session.shutdown();
    let wait_failed = wait_status == WAIT_FAILED;
    let exit_code = shell_exit_code(wait_status);
    let signal = signal_of(wait_status);
    let host_ok = !timed_out && !wait_failed && io_error.is_none();

    eprintln!(
        "ZD_VPATH_HOST_DONE wait_status={wait_status} exit_code={exit_code} signal={signal} timed_out={} wait_failed={} bytes={total_bytes}",
        if timed_out { 1 } else { 0 },
        if wait_failed { 1 } else { 0 }
    );
    if let Some(e) = &io_error {
        eprintln!("ZD_VPATH_HOST_ERROR=host_io: {}", one_line(e));
    }

    let mut lines = result_lines_base(host_ok);
    push_kv(&mut lines, "ZD_VPATH_HOST_PLAN_OK", 1);
    push_kv(&mut lines, "ZD_VPATH_HOST_SPAWN_OK", 1);
    push_kv(&mut lines, "ZD_VPATH_HOST_CMD", &plan_log.cmd);
    push_kv(&mut lines, "ZD_VPATH_HOST_CWD", &plan_log.cwd);
    push_kv(&mut lines, "ZD_VPATH_HOST_GUEST_CWD", &plan_log.guest_cwd);
    push_kv(&mut lines, "ZD_VPATH_HOST_GUEST_PROGRAM", &plan_log.guest_program);
    push_kv(&mut lines, "ZD_VPATH_HOST_ARGS_COUNT", plan_log.args.len());
    push_kv(&mut lines, "ZD_VPATH_HOST_ENV_COUNT", plan_log.env.len());
    push_kv(&mut lines, "ZD_VPATH_HOST_BINDS_COUNT", plan_log.binds.len());
    push_kv(&mut lines, "ZD_VPATH_HOST_BINDS_SPEC_BYTES", plan_log.binds_spec.len());
    push_kv(&mut lines, "ZD_VPATH_HOST_BINDS_SPEC", &plan_log.binds_spec);
    push_kv(&mut lines, "ZD_VPATH_HOST_FAKE_ROOT", if a.fake_root { 1 } else { 0 });
    push_kv(&mut lines, "ZD_VPATH_HOST_WS_SHARED", if a.ws_shared { 1 } else { 0 });
    push_kv(&mut lines, "ZD_VPATH_HOST_STORAGE_GRANTED", if a.storage_granted { 1 } else { 0 });
    push_kv(&mut lines, "ZD_VPATH_HOST_COLS", a.cols);
    push_kv(&mut lines, "ZD_VPATH_HOST_ROWS", a.rows);
    push_kv(&mut lines, "ZD_VPATH_HOST_CELL_W", a.cell_width);
    push_kv(&mut lines, "ZD_VPATH_HOST_CELL_H", a.cell_height);
    push_kv(&mut lines, "ZD_VPATH_HOST_MEM_LIMIT_MB", a.mem_limit_mb);
    push_kv(&mut lines, "ZD_VPATH_HOST_SHELL_LOGIN", if a.shell_login { 1 } else { 0 });
    push_kv(&mut lines, "ZD_VPATH_HOST_PANE_PID", pane_pid);
    push_kv(&mut lines, "ZD_VPATH_HOST_WAIT_STATUS", wait_status);
    push_kv(&mut lines, "ZD_VPATH_HOST_EXIT_CODE", exit_code);
    push_kv(&mut lines, "ZD_VPATH_HOST_SIGNAL", signal);
    push_kv(&mut lines, "ZD_VPATH_HOST_WAIT_FAILED", if wait_failed { 1 } else { 0 });
    push_kv(&mut lines, "ZD_VPATH_HOST_TIMED_OUT", if timed_out { 1 } else { 0 });
    push_kv(&mut lines, "ZD_VPATH_HOST_OUTPUT_BYTES", total_bytes);
    push_kv(&mut lines, "ZD_VPATH_HOST_INPUT_BYTES", input_bytes);
    push_kv(&mut lines, "ZD_VPATH_HOST_PLAN_WARNINGS", plan_log.warnings.join(" | "));
    if let Some(e) = &io_error {
        push_kv(&mut lines, "ZD_VPATH_HOST_ERROR", one_line(e));
    }
    if let Err(we) = write_result(&a.result, &lines) {
        eprintln!("ZD_VPATH_HOST_ERROR=result_write: {}", one_line(&we));
        return 125;
    }

    if timed_out {
        124
    } else if wait_failed || io_error.is_some() {
        125
    } else {
        // 0..=255 直接返回；信号映射为 128+sig，便于调用方从进程 rc 粗略识别。
        exit_code.clamp(0, 255)
    }
}

fn main() {
    std::process::exit(run());
}
