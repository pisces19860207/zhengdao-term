// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/**
 * 64 位单元格样式编码，与 `rust/vt/src/style.rs` 保持同一布局：
 * - bit 0..8：效果位（粗体、斜体、下划线、闪烁、反色、隐藏、删除线、保护、暗化）；
 * - bit 9/10：前景/背景是否为 24 位真彩色；
 * - bit 16..39：背景色（索引色取低 9 位，真彩色取低 24 位）；
 * - bit 40..63：前景色（同上）。
 */
object TextStyle {
    const val CHARACTER_ATTRIBUTE_BOLD = 1 shl 0
    const val CHARACTER_ATTRIBUTE_ITALIC = 1 shl 1
    const val CHARACTER_ATTRIBUTE_UNDERLINE = 1 shl 2
    const val CHARACTER_ATTRIBUTE_BLINK = 1 shl 3
    const val CHARACTER_ATTRIBUTE_INVERSE = 1 shl 4
    const val CHARACTER_ATTRIBUTE_INVISIBLE = 1 shl 5
    const val CHARACTER_ATTRIBUTE_STRIKETHROUGH = 1 shl 6
    const val CHARACTER_ATTRIBUTE_PROTECTED = 1 shl 7
    const val CHARACTER_ATTRIBUTE_DIM = 1 shl 8

    private const val EFFECT_MASK = 0x1FF
    private const val TRUECOLOR_FOREGROUND = 1 shl 9
    private const val TRUECOLOR_BACKGROUND = 1 shl 10
    private const val INDEXED_MASK = 0x1FF
    private const val RGB_MASK = 0xFFFFFF

    const val COLOR_INDEX_FOREGROUND = 256
    const val COLOR_INDEX_BACKGROUND = 257
    const val COLOR_INDEX_CURSOR = 258
    /** 选区底色槽位；默认 0 表示未配置，由渲染层退回反色绘制。 */
    const val COLOR_INDEX_SELECTION = 259
    const val NUM_INDEXED_COLORS = 260

    @JvmField
    val NORMAL: Long = encode(COLOR_INDEX_FOREGROUND, COLOR_INDEX_BACKGROUND, 0)

    private fun isTrueColor(color: Int): Boolean = (color ushr 24) == 0xFF

    @JvmStatic
    fun encode(foreColor: Int, backColor: Int, effect: Int): Long {
        var encoded = (effect and EFFECT_MASK).toLong()
        encoded = encoded or
            if (isTrueColor(foreColor)) {
                TRUECOLOR_FOREGROUND.toLong() or ((foreColor and RGB_MASK).toLong() shl 40)
            } else {
                (foreColor and INDEXED_MASK).toLong() shl 40
            }
        encoded = encoded or
            if (isTrueColor(backColor)) {
                TRUECOLOR_BACKGROUND.toLong() or ((backColor and RGB_MASK).toLong() shl 16)
            } else {
                (backColor and INDEXED_MASK).toLong() shl 16
            }
        return encoded
    }

    @JvmStatic
    fun decodeForeColor(style: Long): Int {
        val payload = ((style ushr 40) and RGB_MASK.toLong()).toInt()
        return if (style and TRUECOLOR_FOREGROUND.toLong() != 0L) {
            (0xFF000000L or payload.toLong()).toInt()
        } else {
            payload and INDEXED_MASK
        }
    }

    @JvmStatic
    fun decodeBackColor(style: Long): Int {
        val payload = ((style ushr 16) and RGB_MASK.toLong()).toInt()
        return if (style and TRUECOLOR_BACKGROUND.toLong() != 0L) {
            (0xFF000000L or payload.toLong()).toInt()
        } else {
            payload and INDEXED_MASK
        }
    }

    @JvmStatic
    fun decodeEffect(style: Long): Int = (style and EFFECT_MASK.toLong()).toInt()
}