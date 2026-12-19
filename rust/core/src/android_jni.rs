// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! Android 平台证书验证器初始化桥（P5 第 24/26 项）。
//!
//! `rustls-platform-verifier` 的 `init_with_env` 签名使用 crates.io `jni` 类型；
//! 为避免 `zdjni` 直接依赖 `jni` crate，由 core 在本模块把它与 `zdjni` 的第一方
//! JNI 句柄在原始指针层面衔接一次。本模块只做指针重解释与转发，不保存任何引用。

use std::ffi::c_void;

/// 用当前线程的 `JNIEnv*` 与 Android `Context` 引用初始化平台证书验证器。
///
/// # Safety 约束（由调用方保证）
/// - `env_raw` 必须是当前 JVM 附着线程内的合法 `JNIEnv*`；
/// - `context_raw` 必须是当前局部帧内有效的 `android.content.Context` 引用。
pub fn init_platform_verifier(env_raw: *mut c_void, context_raw: *mut c_void) -> Result<(), String> {
    if env_raw.is_null() || context_raw.is_null() {
        return Err("JNIEnv 或 Context 为空".to_string());
    }
    // SAFETY: 调用方保证 env_raw 为当前线程合法 JNIEnv*；jni::JNIEnv::from_raw 只包装该指针，不取得所有权。
    let mut env = unsafe { jni::JNIEnv::from_raw(env_raw as *mut jni::sys::JNIEnv) }
        .map_err(|e| format!("包装 JNIEnv 失败: {e}"))?;
    // SAFETY: 调用方保证 context_raw 是当前局部帧内有效的 Context 引用；JObject 仅借用该引用。
    let context = unsafe { jni::objects::JObject::from_raw(context_raw as jni::sys::jobject) };
    rustls_platform_verifier::android::init_with_env(&mut env, context)
        .map_err(|e| format!("初始化 Android 平台证书验证器失败: {e}"))
}