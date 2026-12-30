// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 自研会话宿主 JNI 层（`com.example.zhengdao.zdjni.ZdJni.sessionHost*`）。
//!
//! 所有句柄经 [`HandleTable`] 管理，ID 单调不复用。默认后端始终是生产
//! `zd_session::SessionHost`（proot + 内核 PTY）；只有显式调用新增的
//! `sessionHostConfigureVseat` + `sessionHostSetEngine(1)` 后，新建句柄才路由到
//! 默认关闭的虚席 host 候选适配层。删除句柄时先摘表再从共享槽位取走后端并立即
//! 析构，即使读/等待线程仍持有句柄槽位引用，也会立刻关闭 guest 进程。

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::jni_compat::objects::{JByteArray, JClass, JIntArray, JString};
use crate::jni_compat::sys::{jboolean, jint, jlong, jobjectArray, JNI_FALSE, JNI_TRUE};
use crate::jni_compat::JNIEnv;

use crate::error::ZdError;
use crate::handles::HandleTable;
use crate::jni_support::{guard, read_string_array, req_string, throw_runtime};
use crate::vseat_backend::{self, VseatHost, VseatTransport};
use zd_session::buffer::{OutputQueue, TakeResult};
use zd_session::host::{ExitCell, LaunchSpec, SessionHost};

type VseatSession = zd_vseat_host::unix::Session;

enum HostBackend {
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
/// 配置本身不会切换默认引擎；默认仍为生产 SessionHost。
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
        let spec = LaunchSpec {
            cmd: cmd_s,
            cwd: cwd_s,
            args: args_v,
            env: env_v,
            cell_width,
            cell_height,
        };
        let engine = vseat_backend::engine_mode();
        let (backend, pid, pane_id) = if engine == vseat_backend::ENGINE_LEGACY {
            let (host, spawned) = SessionHost::new(spec, columns as u16, rows as u16)
                .map_err(|e| ZdError::internal(e.to_string()))?;
            (HostBackend::Legacy(host), spawned.pid, spawned.pane_id)
        } else if engine == vseat_backend::ENGINE_VSEAT {
            let transport = vseat_backend::current_transport()
                .ok_or_else(|| ZdError::internal("vseat transport is not configured"))?;
            let config = vseat_backend::session_config_from_launch(&transport, &spec)
                .map_err(|e| ZdError::invalid_arg(format!("虚席启动参数适配失败: {e}")))?;
            let (host, spawned) =
                VseatHost::new(config, rows as u16, columns as u16, cell_width, cell_height)
                    .map_err(|e| vseat_error("create", e))?;
            (HostBackend::Vseat(host), spawned.pid, spawned.pane_id.raw())
        } else {
            return Err(ZdError::internal(format!(
                "会话宿主引擎状态非法 mode={engine}"
            )));
        };
        write_int_pair(&mut env, &info, pid, pane_id as i32)?;
        let handle = hosts().insert(Arc::new(Mutex::new(Some(backend))));
        Ok(handle as jlong)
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

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostClosePane(
    mut env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
) -> jint {
    let result = guard(|| -> Result<jint, ZdError> {
        let shared = lookup_host(handle)?;
        let pane = pane_id.max(0) as u32;
        let mut guard = lock_shared(&shared);
        let backend = guard
            .as_mut()
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
        match backend {
            HostBackend::Legacy(host) => {
                host.close_pane(pane)
                    .map_err(|e| ZdError::internal(e.to_string()))?;
            }
            HostBackend::Vseat(host) => {
                host.close_pane(pane)
                    .map_err(|e| vseat_error("close_pane", e))?;
            }
        }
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
    Legacy(OwnedFd),
    Done(jint),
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
        let pane = pane_id.max(0) as u32;
        let shared = lookup_host(handle)?;
        // 旧 SessionHost 只在句柄锁内 dup 一份写 fd，阻塞写放到锁外；虚席后端
        // 的 feed 本身为非阻塞写/行规程入队，在适配器锁内完成并返回实际消费字节。
        let step = {
            let mut guard = lock_shared(&shared);
            let backend = guard
                .as_mut()
                .ok_or_else(|| ZdError::invalid_handle(handle))?;
            match backend {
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
                    let written = host
                        .write_input(pane, &bytes)
                        .map_err(|e| vseat_error("write", e))?;
                    WriteStep::Done(written as jint)
                }
            }
        };
        match step {
            WriteStep::Done(n) => Ok(n),
            WriteStep::Legacy(owned) => {
                let written = zd_session::host::write_to_fd(owned.as_raw_fd(), &bytes)
                    .map_err(|e| ZdError::io(e.to_string()))?;
                Ok(written as jint)
            }
        }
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
            Legacy(Arc<OutputQueue>),
            Vseat,
        }
        let source = {
            let guard = lock_shared(&shared);
            match guard.as_ref() {
                None => return Ok(-2),
                Some(HostBackend::Legacy(host)) => match host.output_queue(pane) {
                    Some(queue) => Source::Legacy(queue),
                    None => return Ok(-2),
                },
                Some(HostBackend::Vseat(_)) => Source::Vseat,
            }
        };
        let outcome = match source {
            Source::Legacy(queue) => queue.take(want, timeout_ms),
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
    loop {
        let outcome = {
            let mut guard = lock_shared(&shared);
            match guard.as_mut() {
                None => return i32::MIN as jint,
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
            HostBackend::Legacy(host) => host.pane_pid(pane_id.max(0) as u32),
            HostBackend::Vseat(host) => host.pane_pid(pane_id.max(0) as u32),
        };
        Ok(pid.unwrap_or(-1) as jint)
    })
    .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostDestroy(
    _env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
) {
    let _ = guard(|| -> Result<(), ZdError> {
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
    });
}
