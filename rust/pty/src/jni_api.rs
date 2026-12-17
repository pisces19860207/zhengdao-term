// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! JNI 导出层（仅 Android 目标编译）。
//!
//! 符号名与现有 `com.termux.terminal.JNI` 的 4 个 `static native` 方法逐字一致：
//! - `Java_com_example_zhengdao_zd_terminal_ZdPtyJni_createSubprocess`
//! - `Java_com_example_zhengdao_zd_terminal_ZdPtyJni_setPtyWindowSize`
//! - `Java_com_example_zhengdao_zd_terminal_ZdPtyJni_waitFor`
//! - `Java_com_example_zhengdao_zd_terminal_ZdPtyJni_close`
//! 这样 Kotlin 侧只改 `System.loadLibrary("zd_pty")`，方法声明/调用点零改动（P2 再把包迁到 zd）。
//!
//! 错误契约与 C 版一致：建 pty/fork 失败抛 `java/lang/RuntimeException` 并返回 -1；
//! 任何 Rust panic 都不许跨 FFI，统一兜成 RuntimeException。

use jni::objects::{JClass, JIntArray, JObjectArray, JString};
use jni::sys::{jint, jobjectArray};
use jni::JNIEnv;

fn jstring_to_string(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s)
        .map(|v| v.to_string_lossy().into_owned())
        .map_err(|e| format!("GetStringUTFChars failed: {e}"))
}

/// 读 Java `String[]`；null 视为空数组（C 版对 args/envVars 为 NULL 的处理一致）。
fn read_string_array(env: &mut JNIEnv, arr: jobjectArray) -> Result<Vec<String>, String> {
    if arr.is_null() {
        return Ok(Vec::new());
    }
    let array: JObjectArray = unsafe { JObjectArray::from_raw(arr) };
    let len = env
        .get_array_length(&array)
        .map_err(|e| format!("GetArrayLength failed: {e}"))?;
    let mut out = Vec::with_capacity(len.max(0) as usize);
    for i in 0..len {
        let obj = env
            .get_object_array_element(&array, i)
            .map_err(|e| format!("GetObjectArrayElement({i}) failed: {e}"))?;
        let s: JString = obj.into();
        out.push(jstring_to_string(env, &s)?);
    }
    Ok(out)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdPtyJni_createSubprocess(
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
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<jint, String> {
        let cmd_s = jstring_to_string(&mut env, &cmd)?;
        let cwd_s = jstring_to_string(&mut env, &cwd)?;
        let args_v = read_string_array(&mut env, args)?;
        let env_v = read_string_array(&mut env, env_vars)?;
        let spawned = crate::pty::spawn(
            &cmd_s,
            &cwd_s,
            &args_v,
            &env_v,
            rows,
            columns,
            cell_width,
            cell_height,
        )
        .map_err(|e| format!("createSubprocess failed: {e}"))?;
        // C 版在 fork 之后才写 processIdArray[0]；这里在 return 之前写（调用方只在返回后读）。
        env.set_int_array_region(&process_id, 0, &[spawned.pid as jint])
            .map_err(|e| format!("SetIntArrayRegion(processId) failed: {e}"))?;
        Ok(spawned.master_fd as jint)
    }));
    match outcome {
        Ok(Ok(fd)) => fd,
        Ok(Err(msg)) => {
            let _ = env.throw_new("java/lang/RuntimeException", &msg);
            -1
        }
        Err(_) => {
            let _ = env.throw_new("java/lang/RuntimeException", "zd_pty: native panic in createSubprocess");
            -1
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdPtyJni_setPtyWindowSize(
    _env: JNIEnv,
    _clazz: JClass,
    fd: jint,
    rows: jint,
    cols: jint,
    cell_width: jint,
    cell_height: jint,
) {
    let _ = std::panic::catch_unwind(|| {
        crate::pty::set_window_size(fd, rows, cols, cell_width, cell_height);
    });
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdPtyJni_setPtyUTF8Mode(
    _env: JNIEnv,
    _clazz: JClass,
    fd: jint,
) {
    let _ = std::panic::catch_unwind(|| {
        crate::pty::set_utf8_mode(fd);
    });
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdPtyJni_waitFor(
    _env: JNIEnv,
    _clazz: JClass,
    pid: jint,
) -> jint {
    std::panic::catch_unwind(|| crate::pty::wait_for(pid)).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdPtyJni_close(
    _env: JNIEnv,
    _clazz: JClass,
    fd: jint,
) {
    let _ = std::panic::catch_unwind(|| crate::pty::close_fd(fd));
}
