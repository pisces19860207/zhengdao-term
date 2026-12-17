// 本文件原为 Termux terminal-emulator（Apache-2.0）衍生文件；2026-12-17 已改写为
// 证道自研 Rust 终端仿真核心（rust/term）的只读行快照：文本/样式/链接由 Rust 按需灌入。
package com.example.zhengdao.zd.terminal

/** 一行的只读快照（由 [TerminalBuffer.getRowSnapshot] 创建）。 */
class TerminalRow internal constructor(
    @JvmField var mText: CharArray,
    private val mStyle: LongArray,
    private var mLinkStarts: IntArray?,
    private var mLinkEnds: IntArray?,
    private var mLinkUris: Array<String?>?,
    private var mLinkCount: Int,
) {
    val spaceUsed: Int
        get() = mText.size

    fun getStyle(column: Int): Long = mStyle[column]

    /** 某列是否落在 OSC 8 链接区间内；命中返回 URI，否则 null。 */
    fun getLinkAt(column: Int): String? {
        if (mLinkCount == 0 || column < 0 || column >= mStyle.size) return null
        val starts = mLinkStarts ?: return null
        val ends = mLinkEnds ?: return null
        val uris = mLinkUris ?: return null
        for (i in 0 until mLinkCount) {
            if (column >= starts[i] && column < ends[i]) return uris[i]
        }
        return null
    }

    fun hasLinks(): Boolean = mLinkCount > 0

    /** 列 → 字符索引（与旧 TerminalRow.findStartOfColumn 同判据；列号越界返回行尾）。 */
    fun findStartOfColumn(column: Int): Int {
        val columns = mStyle.size
        if (column >= columns) return spaceUsed

        var currentColumn = 0
        var currentCharIndex = 0
        while (true) {
            var newCharIndex = currentCharIndex
            val c = mText[newCharIndex++]
            val isHigh = Character.isHighSurrogate(c)
            val codePoint = if (isHigh) Character.toCodePoint(c, mText[newCharIndex++]) else c.code
            val wcwidth = WcWidth.width(codePoint)
            if (wcwidth > 0) {
                currentColumn += wcwidth
                if (currentColumn == column) {
                    while (newCharIndex < spaceUsed) {
                        if (Character.isHighSurrogate(mText[newCharIndex])) {
                            if (WcWidth.width(
                                    Character.toCodePoint(mText[newCharIndex], mText[newCharIndex + 1]),
                                ) <= 0
                            ) {
                                newCharIndex += 2
                            } else {
                                break
                            }
                        } else if (WcWidth.width(mText[newCharIndex].code) <= 0) {
                            newCharIndex++
                        } else {
                            break
                        }
                    }
                    return newCharIndex
                } else if (currentColumn > column) {
                    return currentCharIndex
                }
            }
            currentCharIndex = newCharIndex
        }
    }

    companion object {
        internal fun fromNative(emulator: TerminalEmulator, externalRow: Int): TerminalRow {
            val handle = emulator.getNativeHandle()
            val text = ZdTermNative.nativeGetRowText(handle, externalRow) ?: ""
            val chars = text.toCharArray()
            val styles = ZdTermNative.nativeGetRowStyles(handle, externalRow)
                ?: LongArray(maxOf(0, emulator.mColumns))

            var starts: IntArray? = null
            var ends: IntArray? = null
            var uris: Array<String?>? = null
            var count = 0
            val encoded = ZdTermNative.nativeGetRowLinks(handle, externalRow)
            if (!encoded.isNullOrEmpty()) {
                val records = encoded.split("\n")
                starts = IntArray(records.size)
                ends = IntArray(records.size)
                uris = arrayOfNulls(records.size)
                for (record in records) {
                    if (record.isEmpty()) continue
                    val parts = record.split("\t", limit = 3)
                    if (parts.size != 3) continue
                    try {
                        starts[count] = parts[0].toInt()
                        ends[count] = parts[1].toInt()
                        uris[count] = parts[2]
                        count++
                    } catch (ignored: NumberFormatException) {
                        // 忽略畸形记录
                    }
                }
            }
            return TerminalRow(chars, styles, starts, ends, uris, count)
        }
    }
}
