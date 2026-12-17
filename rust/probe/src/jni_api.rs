// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! JNI 导出层（仅 Android 目标编译）。
//!
//! Kotlin：`com.example.zhengdao.terminal.ZdCapabilities.nativeProbe(): String`
//! （Kotlin `object` 的成员方法 ⇒ JNI 第二个参数是 `this` 对象，用 `JObject` 接）。
//! 返回单行 `ZD_PROBE ...`；任何 panic 都不许跨 FFI，统一兜成 `ZD_PROBE error=...`。

use jni::objects::JObject;
use jni::JNIEnv;

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_terminal_ZdCapabilities_nativeProbe(
    env: JNIEnv,
    _this: JObject,
) -> jni::sys::jstring {
    let line = std::panic::catch_unwind(|| crate::linux::probe_all().line())
        .unwrap_or_else(|_| "ZD_PROBE error=panic".to_string());
    match env.new_string(line) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}
