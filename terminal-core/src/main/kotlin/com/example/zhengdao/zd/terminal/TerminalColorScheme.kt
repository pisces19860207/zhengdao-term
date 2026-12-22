// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import java.util.Properties

/** 终端默认配色方案：xterm 256 色 + 前景/背景/光标/选区槽位，可由主题覆盖。 */
class TerminalColorScheme {

    @JvmField
    val mDefaultColors = IntArray(TextStyle.NUM_INDEXED_COLORS)

    init {
        reset()
    }

    /** 恢复出厂默认配色。 */
    fun reset() {
        FACTORY_COLORS.copyInto(mDefaultColors)
    }

    /**
     * 用属性表覆盖默认配色。键名支持 `foreground`、`background`、`cursor`、
     * `color0`..`color259`；颜色值须为有效 X11 颜色，否则抛 [IllegalArgumentException]。
     */
    fun updateWith(props: Properties) {
        reset()
        var cursorExplicit = false
        for ((rawKey, rawValue) in props) {
            val key = rawKey as? String ?: throw IllegalArgumentException("Invalid property: '$rawKey'")
            val value = rawValue as? String ?: throw IllegalArgumentException("Invalid property: '$key'")
            val slot = when {
                key == "foreground" -> TextStyle.COLOR_INDEX_FOREGROUND
                key == "background" -> TextStyle.COLOR_INDEX_BACKGROUND
                key == "cursor" -> {
                    cursorExplicit = true
                    TextStyle.COLOR_INDEX_CURSOR
                }
                key.startsWith("color") -> {
                    val index = key.substring(5).toIntOrNull()
                        ?: throw IllegalArgumentException("Invalid property: '$key'")
                    if (index !in 0 until TextStyle.NUM_INDEXED_COLORS) {
                        throw IllegalArgumentException("Invalid property: '$key'")
                    }
                    index
                }
                else -> throw IllegalArgumentException("Invalid property: '$key'")
            }
            val parsed = TerminalColors.parse(value)
            if (parsed == 0) {
                throw IllegalArgumentException("Property '$key' has invalid color: '$value'")
            }
            mDefaultColors[slot] = parsed
        }
        if (!cursorExplicit) setCursorColorForBackground()
    }

    /** 光标色未显式指定时，深色背景配白光标，浅色背景配黑光标。 */
    fun setCursorColorForBackground() {
        val background = mDefaultColors[TextStyle.COLOR_INDEX_BACKGROUND]
        val brightness = TerminalColors.getPerceivedBrightnessOfColor(background)
        mDefaultColors[TextStyle.COLOR_INDEX_CURSOR] =
            if (brightness < 130) 0xFFFFFFFF.toInt() else 0xFF000000.toInt()
    }

    companion object {
        private val CUBE_LEVELS = intArrayOf(0x00, 0x5F, 0x87, 0xAF, 0xD7, 0xFF)
        private val FACTORY_COLORS: IntArray = buildFactoryColors()

        /** 皮肤模型需要一份出厂 xterm 16 色作为琥珀/复古绿等主题的初始 ANSI 色。 */
        internal fun factoryAnsi16(): IntArray = FACTORY_COLORS.copyOfRange(0, 16)

        private fun buildFactoryColors(): IntArray {
            val colors = IntArray(TextStyle.NUM_INDEXED_COLORS)
            // 0..15：经典 16 色（黑/红/绿/黄/蓝/品红/青/白 + 高亮档）。
            val ansi16 = intArrayOf(
                0x000000, 0xCD0000, 0x00CD00, 0xCDCD00,
                0x6495ED, 0xCD00CD, 0x00CDCD, 0xE5E5E5,
                0x7F7F7F, 0xFF0000, 0x00FF00, 0xFFFF00,
                0x5C5CFF, 0xFF00FF, 0x00FFFF, 0xFFFFFF,
            )
            for (i in ansi16.indices) colors[i] = 0xFF000000.toInt() or ansi16[i]

            // 16..231：6×6×6 色立方。
            var slot = 16
            for (r in CUBE_LEVELS) {
                for (g in CUBE_LEVELS) {
                    for (b in CUBE_LEVELS) {
                        colors[slot++] = 0xFF000000.toInt() or (r shl 16) or (g shl 8) or b
                    }
                }
            }
            // 232..255：24 级灰阶。
            for (step in 0 until 24) {
                val channel = 8 + step * 10
                colors[232 + step] = 0xFF000000.toInt() or
                    (channel shl 16) or (channel shl 8) or channel
            }
            colors[TextStyle.COLOR_INDEX_FOREGROUND] = 0xFFFFFFFF.toInt()
            colors[TextStyle.COLOR_INDEX_BACKGROUND] = 0xFF000000.toInt()
            colors[TextStyle.COLOR_INDEX_CURSOR] = 0xFFFFFFFF.toInt()
            colors[TextStyle.COLOR_INDEX_SELECTION] = 0
            return colors
        }
    }
}