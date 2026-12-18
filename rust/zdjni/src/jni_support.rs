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
    // Java String 是 UTF-16，天然表达不了非法路径字节；这里用 jni 的 JavaStr→String
    // （内部按 modified UTF-8/CESU-8 正确还原补充平面字符，仅孤立代理项会变成 U+FFFD），
    // 不用 CStr::to_string_lossy（会把 CESU-8 代理对当非法 UTF-8 拆成两个替换符）。
    env.get_string(s)
        .map(|v| Some(String::from(v)))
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
    // 不按不可信的 len 直接预分配：超大数组的 len×24B 可能直接分配失败 abort。
    let mut out = Vec::with_capacity(initial_array_capacity(len));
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

/// 数组结果集的初始预分配上限：真实长度仍由循环逐项读取决定，只限制一次性预分配。
const INITIAL_ARRAY_CAPACITY_LIMIT: usize = 4096;

fn initial_array_capacity(len: jint) -> usize {
    len.max(0).min(INITIAL_ARRAY_CAPACITY_LIMIT as jint) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_array_capacity_is_bounded() {
        assert_eq!(initial_array_capacity(-1), 0);
        assert_eq!(initial_array_capacity(10), 10);
        assert_eq!(initial_array_capacity(4096), 4096);
        assert_eq!(initial_array_capacity(i32::MAX), INITIAL_ARRAY_CAPACITY_LIMIT);
    }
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
///
/// 注意：`AssertUnwindSafe` 只保证 panic 不穿过 FFI，不做回滚——闭包执行到一半 panic 时，
/// 已经写下的状态仍留原处。会修改共享对象不变量的入口必须自己保证“panic 后对象失效”：
/// 例如 [`crate::handles::HandleTable::with`] 捕获到闭包 panic 会先摘除该句柄再继续 unwind，
/// 后续访问只会看到无效句柄，而不是半更新状态。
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