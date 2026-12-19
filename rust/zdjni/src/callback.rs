// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 线程与回调管理（统一）：
//! - `with_env`：Rust 回调线程若未附着 JVM，自动 attach/guard，调用结束自动 detach；
//! - 回调失败统一清 pending exception（E-022 教训）；
//! - 进度回调统一指向 `com/example/zhengdao/zdjni/ZdJni.onProgress`。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::jni_compat::objects::{GlobalRef, JValue};
use crate::jni_compat::JNIEnv;
use crate::jni_compat::JavaVM;

use crate::jni_support::clear_pending;

/// 在已附着或新附着的 JNIEnv 上执行回调；任何 Java 异常都会被清掉，不冒顶。
pub fn with_env<R>(
    vm: &JavaVM,
    f: impl FnOnce(&mut JNIEnv) -> crate::jni_compat::errors::Result<R>,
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

/// 失败后的冷却时间：到点后放行一次半开重试，成功即恢复；仍失败则重新计时。
/// 不再是“一次瞬时失败就永久禁用”。
const PROGRESS_RETRY_AFTER: Duration = Duration::from_secs(2);

static PROGRESS_CLOCK: OnceLock<Instant> = OnceLock::new();
/// 0 表示未熔断；非 0 表示在该单调毫秒时间点之后允许半开重试。
static PROGRESS_RETRY_AT_MS: AtomicU64 = AtomicU64::new(0);
/// 缓存 `ZdJni` 类的全局引用，避免高频进度回调每次都 `find_class`。
static PROGRESS_CLASS: Mutex<Option<GlobalRef>> = Mutex::new(None);
/// P5 第 27 项：Rust→Kotlin 进度回调 1Hz 合并节流（同一通道名 1 秒内只发一次）。
static PROGRESS_LAST: Mutex<Option<(u64, String)>> = Mutex::new(None);
const PROGRESS_MIN_INTERVAL_MS: u64 = 1000;

fn progress_now_ms() -> u64 {
    PROGRESS_CLOCK
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

fn progress_suppressed() -> bool {
    let retry_at = PROGRESS_RETRY_AT_MS.load(Ordering::Relaxed);
    retry_at != 0 && progress_now_ms() < retry_at
}

fn progress_class(env: &mut JNIEnv) -> crate::jni_compat::errors::Result<GlobalRef> {
    let mut cached = PROGRESS_CLASS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(cls) = cached.as_ref() {
        return Ok(cls.clone());
    }
    let local = env.find_class("com/example/zhengdao/zdjni/ZdJni")?;
    let global = env.new_global_ref(&local)?;
    *cached = Some(global.clone());
    Ok(global)
}

pub fn reset_progress_callback() {
    PROGRESS_RETRY_AT_MS.store(0, Ordering::Relaxed);
}

pub fn report_progress(env: &mut JNIEnv, entries: u64, name: &str) {
    if progress_suppressed() {
        return;
    }
    let now = progress_now_ms();
    {
        let mut last = PROGRESS_LAST.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((at, prev_name)) = last.as_ref() {
            if prev_name == name && now.saturating_sub(*at) < PROGRESS_MIN_INTERVAL_MS {
                return;
            }
        }
        *last = Some((now, name.to_string()));
    }
    let result = (|| -> crate::jni_compat::errors::Result<()> {
        let cls = progress_class(env)?;
        let jentries = env.new_string(format!("{entries}"))?;
        let jname = env.new_string(name)?;
        env.call_static_method(
            &cls,
            "onProgress",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(&jentries), JValue::Object(&jname)],
        )?;
        Ok(())
    })();
    if result.is_err() {
        let retry_at = progress_now_ms()
            .saturating_add(PROGRESS_RETRY_AFTER.as_millis() as u64)
            .max(1);
        PROGRESS_RETRY_AT_MS.store(retry_at, Ordering::Relaxed);
        let _ = env.exception_clear();
    } else {
        // 半开重试成功（或正常成功）：解除熔断。
        PROGRESS_RETRY_AT_MS.store(0, Ordering::Relaxed);
    }
}