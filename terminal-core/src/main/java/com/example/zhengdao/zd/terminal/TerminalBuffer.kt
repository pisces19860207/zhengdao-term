// 本文件原为 Termux terminal-emulator（Apache-2.0）衍生文件；2026-12-17 已改写为
// 证道自研 Rust 终端仿真核心（rust/term）的只读视图代理：选区/回滚/链接走 JNI，行内容按需拉快照。
package com.example.zhengdao.zd.terminal

/** 终端屏幕只读视图：所有状态在 Rust `zd_term` 的 Buffer 里。 */
class TerminalBuffer internal constructor(private val mEmulator: TerminalEmulator) {

    private val mRowCache = HashMap<Int, TerminalRow>()
    private var mCacheVersion = -1L

    /** 取外部行号（可为回滚区负数）的只读行快照；同一屏幕版本内复用缓存。 */
    fun getRowSnapshot(externalRow: Int): TerminalRow {
        val version = mEmulator.getScreenVersion()
        if (version != mCacheVersion) {
            mCacheVersion = version
            mRowCache.clear()
        }
        return mRowCache.getOrPut(externalRow) { TerminalRow.fromNative(mEmulator, externalRow) }
    }

    val activeTranscriptRows: Int
        get() = ZdTermNative.nativeGetActiveTranscriptRows(mEmulator.getNativeHandle())

    val activeRows: Int
        get() = ZdTermNative.nativeGetActiveRows(mEmulator.getNativeHandle())

    fun getTranscriptText(): String =
        getSelectedText(0, -activeTranscriptRows, mEmulator.mColumns, mEmulator.mRows).trim()

    fun getTranscriptTextWithoutJoinedLines(): String =
        getSelectedText(0, -activeTranscriptRows, mEmulator.mColumns, mEmulator.mRows, false, false).trim()

    fun getTranscriptTextWithFullLinesJoined(): String =
        getSelectedText(0, -activeTranscriptRows, mEmulator.mColumns, mEmulator.mRows, true, true).trim()

    fun getSelectedText(selX1: Int, selY1: Int, selX2: Int, selY2: Int): String {
        val text = ZdTermNative.nativeGetSelectedText(mEmulator.getNativeHandle(), selX1, selY1, selX2, selY2)
        return text ?: ""
    }

    fun getSelectedText(selX1: Int, selY1: Int, selX2: Int, selY2: Int, joinBackLines: Boolean): String =
        getSelectedText(selX1, selY1, selX2, selY2, joinBackLines, false)

    fun getSelectedText(
        selX1: Int,
        selY1: Int,
        selX2: Int,
        selY2: Int,
        joinBackLines: Boolean,
        joinFullLines: Boolean,
    ): String {
        val text = ZdTermNative.nativeGetSelectedTextEx(
            mEmulator.getNativeHandle(), selX1, selY1, selX2, selY2, joinBackLines, joinFullLines,
        )
        return text ?: ""
    }

    fun getWordAtLocation(x: Int, y: Int): String =
        ZdTermNative.nativeGetWordAtLocation(mEmulator.getNativeHandle(), x, y) ?: ""

    /** 查（屏幕行, 列）的 OSC 8 链接；无则 null。 */
    fun getLinkAt(screenRow: Int, column: Int): String? =
        ZdTermNative.nativeGetLinkAt(mEmulator.getNativeHandle(), screenRow, column)
}
