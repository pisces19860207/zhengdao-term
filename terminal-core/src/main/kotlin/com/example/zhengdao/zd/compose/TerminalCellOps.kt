// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

import com.example.zhengdao.zd.terminal.WcWidth

/**
 * 单元格几何与长按选词的纯逻辑（输入是行快照的字符数组，不依赖 View/Canvas）。
 */
object TerminalCellOps {

    /** 一个逻辑字符占用的列区间（宽字符 width = 2，普通字符 width = 1）。 */
    data class Cell(
        val startColumn: Int,
        val width: Int,
        val codePoint: Int,
    )

    /** 把行快照文本拆成按列排列的单元格（零宽/组合字符不单独成格）。 */
    @JvmStatic
    fun cellsOf(text: CharArray, used: Int, maxColumns: Int = Int.MAX_VALUE): List<Cell> {
        val cells = ArrayList<Cell>()
        var i = 0
        var column = 0
        val limit = used.coerceAtMost(text.size)
        while (i < limit && column < maxColumns) {
            val c = text[i]
            val isHigh = Character.isHighSurrogate(c)
            val chars = if (isHigh && i + 1 < limit) 2 else 1
            val codePoint = if (chars == 2) Character.toCodePoint(c, text[i + 1]) else c.code
            val width = WcWidth.widthLocal(codePoint)
            if (width > 0) {
                val clampedWidth = width.coerceAtMost(maxColumns - column)
                cells.add(Cell(column, clampedWidth, codePoint))
                column += width
            }
            i += chars
        }
        return cells
    }

    /** 空白/控制字符不参与选词。 */
    @JvmStatic
    fun isWordCodePoint(codePoint: Int): Boolean =
        !Character.isWhitespace(codePoint) && !Character.isISOControl(codePoint) && codePoint != 0x3000

    /**
     * 长按位置所在的连续非空白词覆盖的列区间（含端点）。
     *
     * 找不到对应单元格、或按在空白上时，退化为只选该列单格。返回值总会收敛到 `0..columns-1`。
     */
    @JvmStatic
    fun wordRangeAt(text: CharArray, used: Int, column: Int, columns: Int): IntRange {
        if (columns <= 0) return 0..0
        val col = column.coerceIn(0, columns - 1)
        val cells = cellsOf(text, used, columns)
        if (cells.isEmpty()) return col..col
        var hitIndex = -1
        for ((index, cell) in cells.withIndex()) {
            if (col >= cell.startColumn && col < cell.startColumn + cell.width) {
                hitIndex = index
                break
            }
        }
        if (hitIndex < 0) return col..col
        if (!isWordCodePoint(cells[hitIndex].codePoint)) {
            val cell = cells[hitIndex]
            val endCol = (cell.startColumn + cell.width - 1).coerceAtMost(columns - 1)
            return cell.startColumn..endCol
        }
        var start = hitIndex
        while (start > 0 && isWordCodePoint(cells[start - 1].codePoint)) start--
        var end = hitIndex
        while (end + 1 < cells.size && isWordCodePoint(cells[end + 1].codePoint)) end++
        val startCol = cells[start].startColumn
        val endCol = (cells[end].startColumn + cells[end].width - 1).coerceAtMost(columns - 1)
        return startCol..endCol
    }
}