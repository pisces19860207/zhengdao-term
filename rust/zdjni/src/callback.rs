// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 线程与回调管理（统一）：
//! - `with_env`：Rust 回调线程若未附着 JVM，自动 attach/guard，调用结束自动 detach；
//! - 回调失败统一清 pending exception（E-022 教训）；
//! - 进度回调统一指向 `com/example/zhengdao/zdjni/ZdJni.onProgress`。

use std::sync::atomic::{AtomicBool, Ordering};

use jni::objects::JValue;
use jni::JNIEnv;
use jni::JavaVM;

use crate::jni_support::clear_pending;

/// 在已附着或新附着的 JNIEnv 上执行回调；任何 Java 异常都会被清掉，不冒顶。
pub fn with_env<R>(
    vm: &JavaVM,
    f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<R>,
) -> Option<R> {
    if let Ok(mut env) = vm.get_env() {
        let res = f(&mut env);
        if res.is_err() {
            clear_pending(&mut env);
        }
        return res.ok();
    }
    match vm.attach_current_thread() {
        Ok(mut guard) => {
            let res = f(&mut guard);
            if res.is_err() {
                clear_pending(&mut guard);
            }
            res.ok()
        }
        Err(_) => None,
    }
}

static PROGRESS_DISABLED: AtomicBool = AtomicBool::new(false);

pub fn reset_progress_callback() {
    PROGRESS_DISABLED.store(false, Ordering::Relaxed);
}

pub fn report_progress(env: &mut JNIEnv, entries: u64, name: &str) {
    if PROGRESS_DISABLED.load(Ordering::Relaxed) {
        return;
    }
    let result = (|| -> jni::errors::Result<()> {
        let cls = env.find_class("com/example/zhengdao/zdjni/ZdJni")?;
        let jentries = env.new_string(format!("{entries}"))?;
        let jname = env.new_string(name)?;
        env.call_static_method(
            cls,
            "onProgress",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(&jentries), JValue::Object(&jname)],
        )?;
        Ok(())
    })();
    if result.is_err() {
        PROGRESS_DISABLED.store(true, Ordering::Relaxed);
        let _ = env.exception_clear();
    }
}