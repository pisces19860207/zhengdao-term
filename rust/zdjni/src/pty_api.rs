// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 统一 JNI 桥的 PTY 分册（`Java_com_example_zhengdao_zdjni_ZdJni_*`）。
//! 参数转换 / 统一错误 ZdError / panic 兜底均走 `jni_support`。

use crate::error::ZdError;
use crate::jni_support::{guard, read_string_array, req_string, throw_runtime};
use crate::jni_compat::objects::{JClass, JIntArray, JString};
use crate::jni_compat::sys::{jint, jobjectArray};
use crate::jni_compat::JNIEnv;

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_createSubprocess(
    mut env: JNIEnv,
    _clazz: JClass,
    cmd: JString,
    cwd: JString,
    args: jobjectArray,
    env_vars: jobjectArray,
    process_id: JIntArray,
    rows: jint,
    columns: jint,
    cell_width: jint,
    cell_height: jint,
) -> jint {
    let outcome = guard(|| -> Result<jint, ZdError> {
        let cmd_s = req_string(&mut env, &cmd, "cmd")?;
        let cwd_s = req_string(&mut env, &cwd, "cwd")?;
        let args_v = read_string_array(&mut env, args)?;
        let env_v = read_string_array(&mut env, env_vars)?;
        let spawned = zd_pty::pty::spawn(
            &cmd_s,
            &cwd_s,
            &args_v,
            &env_v,
            rows,
            columns,
            cell_width,
            cell_height,
        )
        .map_err(|e| ZdError::internal(format!("createSubprocess failed: {e}")))?;
        let pid = spawned.pid();
        let master_fd = spawned.master_fd();
        env.set_int_array_region(&process_id, 0, &[pid as jint])
            .map_err(|e| ZdError::internal(format!("SetIntArrayRegion(processId) failed: {e}")))?;
        // pid 回写成功后才把 fd/pid 的所有权交给 Kotlin；失败时 `spawned` 在返回前 Drop，
        // 自动关闭 master fd 并杀掉、回收子进程，不会泄漏孤儿或僵尸。
        let (master_fd, _pid) = spawned.into_raw();
        Ok(master_fd as jint)
    });
    match outcome {
        Ok(fd) => fd,
        Err(e) => {
            throw_runtime(&mut env, e);
            -1
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_setPtyWindowSize(
    _env: JNIEnv,
    _clazz: JClass,
    fd: jint,
    rows: jint,
    cols: jint,
    cell_width: jint,
    cell_height: jint,
) {
    let _ = guard(|| {
        zd_pty::pty::set_window_size(fd, rows, cols, cell_width, cell_height);
        Ok(())
    });
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_setPtyUTF8Mode(
    _env: JNIEnv,
    _clazz: JClass,
    fd: jint,
) {
    let _ = guard(|| {
        zd_pty::pty::set_utf8_mode(fd);
        Ok(())
    });
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_waitFor(
    _env: JNIEnv,
    _clazz: JClass,
    pid: jint,
) -> jint {
    guard(|| Ok(zd_pty::pty::wait_for(pid))).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_close(
    _env: JNIEnv,
    _clazz: JClass,
    fd: jint,
) {
    let _ = guard(|| {
        zd_pty::pty::close_fd(fd);
        Ok(())
    });
}