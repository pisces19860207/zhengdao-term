// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/**
 * Rust 终端仿真核心（rust/term → libzd_term.so）的 JNI 桥（P2）。
 *
 * JNI 导出符号：`Java_com_example_zhengdao_zd_terminal_ZdTermNative_*`。
 * 所有仿真状态常驻 Rust；本类只声明原生方法，句柄生命周期由 TerminalEmulator 的 Cleaner 管理。
 */
internal object ZdTermNative {

    init {
        System.loadLibrary("zd_term")
    }

    // ── 生命周期 ──
    external fun nativeNew(
        output: TerminalOutput,
        client: TerminalSessionClient?,
        columns: Int,
        rows: Int,
        cellWidthPixels: Int,
        cellHeightPixels: Int,
        transcriptRows: Int,
        defaultColors: IntArray,
    ): Long

    external fun nativeDestroy(handle: Long)

    // ── 状态变更 ──
    external fun nativeAppend(handle: Long, buffer: ByteArray, length: Int)

    external fun nativeResize(handle: Long, columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int)

    external fun nativeReset(handle: Long)

    external fun nativePaste(handle: Long, text: String)

    external fun nativeSendMouseEvent(handle: Long, mouseButton: Int, column: Int, row: Int, pressed: Boolean)

    external fun nativeUpdateClient(handle: Long, client: TerminalSessionClient?)

    external fun nativeSetCursorStyle(handle: Long, style: Int)

    // ── 查询 ──
    external fun nativeGetTitle(handle: Long): String?

    external fun nativeGetCursorRow(handle: Long): Int

    external fun nativeGetCursorCol(handle: Long): Int

    external fun nativeGetCursorStyle(handle: Long): Int

    external fun nativeIsAlternateBufferActive(handle: Long): Boolean

    external fun nativeIsReverseVideo(handle: Long): Boolean

    external fun nativeIsCursorEnabled(handle: Long): Boolean

    external fun nativeIsKeypadApplicationMode(handle: Long): Boolean

    external fun nativeIsCursorKeysApplicationMode(handle: Long): Boolean

    external fun nativeIsMouseTrackingActive(handle: Long): Boolean

    external fun nativeGetScrollCounter(handle: Long): Int

    external fun nativeClearScrollCounter(handle: Long)

    external fun nativeIsAutoScrollDisabled(handle: Long): Boolean

    external fun nativeToggleAutoScrollDisabled(handle: Long)

    external fun nativeGetTopRow(handle: Long): Int

    external fun nativeSetTopRow(handle: Long, topRow: Int)

    external fun nativeGetSelectedText(handle: Long, x1: Int, y1: Int, x2: Int, y2: Int): String?

    external fun nativeGetSelectedTextEx(
        handle: Long,
        x1: Int,
        y1: Int,
        x2: Int,
        y2: Int,
        joinBackLines: Boolean,
        joinFullLines: Boolean,
    ): String?

    external fun nativeGetWordAtLocation(handle: Long, x: Int, y: Int): String?

    external fun nativeGetActiveTranscriptRows(handle: Long): Int

    external fun nativeGetActiveRows(handle: Long): Int

    external fun nativeGetLinkAt(handle: Long, screenRow: Int, column: Int): String?

    // ── 行快照（渲染 / Activity 链接扫描） ──
    external fun nativeGetRowText(handle: Long, externalRow: Int): String?

    external fun nativeGetRowStyles(handle: Long, externalRow: Int): LongArray?

    external fun nativeGetRowLinks(handle: Long, externalRow: Int): String?

    // ── 调色板 ──
    external fun nativeCopyColors(handle: Long, out: IntArray)

    external fun nativeSetDefaultPalette(handle: Long, palette: IntArray)

    external fun nativeResetColorIndex(handle: Long, index: Int)

    external fun nativeSetColorIndex(handle: Long, index: Int, color: Int)
}
