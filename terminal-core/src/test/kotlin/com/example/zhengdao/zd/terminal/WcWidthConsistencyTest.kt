// 独立开发声明：本文件为本项目原创。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * `WcWidth.widthLocal` 与 `rust/vt/src/wcwidth_tables.rs` 的全码点一致性门禁。
 *
 * Rust 仿真核心决定光标/字符占几列，Compose 绘制又用 `widthLocal` 决定每格宽度；
 * 两份表一旦分叉，宽字符位置、选区和光标就会错位。这里直接以 Rust 生成的表为准，
 * 对 U+0000..U+10FFFF 全码点逐一核对 Kotlin 表。
 */
class WcWidthConsistencyTest {

    private fun repoRoot(): File {
        val candidates = listOf(File(".."), File("."))
        return candidates.firstOrNull { File(it, "PROVENANCE.md").isFile || File(it, "settings.gradle.kts").isFile }
            ?: error("找不到仓库根")
    }

    private fun extractRanges(source: String, constName: String): List<IntRange> {
        val start = source.indexOf("const $constName")
        check(start >= 0) { "缺少 $constName" }
        val bodyStart = source.indexOf('&', start)
        val bodyEnd = source.indexOf("];", bodyStart)
        check(bodyStart >= 0 && bodyEnd > bodyStart) { "$constName 格式异常" }
        val regex = Regex("""\(0x([0-9A-Fa-f]+),\s*0x([0-9A-Fa-f]+)\)""")
        val ranges = regex.findAll(source.substring(bodyStart, bodyEnd)).map { m ->
            val lo = m.groupValues[1].toInt(16)
            val hi = m.groupValues[2].toInt(16)
            lo..hi
        }.toList()
        assertTrue("$constName 为空", ranges.isNotEmpty())
        ranges.zipWithNext().forEach { (a, b) ->
            assertTrue("$constName 区间未排序或重叠：$a / $b", a.last < b.first)
        }
        return ranges
    }

    private fun contains(ranges: List<IntRange>, cp: Int): Boolean {
        var low = 0
        var high = ranges.size - 1
        while (low <= high) {
            val mid = (low + high) ushr 1
            val r = ranges[mid]
            when {
                cp < r.first -> high = mid - 1
                cp > r.last -> low = mid + 1
                else -> return true
            }
        }
        return false
    }

    private fun rustWidth(cp: Int, zero: List<IntRange>, wide: List<IntRange>): Int {
        if (cp < 0x20 || cp in 0x7F..0x9F) return 0
        if (cp < 0x300) return 1
        if (cp == 0xFEFF) return 0
        if (contains(zero, cp)) return 0
        if (contains(wide, cp)) return 2
        return 1
    }

    @Test
    fun `全码点宽度与 Rust vt 表一致`() {
        val source = File(repoRoot(), "rust/vt/src/wcwidth_tables.rs").readText()
        val zero = extractRanges(source, "ZERO_WIDTH_RANGES")
        val wide = extractRanges(source, "WIDE_RANGES")
        val mismatches = mutableListOf<String>()
        for (cp in 0..0x10FFFF) {
            val expected = rustWidth(cp, zero, wide)
            val actual = WcWidth.widthLocal(cp)
            if (expected != actual) {
                mismatches += "U+%04X rust=%d kotlin=%d".format(cp, expected, actual)
                if (mismatches.size >= 10) break
            }
        }
        assertTrue(
            "Kotlin WcWidth 与 Rust wcwidth_tables.rs 分叉（前 ${mismatches.size} 项）：${mismatches.joinToString("; ")}",
            mismatches.isEmpty(),
        )
    }
}