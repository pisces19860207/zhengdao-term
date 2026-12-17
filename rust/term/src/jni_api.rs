// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! JNI 导出层（仅 Android 目标编译）。
//!
//! Kotlin/Java 侧桥类是 `com.example.zhengdao.zd.terminal.ZdTermNative`（静态方法）。
//! 所有仿真状态常驻在 Rust 的 [`Emulator`] 里；Java 侧 `TerminalEmulator` 只是持有原生句柄
//! 的薄包装，`TerminalBuffer`/`TerminalRow` 是只读行快照视图。
//!
//! 回调采用**直接回调 Java**（与旧 Java 实现同步调 `TerminalOutput`/`TerminalSessionClient`
//! 的时序一致）：`JniOutput` 持有 `TerminalOutput`（实际是 `TerminalSession`）的全局引用，
//! `JniClient` 持有 `TerminalSessionClient` 的全局引用。任何 JNI 回调失败都清掉 pending
//! exception，绝不让异常跨 FFI 冒顶；每个导出函数都包 `catch_unwind`。

use crate::emulator::{Emulator, Output, SessionClient};
use crate::style::NUM_INDEXED_COLORS;
use jni::objects::{GlobalRef, JByteArray, JClass, JIntArray, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use jni::JavaVM;
use std::panic::{catch_unwind, AssertUnwindSafe};

struct TerminalHandle {
    emulator: Emulator,
}

unsafe fn get_handle<'a>(handle: jlong) -> Option<&'a mut TerminalHandle> {
    if handle == 0 {
        None
    } else {
        Some(&mut *(handle as *mut TerminalHandle))
    }
}

fn clear_pending(env: &mut JNIEnv) {
    if let Ok(true) = env.exception_check() {
        let _ = env.exception_clear();
    }
}

fn jstring_from(env: &mut JNIEnv, s: &str) -> jstring {
    match env.new_string(s) {
        Ok(js) => js.into_raw(),
        Err(_) => {
            clear_pending(env);
            std::ptr::null_mut()
        }
    }
}

// ───────────────────────────── Java 回调实现 ─────────────────────────────

struct JniOutput {
    vm: JavaVM,
    output: GlobalRef,
}

impl Output for JniOutput {
    fn write(&mut self, data: &[u8]) {
        let Ok(mut env) = self.vm.get_env() else {
            return;
        };
        let result = (|| -> jni::errors::Result<()> {
            let arr = env.byte_array_from_slice(data)?;
            let obj = JObject::from(arr);
            env.call_method(
                self.output.as_obj(),
                "write",
                "([BII)V",
                &[
                    JValue::Object(&obj),
                    JValue::Int(0),
                    JValue::Int(data.len() as jint),
                ],
            )?;
            Ok(())
        })();
        if result.is_err() {
            clear_pending(&mut env);
        }
    }

    fn title_changed(&mut self, old_title: Option<&str>, new_title: Option<&str>) {
        let Ok(mut env) = self.vm.get_env() else {
            return;
        };
        let result = (|| -> jni::errors::Result<()> {
            let old_obj = match old_title {
                Some(s) => JObject::from(env.new_string(s)?),
                None => JObject::null(),
            };
            let new_obj = match new_title {
                Some(s) => JObject::from(env.new_string(s)?),
                None => JObject::null(),
            };
            env.call_method(
                self.output.as_obj(),
                "titleChanged",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&old_obj), JValue::Object(&new_obj)],
            )?;
            Ok(())
        })();
        if result.is_err() {
            clear_pending(&mut env);
        }
    }

    fn copy_to_clipboard(&mut self, text: &str) {
        let Ok(mut env) = self.vm.get_env() else {
            return;
        };
        let result = (|| -> jni::errors::Result<()> {
            let obj = JObject::from(env.new_string(text)?);
            env.call_method(
                self.output.as_obj(),
                "onCopyTextToClipboard",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&obj)],
            )?;
            Ok(())
        })();
        if result.is_err() {
            clear_pending(&mut env);
        }
    }

    fn paste_from_clipboard(&mut self) {
        let Ok(mut env) = self.vm.get_env() else {
            return;
        };
        let result = env.call_method(
            self.output.as_obj(),
            "onPasteTextFromClipboard",
            "()V",
            &[],
        );
        if result.is_err() {
            clear_pending(&mut env);
        }
    }

    fn bell(&mut self) {
        let Ok(mut env) = self.vm.get_env() else {
            return;
        };
        let result = env.call_method(self.output.as_obj(), "onBell", "()V", &[]);
        if result.is_err() {
            clear_pending(&mut env);
        }
    }

    fn colors_changed(&mut self) {
        let Ok(mut env) = self.vm.get_env() else {
            return;
        };
        let result = env.call_method(self.output.as_obj(), "onColorsChanged", "()V", &[]);
        if result.is_err() {
            clear_pending(&mut env);
        }
    }
}

struct JniClient {
    vm: JavaVM,
    client: Option<GlobalRef>,
}

impl SessionClient for JniClient {
    fn cursor_style(&self) -> Option<i32> {
        let client = self.client.as_ref()?;
        let mut env = self.vm.get_env().ok()?;
        let result = (|| -> jni::errors::Result<Option<i32>> {
            let value = env.call_method(
                client.as_obj(),
                "getTerminalCursorStyle",
                "()Ljava/lang/Integer;",
                &[],
            )?;
            let obj = value.l()?;
            if obj.as_raw().is_null() {
                return Ok(None);
            }
            let int_value = env.call_method(&obj, "intValue", "()I", &[])?;
            Ok(Some(int_value.i()?))
        })();
        clear_pending(&mut env);
        result.ok().flatten()
    }

    fn cursor_state_changed(&mut self, state: bool) {
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let Ok(mut env) = self.vm.get_env() else {
            return;
        };
        let result = env.call_method(
            client.as_obj(),
            "onTerminalCursorStateChange",
            "(Z)V",
            &[JValue::Bool(if state { JNI_TRUE } else { JNI_FALSE })],
        );
        if result.is_err() {
            clear_pending(&mut env);
        }
    }

    fn log_warn(&mut self, tag: &str, message: &str) {
        self.log("logWarn", tag, message);
    }

    fn log_error(&mut self, tag: &str, message: &str) {
        self.log("logError", tag, message);
    }
}

impl JniClient {
    fn log(&self, method: &str, tag: &str, message: &str) {
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let Ok(mut env) = self.vm.get_env() else {
            return;
        };
        let result = (|| -> jni::errors::Result<()> {
            let tag_obj = JObject::from(env.new_string(tag)?);
            let msg_obj = JObject::from(env.new_string(message)?);
            env.call_method(
                client.as_obj(),
                method,
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&tag_obj), JValue::Object(&msg_obj)],
            )?;
            Ok(())
        })();
        if result.is_err() {
            clear_pending(&mut env);
        }
    }
}

// ───────────────────────────── 生命周期 ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeNew(
    env: JNIEnv,
    _class: JClass,
    output: JObject,
    client: JObject,
    columns: jint,
    rows: jint,
    cell_width_pixels: jint,
    cell_height_pixels: jint,
    transcript_rows: jint,
    default_colors: JIntArray,
) -> jlong {
    let result = catch_unwind(AssertUnwindSafe(|| -> jni::errors::Result<jlong> {
        let output_ref = env.new_global_ref(&output)?;
        let client_ref = if client.as_raw().is_null() {
            None
        } else {
            Some(env.new_global_ref(&client)?)
        };
        let jni_output = JniOutput {
            vm: env.get_java_vm()?,
            output: output_ref,
        };
        let jni_client = JniClient {
            vm: env.get_java_vm()?,
            client: client_ref,
        };
        let mut emulator = Emulator::new(
            Box::new(jni_output),
            columns,
            rows,
            cell_width_pixels,
            cell_height_pixels,
            Some(transcript_rows),
            Some(Box::new(jni_client)),
        );
        let mut palette = [0i32; NUM_INDEXED_COLORS];
        if env.get_int_array_region(&default_colors, 0, &mut palette).is_ok() {
            emulator.apply_palette(&palette);
        }
        let handle = Box::into_raw(Box::new(TerminalHandle { emulator })) as jlong;
        Ok(handle)
    }));
    match result {
        Ok(Ok(handle)) => handle,
        _ => 0,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle != 0 {
            unsafe {
                drop(Box::from_raw(handle as *mut TerminalHandle));
            }
        }
    }));
}

// ───────────────────────────── 状态变更 ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeAppend(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    buffer: JByteArray,
    length: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(bytes) = env.convert_byte_array(&buffer) {
            if let Some(h) = unsafe { get_handle(handle) } {
                let len = (length.max(0) as usize).min(bytes.len());
                h.emulator.append(&bytes[..len]);
            }
        } else {
            clear_pending(&mut env);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeResize(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    columns: jint,
    rows: jint,
    cell_width_pixels: jint,
    cell_height_pixels: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(h) = unsafe { get_handle(handle) } {
            h.emulator
                .resize(columns, rows, cell_width_pixels, cell_height_pixels);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeReset(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(h) = unsafe { get_handle(handle) } {
            h.emulator.reset();
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativePaste(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    text: JString,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let text_str = match env.get_string(&text) {
            Ok(s) => s.to_string_lossy().into_owned(),
            Err(_) => {
                clear_pending(&mut env);
                return;
            }
        };
        if let Some(h) = unsafe { get_handle(handle) } {
            h.emulator.paste(&text_str);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeSendMouseEvent(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    mouse_button: jint,
    column: jint,
    row: jint,
    pressed: jboolean,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(h) = unsafe { get_handle(handle) } {
            h.emulator
                .send_mouse_event(mouse_button, column, row, pressed != 0);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeUpdateClient(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    client: JObject,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Ok(vm) = env.get_java_vm() else {
            return;
        };
        let client_ref = if client.as_raw().is_null() {
            None
        } else {
            match env.new_global_ref(&client) {
                Ok(r) => Some(r),
                Err(_) => {
                    clear_pending(&mut env);
                    None
                }
            }
        };
        if let Some(h) = unsafe { get_handle(handle) } {
            let jni_client = JniClient {
                vm,
                client: client_ref,
            };
            h.emulator
                .update_terminal_session_client(Some(Box::new(jni_client)));
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeSetCursorStyle(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    style: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(h) = unsafe { get_handle(handle) } {
            h.emulator.set_cursor_style_value(style);
        }
    }));
}

// ───────────────────────────── 查询 ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetTitle(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).and_then(|h| h.emulator.get_title().map(|s| s.to_string()))
    }));
    match result {
        Ok(Some(title)) => jstring_from(&mut env, &title),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetCursorRow(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map_or(0, |h| h.emulator.get_cursor_row())
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetCursorCol(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map_or(0, |h| h.emulator.get_cursor_col())
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetCursorStyle(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map_or(0, |h| h.emulator.get_cursor_style())
    }))
    .unwrap_or(0)
}

macro_rules! bool_query {
    ($fn_name:ident, $method:ident) => {
        #[no_mangle]
        pub extern "system" fn $fn_name(
            _env: JNIEnv,
            _class: JClass,
            handle: jlong,
        ) -> jboolean {
            let v = catch_unwind(AssertUnwindSafe(|| unsafe {
                get_handle(handle).map_or(false, |h| h.emulator.$method())
            }))
            .unwrap_or(false);
            if v {
                JNI_TRUE
            } else {
                JNI_FALSE
            }
        }
    };
}

bool_query!(
    Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeIsAlternateBufferActive,
    is_alternate_buffer_active
);
bool_query!(
    Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeIsReverseVideo,
    is_reverse_video
);
bool_query!(
    Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeIsCursorEnabled,
    is_cursor_enabled
);
bool_query!(
    Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeIsKeypadApplicationMode,
    is_keypad_application_mode
);
bool_query!(
    Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeIsCursorKeysApplicationMode,
    is_cursor_keys_application_mode
);
bool_query!(
    Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeIsMouseTrackingActive,
    is_mouse_tracking_active
);
bool_query!(
    Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeIsAutoScrollDisabled,
    is_auto_scroll_disabled
);

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetScrollCounter(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map_or(0, |h| h.emulator.get_scroll_counter())
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeClearScrollCounter(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(h) = unsafe { get_handle(handle) } {
            h.emulator.clear_scroll_counter();
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeToggleAutoScrollDisabled(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(h) = unsafe { get_handle(handle) } {
            h.emulator.toggle_auto_scroll_disabled();
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetTopRow(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map_or(0, |h| h.emulator.get_top_row())
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeSetTopRow(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    top_row: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(h) = unsafe { get_handle(handle) } {
            h.emulator.set_top_row(top_row);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetSelectedText(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    x1: jint,
    y1: jint,
    x2: jint,
    y2: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map(|h| h.emulator.get_selected_text(x1, y1, x2, y2))
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetSelectedTextEx(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    x1: jint,
    y1: jint,
    x2: jint,
    y2: jint,
    join_back: jboolean,
    join_full: jboolean,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map(|h| {
            h.emulator
                .selected_text_ex(x1, y1, x2, y2, join_back != 0, join_full != 0)
        })
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetWordAtLocation(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    x: jint,
    y: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map(|h| h.emulator.word_at_location(x, y))
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetActiveTranscriptRows(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map_or(0, |h| h.emulator.active_transcript_rows() as jint)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetActiveRows(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map_or(0, |h| h.emulator.active_rows() as jint)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetLinkAt(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    screen_row: jint,
    column: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle)
            .and_then(|h| h.emulator.link_at(screen_row, column.max(0) as usize))
            .map(|s| s.to_string())
    }));
    match result {
        Ok(Some(uri)) => jstring_from(&mut env, &uri),
        _ => std::ptr::null_mut(),
    }
}

// ───────────────────────────── 行快照（渲染/选区视图） ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetRowText(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    external_row: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        get_handle(handle).map(|h| h.emulator.row_snapshot(external_row).text)
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => jstring_from(&mut env, ""),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetRowStyles(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    external_row: jint,
) -> jni::sys::jlongArray {
    let result = catch_unwind(AssertUnwindSafe(|| -> jni::errors::Result<jni::sys::jlongArray> {
        let styles = unsafe {
            get_handle(handle)
                .map(|h| h.emulator.row_snapshot(external_row).styles)
                .unwrap_or_default()
        };
        let array = env.new_long_array(styles.len() as jint)?;
        let styles_i64: Vec<i64> = styles.iter().map(|&v| v as i64).collect();
        env.set_long_array_region(&array, 0, &styles_i64)?;
        Ok(array.into_raw())
    }));
    match result {
        Ok(Ok(raw)) => raw,
        _ => {
            clear_pending(&mut env);
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeGetRowLinks(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    external_row: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        let snapshot = get_handle(handle)?.emulator.row_snapshot(external_row);
        let mut encoded = String::new();
        for (start, end, uri) in snapshot.links {
            encoded.push_str(&format!("{start}\t{end}\t{uri}\n"));
        }
        Some(encoded)
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => jstring_from(&mut env, ""),
    }
}

// ───────────────────────────── 调色板 ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeCopyColors(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out: JIntArray,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if let Some(h) = get_handle(handle) {
            let palette = &h.emulator.colors().current;
            if env.set_int_array_region(&out, 0, palette).is_err() {
                clear_pending(&mut env);
            }
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeSetDefaultPalette(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    palette: JIntArray,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let mut buf = [0i32; NUM_INDEXED_COLORS];
        if env.get_int_array_region(&palette, 0, &mut buf).is_ok() {
            if let Some(h) = unsafe { get_handle(handle) } {
                h.emulator.apply_palette(&buf);
            }
        } else {
            clear_pending(&mut env);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeResetColorIndex(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    index: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if index >= 0 && (index as usize) < NUM_INDEXED_COLORS {
            if let Some(h) = unsafe { get_handle(handle) } {
                h.emulator.reset_color_index(index as usize);
            }
        }
    }));
}

#[no_mangle]
/// Kotlin: `WcWidth.nativeWcWidth(ucs) -> Int`（Unicode 15 wcwidth，0/1/2）。
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_WcWidth_nativeWcWidth(
    _env: JNIEnv,
    _class: JClass,
    ucs: jint,
) -> jint {
    crate::wcwidth::width(ucs as u32)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zd_terminal_ZdTermNative_nativeSetColorIndex(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    index: jint,
    color: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if index >= 0 && (index as usize) < NUM_INDEXED_COLORS {
            if let Some(h) = unsafe { get_handle(handle) } {
                h.emulator.colors_mut().current[index as usize] = color;
            }
        }
    }));
}
