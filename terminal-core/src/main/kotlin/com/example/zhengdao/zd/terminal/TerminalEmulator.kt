// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 证道自研 Rust 终端仿真核心（rust/vt → 经统一桥 libzd_jni.so 导出）的 Kotlin JNI 薄包装。
// 对外 API/公开字段（mRows/mColumns/mColors/常量）保持不变；仿真状态机全部在 Rust。
package com.example.zhengdao.zd.terminal

import android.os.Looper
import java.lang.ref.Cleaner
import java.util.concurrent.atomic.AtomicLong

/** 终端仿真器门面（P2）：所有 VT 状态机/缓冲/颜色状态在 Rust crate `zd_vt`。 */
class TerminalEmulator(
    session: TerminalOutput,
    columns: Int,
    rows: Int,
    cellWidthPixels: Int,
    cellHeightPixels: Int,
    transcriptRows: Int?,
    private var mClient: TerminalSessionClient?,
) {

    @JvmField
    var mRows: Int = rows

    @JvmField
    var mColumns: Int = columns

    @JvmField
    val mColors: TerminalColors = TerminalColors()

    private val mScreen: TerminalBuffer = TerminalBuffer(this)
    private val mNative = AtomicLong(0)
    private var mCursorBlinkingEnabled = false
    private var mCursorBlinkState = false
    /** 屏幕内容版本：append/resize/reset 递增，驱动 TerminalBuffer 行快照缓存失效。 */
    private var mScreenVersion = 0L
    private var cleanable: Cleaner.Cleanable? = null

    init {
        requireMainThread()
        val transcript = getTerminalTranscriptRows(transcriptRows)
        val handle = ZdTermNative.nativeNew(
            session,
            mClient,
            columns,
            rows,
            cellWidthPixels,
            cellHeightPixels,
            transcript,
            TerminalColors.COLOR_SCHEME.mDefaultColors,
        )
        check(handle != 0L) { "zd_vt: nativeNew failed" }
        mNative.set(handle)
        cleanable = CLEANER.register(this, Releaser(mNative))
        mColors.attachNative(handle)
        mScreenVersion++
    }

    private class Releaser(private val handle: AtomicLong) : Runnable {
        override fun run() {
            val h = handle.getAndSet(0)
            if (h != 0L) ZdTermNative.nativeDestroy(h)
        }
    }

    /** 启动失败回滚时立即释放本地句柄；重复调用安全。 */
    internal fun close() {
        cleanable?.clean()
        cleanable = null
    }

    /**
     * JNI 回调由 Rust 在发起调用的线程上同步派发；强制所有会产生回调的入口在主线程执行，
     * 保证 `TerminalSessionClient` 回调不会落到后台线程（JVM 单测中 main looper 为 null 时跳过）。
     */
    private fun requireMainThread() {
        val main = Looper.getMainLooper() ?: return
        check(Looper.myLooper() === main) {
            "TerminalEmulator callbacks must run on the main thread (current=${Looper.myLooper()})"
        }
    }

    internal fun getNativeHandle(): Long {
        val h = mNative.get()
        check(h != 0L) { "TerminalEmulator native handle released" }
        return h
    }

    internal fun getScreenVersion(): Long = mScreenVersion

    val screen: TerminalBuffer
        get() = mScreen

    val title: String?
        get() = ZdTermNative.nativeGetTitle(getNativeHandle())

    val cursorRow: Int
        get() = ZdTermNative.nativeGetCursorRow(getNativeHandle())

    val cursorCol: Int
        get() = ZdTermNative.nativeGetCursorCol(getNativeHandle())

    val cursorStyle: Int
        get() = ZdTermNative.nativeGetCursorStyle(getNativeHandle())

    val isAlternateBufferActive: Boolean
        get() = ZdTermNative.nativeIsAlternateBufferActive(getNativeHandle())

    val isReverseVideo: Boolean
        get() = ZdTermNative.nativeIsReverseVideo(getNativeHandle())

    val isCursorEnabled: Boolean
        get() = ZdTermNative.nativeIsCursorEnabled(getNativeHandle())

    val isKeypadApplicationMode: Boolean
        get() = ZdTermNative.nativeIsKeypadApplicationMode(getNativeHandle())

    val isCursorKeysApplicationMode: Boolean
        get() = ZdTermNative.nativeIsCursorKeysApplicationMode(getNativeHandle())

    val isMouseTrackingActive: Boolean
        get() = ZdTermNative.nativeIsMouseTrackingActive(getNativeHandle())

    val isAutoScrollDisabled: Boolean
        get() = ZdTermNative.nativeIsAutoScrollDisabled(getNativeHandle())

    fun updateTerminalSessionClient(client: TerminalSessionClient?) {
        requireMainThread()
        mClient = client
        val h = mNative.get()
        if (h != 0L) {
            ZdTermNative.nativeUpdateClient(h, client)
            setCursorBlinkState(true)
        }
    }

    fun sendMouseEvent(mouseButton: Int, column: Int, row: Int, pressed: Boolean) {
        requireMainThread()
        ZdTermNative.nativeSendMouseEvent(getNativeHandle(), mouseButton, column, row, pressed)
    }

    fun resize(columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int) {
        requireMainThread()
        if (mRows == rows && mColumns == columns) {
            ZdTermNative.nativeResize(getNativeHandle(), columns, rows, cellWidthPixels, cellHeightPixels)
            return
        }
        require(columns >= 2 && rows >= 2) { "rows=$rows, columns=$columns" }
        mRows = rows
        mColumns = columns
        ZdTermNative.nativeResize(getNativeHandle(), columns, rows, cellWidthPixels, cellHeightPixels)
        mScreenVersion++
    }

    fun setCursorStyle() {
        requireMainThread()
        val style = mClient?.getTerminalCursorStyle()
        val valid = style == TERMINAL_CURSOR_STYLE_BLOCK ||
            style == TERMINAL_CURSOR_STYLE_UNDERLINE ||
            style == TERMINAL_CURSOR_STYLE_BAR
        val value = if (valid) style!! else DEFAULT_TERMINAL_CURSOR_STYLE
        val h = mNative.get()
        if (h != 0L) ZdTermNative.nativeSetCursorStyle(h, value)
    }

    fun shouldCursorBeVisible(): Boolean {
        if (!isCursorEnabled) return false
        return if (mCursorBlinkingEnabled) mCursorBlinkState else true
    }

    fun setCursorBlinkingEnabled(cursorBlinkingEnabled: Boolean) {
        mCursorBlinkingEnabled = cursorBlinkingEnabled
    }

    fun setCursorBlinkState(cursorBlinkState: Boolean) {
        mCursorBlinkState = cursorBlinkState
    }

    fun append(buffer: ByteArray, length: Int) {
        requireMainThread()
        ZdTermNative.nativeAppend(getNativeHandle(), buffer, length)
        mColors.syncFromNative()
        mScreenVersion++
    }

    fun getScrollCounter(): Int = ZdTermNative.nativeGetScrollCounter(getNativeHandle())

    fun clearScrollCounter() {
        ZdTermNative.nativeClearScrollCounter(getNativeHandle())
    }

    fun toggleAutoScrollDisabled() {
        ZdTermNative.nativeToggleAutoScrollDisabled(getNativeHandle())
    }

    fun getTopRow(): Int = ZdTermNative.nativeGetTopRow(getNativeHandle())

    fun setTopRow(topRow: Int) {
        ZdTermNative.nativeSetTopRow(getNativeHandle(), topRow)
    }

    fun reset() {
        requireMainThread()
        ZdTermNative.nativeReset(getNativeHandle())
        mColors.syncFromNative()
        mScreenVersion++
    }

    fun getSelectedText(x1: Int, y1: Int, x2: Int, y2: Int): String =
        mScreen.getSelectedText(x1, y1, x2, y2)

    fun paste(text: String?) {
        requireMainThread()
        if (text == null) return
        ZdTermNative.nativePaste(getNativeHandle(), text)
    }

    /**
     * 在 Rust 侧按当前 bracketed-paste 状态与换行规范准备粘贴载荷，供宿主在后台分块写入。
     * 返回 null 表示 native 句柄不可用（调用方应报错而不是退回原始写入）。
     */
    fun preparePaste(text: String?): String? {
        requireMainThread()
        if (text == null) return null
        return ZdTermNative.nativePreparePaste(getNativeHandle(), text)
    }

    override fun toString(): String = "TerminalEmulator[size=${mColumns}x${mRows}]"

    companion object {
        private val CLEANER: Cleaner = Cleaner.create()

        const val MOUSE_LEFT_BUTTON = 0
        const val MOUSE_LEFT_BUTTON_MOVED = 32
        const val MOUSE_WHEELUP_BUTTON = 64
        const val MOUSE_WHEELDOWN_BUTTON = 65
        const val UNICODE_REPLACEMENT_CHAR = 0xFFFD

        const val TERMINAL_TRANSCRIPT_ROWS_MIN = 100
        const val TERMINAL_TRANSCRIPT_ROWS_MAX = 50000
        const val DEFAULT_TERMINAL_TRANSCRIPT_ROWS = 2000

        const val TERMINAL_CURSOR_STYLE_BLOCK = 0
        const val TERMINAL_CURSOR_STYLE_UNDERLINE = 1
        const val TERMINAL_CURSOR_STYLE_BAR = 2
        const val DEFAULT_TERMINAL_CURSOR_STYLE = TERMINAL_CURSOR_STYLE_BLOCK

        @JvmField
        val TERMINAL_CURSOR_STYLES_LIST: Array<Int> = arrayOf(
            TERMINAL_CURSOR_STYLE_BLOCK,
            TERMINAL_CURSOR_STYLE_UNDERLINE,
            TERMINAL_CURSOR_STYLE_BAR,
        )

        private fun getTerminalTranscriptRows(transcriptRows: Int?): Int {
            if (transcriptRows == null ||
                transcriptRows < TERMINAL_TRANSCRIPT_ROWS_MIN ||
                transcriptRows > TERMINAL_TRANSCRIPT_ROWS_MAX
            ) {
                return DEFAULT_TERMINAL_TRANSCRIPT_ROWS
            }
            return transcriptRows
        }
    }
}
