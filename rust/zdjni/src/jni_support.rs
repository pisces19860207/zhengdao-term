// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! JNI 参数转换与错误封壳（统一入口，避免各模块各写一套 GetString/throw/catch）。

use crate::error::ZdError;
use jni::objects::{JObjectArray, JString};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

pub fn clear_pending(env: &mut JNIEnv) {
    if let Ok(true) = env.exception_check() {
        let _ = env.exception_clear();
    }
}

pub fn opt_string(env: &mut JNIEnv, s: &JString) -> Result<Option<String>, ZdError> {
    if s.is_null() {
        return Ok(None);
    }
    env.get_string(s)
        .map(|v| Some(v.to_string_lossy().into_owned()))
        .map_err(|e| ZdError::invalid_arg(format!("读取字符串失败: {e}")))
}

pub fn req_string(env: &mut JNIEnv, s: &JString, what: &str) -> Result<String, ZdError> {
    opt_string(env, s)?.ok_or_else(|| ZdError::invalid_arg(format!("参数 {what} 为空")))
}

pub fn read_string_array(env: &mut JNIEnv, arr: jobject_array_t) -> Result<Vec<String>, ZdError> {
    if arr.is_null() {
        return Ok(Vec::new());
    }
    let array: JObjectArray = unsafe { JObjectArray::from_raw(arr) };
    let len = env
        .get_array_length(&array)
        .map_err(|e| ZdError::internal(format!("GetArrayLength failed: {e}")))?;
    let mut out = Vec::with_capacity(len.max(0) as usize);
    for i in 0..len {
        let obj = env
            .get_object_array_element(&array, i)
            .map_err(|e| ZdError::internal(format!("GetObjectArrayElement({i}) failed: {e}")))?;
        let s: JString = obj.into();
        out.push(
            opt_string(env, &s)?.unwrap_or_default(),
        );
    }
    Ok(out)
}

pub type jobject_array_t = jni::sys::jobjectArray;

pub fn jstring_from(env: &mut JNIEnv, s: &str) -> jstring {
    match env.new_string(s) {
        Ok(js) => js.into_raw(),
        Err(_) => {
            clear_pending(env);
            std::ptr::null_mut()
        }
    }
}

pub fn to_json_raw(env: &mut JNIEnv, result: Result<String, ZdError>) -> jstring {
    let json = match result {
        Ok(json) => json,
        Err(e) => e.to_json(),
    };
    jstring_from(env, &json)
}

pub fn to_op_json(env: &mut JNIEnv, result: Result<String, ZdError>) -> jstring {
    let json = match result {
        Ok(value) => format!(
            "{{\"ok\":true,\"value\":\"{}\"}}",
            zhengdao_core::json::json_escape(&value)
        ),
        Err(e) => e.to_json(),
    };
    jstring_from(env, &json)
}

/// 拦截 panic 并转成 `ZdError::Panic`，绝不跨 FFI。
pub fn guard<R>(f: impl FnOnce() -> Result<R, ZdError>) -> Result<R, ZdError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(ZdError::panic()))
}

pub fn throw_runtime(env: &mut JNIEnv, err: ZdError) {
    let _ = env.throw_new("java/lang/RuntimeException", err.to_string());
}

pub fn bool_to_jboolean(v: bool) -> jboolean {
    if v { JNI_TRUE } else { JNI_FALSE }
}

pub fn jint_from_i32(v: i32) -> jint {
    v as jint
}

pub fn jlong_from_i64(v: i64) -> jlong {
    v as jlong
}