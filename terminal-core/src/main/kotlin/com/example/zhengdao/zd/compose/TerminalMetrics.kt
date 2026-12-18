// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

import android.graphics.Paint
import android.graphics.Typeface
import com.example.zhengdao.rust.CoreNative
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max

/**
 * 终端字符网格度量：由字体与字号独立算出格宽、行高与基线偏移。
 *
 * 口径与旧 `TerminalSizeResolver`/`TerminalRenderer` 对齐：
 * - 列数 = max(4, 视口宽 / 单字符宽)，单字符宽取 `"X"` 的测量宽度；
 * - 行数 = max(4, 视口高 / 行距)，行距 = ceil(字体行高 × 行高倍率)；
 * - 行高倍率 ≤ 0 时按 1.0 处理。
 *
 * 纯算术（[columnForX] / [rowForY] / [columnsFor] / [rowsFor]）与 Paint 解耦，供 JVM 单测直接钉住。
 */
class TerminalMetrics(
    val textSizePx: Int,
    val typeface: Typeface,
    lineHeightMultiplier: Float = 1f,
) {
    val lineHeightMultiplier: Float = normalizeMultiplier(lineHeightMultiplier)

    /** 渲染与测量共用的画笔（只设字体/字号/抗锯齿）。 */
    val paint: Paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        this.typeface = this@TerminalMetrics.typeface
        textSize = textSizePx.toFloat()
    }

    /** 单格宽度（px）；字体异常导致测出 0 时退回 1px，避免除零。 */
    val cellWidth: Float = paint.measureText("X").let { if (it > 0f) it else 1f }

    /** 行距（px，含行高倍率）。 */
    val lineSpacing: Int = max(1, ceil(paint.fontSpacing * this.lineHeightMultiplier).toInt())

    /** 字体 ascent（负值，向上取整）。 */
    val ascent: Int = ceil(paint.ascent()).toInt()

    /** 行盒顶部到文字基线的距离（px）。 */
    val baselineOffset: Float = (-ascent).toFloat()

    fun columnsFor(widthPx: Int, minColumns: Int = MIN_COLUMNS): Int =
        columnsForWidth(widthPx, cellWidth, minColumns)

    fun rowsFor(heightPx: Int, minRows: Int = MIN_ROWS): Int =
        rowsForHeight(heightPx, lineSpacing, minRows)

    companion object {
        const val MIN_COLUMNS = 4
        const val MIN_ROWS = 4

        fun normalizeMultiplier(multiplier: Float): Float = if (multiplier > 0f) multiplier else 1f

        /** 水平像素 → 列号（0 起；不钳制，调用方按列数收敛）。 */
        @JvmStatic
        fun columnForX(x: Float, cellWidth: Float): Int {
            CoreNative.op("term.metrics_column_for_x", x.toString(), cellWidth.toString())
                ?.toIntOrNull()?.let { return it }
            if (cellWidth <= 0f || x.isNaN()) return 0
            return floor(x / cellWidth).toInt().coerceAtLeast(0)
        }

        /** 垂直像素 → 相对视口的行号（0 起；不钳制）。 */
        @JvmStatic
        fun rowForY(y: Float, lineSpacing: Int): Int {
            CoreNative.op("term.metrics_row_for_y", y.toString(), lineSpacing.toString())
                ?.toIntOrNull()?.let { return it }
            if (lineSpacing <= 0 || y.isNaN()) return 0
            return floor(y / lineSpacing).toInt().coerceAtLeast(0)
        }

        /** 视口像素 → 列数（与 [TerminalMetrics.columnsFor] 同式，供单测直接用）。 */
        @JvmStatic
        fun columnsForWidth(widthPx: Int, cellWidth: Float, minColumns: Int = MIN_COLUMNS): Int {
            CoreNative.op("term.metrics_columns_for_width", widthPx.toString(), cellWidth.toString(), minColumns.toString())
                ?.toIntOrNull()?.let { return it }
            if (cellWidth <= 0f) return minColumns
            return max(minColumns, floor(widthPx / cellWidth).toInt())
        }

        /** 视口像素 → 行数（与 [TerminalMetrics.rowsFor] 同式，供单测直接用）。 */
        @JvmStatic
        fun rowsForHeight(heightPx: Int, lineSpacing: Int, minRows: Int = MIN_ROWS): Int {
            CoreNative.op("term.metrics_rows_for_height", heightPx.toString(), lineSpacing.toString(), minRows.toString())
                ?.toIntOrNull()?.let { return it }
            if (lineSpacing <= 0) return minRows
            return max(minRows, heightPx / lineSpacing)
        }
    }
}