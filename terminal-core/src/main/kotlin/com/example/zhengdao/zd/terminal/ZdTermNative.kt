// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import com.example.zhengdao.zdjni.ZdJni

/**
 * Rust 终端仿真核心的兼容转发层（第二百五十批统一 JNI 桥）。
 *
 * 真正的 JNI 声明已收敛到 `com.example.zhengdao.zdjni.ZdJni`（libzd_jni.so）；
 * 本对象方法名/签名保持不变，内部一律转发，调用点零改动。
 */
internal object ZdTermNative {

    // ── 生命周期 ──
    fun nativeNew(
        output: TerminalOutput,
        client: TerminalSessionClient?,
        columns: Int,
        rows: Int,
        cellWidthPixels: Int,
        cellHeightPixels: Int,
        transcriptRows: Int,
        defaultColors: IntArray,
    ): Long = ZdJni.nativeNew(
        output, client, columns, rows, cellWidthPixels, cellHeightPixels, transcriptRows, defaultColors,
    )

    fun nativeDestroy(handle: Long) = ZdJni.nativeDestroy(handle)

    // ── 状态变更 ──
    fun nativeAppend(handle: Long, buffer: ByteArray, length: Int) = ZdJni.nativeAppend(handle, buffer, length)

    fun nativeResize(handle: Long, columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int) =
        ZdJni.nativeResize(handle, columns, rows, cellWidthPixels, cellHeightPixels)

    fun nativeReset(handle: Long) = ZdJni.nativeReset(handle)

    fun nativePaste(handle: Long, text: String) = ZdJni.nativePaste(handle, text)

    fun nativePreparePaste(handle: Long, text: String): String? = ZdJni.nativePreparePaste(handle, text)

    fun nativeSendMouseEvent(handle: Long, mouseButton: Int, column: Int, row: Int, pressed: Boolean) =
        ZdJni.nativeSendMouseEvent(handle, mouseButton, column, row, pressed)

    fun nativeUpdateClient(handle: Long, client: TerminalSessionClient?) =
        ZdJni.nativeUpdateClient(handle, client)

    fun nativeSetCursorStyle(handle: Long, style: Int) = ZdJni.nativeSetCursorStyle(handle, style)

    // ── 查询 ──
    fun nativeGetTitle(handle: Long): String? = ZdJni.nativeGetTitle(handle)

    fun nativeGetCursorRow(handle: Long): Int = ZdJni.nativeGetCursorRow(handle)

    fun nativeGetCursorCol(handle: Long): Int = ZdJni.nativeGetCursorCol(handle)

    fun nativeGetCursorStyle(handle: Long): Int = ZdJni.nativeGetCursorStyle(handle)

    fun nativeIsAlternateBufferActive(handle: Long): Boolean = ZdJni.nativeIsAlternateBufferActive(handle)

    fun nativeIsReverseVideo(handle: Long): Boolean = ZdJni.nativeIsReverseVideo(handle)

    fun nativeIsCursorEnabled(handle: Long): Boolean = ZdJni.nativeIsCursorEnabled(handle)

    fun nativeIsKeypadApplicationMode(handle: Long): Boolean = ZdJni.nativeIsKeypadApplicationMode(handle)

    fun nativeIsCursorKeysApplicationMode(handle: Long): Boolean = ZdJni.nativeIsCursorKeysApplicationMode(handle)

    fun nativeIsMouseTrackingActive(handle: Long): Boolean = ZdJni.nativeIsMouseTrackingActive(handle)

    fun nativeGetScrollCounter(handle: Long): Int = ZdJni.nativeGetScrollCounter(handle)

    fun nativeClearScrollCounter(handle: Long) = ZdJni.nativeClearScrollCounter(handle)

    fun nativeIsAutoScrollDisabled(handle: Long): Boolean = ZdJni.nativeIsAutoScrollDisabled(handle)

    fun nativeToggleAutoScrollDisabled(handle: Long) = ZdJni.nativeToggleAutoScrollDisabled(handle)

    fun nativeGetTopRow(handle: Long): Int = ZdJni.nativeGetTopRow(handle)

    fun nativeSetTopRow(handle: Long, topRow: Int) = ZdJni.nativeSetTopRow(handle, topRow)

    fun nativeGetSelectedText(handle: Long, x1: Int, y1: Int, x2: Int, y2: Int): String? =
        ZdJni.nativeGetSelectedText(handle, x1, y1, x2, y2)

    fun nativeGetSelectedTextEx(
        handle: Long,
        x1: Int,
        y1: Int,
        x2: Int,
        y2: Int,
        joinBackLines: Boolean,
        joinFullLines: Boolean,
    ): String? = ZdJni.nativeGetSelectedTextEx(handle, x1, y1, x2, y2, joinBackLines, joinFullLines)

    fun nativeGetWordAtLocation(handle: Long, x: Int, y: Int): String? =
        ZdJni.nativeGetWordAtLocation(handle, x, y)

    fun nativeGetActiveTranscriptRows(handle: Long): Int = ZdJni.nativeGetActiveTranscriptRows(handle)

    fun nativeGetActiveRows(handle: Long): Int = ZdJni.nativeGetActiveRows(handle)

    fun nativeGetLinkAt(handle: Long, screenRow: Int, column: Int): String? =
        ZdJni.nativeGetLinkAt(handle, screenRow, column)

    // ── 行快照（渲染 / Activity 链接扫描） ──
    fun nativeGetRowText(handle: Long, externalRow: Int): String? = ZdJni.nativeGetRowText(handle, externalRow)

    fun nativeGetRowStyles(handle: Long, externalRow: Int): LongArray? = ZdJni.nativeGetRowStyles(handle, externalRow)

    fun nativeGetRowLinks(handle: Long, externalRow: Int): String? = ZdJni.nativeGetRowLinks(handle, externalRow)

    fun nativeFillScreen(handle: Long, firstRow: Int, rowCount: Int, out: ByteArray): Int =
        ZdJni.nativeFillScreen(handle, firstRow, rowCount, out)

    // ── 调色板 ──
    fun nativeCopyColors(handle: Long, out: IntArray) = ZdJni.nativeCopyColors(handle, out)

    fun nativeSetDefaultPalette(handle: Long, palette: IntArray) = ZdJni.nativeSetDefaultPalette(handle, palette)

    fun nativeResetColorIndex(handle: Long, index: Int) = ZdJni.nativeResetColorIndex(handle, index)

    fun nativeSetColorIndex(handle: Long, index: Int, color: Int) =
        ZdJni.nativeSetColorIndex(handle, index, color)
}