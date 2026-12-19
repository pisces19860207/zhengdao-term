// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 自研会话宿主 JNI 层（`com.example.zhengdao.zdjni.ZdJni.sessionHost*`）。
//!
//! 所有句柄经 [`HandleTable<SessionHost>`] 管理，ID 单调不复用；阻塞读/等待退出
//! 都先在锁内克隆队列/退出信标，释放句柄锁后再阻塞，绝不持锁阻塞其它 pane 操作。

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::OnceLock;

use crate::jni_compat::objects::{JByteArray, JClass, JIntArray, JString};
use crate::jni_compat::sys::{jboolean, jint, jlong, jobjectArray, JNI_FALSE, JNI_TRUE};
use crate::jni_compat::JNIEnv;

use crate::error::ZdError;
use crate::handles::HandleTable;
use crate::jni_support::{guard, read_string_array, req_string, throw_runtime};
use zd_session::buffer::TakeResult;
use zd_session::host::{LaunchSpec, SessionHost};

static HOSTS: OnceLock<HandleTable<SessionHost>> = OnceLock::new();

/// 单次 JNI 写入上限：避免 ByteArray → Vec 复制与持锁外阻塞写无限膨胀。
const MAX_SESSION_WRITE_BYTES: usize = 64 * 1024;

fn hosts() -> &'static HandleTable<SessionHost> {
    HOSTS.get_or_init(HandleTable::new)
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
        let (host, spawned) = SessionHost::new(spec, columns as u16, rows as u16)
            .map_err(|e| ZdError::internal(e.to_string()))?;
        write_int_pair(&mut env, &info, spawned.pid, spawned.pane_id as i32)?;
        let handle = hosts().insert(host);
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
        let spawned = hosts()
            .with(handle, |host| host.split_pane())
            .ok_or_else(|| ZdError::invalid_handle(handle))?
            .map_err(|e| ZdError::internal(e.to_string()))?;
        write_int_pair(&mut env, &info, spawned.pid, spawned.pane_id as i32)?;
        Ok(spawned.pane_id as jint)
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
        hosts()
            .with(handle, |host| host.close_pane(pane_id.max(0) as u32))
            .ok_or_else(|| ZdError::invalid_handle(handle))?
            .map_err(|e| ZdError::internal(e.to_string()))?;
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
        Ok(hosts()
            .with(handle, |host| host.focus_pane(pane_id.max(0) as u32))
            .ok_or_else(|| ZdError::invalid_handle(handle))?)
    })
    .unwrap_or(false);
    if ok { JNI_TRUE } else { JNI_FALSE }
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
        let geom = hosts()
            .with(handle, |host| {
                host.resize_with_cells(columns as u16, rows as u16, cell_width, cell_height)
            })
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
        Ok(geom.len() as jint)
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
        // 只在句柄锁内 dup 一份写 fd，阻塞写放到锁外；OwnedFd 保证任何路径都会关闭副本。
        let dup_fd = hosts()
            .with(handle, |host| host.dup_write_fd(pane_id.max(0) as u32))
            .ok_or_else(|| ZdError::invalid_handle(handle))?
            .map_err(|e| ZdError::io(e.to_string()))?;
        let owned = unsafe { OwnedFd::from_raw_fd(dup_fd) };
        let written = zd_session::host::write_to_fd(owned.as_raw_fd(), &bytes)
            .map_err(|e| ZdError::io(e.to_string()))?;
        Ok(written as jint)
    });
    match result {
        Ok(v) => v,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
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
        let queue = hosts()
            .with(handle, |host| host.output_queue(pane_id.max(0) as u32))
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
        let Some(queue) = queue else {
            return Ok(-2);
        };
        match queue.take(want, timeout_ms) {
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

/// 阻塞等待 pane 退出，返回退出码；句柄无效返回 `WAIT_FAILED`(-2147483648?) 用 i32::MIN。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_sessionHostWait(
    _env: JNIEnv,
    _clazz: JClass,
    handle: jlong,
    pane_id: jint,
) -> jint {
    let cell = guard(|| -> Result<Option<_>, ZdError> {
        Ok(hosts()
            .with(handle, |host| host.exit_cell(pane_id.max(0) as u32))
            .ok_or_else(|| ZdError::invalid_handle(handle))?)
    })
    .unwrap_or(None);
    match cell {
        Some(cell) => cell.wait() as jint,
        None => i32::MIN as jint,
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
        let spawned = hosts()
            .with(handle, |host| host.restart_pane(pane_id.max(0) as u32, &cmd_s, &args_v))
            .ok_or_else(|| ZdError::invalid_handle(handle))?
            .map_err(|e| ZdError::internal(e.to_string()))?;
        write_int_pair(&mut env, &info, spawned.pid, spawned.pane_id as i32)?;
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
        let active = hosts()
            .with(handle, |host| host.active_pane())
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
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
        let pid = hosts()
            .with(handle, |host| host.pane_pid(pane_id.max(0) as u32))
            .ok_or_else(|| ZdError::invalid_handle(handle))?;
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
        hosts().remove(handle);
        Ok(())
    });
}