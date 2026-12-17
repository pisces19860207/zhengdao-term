// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! JNI 导出层（仅 Android 目标编译）。
//!
//! Kotlin/Java 侧桥类是 `com.example.zhengdao.zdjni.ZdJni`（统一 `System.loadLibrary("zd_jni")`）。
//! 所有仿真状态常驻在 Rust 的 [`Emulator`] 里；Java 侧 `TerminalEmulator` 只是持有原生句柄
//! 的薄包装，`TerminalBuffer`/`TerminalRow` 是只读行快照视图。
//!
//! 生命周期与回调：
//! - 句柄经 [`HandleTable`] 的 `Arc<Mutex<TemplateHandle>>` 管理，操作期间并发 destroy 不会提前
//!   释放对象；
//! - 仿真过程中产生的 Java 回调（write/title/clipboard/bell/colors/cursor/log）先进入
//!   [`CallbackSink`] 队列，**对象锁释放后**再派发，允许回调链安全重入其它 JNI 查询；
//! - 客户端光标样式 `getTerminalCursorStyle()` 在 `nativeNew`/`nativeUpdateClient` 入口处
//!   （尚未持对象锁）预先读取并缓存，仿真器内部 `cursor_style()` 只读缓存，不再持锁回调 Java。

use crate::handles::HandleTable;
use crate::jni_support::{clear_pending, jstring_from};
use jni::objects::{GlobalRef, JByteArray, JClass, JIntArray, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::{JNIEnv, JavaVM};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, OnceLock};
use zd_term::emulator::{Emulator, Output, SessionClient};
use zd_term::style::NUM_INDEXED_COLORS;

enum CallbackEvent {
    Write(Vec<u8>),
    TitleChanged(Option<String>, Option<String>),
    CopyToClipboard(String),
    PasteFromClipboard,
    Bell,
    ColorsChanged,
    CursorStateChanged(bool),
    Log { error: bool, tag: String, message: String },
}

struct CallbackSink {
    vm: JavaVM,
    output: GlobalRef,
    client: Mutex<Option<GlobalRef>>,
    cursor_style: Mutex<Option<i32>>,
    events: Mutex<Vec<CallbackEvent>>,
}

impl CallbackSink {
    fn push(&self, event: CallbackEvent) {
        self.events
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(event);
    }

    fn take_events(&self) -> Vec<CallbackEvent> {
        let mut guard = self.events.lock().unwrap_or_else(|p| p.into_inner());
        std::mem::take(&mut *guard)
    }

    fn set_client(&self, client: Option<GlobalRef>, cursor_style: Option<i32>) {
        *self.client.lock().unwrap_or_else(|p| p.into_inner()) = client;
        self.set_cursor_style(cursor_style);
    }

    fn set_cursor_style(&self, cursor_style: Option<i32>) {
        *self
            .cursor_style
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = cursor_style;
    }

    fn cursor_style(&self) -> Option<i32> {
        *self
            .cursor_style
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    fn client_ref(&self) -> Option<GlobalRef> {
        self.client
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

/// 在对象锁外预先读取 Kotlin 侧的 `getTerminalCursorStyle(): Int?`。
/// 返回 None 时仿真器按默认样式处理；异常会被清掉，不向上层泄漏 pending exception。
fn query_cursor_style(env: &mut JNIEnv, client: &JObject) -> Option<i32> {
    if client.as_raw().is_null() {
        return None;
    }
    let call = (|| -> jni::errors::Result<Option<i32>> {
        let value = env.call_method(
            client,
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
    match call {
        Ok(style) => style,
        Err(_) => {
            clear_pending(env);
            None
        }
    }
}

struct TerminalHandle {
    emulator: Emulator,
    sink: Arc<CallbackSink>,
}

static TERMINAL_HANDLES: OnceLock<HandleTable<TerminalHandle>> = OnceLock::new();

fn handles() -> &'static HandleTable<TerminalHandle> {
    TERMINAL_HANDLES.get_or_init(HandleTable::new)
}

/// 在对象锁内执行 `f`，锁释放后再统一派发本次产生的 Java 回调。
fn with_handle<R>(handle: jlong, f: impl FnOnce(&mut TerminalHandle) -> R) -> Option<R> {
    let (outcome, sink, events) = handles().with(handle, |h| {
        let outcome = catch_unwind(AssertUnwindSafe(|| f(h)));
        let sink = h.sink.clone();
        let events = sink.take_events();
        (outcome, sink, events)
    })?;
    match outcome {
        Ok(result) => {
            dispatch_events(&sink, events);
            Some(result)
        }
        Err(panic) => {
            drop(events);
            std::panic::resume_unwind(panic)
        }
    }
}

// ───────────────────────────── Java 回调实现（只入队，不直接跨 JNI） ─────────────────────────────

struct JniOutput {
    sink: Arc<CallbackSink>,
}

impl Output for JniOutput {
    fn write(&mut self, data: &[u8]) {
        self.sink.push(CallbackEvent::Write(data.to_vec()));
    }

    fn title_changed(&mut self, old_title: Option<&str>, new_title: Option<&str>) {
        self.sink.push(CallbackEvent::TitleChanged(
            old_title.map(|s| s.to_string()),
            new_title.map(|s| s.to_string()),
        ));
    }

    fn copy_to_clipboard(&mut self, text: &str) {
        self.sink
            .push(CallbackEvent::CopyToClipboard(text.to_string()));
    }

    fn paste_from_clipboard(&mut self) {
        self.sink.push(CallbackEvent::PasteFromClipboard);
    }

    fn bell(&mut self) {
        self.sink.push(CallbackEvent::Bell);
    }

    fn colors_changed(&mut self) {
        self.sink.push(CallbackEvent::ColorsChanged);
    }
}

struct JniClient {
    sink: Arc<CallbackSink>,
}

impl SessionClient for JniClient {
    fn cursor_style(&self) -> Option<i32> {
        // 只读缓存：真正的 JNI 读取在 nativeNew/nativeUpdateClient 持锁前完成。
        self.sink.cursor_style()
    }

    fn cursor_state_changed(&mut self, state: bool) {
        self.sink.push(CallbackEvent::CursorStateChanged(state));
    }

    fn log_warn(&mut self, tag: &str, message: &str) {
        self.sink.push(CallbackEvent::Log {
            error: false,
            tag: tag.to_string(),
            message: message.to_string(),
        });
    }

    fn log_error(&mut self, tag: &str, message: &str) {
        self.sink.push(CallbackEvent::Log {
            error: true,
            tag: tag.to_string(),
            message: message.to_string(),
        });
    }
}

fn dispatch_events(sink: &Arc<CallbackSink>, events: Vec<CallbackEvent>) {
    for event in events {
        match event {
            CallbackEvent::Write(data) => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> jni::errors::Result<()> {
                    let arr = env.byte_array_from_slice(&data)?;
                    let obj = JObject::from(arr);
                    env.call_method(
                        output.as_obj(),
                        "write",
                        "([BII)V",
                        &[
                            JValue::Object(&obj),
                            JValue::Int(0),
                            JValue::Int(data.len() as jint),
                        ],
                    )?;
                    Ok(())
                });
            }
            CallbackEvent::TitleChanged(old_title, new_title) => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> jni::errors::Result<()> {
                    let old_obj = match old_title {
                        Some(s) => JObject::from(env.new_string(s)?),
                        None => JObject::null(),
                    };
                    let new_obj = match new_title {
                        Some(s) => JObject::from(env.new_string(s)?),
                        None => JObject::null(),
                    };
                    env.call_method(
                        output.as_obj(),
                        "titleChanged",
                        "(Ljava/lang/String;Ljava/lang/String;)V",
                        &[JValue::Object(&old_obj), JValue::Object(&new_obj)],
                    )?;
                    Ok(())
                });
            }
            CallbackEvent::CopyToClipboard(text) => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> jni::errors::Result<()> {
                    let obj = JObject::from(env.new_string(text)?);
                    env.call_method(
                        output.as_obj(),
                        "onCopyTextToClipboard",
                        "(Ljava/lang/String;)V",
                        &[JValue::Object(&obj)],
                    )?;
                    Ok(())
                });
            }
            CallbackEvent::PasteFromClipboard => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> jni::errors::Result<()> {
                    env.call_method(output.as_obj(), "onPasteTextFromClipboard", "()V", &[])?;
                    Ok(())
                });
            }
            CallbackEvent::Bell => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> jni::errors::Result<()> {
                    env.call_method(output.as_obj(), "onBell", "()V", &[])?;
                    Ok(())
                });
            }
            CallbackEvent::ColorsChanged => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> jni::errors::Result<()> {
                    env.call_method(output.as_obj(), "onColorsChanged", "()V", &[])?;
                    Ok(())
                });
            }
            CallbackEvent::CursorStateChanged(state) => {
                let Some(client) = sink.client_ref() else {
                    continue;
                };
                let _ = crate::callback::with_env(&sink.vm, |env| -> jni::errors::Result<()> {
                    env.call_method(
                        client.as_obj(),
                        "onTerminalCursorStateChange",
                        "(Z)V",
                        &[JValue::Bool(if state { JNI_TRUE } else { JNI_FALSE })],
                    )?;
                    Ok(())
                });
            }
            CallbackEvent::Log { error, tag, message } => {
                let Some(client) = sink.client_ref() else {
                    continue;
                };
                let method = if error { "logError" } else { "logWarn" };
                let _ = crate::callback::with_env(&sink.vm, |env| -> jni::errors::Result<()> {
                    let tag_obj = JObject::from(env.new_string(tag)?);
                    let msg_obj = JObject::from(env.new_string(message)?);
                    env.call_method(
                        client.as_obj(),
                        method,
                        "(Ljava/lang/String;Ljava/lang/String;)V",
                        &[JValue::Object(&tag_obj), JValue::Object(&msg_obj)],
                    )?;
                    Ok(())
                });
            }
        }
    }
}

// ───────────────────────────── 生命周期 ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeNew(
    mut env: JNIEnv,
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
        let initial_cursor_style = query_cursor_style(&mut env, &client);
        let output_ref = env.new_global_ref(&output)?;
        let client_ref = if client.as_raw().is_null() {
            None
        } else {
            Some(env.new_global_ref(&client)?)
        };
        let vm = env.get_java_vm()?;
        let sink = Arc::new(CallbackSink {
            vm,
            output: output_ref,
            client: Mutex::new(client_ref),
            cursor_style: Mutex::new(initial_cursor_style),
            events: Mutex::new(Vec::new()),
        });
        let jni_output = JniOutput { sink: sink.clone() };
        let jni_client = JniClient { sink: sink.clone() };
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
        // 初始化阶段不应产生 Java 回调；若产生则直接留在队列，由首次操作后统一派发。
        let handle = handles().insert(TerminalHandle { emulator, sink });
        Ok(handle)
    }));
    match result {
        Ok(Ok(handle)) => handle,
        _ => 0,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        handles().remove(handle);
    }));
}

// ───────────────────────────── 状态变更 ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeAppend(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    buffer: JByteArray,
    length: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(bytes) = env.convert_byte_array(&buffer) {
            let len = (length.max(0) as usize).min(bytes.len());
            with_handle(handle, |h| h.emulator.append(&bytes[..len]));
        } else {
            clear_pending(&mut env);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeResize(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    columns: jint,
    rows: jint,
    cell_width_pixels: jint,
    cell_height_pixels: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| {
            h.emulator
                .resize(columns, rows, cell_width_pixels, cell_height_pixels);
        });
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeReset(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.reset());
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativePaste(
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
        with_handle(handle, |h| h.emulator.paste(&text_str));
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSendMouseEvent(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    mouse_button: jint,
    column: jint,
    row: jint,
    pressed: jboolean,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| {
            h.emulator
                .send_mouse_event(mouse_button, column, row, pressed != 0);
        });
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeUpdateClient(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    client: JObject,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let cursor_style = query_cursor_style(&mut env, &client);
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
        with_handle(handle, |h| {
            h.sink.set_client(client_ref, cursor_style);
            let jni_client = JniClient {
                sink: h.sink.clone(),
            };
            h.emulator
                .update_terminal_session_client(Some(Box::new(jni_client)));
        });
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSetCursorStyle(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    style: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| {
            h.sink.set_cursor_style(Some(style));
            h.emulator.set_cursor_style_value(style);
        });
    }));
}

// ───────────────────────────── 查询 ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetTitle(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.get_title().map(|s| s.to_string())).flatten()
    }));
    match result {
        Ok(Some(title)) => jstring_from(&mut env, &title),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetCursorRow(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.get_cursor_row()).unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetCursorCol(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.get_cursor_col()).unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetCursorStyle(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.get_cursor_style()).unwrap_or(0)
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
            let v = catch_unwind(AssertUnwindSafe(|| {
                with_handle(handle, |h| h.emulator.$method()).unwrap_or(false)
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
    Java_com_example_zhengdao_zdjni_ZdJni_nativeIsAlternateBufferActive,
    is_alternate_buffer_active
);
bool_query!(
    Java_com_example_zhengdao_zdjni_ZdJni_nativeIsReverseVideo,
    is_reverse_video
);
bool_query!(
    Java_com_example_zhengdao_zdjni_ZdJni_nativeIsCursorEnabled,
    is_cursor_enabled
);
bool_query!(
    Java_com_example_zhengdao_zdjni_ZdJni_nativeIsKeypadApplicationMode,
    is_keypad_application_mode
);
bool_query!(
    Java_com_example_zhengdao_zdjni_ZdJni_nativeIsCursorKeysApplicationMode,
    is_cursor_keys_application_mode
);
bool_query!(
    Java_com_example_zhengdao_zdjni_ZdJni_nativeIsMouseTrackingActive,
    is_mouse_tracking_active
);
bool_query!(
    Java_com_example_zhengdao_zdjni_ZdJni_nativeIsAutoScrollDisabled,
    is_auto_scroll_disabled
);

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetScrollCounter(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.get_scroll_counter()).unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeClearScrollCounter(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.clear_scroll_counter());
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeToggleAutoScrollDisabled(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.toggle_auto_scroll_disabled());
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetTopRow(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.get_top_row()).unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSetTopRow(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    top_row: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.set_top_row(top_row));
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetSelectedText(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    x1: jint,
    y1: jint,
    x2: jint,
    y2: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.get_selected_text(x1, y1, x2, y2))
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetSelectedTextEx(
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
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| {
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
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetWordAtLocation(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    x: jint,
    y: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.word_at_location(x, y))
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetActiveTranscriptRows(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.active_transcript_rows() as jint).unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetActiveRows(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.active_rows() as jint).unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetLinkAt(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    screen_row: jint,
    column: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| {
            h.emulator
                .link_at(screen_row, column.max(0) as usize)
                .map(|s| s.to_string())
        })
        .flatten()
    }));
    match result {
        Ok(Some(uri)) => jstring_from(&mut env, &uri),
        _ => std::ptr::null_mut(),
    }
}

// ───────────────────────────── 行快照（渲染/选区视图） ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetRowText(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    external_row: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| h.emulator.row_snapshot(external_row).text)
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => jstring_from(&mut env, ""),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetRowStyles(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    external_row: jint,
) -> jni::sys::jlongArray {
    let result = catch_unwind(AssertUnwindSafe(|| -> jni::errors::Result<jni::sys::jlongArray> {
        let styles = with_handle(handle, |h| h.emulator.row_snapshot(external_row).styles)
            .unwrap_or_default();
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
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeGetRowLinks(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    external_row: jint,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| {
            let snapshot = h.emulator.row_snapshot(external_row);
            let mut encoded = String::new();
            for (start, end, uri) in snapshot.links {
                encoded.push_str(&format!("{start}\t{end}\t{uri}\n"));
            }
            encoded
        })
    }));
    match result {
        Ok(Some(text)) => jstring_from(&mut env, &text),
        _ => jstring_from(&mut env, ""),
    }
}

// ───────────────────────────── 调色板 ─────────────────────────────

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeCopyColors(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out: JIntArray,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(palette) = with_handle(handle, |h| h.emulator.colors().current) {
            if env.set_int_array_region(&out, 0, &palette).is_err() {
                clear_pending(&mut env);
            }
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSetDefaultPalette(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    palette: JIntArray,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let mut buf = [0i32; NUM_INDEXED_COLORS];
        if env.get_int_array_region(&palette, 0, &mut buf).is_ok() {
            with_handle(handle, |h| h.emulator.apply_palette(&buf));
        } else {
            clear_pending(&mut env);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeResetColorIndex(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    index: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if index >= 0 && (index as usize) < NUM_INDEXED_COLORS {
            with_handle(handle, |h| {
                h.emulator.reset_color_index(index as usize);
            });
        }
    }));
}

#[no_mangle]
/// Kotlin: `WcWidth.nativeWcWidth(ucs) -> Int`（Unicode 15 wcwidth，0/1/2）。
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeWcWidth(
    _env: JNIEnv,
    _class: JClass,
    ucs: jint,
) -> jint {
    zd_term::wcwidth::width(ucs as u32)
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSetColorIndex(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    index: jint,
    color: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if index >= 0 && (index as usize) < NUM_INDEXED_COLORS {
            with_handle(handle, |h| {
                h.emulator.colors_mut().current[index as usize] = color;
            });
        }
    }));
}