// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.zd.compose

/**
 * 从终端可见屏幕提取「当前提示符之后正在编辑的命令行」。
 *
 * 为什么不继续只信 [TerminalViewState] 里的 `inputLine`：快捷键条方向键/Home/End/DEL、
 * TAB 补全、硬件 Ctrl+A/E/W/U 等都会让远端 shell 改写命令行，而 App 侧只能看到
 * PTY 回显，无法逐一预测 readline 的结果。高危命令确认必须以屏幕上的当前行为准。
 *
 * 纯函数，便于 JVM 单测；行文本来自 `TerminalRow.mText`（含尾部空格）。
 */
internal object TerminalCommandLine {

    /**
     * @param rows 可见屏所有行（0 起，按屏幕顺序）
     * @param cursorRow 当前光标所在行（0 起）
     * @param prompt 输入前捕获的提示符前缀（含提示符后的空格）
     * @return 提示符后的命令文本；找不到提示符时返回 null（调用方退回本地缓冲）
     */
    fun extract(rows: List<String>, cursorRow: Int, prompt: String?): String? {
        if (prompt.isNullOrEmpty()) return null
        if (rows.isEmpty()) return null
        val last = cursorRow.coerceIn(0, rows.lastIndex)
        var start = -1
        for (r in last downTo 0) {
            if (rows[r].startsWith(prompt)) {
                start = r
                break
            }
        }
        if (start < 0) return null

        val first = rows[start].substring(prompt.length).trimEnd(' ', '\u0000')
        val sb = StringBuilder(first)
        var r = start + 1
        while (r < rows.size) {
            val next = rows[r].trimEnd(' ', '\u0000')
            if (next.isEmpty()) break
            sb.append(next)
            r++
        }
        return sb.toString().trim()
    }
}