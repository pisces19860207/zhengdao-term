/*
 * 本文件原为 Termux terminal-emulator（Apache-2.0，上游 v0.119.0-beta.3）的衍生文件；
 * 2026-12-17（P2）已改写为证道自研 Rust 终端仿真核心（rust/term → libzd_term.so）的只读视图代理：
 * 回滚/选区/链接查询全部经 JNI 问 Rust；行内容按需拉取为渲染用行快照（带版本缓存）。
 * 修改点汇总见仓库根目录 PROVENANCE.md §3。This file has been modified by the zhengdao project.
 */

package com.termux.terminal;

import com.example.zhengdao.terminal.ZdTermNative;

import java.util.HashMap;

/**
 * 终端屏幕的只读视图：所有状态在 Rust `zd_term` 的 Buffer 里，本类只负责：
 * - 选区/回滚文本/链接查询（直接转发 JNI）；
 * - 渲染行快照缓存（`getRowSnapshot(externalRow)`，随 `TerminalEmulator` 屏幕版本失效）。
 */
public final class TerminalBuffer {

    private final TerminalEmulator mEmulator;
    private final HashMap<Integer, TerminalRow> mRowCache = new HashMap<>();
    private long mCacheVersion = -1;

    TerminalBuffer(TerminalEmulator emulator) {
        this.mEmulator = emulator;
    }

    /** 取外部行号（可为回滚区负数）的只读行快照；同一屏幕版本内复用缓存。 */
    public TerminalRow getRowSnapshot(int externalRow) {
        long version = mEmulator.getScreenVersion();
        if (version != mCacheVersion) {
            mCacheVersion = version;
            mRowCache.clear();
        }
        Integer key = externalRow;
        TerminalRow row = mRowCache.get(key);
        if (row == null) {
            row = TerminalRow.fromNative(mEmulator, externalRow);
            mRowCache.put(key, row);
        }
        return row;
    }

    public int getActiveTranscriptRows() {
        return ZdTermNative.nativeGetActiveTranscriptRows(mEmulator.getNativeHandle());
    }

    public int getActiveRows() {
        return ZdTermNative.nativeGetActiveRows(mEmulator.getNativeHandle());
    }

    public String getTranscriptText() {
        return getSelectedText(0, -getActiveTranscriptRows(), mEmulator.mColumns, mEmulator.mRows).trim();
    }

    public String getTranscriptTextWithoutJoinedLines() {
        return getSelectedText(
            0, -getActiveTranscriptRows(), mEmulator.mColumns, mEmulator.mRows, false, false).trim();
    }

    public String getTranscriptTextWithFullLinesJoined() {
        return getSelectedText(
            0, -getActiveTranscriptRows(), mEmulator.mColumns, mEmulator.mRows, true, true).trim();
    }

    public String getSelectedText(int selX1, int selY1, int selX2, int selY2) {
        String text = ZdTermNative.nativeGetSelectedText(
            mEmulator.getNativeHandle(), selX1, selY1, selX2, selY2);
        return text == null ? "" : text;
    }

    public String getSelectedText(int selX1, int selY1, int selX2, int selY2, boolean joinBackLines) {
        return getSelectedText(selX1, selY1, selX2, selY2, joinBackLines, false);
    }

    public String getSelectedText(
        int selX1, int selY1, int selX2, int selY2, boolean joinBackLines, boolean joinFullLines) {
        String text = ZdTermNative.nativeGetSelectedTextEx(
            mEmulator.getNativeHandle(), selX1, selY1, selX2, selY2, joinBackLines, joinFullLines);
        return text == null ? "" : text;
    }

    public String getWordAtLocation(int x, int y) {
        String text = ZdTermNative.nativeGetWordAtLocation(mEmulator.getNativeHandle(), x, y);
        return text == null ? "" : text;
    }

    /** 查（屏幕行, 列）的 OSC 8 链接；无则 null。 */
    public String getLinkAt(int screenRow, int column) {
        return ZdTermNative.nativeGetLinkAt(mEmulator.getNativeHandle(), screenRow, column);
    }
}
