/*
 * 本文件原为 Termux terminal-emulator（Apache-2.0，上游 v0.119.0-beta.3）的衍生文件；
 * 2026-12-17（P2）已改写为证道自研 Rust 终端仿真核心（rust/term → libzd_term.so）的 JNI 薄包装。
 * 对外 API 与公开字段（mRows / mColumns / mColors / 常量）保持不变；仿真状态机已全部移入 Rust。
 * 修改点汇总见仓库根目录 PROVENANCE.md §3。This file has been modified by the zhengdao project.
 */

package com.termux.terminal;

import com.example.zhengdao.terminal.ZdTermNative;

import java.lang.ref.Cleaner;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicLong;

/**
 * 终端仿真器门面（P2）：所有 VT 状态机/屏幕缓冲/颜色状态在 Rust crate `zd_term` 里，
 * 本类只持有原生句柄并转发调用；视图渲染、IME、选区等仍在 Java 侧。
 */
public final class TerminalEmulator {

    public static final int MOUSE_LEFT_BUTTON = 0;
    public static final int MOUSE_LEFT_BUTTON_MOVED = 32;
    public static final int MOUSE_WHEELUP_BUTTON = 64;
    public static final int MOUSE_WHEELDOWN_BUTTON = 65;
    public static final int UNICODE_REPLACEMENT_CHAR = 0xFFFD;

    public static final int TERMINAL_TRANSCRIPT_ROWS_MIN = 100;
    public static final int TERMINAL_TRANSCRIPT_ROWS_MAX = 50000;
    public static final int DEFAULT_TERMINAL_TRANSCRIPT_ROWS = 2000;

    public static final int TERMINAL_CURSOR_STYLE_BLOCK = 0;
    public static final int TERMINAL_CURSOR_STYLE_UNDERLINE = 1;
    public static final int TERMINAL_CURSOR_STYLE_BAR = 2;
    public static final int DEFAULT_TERMINAL_CURSOR_STYLE = TERMINAL_CURSOR_STYLE_BLOCK;
    public static final Integer[] TERMINAL_CURSOR_STYLES_LIST = new Integer[]{
        TERMINAL_CURSOR_STYLE_BLOCK, TERMINAL_CURSOR_STYLE_UNDERLINE, TERMINAL_CURSOR_STYLE_BAR
    };

    /** 可见屏幕的行数/列数（视图层直接读）。 */
    public int mRows;
    public int mColumns;

    /** 当前终端颜色；`mCurrentColors` 由原生侧在每次可能改色的调用后同步过来。 */
    public final TerminalColors mColors = new TerminalColors();

    private final TerminalBuffer mScreen = new TerminalBuffer(this);
    private final AtomicLong mNative = new AtomicLong(0);
    private TerminalSessionClient mClient;
    private boolean mCursorBlinkingEnabled;
    private boolean mCursorBlinkState;
    /** 屏幕内容版本：append/resize/reset 递增，驱动 TerminalBuffer 的行快照缓存失效。 */
    private long mScreenVersion;

    private static final Cleaner CLEANER = Cleaner.create();

    private static final class Releaser implements Runnable {
        private final AtomicLong handle;

        Releaser(AtomicLong handle) {
            this.handle = handle;
        }

        @Override
        public void run() {
            long h = handle.getAndSet(0);
            if (h != 0) ZdTermNative.nativeDestroy(h);
        }
    }

    public TerminalEmulator(
        TerminalOutput session,
        int columns,
        int rows,
        int cellWidthPixels,
        int cellHeightPixels,
        Integer transcriptRows,
        TerminalSessionClient client) {
        this.mClient = client;
        int transcript = getTerminalTranscriptRows(transcriptRows);
        long handle = ZdTermNative.nativeNew(
            session,
            client,
            columns,
            rows,
            cellWidthPixels,
            cellHeightPixels,
            transcript,
            TerminalColors.COLOR_SCHEME.mDefaultColors);
        if (handle == 0) throw new IllegalStateException("zd_term: nativeNew failed");
        mNative.set(handle);
        CLEANER.register(this, new Releaser(mNative));
        this.mRows = rows;
        this.mColumns = columns;
        mColors.attachNative(handle);
        mScreenVersion++;
    }

    private static int getTerminalTranscriptRows(Integer transcriptRows) {
        if (transcriptRows == null
            || transcriptRows < TERMINAL_TRANSCRIPT_ROWS_MIN
            || transcriptRows > TERMINAL_TRANSCRIPT_ROWS_MAX) {
            return DEFAULT_TERMINAL_TRANSCRIPT_ROWS;
        }
        return transcriptRows;
    }

    long getNativeHandle() {
        long h = mNative.get();
        if (h == 0) throw new IllegalStateException("TerminalEmulator native handle released");
        return h;
    }

    long getScreenVersion() {
        return mScreenVersion;
    }

    public void updateTerminalSessionClient(TerminalSessionClient client) {
        mClient = client;
        long h = mNative.get();
        if (h != 0) {
            ZdTermNative.nativeUpdateClient(h, client);
            setCursorBlinkState(true);
        }
    }

    public TerminalBuffer getScreen() {
        return mScreen;
    }

    public boolean isAlternateBufferActive() {
        return ZdTermNative.nativeIsAlternateBufferActive(getNativeHandle());
    }

    public void sendMouseEvent(int mouseButton, int column, int row, boolean pressed) {
        ZdTermNative.nativeSendMouseEvent(getNativeHandle(), mouseButton, column, row, pressed);
    }

    public void resize(int columns, int rows, int cellWidthPixels, int cellHeightPixels) {
        if (mRows == rows && mColumns == columns) {
            // 尺寸未变：仍要更新像素尺寸（与旧实现一致），不递增屏幕版本。
            ZdTermNative.nativeResize(getNativeHandle(), columns, rows, cellWidthPixels, cellHeightPixels);
            return;
        }
        if (columns < 2 || rows < 2) {
            throw new IllegalArgumentException("rows=" + rows + ", columns=" + columns);
        }
        mRows = rows;
        mColumns = columns;
        ZdTermNative.nativeResize(getNativeHandle(), columns, rows, cellWidthPixels, cellHeightPixels);
        mScreenVersion++;
    }

    public int getCursorRow() {
        return ZdTermNative.nativeGetCursorRow(getNativeHandle());
    }

    public int getCursorCol() {
        return ZdTermNative.nativeGetCursorCol(getNativeHandle());
    }

    public int getCursorStyle() {
        return ZdTermNative.nativeGetCursorStyle(getNativeHandle());
    }

    public void setCursorStyle() {
        Integer cursorStyle = null;
        if (mClient != null) cursorStyle = mClient.getTerminalCursorStyle();
        int style;
        if (cursorStyle == null || !Arrays.asList(TERMINAL_CURSOR_STYLES_LIST).contains(cursorStyle)) {
            style = DEFAULT_TERMINAL_CURSOR_STYLE;
        } else {
            style = cursorStyle;
        }
        long h = mNative.get();
        if (h != 0) ZdTermNative.nativeSetCursorStyle(h, style);
    }

    public boolean isReverseVideo() {
        return ZdTermNative.nativeIsReverseVideo(getNativeHandle());
    }

    public boolean isCursorEnabled() {
        return ZdTermNative.nativeIsCursorEnabled(getNativeHandle());
    }

    public boolean shouldCursorBeVisible() {
        if (!isCursorEnabled()) return false;
        return mCursorBlinkingEnabled ? mCursorBlinkState : true;
    }

    public void setCursorBlinkingEnabled(boolean cursorBlinkingEnabled) {
        this.mCursorBlinkingEnabled = cursorBlinkingEnabled;
    }

    public void setCursorBlinkState(boolean cursorBlinkState) {
        this.mCursorBlinkState = cursorBlinkState;
    }

    public boolean isKeypadApplicationMode() {
        return ZdTermNative.nativeIsKeypadApplicationMode(getNativeHandle());
    }

    public boolean isCursorKeysApplicationMode() {
        return ZdTermNative.nativeIsCursorKeysApplicationMode(getNativeHandle());
    }

    public boolean isMouseTrackingActive() {
        return ZdTermNative.nativeIsMouseTrackingActive(getNativeHandle());
    }

    public void append(byte[] buffer, int length) {
        ZdTermNative.nativeAppend(getNativeHandle(), buffer, length);
        mColors.syncFromNative();
        mScreenVersion++;
    }

    public int getScrollCounter() {
        return ZdTermNative.nativeGetScrollCounter(getNativeHandle());
    }

    public void clearScrollCounter() {
        ZdTermNative.nativeClearScrollCounter(getNativeHandle());
    }

    public boolean isAutoScrollDisabled() {
        return ZdTermNative.nativeIsAutoScrollDisabled(getNativeHandle());
    }

    public void toggleAutoScrollDisabled() {
        ZdTermNative.nativeToggleAutoScrollDisabled(getNativeHandle());
    }

    public int getTopRow() {
        return ZdTermNative.nativeGetTopRow(getNativeHandle());
    }

    public void setTopRow(int topRow) {
        ZdTermNative.nativeSetTopRow(getNativeHandle(), topRow);
    }

    public void reset() {
        ZdTermNative.nativeReset(getNativeHandle());
        mColors.syncFromNative();
        mScreenVersion++;
    }

    public String getSelectedText(int x1, int y1, int x2, int y2) {
        return mScreen.getSelectedText(x1, y1, x2, y2);
    }

    public String getTitle() {
        return ZdTermNative.nativeGetTitle(getNativeHandle());
    }

    public void paste(String text) {
        ZdTermNative.nativePaste(getNativeHandle(), text);
    }

    @Override
    public String toString() {
        return "TerminalEmulator[size=" + mColumns + "x" + mRows + "]";
    }
}
