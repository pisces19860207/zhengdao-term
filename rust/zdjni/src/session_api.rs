// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 自研会话宿主 JNI 层（`com.example.zhengdao.zdjni.ZdJni.sessionHost*`）。
//!
//! 所有句柄经 [`HandleTable`] 管理，ID 单调不复用。默认后端始终是生产
//! `zd_session::SessionHost`（proot + 内核 PTY）；只有显式调用新增的
//! `sessionHostConfigureVseat` + `sessionHostSetEngine(1)` 后，新建句柄才路由到
//! 默认关闭的虚席 host 候选适配层。删除句柄时先摘表再从共享槽位取走后端并立即
//! 析构，即使读/等待线程仍持有句柄槽位引用，也会立刻关闭 guest 进程。

#[cfg(feature = "legacy-pty")]
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::jni_compat::objects::{JByteArray, JClass, JIntArray, JString};
use crate::jni_compat::sys::{jboolean, jint, jlong, jobjectArray, JNI_FALSE, JNI_TRUE};
use crate::jni_compat::JNIEnv;

use crate::error::ZdError;
use crate::handles::HandleTable;
use crate::jni_support::{guard, read_string_array, req_string, throw_runtime};
use crate::vseat_backend::{self, TakeResult, VseatHost, VseatTransport};
#[cfg(feature = "legacy-pty")]
use zd_session::buffer::OutputQueue;
#[cfg(feature = "legacy-pty")]
use zd_session::host::{ExitCell, LaunchSpec, SessionHost};

type VseatSession = zd_vseat::unix::Session;

enum HostBackend {
    #[cfg(feature = "legacy-pty")]
    Legacy(SessionHost),
    Vseat(VseatHost<VseatSession>),
}

type SharedHost = Arc<Mutex<Option<HostBackend>>>;

static HOSTS: OnceLock<HandleTable<SharedHost>> = OnceLock::new();

/// 单次 JNI 写入上限：避免 ByteArray → Vec 复制与持锁外阻塞写无限膨胀。
const MAX_SESSION_WRITE_BYTES: usize = 64 * 1024;
/// 虚席后端非阻塞轮询粒度；仅在 JNI 轮询循环中短暂睡眠，不持宿主锁。
const VSEAT_POLL_INTERVAL: Duration = Duration::from_millis(5);
const VSEAT_WAIT_INTERVAL: Duration = Duration::from_millis(10);

fn hosts() -> &'static HandleTable<SharedHost> {
    HOSTS.get_or_init(HandleTable::new)
}

fn lock_shared(shared: &SharedHost) -> MutexGuard<'_, Option<HostBackend>> {
    shared.lock().unwrap_or_else(|p| p.into_inner())
}

fn lookup_host(handle: jlong) -> Result<SharedHost, ZdError> {
    hosts()
        .with(handle, |slot| slot.clone())
        .ok_or_else(|| ZdError::invalid_handle(handle))
}

fn vseat_error(context: &str, err: impl std::fmt::Display) -> ZdError {
    ZdError::internal(format!("vseat {context}: {err}"))
}

fn write_int_pair(env: &mut JNIEnv, arr: &JIntArray, a: i32, b: i32) -> Result<(), ZdError> {
    env.set_int_array_region(arr, 0, &[a as jint, b as jint])
        .map_err(|e| ZdError::internal(format!("写回 IntArray 失败: {e}")))
}

fn set_errno_result(env: &mut JNIEnv, result: Result<jlong, ZdError>, fallback: jlong) -> jlong {
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(env, e);
            fallback
        }
    }
}

/// 显式选择会话宿主后端：0=生产 SessionHost（默认），1=虚席候选（需先配置传输参数）。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostSetEngine(
    mut env: JNIEnv,
    _clazz: JClass,
    engine: jint,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        vseat_backend::set_engine_mode(engine)
            .map_err(|e| ZdError::invalid_arg(format!("设置会话引擎失败: {e}")))?;
        Ok(0)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

/// 查询当前会话宿主后端：0=生产 SessionHost，1=虚席候选。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostEngine(
    _env: JNIEnv,
    _clazz: JClass,
) -> jint {
    vseat_backend::engine_mode() as jint
}

/// 配置虚席候选传输参数（仅由虚径 P0-3 启动规划库/受控候选入口调用）。
/// 配置本身不会切换默认引擎；默认仍为生产 SessionHost。`vseat-qa` 构建禁用
/// 手工传输参数，防止 QA 绕过 `plan_launch` 走测试 launcher。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostConfigureVseat(
    mut env: JNIEnv,
    _clazz: JClass,
    launcher: JString,
    preload: JString,
    root: JString,
    binds: JString,
    host_root: JString,
    seat_file: JString,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        let launcher_s = req_string(&mut env, &launcher, "launcher")?;
        let preload_s = req_string(&mut env, &preload, "preload")?;
        let root_s = req_string(&mut env, &root, "root")?;
        let binds_s = req_string(&mut env, &binds, "binds")?;
        let host_root_s = req_string(&mut env, &host_root, "hostRoot")?;
        let seat_file_s = req_string(&mut env, &seat_file, "seatFile")?;
        let host_root = if host_root_s.is_empty() {
            None
        } else {
            Some(host_root_s)
        };
        let transport = VseatTransport::new(
            launcher_s,
            preload_s,
            root_s,
            binds_s,
            host_root,
            seat_file_s,
        )
        .map_err(|e| ZdError::invalid_arg(format!("虚席传输参数非法: {e}")))?;
        vseat_backend::configure_transport(transport)
            .map_err(|e| ZdError::internal(format!("保存虚席传输参数失败: {e}")))?;
        Ok(0)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

/// 生产等价启动规划入口：调用 `zd_vpath_launch::plan_launch` 生成
/// cmd/cwd/args/env/binds，并保存虚席 `SessionConfig` 模板。
/// flags: bit0=ws_shared, bit1=storage_granted, bit2=fake_root。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostConfigureVseatPlan(
    mut env: JNIEnv,
    _clazz: JClass,
    rootfs: JString,
    home: JString,
    workspace: JString,
    store_root: JString,
    native_dir: JString,
    guest_cwd: JString,
    mem_limit_mb: jint,
    flags: jint,
    seat_dir: JString,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        let rootfs_s = req_string(&mut env, &rootfs, "rootfs")?;
        let home_s = req_string(&mut env, &home, "home")?;
        let workspace_s = req_string(&mut env, &workspace, "workspace")?;
        let store_root_s = req_string(&mut env, &store_root, "storeRoot")?;
        let native_dir_s = req_string(&mut env, &native_dir, "nativeDir")?;
        let guest_cwd_s = req_string(&mut env, &guest_cwd, "guestCwd")?;
        let seat_dir_s = req_string(&mut env, &seat_dir, "seatDir")?;
        let built = build_plan_config(
            &rootfs_s,
            &home_s,
            &workspace_s,
            &store_root_s,
            &native_dir_s,
            &guest_cwd_s,
            mem_limit_mb,
            flags,
            &seat_dir_s,
        )
        .map_err(|e| ZdError::invalid_arg(format!("虚席启动规划失败: {e}")))?;
        vseat_backend::configure_plan(built)
            .map_err(|e| ZdError::internal(format!("保存虚席启动规划失败: {e}")))?;
        Ok(0)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

#[cfg(unix)]
fn build_plan_config(
    rootfs: &str,
    home: &str,
    workspace: &str,
    store_root: &str,
    native_dir: &str,
    guest_cwd: &str,
    mem_limit_mb: i32,
    flags: i32,
    seat_dir: &str,
) -> Result<vseat_backend::PlanConfig, String> {
    use std::path::Path;
    if seat_dir.is_empty() || seat_dir.contains('\0') {
        return Err("seatDir must not be empty or contain NUL".to_string());
    }
    std::fs::create_dir_all(seat_dir).map_err(|e| format!("创建 seatDir 失败: {e}"))?;
    let native = Path::new(native_dir);
    let launcher = native.join("libzd_sv_launch.so");
    // M6a 生产链：启动器静态内嵌 M5 纯 Rust zd_sv 引擎，无 libzd_sv.so / LD_PRELOAD；
    // preload 传空即不产生 LD_PRELOAD 环境项（见 zd_vpath_launch::plan_launch）。
    let preload = "";
    let mut cfg = zd_vpath_launch::LaunchConfig::new(
        rootfs,
        home,
        workspace,
        store_root,
        launcher,
        preload,
    );
    cfg.ws_shared = flags & 1 != 0;
    cfg.storage_granted = flags & 2 != 0;
    cfg.fake_root = flags & 4 != 0;
    let cwd = if guest_cwd.is_empty() {
        zd_vpath_launch::DEFAULT_GUEST_CWD.to_string()
    } else {
        guest_cwd.to_string()
    };
    let req = zd_vpath_launch::LaunchRequest {
        program: "/bin/bash".to_string(),
        args: Vec::new(),
        cwd,
        env_overrides: Vec::new(),
        mem_limit_mb,
        shell_login: true,
    };
    let plan = zd_vpath_launch::plan_launch(&cfg, &req).map_err(|e| e.0)?;
    let seat_file = format!("{}/vseat-plan-{}.bin", seat_dir.trim_end_matches('/'), std::process::id());
    let config = vseat_backend::session_config_from_plan(&plan, &seat_file, 0, 0)?;
    Ok(vseat_backend::PlanConfig {
        config,
        seat_dir: seat_dir.to_string(),
    })
}

#[cfg(not(unix))]
fn build_plan_config(
    _rootfs: &str,
    _home: &str,
    _workspace: &str,
    _store_root: &str,
    _native_dir: &str,
    _guest_cwd: &str,
    _mem_limit_mb: i32,
    _flags: i32,
    _seat_dir: &str,
) -> Result<vseat_backend::PlanConfig, String> {
    Err("vseat plan launch is only available on unix targets".to_string())
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostCreate(
    mut env: JNIEnv,
    _clazz: JClass,
    cmd: JString,
    cwd: JString,
    args: jobjectArray,
    env_vars: jobjectArray,
    rows: jint,
    columns: jint,
    cell_width: jint,
    cell_height: jint,
    info: JIntArray,
) -> jlong {
    let result = guard(|| -> Result<jlong, ZdError> {
        if rows <= 0 || columns <= 0 {
            return Err(ZdError::invalid_arg(format!(
                "尺寸非法 rows={rows} columns={columns}"
            )));
        }
        if rows > u16::MAX as i32 || columns > u16::MAX as i32 {
            return Err(ZdError::invalid_arg(format!(
                "尺寸过大 rows={rows} columns={columns}"
            )));
        }
        if cell_width < 0 || cell_height < 0 {
            return Err(ZdError::invalid_arg("单元格像素不能为负"));
        }
        let cmd_s = req_string(&mut env, &cmd, "cmd")?;
        let cwd_s = req_string(&mut env, &cwd, "cwd")?;
        let args_v = read_string_array(&mut env, args)?;
        let env_v = read_string_array(&mut env, env_vars)?;
        #[cfg(feature = "legacy-pty")]
        let spec = LaunchSpec {
            cmd: cmd_s,
            cwd: cwd_s,
            args: args_v,
            env: env_v,
            cell_width,
            cell_height,
        };
        #[cfg(not(feature = "legacy-pty"))]
        {
            // vseat-qa: old launch fields are still accepted for JNI signature
            // compatibility but must not be used for spawning.
            let _ = (&cmd_s, &cwd_s, &args_v, &env_v);
        }
        let engine = vseat_backend::engine_mode();
        #[cfg(feature = "legacy-pty")]
        let create_legacy = engine == vseat_backend::ENGINE_LEGACY;
        #[cfg(not(feature = "legacy-pty"))]
        let create_legacy = false;
        if create_legacy {
            #[cfg(feature = "legacy-pty")]
            {
                let (host, spawned) = SessionHost::new(spec, columns as u16, rows as u16)
                    .map_err(|e| ZdError::internal(e.to_string()))?;
                let backend = HostBackend::Legacy(host);
                write_int_pair(&mut env, &info, spawned.pid, spawned.pane_id as i32)?;
                let handle = hosts().insert(Arc::new(Mutex::new(Some(backend))));
                return Ok(handle as jlong);
            }
        }
        if engine == vseat_backend::ENGINE_VSEAT {
            let config = if vseat_backend::current_plan().is_some() {
                vseat_backend::plan_session_config()
                    .map_err(|e| ZdError::invalid_arg(format!("虚席启动参数适配失败: {e}")))?
            } else {
                #[cfg(feature = "legacy-pty")]
                {
                    let transport = vseat_backend::current_transport()
                        .ok_or_else(|| ZdError::internal("vseat transport is not configured"))?;
                    vseat_backend::session_config_from_launch(&transport, &spec)
                        .map_err(|e| ZdError::invalid_arg(format!("虚席启动参数适配失败: {e}")))?
                }
                #[cfg(not(feature = "legacy-pty"))]
                {
                    return Err(ZdError::internal(
                        "vseat plan is not configured in vseat-qa build",
                    ));
                }
            };
            let (backend, pid, pane_id) = {
                let (host, spawned) =
                    VseatHost::new(config, rows as u16, columns as u16, cell_width, cell_height)
                        .map_err(|e| vseat_error("create", e))?;
                (HostBackend::Vseat(host), spawned.pid, spawned.pane_id.raw())
            };
            write_int_pair(&mut env, &info, pid, pane_id as i32)?;
            let handle = hosts().insert(Arc::new(Mutex::new(Some(backend))));
            return Ok(handle as jlong);
        }
        Err(ZdError::internal(format!(
            "会话宿主引擎状态非法 mode={engine}"
        )))
    });
    set_errno_result(&mut env, result, 0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostSplit(
    mut env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    info: JIntArray,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        let shared = lookup_host(handle)?;
        let (pid, pane_id) = {
            let mut guard = lock_shared(&shared);
            let backend = guard
                .as_mut()
                .ok_or_else(|| ZdError::invalid_handle(handle))?;
            match backend {
                #[cfg(feature = "legacy-pty")]
                HostBackend::Legacy(host) => {
                    let spawned = host
                        .split_pane()
                        .map_err(|e| ZdError::internal(e.to_string()))?;
                    (spawned.pid, spawned.pane_id)
                }
                HostBackend::Vseat(host) => {
                    let spawned = host.split_pane().map_err(|e| vseat_error("split", e))?;
                    (spawned.pid, spawned.pane_id.raw())
                }
            }
        };
        write_int_pair(&mut env, &info, pid, pane_id as i32)?;
        Ok(pane_id as jint)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

fn close_session_pane(handle: jlong, pane: u32) -> Result<(), ZdError> {
    let shared = lookup_host(handle)?;
    let mut guard = lock_shared(&shared);
    let backend = guard
        .as_mut()
        .ok_or_else(|| ZdError::invalid_handle(handle))?;
    match backend {
        #[cfg(feature = "legacy-pty")]
        HostBackend::Legacy(host) => {
            host.close_pane(pane)
                .map_err(|e| ZdError::internal(e.to_string()))?;
        }
        HostBackend::Vseat(host) => {
            host.close_pane(pane)
                .map_err(|e| vseat_error("close_pane", e))?;
        }
    }
    Ok(())
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostClosePane(
    mut env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        close_session_pane(handle, pane_id.max(0) as u32)?;
        Ok(0)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostFocus(
    _env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
) -> jboolean {
    let ok = guard(|| -> Result<bool, ZdError> {
        let shared = lookup_host(handle)?;
        let pane = pane_id.max(0) as u32;
        let mut guard = lock_shared(&shared);
        let backend = guard
            .as_mut()
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
        let ok = match backend {
            #[cfg(feature = "legacy-pty")]
            HostBackend::Legacy(host) => host.focus_pane(pane),
            HostBackend::Vseat(host) => host.focus_pane(pane),
        };
        Ok(ok)
    })
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostResize(
    mut env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    columns: jint,
    rows: jint,
    cell_width: jint,
    cell_height: jint,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        if columns <= 0 || rows <= 0 || columns > u16::MAX as i32 || rows > u16::MAX as i32 {
            return Err(ZdError::invalid_arg(format!(
                "尺寸非法 columns={columns} rows={rows}"
            )));
        }
        if cell_width < 0 || cell_height < 0 {
            return Err(ZdError::invalid_arg("单元格像素不能为负"));
        }
        let shared = lookup_host(handle)?;
        let mut guard = lock_shared(&shared);
        let backend = guard
            .as_mut()
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
        let count = match backend {
            #[cfg(feature = "legacy-pty")]
            HostBackend::Legacy(host) => host
                .resize_with_cells(columns as u16, rows as u16, cell_width, cell_height)
                .len(),
            HostBackend::Vseat(host) => host
                .resize_with_cells(columns as u16, rows as u16, cell_width, cell_height)
                .map_err(|e| vseat_error("resize", e))?
                .len(),
        };
        Ok(count as jint)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

enum WriteStep {
    #[cfg(feature = "legacy-pty")]
    Legacy(OwnedFd),
    Done(jint),
}

/// Shared write dispatcher for the JNI entry point and Rust tests.
///
/// Legacy: duplicate the pane write fd under the host lock, then perform the
/// original blocking fd write outside the lock (unchanged).
///
/// Vseat: while holding the host lock only run the bounded line-discipline
/// step and append guest stdin bytes to the per-pane bounded input queue; an
/// independent writer thread drains that queue with `MSG_DONTWAIT`. The return
/// value is the number of input bytes actually accepted into the queue:
/// `0` means queue-full backpressure (caller may retry), a value smaller than
/// `bytes.len()` means partial acceptance of that prefix. The lock is never
/// held across a master socket write, so a non-reading guest cannot block
/// destroy, output/exit polling or later JNI calls.
fn write_session_bytes(handle: jlong, pane_id: jint, bytes: &[u8]) -> Result<jint, ZdError> {
    if bytes.is_empty() {
        return Ok(0);
    }
    let pane = pane_id.max(0) as u32;
    let shared = lookup_host(handle)?;
    let step = {
        let mut guard = lock_shared(&shared);
        let backend = guard
            .as_mut()
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
        match backend {
            #[cfg(feature = "legacy-pty")]
            HostBackend::Legacy(host) => {
                let dup_fd = host
                    .dup_write_fd(pane)
                    .map_err(|e| ZdError::io(e.to_string()))?;
                if dup_fd < 0 {
                    return Err(ZdError::io(format!("非法写 fd={dup_fd}")));
                }
                // SAFETY: dup_write_fd 返回的是本次调用新复制的有效 fd 所有权。
                let owned = unsafe { OwnedFd::from_raw_fd(dup_fd) };
                WriteStep::Legacy(owned)
            }
            HostBackend::Vseat(host) => {
                let accepted = host
                    .write_input(pane, bytes)
                    .map_err(|e| vseat_error("write", e))?;
                WriteStep::Done(accepted as jint)
            }
        }
    };
    match step {
        WriteStep::Done(n) => Ok(n),
        #[cfg(feature = "legacy-pty")]
        WriteStep::Legacy(owned) => {
            let written = zd_session::host::write_to_fd(owned.as_raw_fd(), bytes)
                .map_err(|e| ZdError::io(e.to_string()))?;
            Ok(written as jint)
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostWrite(
    mut env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
    data: JByteArray,
    offset: jint,
    length: jint,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        if offset < 0 || length < 0 {
            return Err(ZdError::invalid_arg("offset/length 不能为负"));
        }
        let arr_len = env
            .get_array_length(&data)
            .map_err(|e| ZdError::internal(format!("GetArrayLength 失败: {e}")))?;
        let end = (offset as i64) + (length as i64);
        if end > arr_len as i64 {
            return Err(ZdError::invalid_arg("写入区间越界"));
        }
        if length == 0 {
            return Ok(0);
        }
        if length as usize > MAX_SESSION_WRITE_BYTES {
            return Err(ZdError::invalid_arg(format!(
                "单次写入过大 length={length}，上限 {MAX_SESSION_WRITE_BYTES}"
            )));
        }
        let mut raw = vec![0i8; length as usize];
        env.get_byte_array_region(&data, offset, &mut raw)
            .map_err(|e| ZdError::internal(format!("读 ByteArray 失败: {e}")))?;
        let bytes: Vec<u8> = raw.into_iter().map(|b| b as u8).collect();
        write_session_bytes(handle, pane_id, &bytes)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

fn poll_vseat_output(
    shared: &SharedHost,
    handle: jlong,
    pane: u32,
    want: usize,
    timeout_ms: i32,
) -> Result<TakeResult, ZdError> {
    let started = Instant::now();
    let timeout = if timeout_ms < 0 {
        None
    } else {
        Some(Duration::from_millis(timeout_ms as u64))
    };
    loop {
        let result = {
            let mut guard = lock_shared(shared);
            let backend = guard
                .as_mut()
                .ok_or_else(|| ZdError::invalid_handle(handle))?;
            match backend {
                #[cfg(feature = "legacy-pty")]
                HostBackend::Legacy(_) => {
                    return Err(ZdError::internal("会话宿主后端在读取期间发生变化"));
                }
                HostBackend::Vseat(host) => host
                    .poll_output(pane, want)
                    .map_err(|e| vseat_error("read", e))?,
            }
        };
        match result {
            TakeResult::Timeout => {
                let Some(limit) = timeout else {
                    std::thread::sleep(VSEAT_POLL_INTERVAL);
                    continue;
                };
                let elapsed = started.elapsed();
                if elapsed >= limit {
                    return Ok(TakeResult::Timeout);
                }
                std::thread::sleep(VSEAT_POLL_INTERVAL.min(limit - elapsed));
            }
            other => return Ok(other),
        }
    }
}

/// 读取 pane 输出：返回 >0 字节数、0 超时、-1 EOF、-2 句柄/pane 无效或错误。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostRead(
    mut env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
    out: JByteArray,
    max_bytes: jint,
    timeout_ms: jint,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        if max_bytes <= 0 {
            return Ok(0);
        }
        let arr_len = env
            .get_array_length(&out)
            .map_err(|e| ZdError::internal(format!("GetArrayLength 失败: {e}")))?;
        if arr_len <= 0 {
            return Ok(0);
        }
        let want = max_bytes.min(arr_len) as usize;
        let pane = pane_id.max(0) as u32;
        let shared = lookup_host(handle)?;
        enum Source {
            #[cfg(feature = "legacy-pty")]
            Legacy(Arc<OutputQueue>),
            Vseat,
        }
        let source = {
            let guard = lock_shared(&shared);
            match guard.as_ref() {
                None => return Ok(-2),
                #[cfg(feature = "legacy-pty")]
                Some(HostBackend::Legacy(host)) => match host.output_queue(pane) {
                    Some(queue) => Source::Legacy(queue),
                    None => return Ok(-2),
                },
                Some(HostBackend::Vseat(_)) => Source::Vseat,
            }
        };
        let outcome = match source {
            #[cfg(feature = "legacy-pty")]
            Source::Legacy(queue) => match queue.take(want, timeout_ms) {
                zd_session::buffer::TakeResult::Data(bytes) => TakeResult::Data(bytes),
                zd_session::buffer::TakeResult::Timeout => TakeResult::Timeout,
                zd_session::buffer::TakeResult::Eof => TakeResult::Eof,
            },
            Source::Vseat => poll_vseat_output(&shared, handle, pane, want, timeout_ms)?,
        };
        match outcome {
            TakeResult::Data(bytes) => {
                let raw: Vec<i8> = bytes.iter().map(|&b| b as i8).collect();
                env.set_byte_array_region(&out, 0, &raw)
                    .map_err(|e| ZdError::internal(format!("写 ByteArray 失败: {e}")))?;
                Ok(bytes.len() as jint)
            }
            TakeResult::Timeout => Ok(0),
            TakeResult::Eof => Ok(-1),
        }
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            // 读线程收到 -2 即结束；不向 UI 抛异常（避免把正常关闭打成崩溃）。
            crate::jni_support::clear_pending(&mut env);
            let _ = e;
            -2
        }
    }
}

/// 阻塞等待 pane 退出，返回退出码；句柄无效或等待失败返回 i32::MIN。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostWait(
    _env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
) -> jint {
    let shared = match lookup_host(handle) {
        Ok(shared) => shared,
        Err(_) => return i32::MIN as jint,
    };
    let pane = pane_id.max(0) as u32;
    #[cfg(feature = "legacy-pty")]
    {
        let legacy_cell: Result<Option<Arc<ExitCell>>, ()> = {
            let mut guard = lock_shared(&shared);
            match guard.as_mut() {
                None => Err(()),
                Some(HostBackend::Legacy(host)) => match host.exit_cell(pane) {
                    Some(cell) => Ok(Some(cell)),
                    None => Err(()),
                },
                Some(HostBackend::Vseat(_)) => Ok(None),
            }
        };
        match legacy_cell {
            Err(()) => return i32::MIN as jint,
            Ok(Some(cell)) => return cell.wait() as jint,
            Ok(None) => {}
        }
    }
    loop {
        let outcome = {
            let mut guard = lock_shared(&shared);
            match guard.as_mut() {
                None => return i32::MIN as jint,
                #[cfg(feature = "legacy-pty")]
                Some(HostBackend::Legacy(_)) => return i32::MIN as jint,
                Some(HostBackend::Vseat(host)) => host.poll_exit(pane),
            }
        };
        match outcome {
            Ok(Some(code)) => return code as jint,
            Ok(None) => std::thread::sleep(VSEAT_WAIT_INTERVAL),
            Err(_) => return i32::MIN as jint,
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostRestart(
    mut env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
    cmd: JString,
    args: jobjectArray,
    info: JIntArray,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        let cmd_s = req_string(&mut env, &cmd, "cmd")?;
        let args_v = read_string_array(&mut env, args)?;
        let pane = pane_id.max(0) as u32;
        let shared = lookup_host(handle)?;
        let (pid, pane_id_raw) = {
            let mut guard = lock_shared(&shared);
            let backend = guard
                .as_mut()
                .ok_or_else(|| ZdError::invalid_handle(handle))?;
            match backend {
                #[cfg(feature = "legacy-pty")]
                HostBackend::Legacy(host) => {
                    let spawned = host
                        .restart_pane(pane, &cmd_s, &args_v)
                        .map_err(|e| ZdError::internal(e.to_string()))?;
                    (spawned.pid, spawned.pane_id)
                }
                HostBackend::Vseat(host) => {
                    let spawned = host
                        .restart_pane(pane, &cmd_s, &args_v)
                        .map_err(|e| vseat_error("restart_pane", e))?;
                    (spawned.pid, spawned.pane_id.raw())
                }
            }
        };
        write_int_pair(&mut env, &info, pid, pane_id_raw as i32)?;
        Ok(0)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostActivePane(
    _env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
) -> jint {
    guard(|| -> Result<jint, ZdError> {
        let shared = lookup_host(handle)?;
        let mut guard = lock_shared(&shared);
        let backend = guard
            .as_mut()
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
        let active = match backend {
            #[cfg(feature = "legacy-pty")]
            HostBackend::Legacy(host) => host.active_pane() as i32,
            HostBackend::Vseat(host) => host.active_pane().map(|id| id as i32).unwrap_or(-1),
        };
        Ok(active as jint)
    })
    .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostPid(
    _env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
) -> jint {
    guard(|| -> Result<jint, ZdError> {
        let shared = lookup_host(handle)?;
        let mut guard = lock_shared(&shared);
        let backend = guard
            .as_mut()
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
        let pid = match backend {
            #[cfg(feature = "legacy-pty")]
            HostBackend::Legacy(host) => host.pane_pid(pane_id.max(0) as u32),
            HostBackend::Vseat(host) => host.pane_pid(pane_id.max(0) as u32),
        };
        Ok(pid.unwrap_or(-1) as jint)
    })
    .unwrap_or(-1)
}

fn destroy_session_handle(handle: jlong) -> Result<(), ZdError> {
    let shared = hosts().with(handle, |slot| slot.clone());
    hosts().remove(handle);
    if let Some(shared) = shared {
        // 先取走后端再在锁外析构：即使读/等待线程仍持有 SharedHost，
        // 也会立即执行 shutdown/join 清理子进程组，不被引用续命拖延。
        let doomed = {
            let mut guard = lock_shared(&shared);
            guard.take()
        };
        drop(doomed);
    }
    Ok(())
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostDestroy(
    _env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
) {
    let _ = guard(|| -> Result<(), ZdError> { destroy_session_handle(handle) });
}

#[cfg(all(test, target_os = "android", feature = "legacy-pty"))]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use zd_vseat::panes::PaneSpawnInfo;
    use zd_vseat::unix::{Session, SessionConfig};

    /// 预注册的有界时间：任何单次候选 `sessionHostWrite` 调用都必须在 500ms 内返回。
    const PREDECLARED_WRITE_CALL_BOUND: Duration = Duration::from_millis(500);
    /// 预注册的有界时间：并发/背压状态下 destroy 与 close 必须在 2s 内完成。
    const PREDECLARED_DESTROY_BOUND: Duration = Duration::from_secs(2);
    const PREDECLARED_RECOVERY_TIMEOUT: Duration = Duration::from_secs(8);
    const PAYLOAD_LEN: usize = 1024 * 1024;
    const PAYLOAD_SHA256: &str = "4bda33b5c6e7e6dfed61cbe7f0c5135b7a84b0d15d5b5eed42b07b7764025115";

    // Guest fd0/1/2 in this host-level real Session harness are the direct
    // socketpair slave (no /dev/tty); stty ioctl fails with ENOTTY, so scripts
    // stay in the default canonical line discipline and inputs are printable
    // 1024-byte lines. That is enough to fill master socket + bounded queue
    // without invoking line-overflow or control-character semantics.
    const ECHO_SCRIPT: &str =
        "printf 'READY-M\\n'; \
         while IFS= read -r line; do printf 'M:%s\\n' \"$line\"; [ \"$line\" = quit ] && exit 0; done";
    const SLEEP_SCRIPT: &str = "printf 'READY-S\\n'; sleep 300";
    const SLEEP_MAIN_SCRIPT: &str = "printf 'READY-MS\\n'; sleep 300";
    const DESTROY_SCRIPT: &str = "printf 'READY-D\\n'; sleep 300";

    fn line_chunk(fill: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 * 1024);
        for _ in 0..64 {
            out.extend(std::iter::repeat(fill).take(1023));
            out.push(b'\n');
        }
        out
    }

    fn recovery_payload() -> Vec<u8> {
        let mut out = Vec::with_capacity(PAYLOAD_LEN);
        let mut line_no = 0usize;
        while out.len() < PAYLOAD_LEN {
            for j in 0..1023 {
                if out.len() >= PAYLOAD_LEN {
                    break;
                }
                out.push(b'A' + ((line_no + j) % 26) as u8);
            }
            if out.len() < PAYLOAD_LEN {
                out.push(b'\n');
            }
            line_no += 1;
        }
        out
    }

    static NEXT_TEST_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TestHost {
        handle: jlong,
        dir: PathBuf,
        main_pid: i32,
        destroyed: bool,
    }

    impl TestHost {
        fn spawn(script: &str) -> Self {
            let n = NEXT_TEST_DIR.fetch_add(1, Ordering::SeqCst);
            let dir = PathBuf::from("/data/local/tmp").join(format!(
                "zd-vseat-wl-{}-{}",
                std::process::id(),
                n
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("mkdir test dir");
            let seat = dir.join("seat.bin");
            let cfg = SessionConfig {
                launcher: "/system/bin/env".to_string(),
                preload: "/system/lib64/liblog.so".to_string(),
                root: "/data/local/tmp/zd-vseat-root".to_string(),
                binds: "/data/local/tmp:/data/local/tmp".to_string(),
                host_root: String::new(),
                seat_file: seat.to_string_lossy().into_owned(),
                guest_path: "/system/bin/sh".to_string(),
                guest_args: vec!["-c".to_string(), script.to_string()],
                extra_env: Vec::new(),
            };
            let (host, spawned) =
                VseatHost::<Session>::new(cfg, 24, 80, 9, 18).expect("spawn real vseat session");
            let shared: SharedHost = Arc::new(Mutex::new(Some(HostBackend::Vseat(host))));
            let handle = hosts().insert(shared);
            Self {
                handle,
                dir,
                main_pid: spawned.pid,
                destroyed: false,
            }
        }

        fn with_vseat<R>(&self, f: impl FnOnce(&mut VseatHost<VseatSession>) -> R) -> R {
            let shared = lookup_host(self.handle).expect("test handle lookup");
            let mut guard = lock_shared(&shared);
            match guard.as_mut().expect("test backend") {
                HostBackend::Vseat(host) => f(host),
                HostBackend::Legacy(_) => panic!("test expects vseat backend"),
            }
        }

        fn split(&self) -> PaneSpawnInfo {
            self.with_vseat(|host| host.split_pane().expect("split pane"))
        }

        fn restart(&self, pane: u32, script: &str) -> PaneSpawnInfo {
            self.with_vseat(|host| {
                host.restart_pane(
                    pane,
                    "/system/bin/sh",
                    &["-c".to_string(), script.to_string()],
                )
                .expect("restart pane")
            })
        }

        fn drain_available(&self, pane: u32, out: &mut Vec<u8>) {
            loop {
                match self.with_vseat(|host| host.poll_output(pane, 4096)) {
                    Ok(TakeResult::Data(bytes)) => out.extend_from_slice(&bytes),
                    Ok(TakeResult::Timeout) | Ok(TakeResult::Eof) => break,
                    Err(_) => break,
                }
            }
        }

        fn read_until_contains(&self, pane: u32, needle: &[u8], timeout: Duration) -> Vec<u8> {
            let deadline = Instant::now() + timeout;
            let mut all = Vec::new();
            let mut eof = false;
            loop {
                let step = self.with_vseat(|host| host.poll_output(pane, 4096));
                match step {
                    Ok(TakeResult::Data(bytes)) => all.extend_from_slice(&bytes),
                    Ok(TakeResult::Timeout) => {}
                    Ok(TakeResult::Eof) => eof = true,
                    Err(e) => panic!("poll output pane {pane} failed: {e}"),
                }
                if all.windows(needle.len()).any(|w| w == needle) {
                    return all;
                }
                if eof {
                    panic!(
                        "pane {pane} EOF before marker {:?}; got {:?}",
                        String::from_utf8_lossy(needle),
                        String::from_utf8_lossy(&all)
                    );
                }
                if Instant::now() >= deadline {
                    panic!(
                        "timeout waiting pane {pane} marker {:?}; got {:?}",
                        String::from_utf8_lossy(needle),
                        String::from_utf8_lossy(&all)
                    );
                }
                thread::sleep(Duration::from_millis(5));
            }
        }

        fn destroy_now(&mut self) -> Duration {
            assert!(!self.destroyed, "test host already destroyed");
            let started = Instant::now();
            destroy_session_handle(self.handle).expect("destroy handle");
            let elapsed = started.elapsed();
            self.destroyed = true;
            elapsed
        }
    }

    impl Drop for TestHost {
        fn drop(&mut self) {
            if !self.destroyed {
                let _ = destroy_session_handle(self.handle);
            }
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn wait_pid_gone(pid: i32, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if !Path::new(&format!("/proc/{pid}")).exists() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn count_writer_threads(pid: i32) -> usize {
        let name = format!("vseat-w-{pid}");
        let Ok(entries) = fs::read_dir("/proc/self/task") else {
            return 0;
        };
        entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                fs::read_to_string(e.path().join("comm"))
                    .map(|s| s.trim() == name)
                    .unwrap_or(false)
            })
            .count()
    }

    struct FloodStats {
        calls: usize,
        attempted: usize,
        zero: usize,
        partial: usize,
        max_call: Duration,
        backpressure_seen: bool,
    }

    impl FloodStats {
        fn new() -> Self {
            Self {
                calls: 0,
                attempted: 0,
                zero: 0,
                partial: 0,
                max_call: Duration::ZERO,
                backpressure_seen: false,
            }
        }

        fn record(&mut self, res: jint, requested: usize, elapsed: Duration) {
            assert!(
                elapsed <= PREDECLARED_WRITE_CALL_BOUND,
                "sessionHostWrite blocked for {elapsed:?} (> {PREDECLARED_WRITE_CALL_BOUND:?}) requested={requested}"
            );
            assert!(
                res >= 0 && (res as usize) <= requested,
                "invalid accepted count res={res} requested={requested}"
            );
            self.calls += 1;
            self.attempted += requested;
            if elapsed > self.max_call {
                self.max_call = elapsed;
            }
            if res == 0 {
                self.zero += 1;
                self.backpressure_seen = true;
            } else if (res as usize) < requested {
                self.partial += 1;
                self.backpressure_seen = true;
            }
        }
    }

    fn flood_until_backpressure(
        handle: jlong,
        pane: u32,
        chunk: &[u8],
        min_attempted: usize,
    ) -> FloodStats {
        let mut stats = FloodStats::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while stats.attempted < min_attempted || !stats.backpressure_seen {
            let started = Instant::now();
            let res = write_session_bytes(handle, pane as jint, chunk).expect("write during flood");
            stats.record(res, chunk.len(), started.elapsed());
            assert!(
                Instant::now() < deadline || stats.backpressure_seen,
                "guest sleeping but no backpressure observed after attempted={} calls={}",
                stats.attempted,
                stats.calls
            );
        }
        stats
    }

    #[test]
    fn legacy_backend_write_destroy_regression() {
        let spec = LaunchSpec {
            cmd: "/system/bin/sh".to_string(),
            cwd: "/data/local/tmp".to_string(),
            args: vec![
                "sh".to_string(),
                "-c".to_string(),
                "printf 'LREADY\\n'; while IFS= read -r line; do printf 'L:%s\\n' \"$line\"; done"
                    .to_string(),
            ],
            env: Vec::new(),
            cell_width: 9,
            cell_height: 18,
        };
        let (host, spawned) = SessionHost::new(spec, 80, 24).expect("spawn legacy SessionHost");
        let pid = spawned.pid;
        let handle = hosts().insert(Arc::new(Mutex::new(Some(HostBackend::Legacy(host)))));
        struct HandleCleanup(jlong);
        impl Drop for HandleCleanup {
            fn drop(&mut self) {
                let _ = destroy_session_handle(self.0);
            }
        }
        let _cleanup = HandleCleanup(handle);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut output = Vec::new();
        loop {
            let queue = {
                let shared = lookup_host(handle).expect("legacy handle");
                let guard = lock_shared(&shared);
                match guard.as_ref().expect("legacy backend") {
                    HostBackend::Legacy(host) => host.output_queue(1).expect("legacy queue"),
                    HostBackend::Vseat(_) => panic!("legacy test got vseat backend"),
                }
            };
            match queue.take(4096, 100) {
                TakeResult::Data(bytes) => output.extend_from_slice(&bytes),
                TakeResult::Timeout => {}
                TakeResult::Eof => {}
            }
            if output.windows(b"LREADY".len()).any(|w| w == b"LREADY") {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "legacy guest did not emit LREADY: {:?}",
                String::from_utf8_lossy(&output)
            );
        }
        let started = Instant::now();
        let written = write_session_bytes(handle, 1, b"ping\n").expect("legacy write");
        let write_elapsed = started.elapsed();
        assert_eq!(written, 5);
        assert!(write_elapsed <= PREDECLARED_WRITE_CALL_BOUND);
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut output = Vec::new();
        loop {
            let queue = {
                let shared = lookup_host(handle).expect("legacy handle");
                let guard = lock_shared(&shared);
                match guard.as_ref().expect("legacy backend") {
                    HostBackend::Legacy(host) => host.output_queue(1).expect("legacy queue"),
                    HostBackend::Vseat(_) => panic!("legacy test got vseat backend"),
                }
            };
            match queue.take(4096, 100) {
                TakeResult::Data(bytes) => output.extend_from_slice(&bytes),
                TakeResult::Timeout => {}
                TakeResult::Eof => {}
            }
            if output.windows(b"L:ping".len()).any(|w| w == b"L:ping") {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "legacy guest did not echo L:ping: {:?}",
                String::from_utf8_lossy(&output)
            );
        }
        let started = Instant::now();
        destroy_session_handle(handle).expect("legacy destroy");
        let destroy_elapsed = started.elapsed();
        assert!(destroy_elapsed <= PREDECLARED_DESTROY_BOUND);
        assert!(wait_pid_gone(pid, Duration::from_secs(1)));
        assert!(write_session_bytes(handle, 1, b"after").is_err());
        println!(
            "LEGACY_OK write_ms={} destroy_ms={} pid={}",
            write_elapsed.as_millis(),
            destroy_elapsed.as_millis(),
            pid
        );
    }

    #[test]
    fn backpressure_then_recovery_preserves_order_and_bounded_write() {
        let script = "printf 'READY-R\\n'; \
                      sleep 2; /system/bin/head -c 1048576 | /system/bin/sha256sum";
        let mut host = TestHost::spawn(script);
        host.read_until_contains(1, b"READY-R", Duration::from_secs(5));
        let payload = recovery_payload();
        let chunk = 64 * 1024usize;
        let mut stats = FloodStats::new();
        let mut offset = 0usize;
        let mut output = Vec::new();
        // Fill the backlog while the guest is still sleeping; >=1 MiB attempted.
        while stats.attempted < PAYLOAD_LEN {
            let req = chunk.min(payload.len() - offset);
            if req == 0 {
                break;
            }
            let started = Instant::now();
            let res =
                write_session_bytes(host.handle, 1, &payload[offset..offset + req]).expect("write");
            stats.record(res, req, started.elapsed());
            if res > 0 {
                offset += res as usize;
            }
        }
        assert!(
            stats.backpressure_seen,
            "expected backpressure while guest sleeps; attempted={} accepted={} calls={}",
            stats.attempted, offset, stats.calls
        );
        assert!(
            stats.zero > 0,
            "expected queue-full backpressure while guest sleeps; attempted={} accepted={} zero={} partial={}",
            stats.attempted, offset, stats.zero, stats.partial
        );
        let flood_calls = stats.calls;
        let flood_attempted = stats.attempted;
        let flood_zero = stats.zero;
        let flood_partial = stats.partial;
        let flood_max_call = stats.max_call;
        // Guest resumes reading after sleep; retry queue-full responses and finish
        // exactly the same byte stream. Every write call must stay bounded.
        let recovery_started = Instant::now();
        let deadline = recovery_started + PREDECLARED_RECOVERY_TIMEOUT;
        let mut recovery_zero = 0usize;
        while offset < payload.len() {
            let req = chunk.min(payload.len() - offset);
            let started = Instant::now();
            let res =
                write_session_bytes(host.handle, 1, &payload[offset..offset + req]).expect("write");
            stats.record(res, req, started.elapsed());
            host.drain_available(1, &mut output);
            if res == 0 {
                recovery_zero += 1;
                thread::sleep(Duration::from_millis(5));
            } else {
                offset += res as usize;
            }
            assert!(
                Instant::now() < deadline,
                "recovery timeout offset={offset} recovery_zero={recovery_zero}"
            );
        }
        assert_eq!(offset, PAYLOAD_LEN);
        let wait_deadline = Instant::now() + Duration::from_secs(5);
        loop {
            host.drain_available(1, &mut output);
            if output
                .windows(PAYLOAD_SHA256.len())
                .any(|w| w == PAYLOAD_SHA256.as_bytes())
            {
                break;
            }
            if Instant::now() >= wait_deadline {
                panic!(
                    "sha256 mismatch/recovery order failure; tail={:?}",
                    String::from_utf8_lossy(&output[output.len().saturating_sub(512)..])
                );
            }
            thread::sleep(Duration::from_millis(5));
        }
        let text = String::from_utf8_lossy(&output);
        assert!(
            text.contains(PAYLOAD_SHA256),
            "sha256 mismatch/recovery order failure: {:?}",
            String::from_utf8_lossy(&output[output.len().saturating_sub(512)..])
        );
        let recovery_elapsed = recovery_started.elapsed();
        let destroy_elapsed = host.destroy_now();
        assert!(
            destroy_elapsed <= PREDECLARED_DESTROY_BOUND,
            "destroy blocked {destroy_elapsed:?}"
        );
        assert_eq!(
            count_writer_threads(host.main_pid),
            0,
            "writer thread leaked after destroy"
        );
        assert!(wait_pid_gone(host.main_pid, Duration::from_secs(1)));
        assert!(write_session_bytes(host.handle, 1, b"after-destroy").is_err());
        println!(
            "BACKPRESSURE_RECOVERY_OK flood_calls={} flood_attempted={} flood_zero={} flood_partial={} flood_max_call_ms={} total_calls={} total_attempted={} zero={} partial={} max_call_ms={} recovery_ms={} recovery_zero={} destroy_ms={} pid={} writer_threads_after=0",
            flood_calls,
            flood_attempted,
            flood_zero,
            flood_partial,
            flood_max_call.as_millis(),
            stats.calls,
            stats.attempted,
            stats.zero,
            stats.partial,
            stats.max_call.as_millis(),
            recovery_elapsed.as_millis(),
            recovery_zero,
            destroy_elapsed.as_millis(),
            host.main_pid
        );
    }

    #[test]
    fn concurrent_destroy_during_backpressure_bounded_and_clean() {
        let mut host = TestHost::spawn(DESTROY_SCRIPT);
        host.read_until_contains(1, b"READY-D", Duration::from_secs(5));
        let pid = host.main_pid;
        let chunk = line_chunk(b'Q');
        let flood = flood_until_backpressure(host.handle, 1, &chunk, PAYLOAD_LEN);
        assert!(flood.backpressure_seen);
        assert!(
            flood.zero > 0,
            "expected real queue-full backpressure; zero={} partial={}",
            flood.zero,
            flood.partial
        );
        let handle = host.handle;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_writer = Arc::clone(&stop);
        let (tx, rx) = mpsc::channel();
        let writer = thread::spawn(move || {
            let buf = vec![b'W'; 64 * 1024];
            let mut calls = 0u64;
            let mut errors = 0u64;
            loop {
                if stop_writer.load(Ordering::SeqCst) {
                    break;
                }
                match write_session_bytes(handle, 1, &buf) {
                    Ok(_) => calls += 1,
                    Err(_) => {
                        errors += 1;
                        break;
                    }
                }
            }
            let _ = tx.send((calls, errors));
        });
        thread::sleep(Duration::from_millis(10));
        let destroy_elapsed = host.destroy_now();
        stop.store(true, Ordering::SeqCst);
        assert!(
            destroy_elapsed <= PREDECLARED_DESTROY_BOUND,
            "destroy under concurrent write blocked {destroy_elapsed:?}"
        );
        let (writer_calls, writer_errors) = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("concurrent writer thread did not exit in bound");
        writer.join().expect("join concurrent writer thread");
        assert_eq!(count_writer_threads(pid), 0, "writer thread leaked");
        assert!(wait_pid_gone(pid, Duration::from_secs(1)));
        assert!(write_session_bytes(host.handle, 1, b"after").is_err());
        assert!(close_session_pane(host.handle, 1).is_err());
        destroy_session_handle(host.handle).expect("destroy idempotent");
        println!(
            "BACKPRESSURE_DESTROY_OK flood_calls={} flood_attempted={} flood_zero={} flood_partial={} flood_max_call_ms={} destroy_ms={} writer_calls={} writer_errors={} pid={} writer_threads_after=0",
            flood.calls,
            flood.attempted,
            flood.zero,
            flood.partial,
            flood.max_call.as_millis(),
            destroy_elapsed.as_millis(),
            writer_calls,
            writer_errors,
            pid
        );
    }

    #[test]
    fn pane_isolation_split_backpressure_keeps_main_io_and_close_bounded() {
        let mut host = TestHost::spawn(ECHO_SCRIPT);
        host.read_until_contains(1, b"READY-M", Duration::from_secs(5));
        let split = host.split();
        let split_pane = split.pane_id.raw();
        let old_split_pid = split.pid;
        let restarted = host.restart(split_pane, SLEEP_SCRIPT);
        let split_pid = restarted.pid;
        assert!(wait_pid_gone(old_split_pid, Duration::from_secs(1)));
        host.read_until_contains(split_pane, b"READY-S", Duration::from_secs(5));
        let chunk = line_chunk(b'Q');
        let flood = flood_until_backpressure(host.handle, split_pane, &chunk, PAYLOAD_LEN);
        assert!(flood.backpressure_seen);
        assert!(
            flood.zero > 0,
            "expected real queue-full backpressure; zero={} partial={}",
            flood.zero,
            flood.partial
        );
        let started = Instant::now();
        let accepted = write_session_bytes(host.handle, 1, b"ping\n").expect("main write");
        let main_write_elapsed = started.elapsed();
        assert_eq!(accepted, 5);
        assert!(
            main_write_elapsed <= PREDECLARED_WRITE_CALL_BOUND,
            "main write blocked {main_write_elapsed:?} while split pane backpressured"
        );
        host.read_until_contains(1, b"M:ping", Duration::from_secs(2));
        let started = Instant::now();
        close_session_pane(host.handle, split_pane).expect("close split");
        let close_elapsed = started.elapsed();
        assert!(
            close_elapsed <= PREDECLARED_DESTROY_BOUND,
            "close split blocked {close_elapsed:?}"
        );
        assert!(wait_pid_gone(split_pid, Duration::from_secs(1)));
        assert!(write_session_bytes(host.handle, split_pane as jint, b"x").is_err());
        let accepted =
            write_session_bytes(host.handle, 1, b"pong\n").expect("main write after close");
        assert_eq!(accepted, 5);
        host.read_until_contains(1, b"M:pong", Duration::from_secs(2));
        let destroy_elapsed = host.destroy_now();
        assert!(destroy_elapsed <= PREDECLARED_DESTROY_BOUND);
        assert!(wait_pid_gone(host.main_pid, Duration::from_secs(1)));
        assert_eq!(count_writer_threads(host.main_pid), 0);
        println!(
            "PANE_ISOLATION_SPLIT_OK flood_calls={} flood_attempted={} flood_max_call_ms={} main_write_ms={} close_ms={} destroy_ms={} split_pid={} main_pid={}",
            flood.calls,
            flood.attempted,
            flood.max_call.as_millis(),
            main_write_elapsed.as_millis(),
            close_elapsed.as_millis(),
            destroy_elapsed.as_millis(),
            split_pid,
            host.main_pid
        );
    }

    #[test]
    fn pane_isolation_main_backpressure_keeps_split_io_and_close_bounded() {
        let mut host = TestHost::spawn(SLEEP_MAIN_SCRIPT);
        host.read_until_contains(1, b"READY-MS", Duration::from_secs(5));
        let split = host.split();
        let split_pane = split.pane_id.raw();
        let restarted = host.restart(split_pane, ECHO_SCRIPT);
        let split_pid = restarted.pid;
        host.read_until_contains(split_pane, b"READY-M", Duration::from_secs(5));
        let chunk = line_chunk(b'Q');
        let flood = flood_until_backpressure(host.handle, 1, &chunk, PAYLOAD_LEN);
        assert!(flood.backpressure_seen);
        assert!(
            flood.zero > 0,
            "expected real queue-full backpressure; zero={} partial={}",
            flood.zero,
            flood.partial
        );
        let started = Instant::now();
        let accepted =
            write_session_bytes(host.handle, split_pane as jint, b"ping\n").expect("split write");
        let split_write_elapsed = started.elapsed();
        assert_eq!(accepted, 5);
        assert!(
            split_write_elapsed <= PREDECLARED_WRITE_CALL_BOUND,
            "split write blocked {split_write_elapsed:?} while main pane backpressured"
        );
        host.read_until_contains(split_pane, b"M:ping", Duration::from_secs(2));
        let started = Instant::now();
        let main_again =
            write_session_bytes(host.handle, 1, &chunk).expect("main write while full");
        let main_again_elapsed = started.elapsed();
        assert!(
            main_again_elapsed <= PREDECLARED_WRITE_CALL_BOUND,
            "backpressured main write blocked {main_again_elapsed:?}"
        );
        assert!(main_again >= 0 && (main_again as usize) <= chunk.len());
        let started = Instant::now();
        close_session_pane(host.handle, split_pane).expect("close split");
        let close_elapsed = started.elapsed();
        assert!(close_elapsed <= PREDECLARED_DESTROY_BOUND);
        assert!(wait_pid_gone(split_pid, Duration::from_secs(1)));
        let destroy_elapsed = host.destroy_now();
        assert!(
            destroy_elapsed <= PREDECLARED_DESTROY_BOUND,
            "destroy blocked {destroy_elapsed:?} with main backpressured"
        );
        assert!(wait_pid_gone(host.main_pid, Duration::from_secs(1)));
        assert_eq!(count_writer_threads(host.main_pid), 0);
        assert!(write_session_bytes(host.handle, 1, b"after").is_err());
        println!(
            "PANE_ISOLATION_MAIN_OK flood_calls={} flood_attempted={} flood_max_call_ms={} split_write_ms={} main_again={} main_again_ms={} close_ms={} destroy_ms={} split_pid={} main_pid={}",
            flood.calls,
            flood.attempted,
            flood.max_call.as_millis(),
            split_write_elapsed.as_millis(),
            main_again,
            main_again_elapsed.as_millis(),
            close_elapsed.as_millis(),
            destroy_elapsed.as_millis(),
            split_pid,
            host.main_pid
        );
    }
}
