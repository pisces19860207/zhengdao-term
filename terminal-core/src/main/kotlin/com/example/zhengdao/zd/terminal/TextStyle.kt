// 本文件由 Termux terminal-emulator 的 TextStyle.java（Apache-2.0，v0.119.0-beta.3）改写为 Kotlin；
// 位布局与常量保持不变，供渲染层（Kotlin）与 Rust 核心样式编码共用同一口径。
package com.example.zhengdao.zd.terminal

/**
 * 64 位单元格样式编码：
 * - 低 11 位效果位；bit 9/10 为真彩色标志；
 * - bit 16..39 背景色，bit 40..63 前景色（索引色用低 9 位，真彩色用低 24 位）。
 */
object TextStyle {
    const val CHARACTER_ATTRIBUTE_BOLD = 1
    const val CHARACTER_ATTRIBUTE_ITALIC = 1 shl 1
    const val CHARACTER_ATTRIBUTE_UNDERLINE = 1 shl 2
    const val CHARACTER_ATTRIBUTE_BLINK = 1 shl 3
    const val CHARACTER_ATTRIBUTE_INVERSE = 1 shl 4
    const val CHARACTER_ATTRIBUTE_INVISIBLE = 1 shl 5
    const val CHARACTER_ATTRIBUTE_STRIKETHROUGH = 1 shl 6
    const val CHARACTER_ATTRIBUTE_PROTECTED = 1 shl 7
    const val CHARACTER_ATTRIBUTE_DIM = 1 shl 8

    private const val CHARACTER_ATTRIBUTE_TRUECOLOR_FOREGROUND = 1 shl 9
    private const val CHARACTER_ATTRIBUTE_TRUECOLOR_BACKGROUND = 1 shl 10

    const val COLOR_INDEX_FOREGROUND = 256
    const val COLOR_INDEX_BACKGROUND = 257
    const val COLOR_INDEX_CURSOR = 258
    /** 选区底色（证道新增；0 表示配色未指定，渲染层退回反色）。 */
    const val COLOR_INDEX_SELECTION = 259
    const val NUM_INDEXED_COLORS = 260

    private const val TRUE_COLOR_MASK = -0x1000000 // 0xff000000
    private const val INDEXED_MASK = 0b1_1111_1111

    @JvmField
    val NORMAL: Long = encode(COLOR_INDEX_FOREGROUND, COLOR_INDEX_BACKGROUND, 0)

    @JvmStatic
    fun encode(foreColor: Int, backColor: Int, effect: Int): Long {
        var result = (effect and 0b111_111_111).toLong()
        if (foreColor and TRUE_COLOR_MASK == TRUE_COLOR_MASK) {
            result = result or CHARACTER_ATTRIBUTE_TRUECOLOR_FOREGROUND.toLong() or
                ((foreColor and 0x00ffffff).toLong() shl 40)
        } else {
            result = result or ((foreColor and INDEXED_MASK).toLong() shl 40)
        }
        if (backColor and TRUE_COLOR_MASK == TRUE_COLOR_MASK) {
            result = result or CHARACTER_ATTRIBUTE_TRUECOLOR_BACKGROUND.toLong() or
                ((backColor and 0x00ffffff).toLong() shl 16)
        } else {
            result = result or ((backColor and INDEXED_MASK).toLong() shl 16)
        }
        return result
    }

    @JvmStatic
    fun decodeForeColor(style: Long): Int {
        return if ((style and CHARACTER_ATTRIBUTE_TRUECOLOR_FOREGROUND.toLong()) == 0L) {
            ((style ushr 40) and INDEXED_MASK.toLong()).toInt()
        } else {
            (0xff000000L or ((style ushr 40) and 0x00ffffffL)).toInt()
        }
    }

    @JvmStatic
    fun decodeBackColor(style: Long): Int {
        return if ((style and CHARACTER_ATTRIBUTE_TRUECOLOR_BACKGROUND.toLong()) == 0L) {
            ((style ushr 16) and INDEXED_MASK.toLong()).toInt()
        } else {
            (0xff000000L or ((style ushr 16) and 0x00ffffffL)).toInt()
        }
    }

    @JvmStatic
    fun decodeEffect(style: Long): Int {
        return (style and 0b111_1111_1111L).toInt()
    }
}
