// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/** 当前生效的终端调色板镜像；渲染层直接读取数组，无需逐色 JNI。 */
class TerminalColors {

    @JvmField
    val mCurrentColors = IntArray(TextStyle.NUM_INDEXED_COLORS)

    /** 关联的 Rust 仿真器句柄；0 表示纯 Kotlin/JVM 使用。 */
    private var nativeHandle: Long = 0

    init {
        reset()
    }

    internal fun attachNative(handle: Long) {
        nativeHandle = handle
        syncFromNative()
    }

    internal fun syncFromNative() {
        if (nativeHandle != 0L) {
            ZdTermNative.nativeCopyColors(nativeHandle, mCurrentColors)
        }
    }

    /** 将单个槽位恢复为默认色。 */
    fun reset(index: Int) {
        if (index !in 0 until TextStyle.NUM_INDEXED_COLORS) return
        if (nativeHandle != 0L) {
            ZdTermNative.nativeResetColorIndex(nativeHandle, index)
            syncFromNative()
        } else {
            mCurrentColors[index] = COLOR_SCHEME.mDefaultColors[index]
        }
    }

    /** 整张恢复默认色，并把当前配色方案重新下发为 Rust 侧默认值。 */
    fun reset() {
        if (nativeHandle != 0L) {
            ZdTermNative.nativeSetDefaultPalette(nativeHandle, COLOR_SCHEME.mDefaultColors)
            syncFromNative()
        } else {
            COLOR_SCHEME.mDefaultColors.copyInto(mCurrentColors)
        }
    }

    /** 按 X11 颜色语法解析并写入槽位；无效颜色忽略。 */
    fun tryParseColor(intoIndex: Int, textParameter: String) {
        if (intoIndex !in 0 until TextStyle.NUM_INDEXED_COLORS) return
        val color = parse(textParameter)
        if (color == 0) return
        if (nativeHandle != 0L) {
            ZdTermNative.nativeSetColorIndex(nativeHandle, intoIndex, color)
            syncFromNative()
        } else {
            mCurrentColors[intoIndex] = color
        }
    }

    companion object {
        @JvmField
        val COLOR_SCHEME = TerminalColorScheme()

        /**
         * 解析 X11 颜色规格：`#` 后跟 3/6/9/12 位十六进制（每通道 1..4 位），
         * 或 `rgb:` 后跟以 `/` 分隔的三段十六进制。
         * 成功返回不透明 `0xFFRRGGBB`，格式错误返回 0。
         */
        @JvmStatic
        fun parse(c: String): Int {
            if (c.isEmpty()) return 0
            val segments: List<String> = when {
                c[0] == '#' -> {
                    val body = c.substring(1)
                    if (body.length % 3 != 0) return 0
                    val width = body.length / 3
                    if (width !in 1..4) return 0
                    listOf(
                        body.substring(0, width),
                        body.substring(width, width * 2),
                        body.substring(width * 2),
                    )
                }
                c.startsWith("rgb:") -> {
                    val parts = c.substring(4).split('/')
                    if (parts.size != 3 || parts.any { it.length !in 1..4 }) return 0
                    parts
                }
                else -> return 0
            }
            var rgb = 0
            for (segment in segments) {
                if (segment.isEmpty() || segment.any { it !in '0'..'9' && it !in 'a'..'f' && it !in 'A'..'F' }) {
                    return 0
                }
                val value = segment.toInt(16)
                val max = (1 shl (4 * segment.length)) - 1
                rgb = (rgb shl 8) or (value * 255 / max)
            }
            return (0xFF shl 24) or rgb
        }

        /** sRGB 感知亮度（0..255）。 */
        @JvmStatic
        fun getPerceivedBrightnessOfColor(color: Int): Int {
            val r = (color ushr 16) and 0xFF
            val g = (color ushr 8) and 0xFF
            val b = color and 0xFF
            return kotlin.math.sqrt(r * r * 0.241 + g * g * 0.691 + b * b * 0.068).toInt()
        }
    }
}