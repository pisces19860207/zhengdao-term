// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.zd.terminal.TextStyle
import com.example.zhengdao.zd.terminal.TerminalColors
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** 皮肤模型 v1：默认口径、旧 id 兼容、阳光变体、可读性护栏与终端调色板。 */
class SkinModelTest {

    @Test
    fun `classic and system defaults stay on original colors`() {
        val classic = Skins.builtIn("classic")!!
        assertEquals(0xFFF8FAFC.toInt(), classic.terminal.background)
        assertEquals(0xFF1F2937.toInt(), classic.terminal.foreground)
        assertEquals(0xFF4F8CFF.toInt(), classic.terminal.cursor)

        val systemLight = Skins.builtIn("system")!!
        assertEquals("跟随系统浅色终端画布必须纯黑", 0xFF000000.toInt(), systemLight.terminal.background)
        assertEquals("跟随系统浅色终端在纯黑底上用亮字", 0xFFF5F5F5.toInt(), systemLight.terminal.foreground)
        assertEquals(0xFFFFFFFF.toInt(), systemLight.terminal.cursor)
        assertEquals(0xFF334155.toInt(), systemLight.terminal.selection)

        val systemDark = Skins.effective(systemLight, systemDark = true, sunlight = false)
        assertEquals(0xFF1C1B18.toInt(), systemDark.terminal.background)
        assertEquals(0xFFEDE9DF.toInt(), systemDark.terminal.foreground)
        assertEquals(0xFF585B70.toInt(), systemDark.terminal.selection)
        assertEquals(0xFF89B4FA.toInt(), systemDark.shell.primary)
    }

    @Test
    fun `follow system preset stays locked and switches with system`() {
        val systemLight = Skins.builtIn("system")!!
        assertTrue("跟随系统必须是内置预设", systemLight.builtIn)
        assertTrue("跟随系统必须保留自适应标记", systemLight.adaptive)
        assertEquals(Skins.ID_SYSTEM, systemLight.id)
        assertFalse("浅色分支是白壳", systemLight.dark)
        // 浅色系统下保持浅色壳 + 纯黑终端；不传系统暗色时不能被改写成暗色主题。
        assertEquals(systemLight, Skins.effective(systemLight, systemDark = false, sunlight = false))
        assertEquals(Skins.systemDark, Skins.effective(systemLight, systemDark = true, sunlight = false))
        assertTrue("跟随系统暗色分支仍须为 Catppuccin Mocha 暗色", Skins.systemDark.dark)
        assertEquals(Skins.ID_SYSTEM, Skins.systemDark.id)
        assertEquals("跟随系统浅色壳仍为白底", 0xFFF6F6F6.toInt(), systemLight.shell.background)
    }

    @Test
    fun `legacy ids resolve to system while unknown ids stay unresolved`() {
        assertEquals(Skins.systemLight, Skins.builtIn("paper"))
        assertEquals(Skins.systemLight, Skins.builtIn("catppuccin_mocha"))
        assertEquals(Skins.systemLight, Skins.builtIn("system"))
        assertNotNull(Skins.builtIn("daylight"))
        assertNull(Skins.builtIn("custom_missing"))
    }

    @Test
    fun `apple preset is readable and system preset stays sixth`() {
        val apple = Skins.builtIn("apple")!!
        assertTrue("苹果必须是内置预设", apple.builtIn)
        assertFalse("苹果采用浅色壳 + 黑色终端", apple.dark)
        assertEquals(Skins.ID_APPLE, apple.id)
        assertEquals(0xFFF5F5F7.toInt(), apple.shell.background)
        assertEquals(0xFF0071E3.toInt(), apple.shell.primary)
        assertEquals(0xFF000000.toInt(), apple.terminal.background)
        assertEquals(0xFFFFFFFF.toInt(), apple.terminal.foreground)
        // Terminal.app 原版色板：红/蓝在黑底上天然偏暗，因此可读性为「良」而非「优」。
        assertEquals(0xFFC23621.toInt(), apple.terminal.ansi[1])
        assertEquals(0xFF492EE1.toInt(), apple.terminal.ansi[4])
        val report = SkinReadabilityCheck.evaluate(apple)
        assertEquals(ReadabilityLevel.GOOD, report.level)
        assertTrue(report.bodyMin >= 7.0)
        assertTrue(report.terminalForeground >= 15.0)

        assertEquals(
            "内置皮肤顺序必须为 经典/琥珀/复古绿/日光/苹果/跟随系统",
            listOf("classic", "amber", "green", "daylight", "apple", "system"),
            Skins.builtIns.map { it.id },
        )
        assertEquals("跟随系统必须排第六个", Skins.ID_SYSTEM, Skins.builtIns[5].id)
    }

    @Test
    fun `five non-apple presets each get a warm colorful readable palette`() {
        val warmPalettes = listOf(
            Skins.classic.terminal.ansi,
            Skins.amber.terminal.ansi,
            Skins.green.terminal.ansi,
            Skins.daylight.terminal.ansi,
            Skins.systemLight.terminal.ansi,
        )
        // 五套暖彩互不相同，但跟随系统的浅/暗终端共用同一套，保证切换时颜色语义一致。
        assertEquals("五套暖彩色板应各不相同", 5, warmPalettes.toSet().size)
        assertEquals(Skins.systemLight.terminal.ansi, Skins.systemDark.terminal.ansi)
        assertEquals(0xFFFFD166.toInt(), Skins.amber.terminal.ansi[3])
        assertEquals(0xFF8A5A00.toInt(), Skins.daylight.terminal.ansi[3])

        val nonApple = listOf(Skins.classic, Skins.amber, Skins.green, Skins.daylight, Skins.systemLight, Skins.systemDark)
        nonApple.forEach { skin ->
            val report = SkinReadabilityCheck.evaluate(skin)
            assertEquals("${skin.id} 暖彩色板仍应保持 EXCELLENT", ReadabilityLevel.EXCELLENT, report.level)
            assertTrue("${skin.id} ANSI 主色应 >= 4.5:1, was ${report.ansiMainMin}", report.ansiMainMin >= 4.5)
        }

        // 苹果不动：仍是 Terminal.app 原版色板（红/蓝偏暗、评级 GOOD）。
        assertEquals(0xFFC23621.toInt(), Skins.apple.terminal.ansi[1])
        assertEquals(0xFF492EE1.toInt(), Skins.apple.terminal.ansi[4])
        assertEquals(ReadabilityLevel.GOOD, SkinReadabilityCheck.evaluate(Skins.apple).level)
    }

    @Test
    fun `daylight is a high contrast sunlight skin`() {
        val report = SkinReadabilityCheck.evaluate(Skins.daylight)
        assertEquals(ReadabilityLevel.EXCELLENT, report.level)
        assertTrue("阳光皮肤正文对比度应 >= 12:1, was ${report.bodyMin}", report.bodyMin >= 12.0)
        assertTrue("阳光皮肤终端前景对比度应 >= 12:1, was ${report.terminalForeground}", report.terminalForeground >= 12.0)
        assertTrue("阳光皮肤 ANSI 主色应 >= 4.5:1, was ${report.ansiMainMin}", report.ansiMainMin >= 4.5)
        assertFalse(Skins.daylight.dark)
        assertEquals(0xFFFFFFFF.toInt(), Skins.daylight.terminal.background)
    }

    @Test
    fun `sunlight variant of any skin becomes light high contrast`() {
        val sun = Skins.effective(Skins.classic, systemDark = false, sunlight = true)
        assertFalse(sun.dark)
        assertTrue(sun.sunlight)
        assertEquals(0xFFFFFFFF.toInt(), sun.terminal.background)
        val report = SkinReadabilityCheck.evaluate(sun)
        assertEquals(ReadabilityLevel.EXCELLENT, report.level)
        assertTrue(report.bodyMin >= 12.0)
        assertTrue(report.terminalForeground >= 12.0)
        assertTrue(report.ansiMainMin >= 4.5)
    }

    @Test
    fun `sunlight forces texture off while normal skin keeps it`() {
        val textured = Skins.classic.copy(
            texture = SkinTextureSpec(SkinTexturePattern.GRID, 0.12f),
        )
        assertEquals(
            textured.texture,
            Skins.effective(textured, systemDark = false, sunlight = false).texture,
        )
        val sun = Skins.effective(textured, systemDark = false, sunlight = true)
        assertFalse("阳光模式必须关闭纹理", sun.texture.active)
        assertEquals(SkinTexturePattern.NONE, sun.texture.pattern)
        assertEquals(0f, sun.texture.opacity)

        val grid = Skins.classic.copy(texture = SkinTextureSpec(SkinTexturePattern.GRID, 0f))
        assertEquals(0f, Skins.effective(grid, false, false).texture.opacity)
    }

    @Test
    fun `terminal background sanitizes scrim and sunlight disables photo`() {
        val withPhoto = Skins.classic.copy(
            terminalBackground = TerminalBackgroundSpec(" bg_1.jpg ", scrim = 2f),
        )
        val cleaned = withPhoto.terminalBackground.sanitized()
        assertEquals("bg_1.jpg", cleaned.imageName)
        assertEquals(TerminalBackgroundSpec.MAX_SCRIM, cleaned.scrim)
        assertTrue(cleaned.hasImage)
        assertEquals(
            withPhoto.terminalBackground,
            Skins.effective(withPhoto, systemDark = false, sunlight = false).terminalBackground,
        )
        assertFalse(
            "阳光模式必须关闭终端背景图，保证强光可读",
            Skins.effective(withPhoto, systemDark = false, sunlight = true).terminalBackground.hasImage,
        )
        assertNull(TerminalBackgroundSpec("   ").sanitized().imageName)
        assertEquals(0f, TerminalBackgroundSpec("a.jpg", -0.5f).sanitized().scrim)
    }

    @Test
    fun `texture spec sanitizes opacity bounds`() {
        assertEquals(0f, SkinTextureSpec(SkinTexturePattern.NONE, 0.18f).sanitized().opacity)
        assertEquals(
            SkinTextureSpec.MAX_OPACITY,
            SkinTextureSpec(SkinTexturePattern.DOTS, 0.9f).sanitized().opacity,
        )
        assertEquals(0f, SkinTextureSpec(SkinTexturePattern.DOTS, -0.2f).sanitized().opacity)
        assertTrue(SkinTextureSpec(SkinTexturePattern.GRID, 0.08f).active)
        assertFalse(SkinTextureSpec(SkinTexturePattern.GRID, 0f).active)
    }

    @Test
    fun `repair preserves manual ansi flag while fixing contrast`() {
        val manual = Skins.classic.copy(
            terminal = Skins.classic.terminal.copy(
                ansi = List(16) { 0xFFEEEEEE.toInt() },
                ansiManual = true,
            ),
        )
        val fixed = SkinReadabilityCheck.repair(manual)
        assertTrue("一键修正不应偷偷把自定义 ANSI 标记清掉", fixed.terminal.ansiManual)
        assertEquals(ReadabilityLevel.EXCELLENT, SkinReadabilityCheck.evaluate(fixed).level)
    }

    @Test
    fun `repair fixes low contrast custom skin`() {
        val badTerminal = TerminalTokens(
            background = 0xFFFFFFFF.toInt(),
            foreground = 0xFFF2F2F2.toInt(),
            cursor = 0xFFFAFAFA.toInt(),
            selection = 0xFFFEFEFE.toInt(),
            ansi = List(16) { 0xFFEEEEEE.toInt() },
        )
        val bad = Skins.classic.copy(
            id = "custom_bad",
            name = "Bad",
            builtIn = false,
            shell = Skins.classic.shell.copy(
                onBackground = 0xFFF0F2F5.toInt(),
                onSurface = 0xFFF0F2F5.toInt(),
                onSurfaceVariant = 0xFFE5E7EB.toInt(),
            ),
            terminal = badTerminal,
        )
        assertEquals(ReadabilityLevel.NEEDS_ADJUST, SkinReadabilityCheck.evaluate(bad).level)

        val fixed = SkinReadabilityCheck.repair(bad)
        val report = SkinReadabilityCheck.evaluate(fixed)
        assertEquals(ReadabilityLevel.EXCELLENT, report.level)
        assertTrue(report.bodyMin >= 7.0)
        assertTrue(report.secondaryMin >= 4.5)
        assertTrue(report.terminalForeground >= 7.0)
        assertTrue(report.ansiMainMin >= 4.5)
    }

    @Test
    fun `writePalette writes whole skin into terminal palette`() {
        val skin = Skins.daylight
        TerminalPrefs.writePalette(skin)
        val palette = TerminalColors.COLOR_SCHEME.mDefaultColors
        assertEquals(skin.terminal.background, palette[TextStyle.COLOR_INDEX_BACKGROUND])
        assertEquals(skin.terminal.foreground, palette[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(skin.terminal.cursor, palette[TextStyle.COLOR_INDEX_CURSOR])
        assertEquals(skin.terminal.selection, palette[TextStyle.COLOR_INDEX_SELECTION])
        assertEquals(skin.terminal.ansi, palette.copyOfRange(0, 16).toList())
    }

    @Test
    fun `hex colors parse and format round trip`() {
        val color = 0xFF2F6BDE.toInt()
        assertEquals("#2F6BDE", SkinColor.formatHex(color))
        assertEquals(color, SkinColor.parseHex("#2f6bde"))
        assertEquals(color, SkinColor.parseHex("2F6BDE"))
        assertNull(SkinColor.parseHex("#2F6BD"))
        assertNull(SkinColor.parseHex("#GGGGGG"))
    }

    @Test
    fun `all built-in themes define a readable dialog palette`() {
        val dialogContainers = mapOf(
            "classic" to 0xFFF1F5FB.toInt(),
            "amber" to 0xFF2A2115.toInt(),
            "green" to 0xFF0B2416.toInt(),
            "daylight" to 0xFFFFFFFF.toInt(),
            "apple" to 0xFFFFFFFF.toInt(),
            "system-light" to 0xFFFFFFFF.toInt(),
            "system-dark" to 0xFF2B2823.toInt(),
        )
        val presets = listOf(
            "classic" to Skins.classic,
            "amber" to Skins.amber,
            "green" to Skins.green,
            "daylight" to Skins.daylight,
            "apple" to Skins.apple,
            "system-light" to Skins.systemLight,
            "system-dark" to Skins.systemDark,
        )
        presets.forEach { (name, skin) ->
            val sh = skin.shell
            assertEquals("$name 对话框底色必须显式配好", dialogContainers[name], sh.dialogContainer)
            assertTrue(
                "$name 对话框正文对比度不足: ${SkinColor.contrast(sh.onDialog, sh.dialogContainer)}",
                SkinColor.contrast(sh.onDialog, sh.dialogContainer) >= 7.0,
            )
            assertTrue(
                "$name 对话框辅助文字对比度不足",
                SkinColor.contrast(sh.onDialogMuted, sh.dialogContainer) >= 4.5,
            )
            assertTrue(
                "$name 仍然执行按钮文字对比度不足",
                SkinColor.contrast(sh.onDialogAction, sh.dialogAction) >= 4.5,
            )
            assertTrue(
                "$name 取消按钮文字对比度不足",
                SkinColor.contrast(sh.onDialogCancel, sh.dialogCancel) >= 7.0,
            )
            assertTrue(
                "$name 对话框描边过淡",
                SkinColor.contrast(sh.dialogOutline, sh.dialogContainer) >= 1.5,
            )
            // 非危险对话框默认也走 dialogContainer，原有正文/次要文字仍需可读。
            assertTrue(
                "$name 默认弹窗正文在对话框底色上对比度不足",
                SkinColor.contrast(sh.onSurface, sh.dialogContainer) >= 7.0,
            )
            assertTrue(
                "$name 默认弹窗次要文字在对话框底色上对比度不足",
                SkinColor.contrast(sh.onSurfaceVariant, sh.dialogContainer) >= 4.5,
            )
        }
    }

    @Test
    fun `derived shell keeps button text readable`() {
        val shell = ShellTokens.derive(
            dark = false,
            background = 0xFFF8FAFC.toInt(),
            surface = 0xFFFFFFFF.toInt(),
            surfaceVariant = 0xFFEDF2F7.toInt(),
            primary = 0xFF2F6BDE.toInt(),
            secondary = 0xFF5B6B80.toInt(),
            tertiary = 0xFF0F766E.toInt(),
            error = 0xFFDC2626.toInt(),
            onBackground = 0xFF172033.toInt(),
            onSurfaceVariant = 0xFF5B6B80.toInt(),
            outline = 0xFF94A3B8.toInt(),
        )
        assertTrue(SkinColor.contrast(shell.onPrimary, shell.primary) >= 4.5)
        assertTrue(SkinColor.contrast(shell.onPrimaryContainer, shell.primaryContainer) >= 7.0)
        assertTrue(SkinColor.contrast(shell.onError, shell.error) >= 4.5)
    }
}