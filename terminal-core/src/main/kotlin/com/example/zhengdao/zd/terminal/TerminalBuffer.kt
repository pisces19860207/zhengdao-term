// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 自研 Rust 终端仿真核心（rust/vt）的只读视图代理：整屏走一次打包快照 JNI，复用缓冲区与行缓存。
package com.example.zhengdao.zd.terminal

/** 终端屏幕只读视图：所有状态在 Rust `zd_vt` 的 Buffer 里。 */
class TerminalBuffer internal constructor(private val mEmulator: TerminalEmulator) {

    private val mRowCache = HashMap<Int, TerminalRow>()
    private var mCacheVersion = -1L
    private var mScreenFetched = false
    /** 复用的打包快照缓冲区（P5 第 27 项：避免每帧分配 byte[] 与每行 3 次 JNI）。 */
    private var mPacked = ByteArray(0)

    /**
     * 取外部行号（可为回滚区负数）的只读行快照。
     *
     * 屏幕版本变化后首次调用整屏一次 JNI 拉回文本/样式/链接与 dirty 位图；
     * 未变化的行直接复用缓存对象，回滚行按单行区间拉取。
     */
    fun getRowSnapshot(externalRow: Int): TerminalRow {
        val version = mEmulator.getScreenVersion()
        if (version != mCacheVersion) {
            mCacheVersion = version
            mScreenFetched = false
        }
        val rows = mEmulator.mRows
        val inScreen = externalRow in 0 until rows
        if (inScreen) {
            if (!mScreenFetched) {
                fetchRange(0, rows)
                mScreenFetched = true
            }
        } else {
            fetchRange(externalRow, 1)
        }
        return mRowCache[externalRow] ?: TerminalRow.fromNative(mEmulator, externalRow)
    }

    private fun fetchRange(firstRow: Int, rowCount: Int) {
        if (rowCount <= 0) return
        val handle = mEmulator.getNativeHandle()
        var written = ZdTermNative.nativeFillScreen(handle, firstRow, rowCount, mPacked)
        if (written < 0) {
            mPacked = ByteArray(-written)
            written = ZdTermNative.nativeFillScreen(handle, firstRow, rowCount, mPacked)
        }
        if (written > 0) parsePacked(mPacked, written, firstRow)
    }

    private fun u16(off: Int): Int =
        (mPacked[off].toInt() and 0xFF) or ((mPacked[off + 1].toInt() and 0xFF) shl 8)

    private fun u64(off: Int): Long {
        var v = 0L
        for (i in 0..7) {
            v = v or ((mPacked[off + i].toLong() and 0xFFL) shl (8 * i))
        }
        return v
    }

    private fun parsePacked(buf: ByteArray, size: Int, firstRow: Int) {
        if (size < 12) return
        val magic = (u16(0)) or (u16(2) shl 16)
        if (magic != 0x3152535A) return
        val rowCount = u16(6)
        val dirtyCount = u16(8)
        var off = 12
        val dirty = BooleanArray(rowCount)
        repeat(dirtyCount) {
            if (off + 2 > size) return
            val idx = u16(off)
            off += 2
            if (idx < rowCount) dirty[idx] = true
        }
        for (i in 0 until rowCount) {
            if (off + 8 > size) break
            val textLen = u16(off)
            val styleLen = u16(off + 2)
            val linkCount = u16(off + 4)
            off += 8
            val stylesOff = off
            off += styleLen * 8
            val textOff = off
            off += textLen * 2
            val linksOff = off
            var scan = linksOff
            for (l in 0 until linkCount) {
                if (scan + 6 > size) break
                val uriLen = u16(scan + 4)
                scan += 6 + uriLen
            }
            val external = firstRow + i
            if ((dirty[i] || !mRowCache.containsKey(external)) &&
                linksOff <= size && textOff + textLen * 2 <= size && stylesOff + styleLen * 8 <= size
            ) {
                val styles = LongArray(styleLen) { p -> u64(stylesOff + p * 8) }
                val chars = CharArray(textLen) { p -> u16(textOff + p * 2).toChar() }
                var starts: IntArray? = null
                var ends: IntArray? = null
                var uris: Array<String?>? = null
                var count = 0
                if (linkCount > 0) {
                    starts = IntArray(linkCount)
                    ends = IntArray(linkCount)
                    uris = arrayOfNulls(linkCount)
                    var p = linksOff
                    for (l in 0 until linkCount) {
                        if (p + 6 > size) break
                        val s = u16(p)
                        val e = u16(p + 2)
                        val len = u16(p + 4)
                        if (p + 6 + len > size) break
                        starts[count] = s
                        ends[count] = e
                        uris[count] = String(buf, p + 6, len, Charsets.UTF_8)
                        count++
                        p += 6 + len
                    }
                }
                mRowCache[external] = TerminalRow(chars, styles, starts, ends, uris, count)
            }
            off = scan
        }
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