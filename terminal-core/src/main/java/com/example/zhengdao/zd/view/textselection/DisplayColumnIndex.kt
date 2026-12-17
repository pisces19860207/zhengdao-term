// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.view.textselection

import com.example.zhengdao.zd.terminal.WcWidth

/**
 * 显示列 ↔ 字符索引的单一判据（证道第一方；与 TerminalRow.findStartOfColumn 同源同判据）。
 * 宽字符内部贴右侧、零宽字符只认起始列、越界列原样返回。
 */
object DisplayColumnIndex {
    fun validCursorColumn(line: CharSequence?, column: Int): Int {
        if (line == null || line.isEmpty()) return column
        var col = 0
        var i = 0
        val len = line.length
        while (i < len) {
            val ch1 = line[i]
            if (ch1 == '\u0000') break
            val wc: Int
            if (Character.isHighSurrogate(ch1) && i + 1 < len) {
                val ch2 = line[i + 1]
                wc = WcWidth.width(Character.toCodePoint(ch1, ch2))
                i += 2
            } else {
                wc = WcWidth.width(ch1.code)
                i += 1
            }
            if (column == col) return col
            val cend = col + wc
            if (column > col && column < cend) return cend
            col = cend
        }
        return column
    }
}
