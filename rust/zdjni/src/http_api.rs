// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! HTTP 客户端 JNI 出口（P5 第 24 项）：把 `zhengdao_core::http` 暴露给 Kotlin。
//!
//! - `nativeHttpInit(context)`：进程启动时调用一次，安装 Android 平台证书验证器所需的
//!   ClassLoader / Context（rustls-platform-verifier）；非 Android 目标不会编到这里。
//! - `nativeHttpFetch(...)`：小文件（索引、文本）GET，返回字节数组，失败返回 null。
//! - `nativeHttpDownload(...)`：大文件多源下载（续传/分片/校验），返回 JSON 结果串。
//! - `nativeHttpReleaseIdle()` / `nativeHttpCancel(token)`：释放空闲连接、取消任务。

use crate::jni_compat::objects::{JClass, JObject, JString};
use crate::jni_compat::sys::{jboolean, jbyteArray, jint, jstring, JNI_FALSE};
use crate::jni_compat::JNIEnv;

use crate::error::ZdError;
use crate::jni_support::{guard, jstring_from, opt_string, req_string};

/// Kotlin: `ZdJni.nativeHttpInit(context: Context): Boolean`
///
/// 必须在任何 HTTPS 请求之前调用；重复调用是幂等的（平台验证器内部只初始化一次）。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeHttpInit(
    mut env: JNIEnv,
    _class: JClass,
    context: JObject,
) -> jboolean {
    let ok = guard(|| {
        if context.is_null() {
            return Err(ZdError::invalid_arg("context 为空"));
        }
        zhengdao_core::android_jni::init_platform_verifier(
            env.raw_env_ptr(),
            context.as_raw(),
        )
            .map_err(|e| ZdError::internal(format!("初始化 Android 平台证书验证器失败: {e}")))
    })
    .is_ok();
    if ok {
        1
    } else {
        JNI_FALSE
    }
}

/// Kotlin: `ZdJni.nativeHttpFetch(url, maxBytes, proxy, timeoutMs): ByteArray?`
///
/// 只走内存小文件路径（默认上限 4 MiB）；非 2xx / 超限 / 网络失败 / Rust 不可用均返回 null，
/// 由 Kotlin 侧 fail-closed 报错，不静默回退到其他 HTTP 实现。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeHttpFetch(
    mut env: JNIEnv,
    _class: JClass,
    url: JString,
    max_bytes: jint,
    proxy: JString,
    timeout_ms: jint,
) -> jbyteArray {
    let result = guard(|| -> Result<Vec<u8>, ZdError> {
        let url_s = req_string(&mut env, &url, "url")?;
        let proxy_s = opt_string(&mut env, &proxy)?;
        let cap = if max_bytes <= 0 {
            zhengdao_core::zdhttp::MAX_SMALL_FILE_BYTES
        } else {
            (max_bytes as usize).min(zhengdao_core::zdhttp::MAX_SMALL_FILE_BYTES)
        };
        let timeout = if timeout_ms <= 0 {
            60_000u64
        } else {
            timeout_ms as u64
        };
        zhengdao_core::zdhttp::fetch_bytes(&url_s, cap, proxy_s.as_deref(), timeout)
            .map_err(ZdError::from_message)
    });
    match result {
        Ok(bytes) => match env.byte_array_from_slice(&bytes) {
            Ok(arr) => arr.into_raw(),
            Err(_) => {
                crate::jni_support::clear_pending(&mut env);
                std::ptr::null_mut()
            }
        },
        Err(_) => {
            crate::jni_support::clear_pending(&mut env);
            std::ptr::null_mut()
        }
    }
}

/// Kotlin: `ZdJni.nativeHttpDownload(urlsJoined, dest, expectedSha, options): String?`
///
/// 返回 `{"ok":true,"sha256":"..."}` 或 `{"ok":false,"kind":"...","error":"..."}`；
/// 参数转换失败/panic 返回 null。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeHttpDownload(
    mut env: JNIEnv,
    _class: JClass,
    urls_joined: JString,
    dest: JString,
    expected_sha: JString,
    options: JString,
) -> jstring {
    let result = guard(|| -> Result<String, ZdError> {
        let urls = req_string(&mut env, &urls_joined, "urlsJoined")?;
        let dest_s = req_string(&mut env, &dest, "dest")?;
        let sha_s = opt_string(&mut env, &expected_sha)?;
        let opts_s = opt_string(&mut env, &options)?;
        Ok(zhengdao_core::zdhttp::download_json(
            &urls,
            &dest_s,
            sha_s.as_deref(),
            opts_s.as_deref(),
        ))
    });
    match result {
        Ok(json) => jstring_from(&mut env, &json),
        Err(_) => {
            crate::jni_support::clear_pending(&mut env);
            std::ptr::null_mut()
        }
    }
}

/// Kotlin: `ZdJni.nativeHttpReleaseIdle()`
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeHttpReleaseIdle(
    _env: JNIEnv,
    _class: JClass,
) {
    let _ = std::panic::catch_unwind(zhengdao_core::zdhttp::release_idle_resources);
}

/// Kotlin: `ZdJni.nativeHttpCancel(token)`
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeHttpCancel(
    mut env: JNIEnv,
    _class: JClass,
    token: JString,
) {
    let result = guard(|| -> Result<(), ZdError> {
        let t = opt_string(&mut env, &token)?;
        if let Some(t) = t.as_deref() {
            zhengdao_core::zdhttp::cancel(t);
        }
        Ok(())
    });
    if result.is_err() {
        crate::jni_support::clear_pending(&mut env);
    }
}
