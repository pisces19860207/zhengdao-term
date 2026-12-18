// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

import com.example.zhengdao.rust.CoreNative

/**
 * 终端选区（锚点 + 焦点），坐标为缓冲区外部行号（可为负，表示回滚区）与列号（0 起）。
 *
 * - 外部行 = 当前 topRow + 屏幕行；滚动回滚/输出推进时外部行与内容的对应关系不随
 *   可见窗口变化改变，只有新输出把旧行往上顶时才需要整体平移（见 [shiftRows]）。
 * - 选区语义与 Rust 核心一致：行、列均为**闭区间**（终点含端点）。
 */
data class ComposeSelection(
    val anchorRow: Int,
    val anchorColumn: Int,
    val focusRow: Int,
    val focusColumn: Int,
) {
    /** 归一化后的阅读顺序边界（起点在左上，终点在右下，含端点）。 */
    fun bounds(): SelectionBounds {
        val anchorFirst = anchorRow < focusRow || (anchorRow == focusRow && anchorColumn <= focusColumn)
        return if (anchorFirst) {
            SelectionBounds(anchorRow, anchorColumn, focusRow, focusColumn)
        } else {
            SelectionBounds(focusRow, focusColumn, anchorRow, anchorColumn)
        }
    }

    /** 屏幕内容向上滚动 [rows] 行时，选区跟着平移（外部行号减小）。 */
    fun shiftRows(rows: Int): ComposeSelection =
        copy(anchorRow = anchorRow - rows, focusRow = focusRow - rows)
}

/** 归一化选区边界（含端点）。 */
data class SelectionBounds(
    val y1: Int,
    val x1: Int,
    val y2: Int,
    val x2: Int,
)

/**
 * 选区在绘图/取词时的几何规则（纯函数）。
 */
object TerminalSelectionRules {

    /**
     * 某外部行落在选区内的列区间（含端点）；该行未被选中时返回 null。
     * 列会被收敛到 `0..columns-1`，收敛后为空区间时也返回 null。
     */
    @JvmStatic
    fun rowRange(bounds: SelectionBounds?, externalRow: Int, columns: Int): IntRange? {
        if (bounds == null || columns <= 0) return null
        CoreNative.op(
            "term.selection_row_range",
            "${bounds.y1},${bounds.x1},${bounds.y2},${bounds.x2},$externalRow,$columns",
        )?.let { out ->
            if (out.isEmpty()) return null
            val parts = out.split(',')
            if (parts.size == 2) {
                val start = parts[0].toIntOrNull()
                val end = parts[1].toIntOrNull()
                if (start != null && end != null) return start..end
            }
        }
        if (externalRow < bounds.y1 || externalRow > bounds.y2) return null
        val rawStart = if (externalRow == bounds.y1) bounds.x1 else 0
        val rawEnd = if (externalRow == bounds.y2) bounds.x2 else columns - 1
        val start = rawStart.coerceIn(0, columns - 1)
        val end = rawEnd.coerceIn(0, columns - 1)
        return if (end < start) null else start..end
    }

    /**
     * 选区手柄（起点、终点）在某外部行上的落点列；不在该行时返回 null。
     * 用于 Compose 层画手柄圆点与判定拖拽命中。
     */
    @JvmStatic
    fun handleColumns(bounds: SelectionBounds?, externalRow: Int, columns: Int): IntArray? {
        if (bounds == null || columns <= 0) return null
        CoreNative.op(
            "term.selection_handles",
            "${bounds.y1},${bounds.x1},${bounds.y2},${bounds.x2},$externalRow,$columns",
        )?.let { out ->
            if (out.isEmpty()) return null
            val parts = out.split('\t')
            if (parts.size == 2) {
                val start = parts[0].toIntOrNull()
                val end = parts[1].toIntOrNull()
                if (start != null && end != null) return intArrayOf(start, end)
            }
        }
        val startCol = if (externalRow == bounds.y1) bounds.x1.coerceIn(0, columns - 1) else -1
        val endCol = if (externalRow == bounds.y2) bounds.x2.coerceIn(0, columns - 1) else -1
        if (startCol < 0 && endCol < 0) return null
        return intArrayOf(startCol, endCol)
    }
}