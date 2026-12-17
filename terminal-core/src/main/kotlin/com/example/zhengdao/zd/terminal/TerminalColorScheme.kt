// 本文件由 Termux terminal-emulator 的 TerminalColorScheme.java（Apache-2.0，v0.119.0-beta.3）
// 改写为 Kotlin；出厂调色板数值与上游逐项一致。
package com.example.zhengdao.zd.terminal

import java.util.Properties

/** 终端出厂配色方案（默认 xterm 256 色 + 前景/背景/光标/选区）；可被应用主题改写。 */
class TerminalColorScheme {

    @JvmField
    val mDefaultColors = IntArray(TextStyle.NUM_INDEXED_COLORS)

    init {
        reset()
    }

    /** 把整张调色板恢复成出厂默认。 */
    fun reset() {
        DEFAULT_COLORSCHEME.copyInto(mDefaultColors, 0, 0, TextStyle.NUM_INDEXED_COLORS)
    }

    fun updateWith(props: Properties) {
        reset()
        var cursorPropExists = false
        for ((keyObj, valueObj) in props.entries) {
            val key = keyObj as String
            val value = valueObj as String
            val colorIndex: Int = when {
                key == "foreground" -> TextStyle.COLOR_INDEX_FOREGROUND
                key == "background" -> TextStyle.COLOR_INDEX_BACKGROUND
                key == "cursor" -> {
                    cursorPropExists = true
                    TextStyle.COLOR_INDEX_CURSOR
                }
                key.startsWith("color") -> key.substring(5).toIntOrNull()
                    ?: throw IllegalArgumentException("Invalid property: '$key'")
                else -> throw IllegalArgumentException("Invalid property: '$key'")
            }
            val colorValue = TerminalColors.parse(value)
            if (colorValue == 0) {
                throw IllegalArgumentException("Property '$key' has invalid color: '$value'")
            }
            mDefaultColors[colorIndex] = colorValue
        }
        if (!cursorPropExists) setCursorColorForBackground()
    }

    /** 光标色未显式指定时按背景亮度自动取白/黑。 */
    fun setCursorColorForBackground() {
        val backgroundColor = mDefaultColors[TextStyle.COLOR_INDEX_BACKGROUND]
        val brightness = TerminalColors.getPerceivedBrightnessOfColor(backgroundColor)
        if (brightness > 0) {
            mDefaultColors[TextStyle.COLOR_INDEX_CURSOR] =
                if (brightness < 130) 0xffffffff.toInt() else 0xff000000.toInt()
        }
    }

    companion object {
        private val DEFAULT_COLORSCHEME: IntArray = buildDefaultScheme()

        private fun buildDefaultScheme(): IntArray {
            val p = IntArray(TextStyle.NUM_INDEXED_COLORS)
            val base16 = intArrayOf(
                0xff000000.toInt(), 0xffcd0000.toInt(), 0xff00cd00.toInt(), 0xffcdcd00.toInt(),
                0xff6495ed.toInt(), 0xffcd00cd.toInt(), 0xff00cdcd.toInt(), 0xffe5e5e5.toInt(),
                0xff7f7f7f.toInt(), 0xffff0000.toInt(), 0xff00ff00.toInt(), 0xffffff00.toInt(),
                0xff5c5cff.toInt(), 0xffff00ff.toInt(), 0xff00ffff.toInt(), 0xffffffff.toInt(),
            )
            base16.copyInto(p, 0)
            val levels = intArrayOf(0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff)
            var idx = 16
            for (r in levels) {
                for (g in levels) {
                    for (b in levels) {
                        p[idx++] = (0xff000000.toInt()) or (r shl 16) or (g shl 8) or b
                    }
                }
            }
            for (i in 0 until 24) {
                val v = 8 + 10 * i
                p[232 + i] = 0xff000000.toInt() or (v shl 16) or (v shl 8) or v
            }
            p[256] = 0xffffffff.toInt()
            p[257] = 0xff000000.toInt()
            p[258] = 0xffffffff.toInt()
            p[259] = 0
            return p
        }
    }
}
