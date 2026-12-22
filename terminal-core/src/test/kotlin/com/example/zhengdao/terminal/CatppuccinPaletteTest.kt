// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import com.example.zhengdao.zd.terminal.TextStyle
import com.example.zhengdao.zd.terminal.TerminalColors
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * 跟随系统（Sys）配色回归：暗色分支是 Catppuccin Mocha，浅色分支是白壳配纯黑终端。
 *
 * 锁三件事：
 * 1. Mocha 16 个 ANSI 色与规格逐色一致（Bright 与 Normal 多数同色是设计特点）；
 * 2. 出厂默认是 system，旧 id（paper / catppuccin_mocha）与未知 id 都回落到 system；
 * 3. 换配色/切回经典时调色板不串色。
 */
class CatppuccinPaletteTest {

    private val system = TerminalPrefs.Scheme.SYSTEM

    /** 规格表：0–7 normal、8–15 bright（用户 2026-10-10 给定）。 */
    private val expectedAnsi = intArrayOf(
        0xFF45475A.toInt(), 0xFFF38BA8.toInt(), 0xFFA6E3A1.toInt(), 0xFFF9E2AF.toInt(),
        0xFF89B4FA.toInt(), 0xFFF5C2E7.toInt(), 0xFF94E2D5.toInt(), 0xFFBAC2DE.toInt(),
        0xFF585B70.toInt(), 0xFFF38BA8.toInt(), 0xFFA6E3A1.toInt(), 0xFFF9E2AF.toInt(),
        0xFF89B4FA.toInt(), 0xFFF5C2E7.toInt(), 0xFF94E2D5.toInt(), 0xFFA6ADC8.toInt(),
    )

    private fun palette() = TerminalColors.COLOR_SCHEME.mDefaultColors

    @Test
    fun `16 个 ANSI 色与规格逐色一致`() {
        TerminalPrefs.writeAdaptivePalette(system, systemDark = true)
        assertArrayEquals(expectedAnsi, palette().copyOfRange(0, 16))
    }

    @Test
    fun `dark system branch matches catppuccin mocha spec`() {
        TerminalPrefs.writeAdaptivePalette(system, systemDark = true)
        val p = palette()
        assertEquals(0xFF1C1B18.toInt(), p[TextStyle.COLOR_INDEX_BACKGROUND])
        assertEquals(0xFFEDE9DF.toInt(), p[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(0xFFF5E0DC.toInt(), p[TextStyle.COLOR_INDEX_CURSOR])
        assertEquals(0xFF585B70.toInt(), p[TextStyle.COLOR_INDEX_SELECTION])
    }

    @Test
    fun `bright and normal share most colors by design`() {
        TerminalPrefs.writeAdaptivePalette(system, systemDark = true)
        val p = palette()
        val samePairs = (0 until 8).count { p[it] == p[it + 8] }
        assertEquals("Catppuccin 的设计就只有 black/white 两档分深浅", 6, samePairs)
    }

    @Test
    fun `default scheme is system`() {
        assertEquals("system", TerminalPrefs.Scheme.default().id)
        assertEquals(system, TerminalPrefs.Scheme.default())
    }

    @Test
    fun `unknown and legacy ids fall back to system`() {
        assertEquals(system, TerminalPrefs.Scheme.of("no_such_scheme"))
        assertEquals(system, TerminalPrefs.Scheme.of(null))
        assertEquals(system, TerminalPrefs.Scheme.of("paper"))
        assertEquals(system, TerminalPrefs.Scheme.of("catppuccin_mocha"))
        // 其余固定主题的 id 仍然认得出
        assertEquals(TerminalPrefs.Scheme.CLASSIC, TerminalPrefs.Scheme.of("classic"))
    }

    @Test
    fun `only classic and system define a fixed selection color`() {
        TerminalPrefs.Scheme.values().forEach { scheme ->
            when (scheme) {
                TerminalPrefs.Scheme.CLASSIC -> assertEquals(0xFFDBEAFE.toInt(), scheme.selection)
                TerminalPrefs.Scheme.SYSTEM -> assertEquals(0xFF334155.toInt(), scheme.selection)
                else -> assertEquals("${scheme.id} 应保持反色选区（老行为）", 0, scheme.selection)
            }
        }
    }

    @Test
    fun `light system branch uses pure black terminal with bright text`() {
        TerminalPrefs.writeAdaptivePalette(system, systemDark = false)
        val p = palette()
        assertEquals(0xFF000000.toInt(), p[TextStyle.COLOR_INDEX_BACKGROUND])
        assertEquals(0xFFF5F5F5.toInt(), p[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(0xFFFFFFFF.toInt(), p[TextStyle.COLOR_INDEX_CURSOR])
        assertEquals(0xFF334155.toInt(), p[TextStyle.COLOR_INDEX_SELECTION])
    }

    @Test
    fun `switching back to classic restores classic ansi colors`() {
        val classic = TerminalPrefs.Scheme.CLASSIC
        TerminalPrefs.writeAdaptivePalette(system, systemDark = true)
        TerminalPrefs.writePalette(classic)
        val p = palette()
        assertArrayEquals(
            "切回经典后 16 个 ANSI 色必须还原成证道蓝白色板，不能残留 Catppuccin 的值",
            classic.ansi!!,
            p.copyOfRange(0, 16),
        )
        assertEquals(classic.selection, p[TextStyle.COLOR_INDEX_SELECTION])
    }

    @Test
    fun `scheme list exposes exactly four themes`() {
        val ids = TerminalPrefs.Scheme.values().map { it.id }
        assertEquals(listOf("classic", "amber", "green", "system"), ids)
        assertTrue(TerminalPrefs.Scheme.values().size == 4)
    }
}