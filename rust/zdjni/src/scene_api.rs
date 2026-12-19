// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 3D 工作台 JNI 薄层：创建/更新/渲染/销毁离屏 wgpu 场景。

use crate::error::ZdError;
use crate::jni_support::{guard, jstring_from, opt_string};
use crate::jni_compat::objects::{JClass, JString};
use crate::jni_compat::sys::{jbyteArray, jfloat, jint, jlong, jstring};
use crate::jni_compat::JNIEnv;
use std::ffi::c_void;
use std::sync::Mutex;
use zhengdao_scene3d::{SceneOptions, SceneRenderer};

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

fn set_last_error(msg: impl Into<String>) {
    if let Ok(mut g) = LAST_ERROR.lock() {
        *g = msg.into();
    }
}

fn read_options(
    env: &mut JNIEnv,
    kind: &JString,
    model_path: &JString,
    outfit: jint,
    skin: jint,
    cloth: jint,
    height: jfloat,
    build: jfloat,
    human_style: jint,
) -> Result<SceneOptions, ZdError> {
    let kind_s = opt_string(env, kind)?.unwrap_or_else(|| "human".to_string());
    let model_s = opt_string(env, model_path)?.unwrap_or_default();
    Ok(SceneOptions {
        kind: kind_s,
        model_path: model_s,
        outfit: outfit as i32,
        skin_color: skin as i32,
        cloth_color: cloth as i32,
        height_scale: height,
        build_scale: build,
        human_style: human_style as i32,
    })
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSceneCreate(
    mut env: JNIEnv,
    _class: JClass,
    width: jint,
    height: jint,
    kind: JString,
    model_path: JString,
    outfit: jint,
    skin: jint,
    cloth: jint,
    height_scale: jfloat,
    build_scale: jfloat,
    human_style: jint,
) -> jlong {
    let res = guard(|| {
        let opts = read_options(
            &mut env, &kind, &model_path, outfit, skin, cloth, height_scale, build_scale, human_style,
        )?;
        SceneRenderer::new(width.max(1) as u32, height.max(1) as u32, opts)
            .map_err(ZdError::internal)
    });
    match res {
        Ok(renderer) => {
            set_last_error("");
            Box::into_raw(Box::new(renderer)) as jlong
        }
        Err(e) => {
            set_last_error(e.to_string());
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSceneUpdate(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    kind: JString,
    model_path: JString,
    outfit: jint,
    skin: jint,
    cloth: jint,
    height_scale: jfloat,
    build_scale: jfloat,
    human_style: jint,
) -> jint {
    if handle == 0 {
        set_last_error("场景句柄为空");
        return 0;
    }
    let res = guard(|| {
        let opts = read_options(
            &mut env, &kind, &model_path, outfit, skin, cloth, height_scale, build_scale, human_style,
        )?;
        let renderer = unsafe { &mut *(handle as *mut SceneRenderer) };
        renderer.update(opts).map_err(ZdError::internal)?;
        Ok(())
    });
    match res {
        Ok(()) => {
            set_last_error("");
            1
        }
        Err(e) => {
            set_last_error(e.to_string());
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSceneRender(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    yaw_deg: jfloat,
    pitch_deg: jfloat,
    zoom: jfloat,
) -> jbyteArray {
    if handle == 0 {
        set_last_error("场景句柄为空");
        return std::ptr::null_mut();
    }
    let res = guard(|| {
        let renderer = unsafe { &mut *(handle as *mut SceneRenderer) };
        renderer
            .render(yaw_deg, pitch_deg, zoom)
            .map_err(ZdError::internal)
    });
    match res {
        Ok(pixels) => {
            set_last_error("");
            match env.byte_array_from_slice(&pixels) {
                Ok(arr) => arr.into_raw(),
                Err(e) => {
                    set_last_error(format!("返回像素数组失败: {e}"));
                    std::ptr::null_mut()
                }
            }
        }
        Err(e) => {
            set_last_error(e.to_string());
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSceneDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle == 0 {
        return;
    }
    let _ = std::panic::catch_unwind(|| unsafe {
        drop(Box::from_raw(handle as *mut SceneRenderer));
    });
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSceneInfo(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    if handle == 0 {
        return jstring_from(&mut env, "{\"ok\":false,\"error\":\"场景句柄为空\"}");
    }
    let json = unsafe { (*(handle as *const SceneRenderer)).stats_json() };
    jstring_from(&mut env, &json)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSceneLastError(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let msg = LAST_ERROR
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    jstring_from(&mut env, &msg)
}

// 确保 c_void 被引用（JNI 原始指针类型在不同平台下的兼容占位）。
#[allow(dead_code)]
fn _keep_c_void(_: *mut c_void) {}