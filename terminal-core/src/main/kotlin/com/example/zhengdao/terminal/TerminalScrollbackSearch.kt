// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

/** 终端回滚缓冲检索：纯函数，JVM 单测直接覆盖。 */
object TerminalScrollbackSearch {

    data class Hit(val lineNo: Int, val text: String)

    /**
     * 在纯文本回滚缓冲里按子串检索（忽略大小写），返回命中行（最多 [limit] 条，按出现顺序）。
     * [lineNo] 从 1 开始计数。
     */
    fun search(transcript: String, query: String, limit: Int = 100): List<Hit> {
        val needle = query.trim()
        if (needle.isEmpty() || transcript.isEmpty() || limit <= 0) return emptyList()
        val hits = ArrayList<Hit>()
        var lineNo = 0
        for (line in transcript.lineSequence()) {
            lineNo++
            if (line.contains(needle, ignoreCase = true)) {
                hits += Hit(lineNo, line.trimEnd())
                if (hits.size >= limit) break
            }
        }
        return hits
    }
}