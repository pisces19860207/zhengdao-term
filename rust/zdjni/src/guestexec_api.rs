// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! GuestExec JNI 层（`com.example.zhengdao.zdjni.ZdJni.guestExec*`）。
//!
//! 任务由 Rust 后台线程管理：直接 spawn 虚径启动器（无 shell），按 4KB 分块回调
//! `ZdJni.onExecOutput(handle, text)`，结束时回调 `ZdJni.onExecExit(handle, code, timedOut, cancelled)`。
//! Kotlin 拿到 handle 后必须调用 `guestExecRelease`；取消调用 `guestExecCancel`。

use std::sync::{Arc, Mutex, OnceLock};

use crate::jni_compat::objects::{GlobalRef, JString, JValue};
use crate::jni_compat::sys::{jboolean, jint, jlong, jobjectArray, JNI_FALSE, JNI_TRUE};
use crate::jni_compat::JNIEnv;

use zhengdao_core::guestexec::{
    build_plan, needs_apt_lock, spawn_exec, AptLease, ExecControl, ExecOutcome,
};

use crate::callback::with_env;
use crate::error::ZdError;
use crate::handles::HandleTable;
use crate::jni_support::{guard, read_string_array, req_string, throw_runtime};

struct ExecJob {
    control: ExecControl,
}

static EXECS: OnceLock<HandleTable<ExecJob>> = OnceLock::new();
static EXEC_CLASS: Mutex<Option<GlobalRef>> = Mutex::new(None);

fn execs() -> &'static HandleTable<ExecJob> {
    EXECS.get_or_init(HandleTable::new)
}

fn cache_exec_class(env: &mut JNIEnv) -> Result<(), ZdError> {
    let mut cached = EXEC_CLASS.lock().unwrap_or_else(|p| p.into_inner());
    if cached.is_some() {
        return Ok(());
    }
    let local = env
        .find_class("com/example/zhengdao/zdjni/ZdJni")
        .map_err(|e| ZdError::internal(format!("查找 ZdJni 类失败: {e}")))?;
    let global = env
        .new_global_ref(&local)
        .map_err(|e| ZdError::internal(format!("缓存 ZdJni 类失败: {e}")))?;
    *cached = Some(global);
    Ok(())
}

fn exec_class(env: &mut JNIEnv) -> crate::jni_compat::errors::Result<GlobalRef> {
    let mut cached = EXEC_CLASS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(c) = cached.as_ref() {
        return Ok(c.clone());
    }
    let local = env.find_class("com/example/zhengdao/zdjni/ZdJni")?;
    let global = env.new_global_ref(&local)?;
    *cached = Some(global.clone());
    Ok(global)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_guestExecStart(
    mut env: JNIEnv,
    _clazz: crate::jni_compat::objects::JClass,
    launcher_bin: JString,
    rootfs: JString,
    home: JString,
    workspace: JString,
    store_root: JString,
    shared_storage: jboolean,
    argv: jobjectArray,
    timeout_ms: jlong,
    callback_token: jlong,
) -> jlong {
    let result = guard(|| -> Result<jlong, ZdError> {
        let launcher_s = req_string(&mut env, &launcher_bin, "launcherBin")?;
        let rootfs_s = req_string(&mut env, &rootfs, "rootfs")?;
        let home_s = req_string(&mut env, &home, "home")?;
        let workspace_s = req_string(&mut env, &workspace, "workspaceHost")?;
        let store_root_s = req_string(&mut env, &store_root, "storeRoot")?;
        let shared = shared_storage != JNI_FALSE;
        let argv_v = read_string_array(&mut env, argv)?;
        cache_exec_class(&mut env)?;
        let vm = std::sync::Arc::new(
            env.get_java_vm()
                .map_err(|e| ZdError::internal(format!("取 JavaVM 失败: {e}")))?,
        );
        let plan = build_plan(
            &launcher_s,
            &rootfs_s,
            &home_s,
            &workspace_s,
            &store_root_s,
            shared,
            &argv_v,
            timeout_ms,
        )
            .map_err(ZdError::invalid_arg)?;
        // 与终端/ACP 共用 guest 环境自愈（DNS/uv/npmrc/overlay/profile.d），
        // 管理面板与软件页非登录执行也能拿到一致的镜像与工具链配置。
        zhengdao_core::runtime_launch::ensure_guest_env_scripts(&rootfs_s, &home_s, &workspace_s);
        let lease = if needs_apt_lock(&argv_v[0]) {
            Some(AptLease::acquire().map_err(ZdError::invalid_arg)?)
        } else {
            None
        };
        let control = ExecControl::new();
        let handle = execs().insert(ExecJob {
            control: control.clone(),
        }) as i64;

        let vm_out = vm.clone();
        let output = Arc::new(move |chunk: &str| {
            let _ = with_env(&vm_out, |env| -> crate::jni_compat::errors::Result<()> {
                let cls = exec_class(env)?;
                let text = env.new_string(chunk)?;
                env.call_static_method(
                    &cls,
                    "onExecOutput",
                    "(JLjava/lang/String;)V",
                    &[JValue::Long(callback_token), JValue::Object(&text)],
                )?;
                Ok(())
            });
        });
        let vm_exit = vm.clone();
        let exit = move |outcome: ExecOutcome| {
            let _ = with_env(&vm_exit, |env| -> crate::jni_compat::errors::Result<()> {
                let cls = exec_class(env)?;
                env.call_static_method(
                    &cls,
                    "onExecExit",
                    "(JIZZ)V",
                    &[
                        JValue::Long(callback_token),
                        JValue::Int(outcome.code as jint),
                        JValue::Bool(if outcome.timed_out { JNI_TRUE } else { JNI_FALSE }),
                        JValue::Bool(if outcome.cancelled { JNI_TRUE } else { JNI_FALSE }),
                    ],
                )?;
                Ok(())
            });
            // 退出回调完成后再释放 apt 互斥，并自动回收句柄（避免 Kotlin 尚未拿到 handle 时竞态泄漏）。
            drop(lease);
            execs().remove(handle);
        };
        if let Err(e) = spawn_exec(plan, control, output, exit) {
            execs().remove(handle);
            return Err(ZdError::internal(e));
        }
        Ok(handle as jlong)
    });
    match result {
        Ok(handle) => handle,
        Err(e) => {
            throw_runtime(&mut env, e);
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_guestExecCancel(
    _env: JNIEnv,
    _clazz: crate::jni_compat::objects::JClass,
    handle: jlong,
) -> jboolean {
    let ok = guard(|| -> Result<bool, ZdError> {
        Ok(execs()
            .with(handle, |job| { job.control.cancel(); true })
            .unwrap_or(false))
    })
    .unwrap_or(false);
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_guestExecRelease(
    _env: JNIEnv,
    _clazz: crate::jni_compat::objects::JClass,
    handle: jlong,
) {
    let _ = guard(|| -> Result<(), ZdError> {
        execs().remove(handle);
        Ok(())
    });
}