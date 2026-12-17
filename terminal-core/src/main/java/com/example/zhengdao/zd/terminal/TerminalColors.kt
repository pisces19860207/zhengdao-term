// 本文件由 Termux terminal-emulator 的 TerminalColors.java（Apache-2.0，v0.119.0-beta.3）改写为 Kotlin；
// P2 起当前调色板状态由 Rust 持有，本类保存镜像数组并把主题默认色表下发回 Rust。
package com.example.zhengdao.zd.terminal

import android.graphics.Color

/** 当前终端颜色（与默认不同时）；`mCurrentColors` 供渲染层零 JNI 读取。 */
class TerminalColors {

    @JvmField
    val mCurrentColors = IntArray(TextStyle.NUM_INDEXED_COLORS)

    /** 关联的原生仿真器句柄（0 = 未关联，纯 JVM 用法）。 */
    private var mNativeHandle: Long = 0

    init {
        reset()
    }

    internal fun attachNative(handle: Long) {
        mNativeHandle = handle
        syncFromNative()
    }

    internal fun syncFromNative() {
        if (mNativeHandle != 0L) {
            ZdTermNative.nativeCopyColors(mNativeHandle, mCurrentColors)
        }
    }

    /** 恢复单个颜色索引到默认色。 */
    fun reset(index: Int) {
        if (index < 0 || index >= TextStyle.NUM_INDEXED_COLORS) return
        if (mNativeHandle != 0L) {
            ZdTermNative.nativeResetColorIndex(mNativeHandle, index)
            syncFromNative()
        } else {
            mCurrentColors[index] = COLOR_SCHEME.mDefaultColors[index]
        }
    }

    /** 恢复整张调色板到默认色（并把主题默认色表下发 Rust 作为新默认）。 */
    fun reset() {
        if (mNativeHandle != 0L) {
            ZdTermNative.nativeSetDefaultPalette(mNativeHandle, COLOR_SCHEME.mDefaultColors)
            syncFromNative()
        } else {
            COLOR_SCHEME.mDefaultColors.copyInto(mCurrentColors, 0, 0, TextStyle.NUM_INDEXED_COLORS)
        }
    }

    /** 尝试按 XParseColor 语法解析颜色并写入指定索引（已关联仿真器时同步写回 Rust）。 */
    fun tryParseColor(intoIndex: Int, textParameter: String) {
        if (intoIndex < 0 || intoIndex >= TextStyle.NUM_INDEXED_COLORS) return
        val c = parse(textParameter)
        if (c == 0) return
        if (mNativeHandle != 0L) {
            ZdTermNative.nativeSetColorIndex(mNativeHandle, intoIndex, c)
            syncFromNative()
        } else {
            mCurrentColors[intoIndex] = c
        }
    }

    companion object {
        @JvmField
        val COLOR_SCHEME = TerminalColorScheme()

        /**
         * 按 XParseColor 语法解析颜色（`#RGB`/`#RRGGBB`/`#RRRGGGBBB`/`#RRRRGGGGBBBB` 或 `rgb:r/g/b`）。
         * 返回 0 表示失败；成功返回 `0xFFRRGGBB`。
         */
        @JvmStatic
        fun parse(c: String): Int {
            return try {
                val skipInitial: Int
                val skipBetween: Int
                if (c[0] == '#') {
                    skipInitial = 1
                    skipBetween = 0
                } else if (c.startsWith("rgb:")) {
                    skipInitial = 4
                    skipBetween = 1
                } else {
                    return 0
                }
                val charsForColors = c.length - skipInitial - 2 * skipBetween
                if (charsForColors % 3 != 0) return 0
                val componentLength = charsForColors / 3
                val mult = 255 / (Math.pow(2.0, (componentLength * 4).toDouble()) - 1)
                var currentPosition = skipInitial
                val rString = c.substring(currentPosition, currentPosition + componentLength)
                currentPosition += componentLength + skipBetween
                val gString = c.substring(currentPosition, currentPosition + componentLength)
                currentPosition += componentLength + skipBetween
                val bString = c.substring(currentPosition, currentPosition + componentLength)
                val r = (Integer.parseInt(rString, 16) * mult).toInt()
                val g = (Integer.parseInt(gString, 16) * mult).toInt()
                val b = (Integer.parseInt(bString, 16) * mult).toInt()
                (0xFF shl 24) or (r shl 16) or (g shl 8) or b
            } catch (e: NumberFormatException) {
                0
            } catch (e: IndexOutOfBoundsException) {
                0
            }
        }

        /** 颜色感知亮度（0..255），公式与上游一致。 */
        @JvmStatic
        fun getPerceivedBrightnessOfColor(color: Int): Int {
            return Math.floor(
                Math.sqrt(
                    Math.pow(Color.red(color).toDouble(), 2.0) * 0.241 +
                        Math.pow(Color.green(color).toDouble(), 2.0) * 0.691 +
                        Math.pow(Color.blue(color).toDouble(), 2.0) * 0.068,
                ),
            ).toInt()
        }
    }
}
