// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.zd.terminal.TextStyle
import com.example.zhengdao.zd.terminal.TerminalColors
import org.junit.Assert.assertEquals
import org.junit.Test

/** 浅色 / Catppuccin 跟随系统深浅色的调色板回归。 */
class AdaptivePaletteTest {

    @Test
    fun `catppuccin follows system between latte and mocha`() {
        val s = TerminalPrefs.Scheme.CATPPUCCIN_MOCHA
        TerminalPrefs.writeAdaptivePalette(s, systemDark = false)
        val palette = TerminalColors.COLOR_SCHEME.mDefaultColors
        assertEquals(
            "系统浅色时 Catppuccin 画布必须切到 Latte",
            0xFFEFF1F5.toInt(),
            palette[TextStyle.COLOR_INDEX_BACKGROUND],
        )
        assertEquals(0xFF4C4F69.toInt(), palette[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(0xFF1E66F5.toInt(), palette[4])
        assertEquals(0xFFEFF1F5.toInt(), TerminalPrefs.adaptiveBackground(s, systemDark = false))

        TerminalPrefs.writeAdaptivePalette(s, systemDark = true)
        assertEquals(0xFF1C1B18.toInt(), TerminalPrefs.adaptiveBackground(s, systemDark = true))
    }

    @Test
    fun `paper follows system between light and dark paper`() {
        val s = TerminalPrefs.Scheme.PAPER
        TerminalPrefs.writeAdaptivePalette(s, systemDark = false)
        assertEquals(0xFFF6F6F6.toInt(), TerminalPrefs.adaptiveBackground(s, systemDark = false))

        TerminalPrefs.writeAdaptivePalette(s, systemDark = true)
        val palette = TerminalColors.COLOR_SCHEME.mDefaultColors
        assertEquals(0xFF1A1A1A.toInt(), palette[TextStyle.COLOR_INDEX_BACKGROUND])
        assertEquals(0xFFF6F6F6.toInt(), palette[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(0xFF1A1A1A.toInt(), TerminalPrefs.adaptiveBackground(s, systemDark = true))
    }
}