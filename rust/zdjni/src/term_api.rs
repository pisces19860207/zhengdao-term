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
//! - 仿真过程中产生的 Java 回调（write/title/clipboard/bell/colors/cursor/log）按产生顺序进入
//!   [`CallbackSink`] 的统一 FIFO 队列，**对象锁释放后**由单一派发循环派发；回调重入时新事件
//!   追加到队尾，由当前派发循环继续处理，保证顺序且不持对象锁回调 Java；
//! - 客户端光标样式 `getTerminalCursorStyle()` 在 `nativeNew`/`nativeUpdateClient` 入口处
//!   （尚未持对象锁）预先读取并缓存，仿真器内部 `cursor_style()` 只读缓存，不再持锁回调 Java。

use crate::event_pump::EventPump;
use crate::handles::HandleTable;
use crate::jni_support::{clear_pending, jstring_from};
use crate::jni_compat::objects::{GlobalRef, JByteArray, JClass, JIntArray, JObject, JString, JValue};
use crate::jni_compat::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use crate::jni_compat::{JNIEnv, JavaVM};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, OnceLock};
use zd_vt::emulator::{Emulator, Output, SemanticMark, SessionClient};
use zd_vt::style::NUM_INDEXED_COLORS;

enum CallbackEvent {
    Write(Vec<u8>),
    TitleChanged(Option<String>, Option<String>),
    CopyToClipboard(String),
    PasteFromClipboard,
    Bell,
    ColorsChanged,
    SemanticMark { mark: u8, exit_code: i32 },
    CursorStateChanged(bool),
    Log { error: bool, tag: String, message: String },
}

struct CallbackSink {
    vm: JavaVM,
    output: GlobalRef,
    client: Mutex<Option<GlobalRef>>,
    cursor_style: Mutex<Option<i32>>,
    events: EventPump<CallbackEvent>,
}

impl CallbackSink {
    fn push(&self, event: CallbackEvent) {
        self.events.push(event);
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
    let call = (|| -> crate::jni_compat::errors::Result<Option<i32>> {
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
    /// P5 第 27 项：整屏快照的行内容哈希，用于生成 dirty 行位图（Kotlin 跳过未变行的重建）。
    row_hashes: std::collections::HashMap<i32, u64>,
}

static TERMINAL_HANDLES: OnceLock<HandleTable<TerminalHandle>> = OnceLock::new();

fn handles() -> &'static HandleTable<TerminalHandle> {
    TERMINAL_HANDLES.get_or_init(HandleTable::new)
}

/// 在对象锁内执行 `f`，锁释放后再统一派发本次产生的 Java 回调。
fn with_handle<R>(handle: jlong, f: impl FnOnce(&mut TerminalHandle) -> R) -> Option<R> {
    let (outcome, sink) = handles().with(handle, |h| {
        let outcome = catch_unwind(AssertUnwindSafe(|| f(h)));
        (outcome, h.sink.clone())
    })?;
    match outcome {
        Ok(result) => {
            kick_dispatch(&sink);
            Some(result)
        }
        Err(panic) => std::panic::resume_unwind(panic),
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

    fn semantic_mark(&mut self, mark: SemanticMark, exit_code: Option<i32>) {
        let code = match mark {
            SemanticMark::PromptStart => b'A',
            SemanticMark::PromptEnd => b'B',
            SemanticMark::CommandStart => b'C',
            SemanticMark::CommandEnd => b'D',
        };
        self.sink.push(CallbackEvent::SemanticMark {
            mark: code,
            exit_code: exit_code.unwrap_or(-1),
        });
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

/// 有序派发入口：对象锁已释放；同一终端同一时刻只有一个派发循环取事件。
/// 回调重入产生的新事件只入队并返回，由当前派发循环按 FIFO 队尾顺序继续处理。
fn kick_dispatch(sink: &Arc<CallbackSink>) {
    sink.events.drain(|event| dispatch_one(sink, event));
}

fn dispatch_one(sink: &Arc<CallbackSink>, event: CallbackEvent) {
    match event {
            CallbackEvent::Write(data) => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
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
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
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
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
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
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
                    env.call_method(output.as_obj(), "onPasteTextFromClipboard", "()V", &[])?;
                    Ok(())
                });
            }
            CallbackEvent::Bell => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
                    env.call_method(output.as_obj(), "onBell", "()V", &[])?;
                    Ok(())
                });
            }
            CallbackEvent::ColorsChanged => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
                    env.call_method(output.as_obj(), "onColorsChanged", "()V", &[])?;
                    Ok(())
                });
            }
            CallbackEvent::SemanticMark { mark, exit_code } => {
                let output = &sink.output;
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
                    env.call_method(
                        output.as_obj(),
                        "onSemanticMark",
                        "(II)V",
                        &[JValue::Int(mark as jint), JValue::Int(exit_code as jint)],
                    )?;
                    Ok(())
                });
            }
            CallbackEvent::CursorStateChanged(state) => {
                let Some(client) = sink.client_ref() else {
                    return;
                };
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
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
                    return;
                };
                let method = if error { "logError" } else { "logWarn" };
                let _ = crate::callback::with_env(&sink.vm, |env| -> crate::jni_compat::errors::Result<()> {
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
    let result = catch_unwind(AssertUnwindSafe(|| -> crate::jni_compat::errors::Result<jlong> {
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
            events: EventPump::new(),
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
        let handle = handles().insert(TerminalHandle {
            emulator,
            sink: sink.clone(),
            row_hashes: std::collections::HashMap::new(),
        });
        kick_dispatch(&sink);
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
            Ok(s) => String::from(s),
            Err(_) => {
                clear_pending(&mut env);
                return;
            }
        };
        with_handle(handle, |h| h.emulator.paste(&text_str));
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativePreparePaste(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    text: JString,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let text_str = env.get_string(&text).map(String::from).ok()?;
        with_handle(handle, |h| h.emulator.paste_payload(&text_str))
    }));
    match result {
        Ok(Some(payload)) => jstring_from(&mut env, &payload),
        _ => std::ptr::null_mut(),
    }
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
        with_handle(handle, |h| h.emulator.get_selected_text(x1, y1, x2, y2)).flatten()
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
        .flatten()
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
        with_handle(handle, |h| h.emulator.word_at_location(x, y)).flatten()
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
) -> crate::jni_compat::sys::jlongArray {
    let result = catch_unwind(AssertUnwindSafe(|| -> crate::jni_compat::errors::Result<crate::jni_compat::sys::jlongArray> {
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

// ───────────────────────────── 整屏打包快照（P5 第 27 项） ─────────────────────────────
//
// 旧路径每行 3 次 JNI（GetRowText/Styles/Links），60 行 = 180 次/帧且每行新建对象。
// 这里一次调用把 [firstRow, firstRow+rowCount) 的文本(UTF-16LE)/样式(u64 LE)/链接(UTF-8)
// 与 dirty 行位图写入调用方复用的 ByteArray，Kotlin 侧整屏只过界一次并复用 TerminalRow。
//
// 编码（小端）：
//   magic u32 = 0x3152535A ("ZSR1")
//   cols u16, row_count u16, dirty_count u16, reserved u16
//   dirty 行相对下标: u16 * dirty_count
//   每行:
//     text_units u16, style_count u16, link_count u16, reserved u16
//     styles: u64 * style_count
//     text:   u16 * text_units
//     links:  (start u16, end u16, uri_len u16, uri bytes UTF-8) * link_count

fn fnv_mix(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn encode_screen_packed(h: &mut TerminalHandle, first_row: i32, row_count: i32) -> Vec<u8> {
    let count = row_count.clamp(0, 4096) as usize;
    let cols = h.emulator.columns();
    let mut rows: Vec<(i32, zd_vt::emulator::RowSnapshot, u64)> = Vec::with_capacity(count);
    let mut dirty: Vec<u16> = Vec::new();
    for i in 0..count {
        let external = first_row.saturating_add(i as i32);
        let snap = h.emulator.row_snapshot(external);
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        hash = fnv_mix(hash, &(snap.text.len() as u32).to_le_bytes());
        for u in snap.text.encode_utf16() {
            hash = fnv_mix(hash, &u.to_le_bytes());
        }
        hash = fnv_mix(hash, &(snap.styles.len() as u32).to_le_bytes());
        for s in &snap.styles {
            hash = fnv_mix(hash, &s.to_le_bytes());
        }
        hash = fnv_mix(hash, &(snap.links.len() as u32).to_le_bytes());
        for (s, e, uri) in &snap.links {
            hash = fnv_mix(hash, &(*s as u32).to_le_bytes());
            hash = fnv_mix(hash, &(*e as u32).to_le_bytes());
            hash = fnv_mix(hash, uri.as_bytes());
        }
        if h.row_hashes.get(&external) != Some(&hash) {
            dirty.push(i as u16);
            h.row_hashes.insert(external, hash);
        }
        rows.push((external, snap, hash));
    }

    let mut out: Vec<u8> = Vec::with_capacity(64 + count * (cols * 10 + 16));
    out.extend_from_slice(&0x3152_535Au32.to_le_bytes());
    out.extend_from_slice(&(cols as u16).to_le_bytes());
    out.extend_from_slice(&(count as u16).to_le_bytes());
    out.extend_from_slice(&(dirty.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    for d in &dirty {
        out.extend_from_slice(&d.to_le_bytes());
    }
    for (_, snap, _) in &rows {
        let units: Vec<u16> = snap.text.encode_utf16().collect();
        let text_len = units.len().min(u16::MAX as usize) as u16;
        let style_len = snap.styles.len().min(u16::MAX as usize) as u16;
        let link_count = snap.links.len().min(u16::MAX as usize) as u16;
        out.extend_from_slice(&text_len.to_le_bytes());
        out.extend_from_slice(&style_len.to_le_bytes());
        out.extend_from_slice(&link_count.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        for s in snap.styles.iter().take(style_len as usize) {
            out.extend_from_slice(&s.to_le_bytes());
        }
        for u in units.iter().take(text_len as usize) {
            out.extend_from_slice(&u.to_le_bytes());
        }
        for (s, e, uri) in snap.links.iter().take(link_count as usize) {
            let bytes = uri.as_bytes();
            let len = bytes.len().min(u16::MAX as usize) as u16;
            out.extend_from_slice(&(*s as u16).to_le_bytes());
            out.extend_from_slice(&(*e as u16).to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&bytes[..len as usize]);
        }
    }
    out
}

/// Kotlin: `ZdJni.nativeFillScreen(handle, firstRow, rowCount, out): Int`
///
/// 返回写入字节数（≥0）或 `-所需字节数`（缓冲区不足，调用方扩容后重试）。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeFillScreen(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    first_row: jint,
    row_count: jint,
    out: JByteArray,
) -> jint {
    let data = match catch_unwind(AssertUnwindSafe(|| {
        with_handle(handle, |h| encode_screen_packed(h, first_row, row_count))
    })) {
        Ok(Some(v)) => v,
        _ => return 0,
    };
    let needed = data.len() as jint;
    let cap = env.get_array_length(&out).unwrap_or(-1);
    if cap < data.len() as jint {
        return -needed;
    }
    let signed: Vec<i8> = data.iter().map(|b| *b as i8).collect();
    if env.set_byte_array_region(&out, 0, &signed).is_err() {
        clear_pending(&mut env);
        return 0;
    }
    needed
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
    zd_vt::wcwidth::width(ucs as u32)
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