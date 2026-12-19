// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.zd.terminal.TextStyle
import com.example.zhengdao.zd.terminal.TerminalColors
import org.junit.Assert.assertEquals
import org.junit.Test

/** 「跟随系统」主题在系统深浅色之间切换的调色板回归。 */
class AdaptivePaletteTest {

    @Test
    fun `system theme switches between paper light and catppuccin mocha dark`() {
        val s = TerminalPrefs.Scheme.SYSTEM
        TerminalPrefs.writeAdaptivePalette(s, systemDark = false)
        val light = TerminalColors.COLOR_SCHEME.mDefaultColors
        assertEquals(0xFFF6F6F6.toInt(), light[TextStyle.COLOR_INDEX_BACKGROUND])
        assertEquals(0xFF1A1A1A.toInt(), light[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(0xFFF6F6F6.toInt(), TerminalPrefs.adaptiveBackground(s, systemDark = false))

        TerminalPrefs.writeAdaptivePalette(s, systemDark = true)
        val dark = TerminalColors.COLOR_SCHEME.mDefaultColors
        assertEquals(0xFF1C1B18.toInt(), dark[TextStyle.COLOR_INDEX_BACKGROUND])
        assertEquals(0xFFEDE9DF.toInt(), dark[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(0xFF89B4FA.toInt(), dark[4])
        assertEquals(0xFF1C1B18.toInt(), TerminalPrefs.adaptiveBackground(s, systemDark = true))
    }

    @Test
    fun `fixed schemes ignore system dark mode`() {
        val s = TerminalPrefs.Scheme.AMBER
        assertEquals(0xFF14100A.toInt(), TerminalPrefs.adaptiveBackground(s, systemDark = false))
        assertEquals(0xFF14100A.toInt(), TerminalPrefs.adaptiveBackground(s, systemDark = true))
    }
}