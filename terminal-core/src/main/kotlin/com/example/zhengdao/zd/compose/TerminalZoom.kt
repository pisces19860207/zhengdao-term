// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

/**
 * 双指捏合缩放字号档位的纯逻辑（与旧 TerminalActivity.onScale 口径一致）：
 * - 累计缩放因子落在 [0.9, 1.1] 内不切档，继续累计；
 * - 越过阈值后按方向切一档（>1 放大、<1 缩小），并无论是否到达边界都把累计因子重置为 1.0，
 *   避免一次捏合连跳多档；
 * - 当前字号不在档位表里时回退到默认字号所在档位。
 */
object TerminalZoom {

    const val MIN_SCALE = 0.9f
    const val MAX_SCALE = 1.1f

    data class Result(
        val sizeDp: Int,
        val changed: Boolean,
        val accumulatedScale: Float,
    )

    @JvmStatic
    fun apply(
        accumulatedScale: Float,
        currentSizeDp: Int,
        options: List<Int>,
        defaultSizeDp: Int,
    ): Result {
        if (options.isEmpty()) return Result(currentSizeDp, false, 1f)
        if (accumulatedScale < MIN_SCALE || accumulatedScale > MAX_SCALE) {
            val currentIndex = options.indexOf(currentSizeDp).let {
                if (it < 0) options.indexOf(defaultSizeDp) else it
            }
            val baseIndex = if (currentIndex < 0) 0 else currentIndex
            val nextIndex = (if (accumulatedScale > 1f) baseIndex + 1 else baseIndex - 1)
                .coerceIn(0, options.size - 1)
            return if (nextIndex != baseIndex) {
                Result(options[nextIndex], true, 1f)
            } else {
                Result(currentSizeDp, false, 1f)
            }
        }
        return Result(currentSizeDp, false, accumulatedScale)
    }
}