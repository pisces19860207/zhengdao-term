// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal;

import com.termux.terminal.TerminalOutput;
import com.termux.terminal.TerminalSessionClient;

/**
 * Rust 终端仿真核心（`rust/term` → `libzd_term.so`）的 JNI 桥（P2）。
 *
 * 所有仿真状态常驻 Rust；Java 侧 `TerminalEmulator` 只持有原生句柄，
 * `TerminalBuffer`/`TerminalRow` 是只读行快照视图（渲染/IME/选区仍留在 Java）。
 *
 * 句柄生命周期：`TerminalEmulator` 用 `Cleaner` 在对象不可达时调 {@link #nativeDestroy(long)}。
 */
public final class ZdTermNative {

    static {
        System.loadLibrary("zd_term");
    }

    private ZdTermNative() {
    }

    // ── 生命周期 ──
    public static native long nativeNew(
        TerminalOutput output,
        TerminalSessionClient client,
        int columns,
        int rows,
        int cellWidthPixels,
        int cellHeightPixels,
        int transcriptRows,
        int[] defaultColors);

    public static native void nativeDestroy(long handle);

    // ── 状态变更 ──
    public static native void nativeAppend(long handle, byte[] buffer, int length);

    public static native void nativeResize(long handle, int columns, int rows, int cellWidthPixels, int cellHeightPixels);

    public static native void nativeReset(long handle);

    public static native void nativePaste(long handle, String text);

    public static native void nativeSendMouseEvent(long handle, int mouseButton, int column, int row, boolean pressed);

    public static native void nativeUpdateClient(long handle, TerminalSessionClient client);

    public static native void nativeSetCursorStyle(long handle, int style);

    // ── 查询 ──
    public static native String nativeGetTitle(long handle);

    public static native int nativeGetCursorRow(long handle);

    public static native int nativeGetCursorCol(long handle);

    public static native int nativeGetCursorStyle(long handle);

    public static native boolean nativeIsAlternateBufferActive(long handle);

    public static native boolean nativeIsReverseVideo(long handle);

    public static native boolean nativeIsCursorEnabled(long handle);

    public static native boolean nativeIsKeypadApplicationMode(long handle);

    public static native boolean nativeIsCursorKeysApplicationMode(long handle);

    public static native boolean nativeIsMouseTrackingActive(long handle);

    public static native int nativeGetScrollCounter(long handle);

    public static native void nativeClearScrollCounter(long handle);

    public static native boolean nativeIsAutoScrollDisabled(long handle);

    public static native void nativeToggleAutoScrollDisabled(long handle);

    public static native int nativeGetTopRow(long handle);

    public static native void nativeSetTopRow(long handle, int topRow);

    public static native String nativeGetSelectedText(long handle, int x1, int y1, int x2, int y2);

    public static native String nativeGetSelectedTextEx(
        long handle, int x1, int y1, int x2, int y2, boolean joinBackLines, boolean joinFullLines);

    public static native String nativeGetWordAtLocation(long handle, int x, int y);

    public static native int nativeGetActiveTranscriptRows(long handle);

    public static native int nativeGetActiveRows(long handle);

    public static native String nativeGetLinkAt(long handle, int screenRow, int column);

    // ── 行快照（渲染 / Activity 链接扫描） ──
    public static native String nativeGetRowText(long handle, int externalRow);

    public static native long[] nativeGetRowStyles(long handle, int externalRow);

    public static native String nativeGetRowLinks(long handle, int externalRow);

    // ── 调色板 ──
    public static native void nativeCopyColors(long handle, int[] out);

    public static native void nativeSetDefaultPalette(long handle, int[] palette);

    public static native void nativeResetColorIndex(long handle, int index);
}
