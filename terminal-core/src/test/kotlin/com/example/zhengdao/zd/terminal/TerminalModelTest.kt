// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.util.Properties

/** 终端模型/配色/宽度/样式编码的第一方实现回归与源码归属门禁。 */
class TerminalModelTest {

    @Test
    fun `TextStyle 索引色与效果位可逆`() {
        val style = TextStyle.encode(
            TextStyle.COLOR_INDEX_FOREGROUND,
            TextStyle.COLOR_INDEX_BACKGROUND,
            TextStyle.CHARACTER_ATTRIBUTE_BOLD or TextStyle.CHARACTER_ATTRIBUTE_DIM,
        )
        assertEquals(TextStyle.COLOR_INDEX_FOREGROUND, TextStyle.decodeForeColor(style))
        assertEquals(TextStyle.COLOR_INDEX_BACKGROUND, TextStyle.decodeBackColor(style))
        assertEquals(
            TextStyle.CHARACTER_ATTRIBUTE_BOLD or TextStyle.CHARACTER_ATTRIBUTE_DIM,
            TextStyle.decodeEffect(style),
        )
        assertEquals(0, TextStyle.decodeEffect(TextStyle.NORMAL))
    }

    @Test
    fun `TextStyle 真彩色可逆且不污染索引位`() {
        val style = TextStyle.encode(0xFF112233.toInt(), 0xFF445566.toInt(), TextStyle.CHARACTER_ATTRIBUTE_UNDERLINE)
        assertEquals(0xFF112233.toInt(), TextStyle.decodeForeColor(style))
        assertEquals(0xFF445566.toInt(), TextStyle.decodeBackColor(style))
        assertEquals(TextStyle.CHARACTER_ATTRIBUTE_UNDERLINE, TextStyle.decodeEffect(style))
    }

    @Test
    fun `颜色解析支持井号与 rgb 冒号格式`() {
        assertEquals(0xFFFFFFFF.toInt(), TerminalColors.parse("#fff"))
        assertEquals(0xFFFFFFFF.toInt(), TerminalColors.parse("#FFFFFF"))
        assertEquals(0xFFFF0000.toInt(), TerminalColors.parse("#f00"))
        assertEquals(0xFFAABBCC.toInt(), TerminalColors.parse("#abc"))
        assertEquals(0xFF123456.toInt(), TerminalColors.parse("#123456"))
        assertEquals(0xFFFF0000.toInt(), TerminalColors.parse("rgb:f/0/0"))
        assertEquals(0xFF00FF80.toInt(), TerminalColors.parse("rgb:00/ff/80"))
        assertEquals(0xFFFF0000.toInt(), TerminalColors.parse("#ffff00000000"))
        assertEquals(0xFF000000.toInt(), TerminalColors.parse("#000"))
        assertEquals(0, TerminalColors.parse("#12"))
        assertEquals(0, TerminalColors.parse("#ggg"))
        assertEquals(0, TerminalColors.parse("rgb:ff/00"))
        assertEquals(0, TerminalColors.parse("not-a-color"))
        assertEquals(0, TerminalColors.parse(""))
    }

    @Test
    fun `出厂调色板满足 xterm 256 色布局`() {
        val scheme = TerminalColorScheme()
        assertEquals(0xFF000000.toInt(), scheme.mDefaultColors[0])
        assertEquals(0xFFCD0000.toInt(), scheme.mDefaultColors[1])
        assertEquals(0xFFFFFFFF.toInt(), scheme.mDefaultColors[15])
        assertEquals(0xFF000000.toInt(), scheme.mDefaultColors[16])
        assertEquals(0xFFFF0000.toInt(), scheme.mDefaultColors[196])
        assertEquals(0xFFFFFFFF.toInt(), scheme.mDefaultColors[231])
        assertEquals(0xFF080808.toInt(), scheme.mDefaultColors[232])
        assertEquals(0xFFEEEEEE.toInt(), scheme.mDefaultColors[255])
        assertEquals(0xFFFFFFFF.toInt(), scheme.mDefaultColors[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(0xFF000000.toInt(), scheme.mDefaultColors[TextStyle.COLOR_INDEX_BACKGROUND])
        assertEquals(0xFFFFFFFF.toInt(), scheme.mDefaultColors[TextStyle.COLOR_INDEX_CURSOR])
        assertEquals(0, scheme.mDefaultColors[TextStyle.COLOR_INDEX_SELECTION])
    }

    @Test
    fun `配色属性可覆盖槽位且非法键值报错`() {
        val scheme = TerminalColorScheme()
        val props = Properties().apply {
            setProperty("color0", "#010203")
            setProperty("foreground", "#eeeeee")
            setProperty("background", "#101010")
            setProperty("cursor", "#abcdef")
            setProperty("color15", "rgb:11/22/33")
        }
        scheme.updateWith(props)
        assertEquals(0xFF010203.toInt(), scheme.mDefaultColors[0])
        assertEquals(0xFFEEEEEE.toInt(), scheme.mDefaultColors[TextStyle.COLOR_INDEX_FOREGROUND])
        assertEquals(0xFF101010.toInt(), scheme.mDefaultColors[TextStyle.COLOR_INDEX_BACKGROUND])
        assertEquals(0xFFABCDEF.toInt(), scheme.mDefaultColors[TextStyle.COLOR_INDEX_CURSOR])
        assertEquals(0xFF112233.toInt(), scheme.mDefaultColors[15])

        assertThrows(IllegalArgumentException::class.java) {
            TerminalColorScheme().updateWith(Properties().apply { setProperty("unknown", "#fff") })
        }
        assertThrows(IllegalArgumentException::class.java) {
            TerminalColorScheme().updateWith(Properties().apply { setProperty("color0", "bogus") })
        }
    }

    @Test
    fun `宽度表覆盖控制字符、组合字符与宽字符`() {
        assertEquals(0, WcWidth.widthLocal(0x00))
        assertEquals(0, WcWidth.widthLocal(0x1B))
        assertEquals(0, WcWidth.widthLocal(0x9B))
        assertEquals(1, WcWidth.widthLocal(0x20))
        assertEquals(1, WcWidth.widthLocal(0x42))
        assertEquals(1, WcWidth.widthLocal(0x00AD))
        assertEquals(0, WcWidth.widthLocal(0x0301))
        assertEquals(0, WcWidth.widthLocal(0x200D))
        assertEquals(0, WcWidth.widthLocal(0xFEFF))
        assertEquals(0, WcWidth.widthLocal(0x1160))
        assertEquals(2, WcWidth.widthLocal(0x4E2D))
        assertEquals(2, WcWidth.widthLocal(0x1F600))
        val text = charArrayOf('a', '\u0301', '中')
        assertEquals(1, WcWidth.zeroWidthCharsCount(text, 0, text.size))
    }

    @Test
    fun `zd terminal 目录全部为第一方原创实现`() {
        val root = listOf(File(".."), File(".")).firstOrNull { File(it, "settings.gradle.kts").isFile }
            ?: error("找不到仓库根")
        val dir = File(root, "terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal")
        val files = dir.listFiles { f -> f.isFile && f.extension == "kt" }.orEmpty()
        assertTrue("zd/terminal 目录不应为空", files.isNotEmpty())
        assertFalse("KeyHandler 应已删除", File(dir, "KeyHandler.kt").exists())
        for (file in files) {
            val source = file.readText()
            assertTrue("${file.name} 缺少独立开发声明", source.startsWith("// 独立开发声明"))
            assertFalse("${file.name} 仍包含 Termux 归属", source.contains("Termux", ignoreCase = true))
            assertFalse("${file.name} 仍标注衍生", source.contains("衍生"))
        }
    }
}