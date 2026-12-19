// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 统一 JNI 桥的 probe 分册（`Java_com_example_zhengdao_zdjni_ZdJni_nativeProbe`）。
//! 返回单行 `ZD_PROBE ...`；任何 panic 都由统一 guard 拦住，兜成 `ZD_PROBE error=PANIC`。

use crate::jni_compat::objects::JObject;
use crate::jni_compat::JNIEnv;

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeProbe(
    mut env: JNIEnv,
    _this: JObject,
) -> crate::jni_compat::sys::jstring {
    let line = crate::jni_support::guard(|| Ok(zd_probe::linux::probe_all().line()))
        .unwrap_or_else(|e| format!("ZD_PROBE error={}", e.code.as_str()));
    crate::jni_support::jstring_from(&mut env, &line)
}