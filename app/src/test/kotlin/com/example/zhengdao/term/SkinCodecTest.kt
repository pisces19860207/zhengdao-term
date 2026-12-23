// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import com.example.zhengdao.terminal.SkinColor
import com.example.zhengdao.terminal.SkinTexturePattern
import com.example.zhengdao.terminal.SkinTextureSpec
import com.example.zhengdao.terminal.Skins
import com.example.zhengdao.terminal.TerminalBackgroundSpec
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** 皮肤导入导出 v2：往返、坏文件拒绝与文件名清理。 */
class SkinCodecTest {

    private fun sample() = Skins.classic.copy(
        id = "custom_sample",
        name = "My Skin",
        builtIn = false,
        terminal = Skins.classic.terminal.copy(
            ansi = List(16) { index -> 0xFF112233.toInt() + index },
            ansiManual = true,
        ),
        texture = SkinTextureSpec(SkinTexturePattern.DOTS, 0.08f),
        terminalBackground = TerminalBackgroundSpec("bg_private.jpg", 0.4f),
    )

    @Test
    fun `encode and decode round trip keeps colors manual ansi and texture`() {
        val skin = sample()
        val raw = SkinCodec.encode(skin)
        assertTrue(raw.contains("\"kind\": \"${SkinCodec.KIND}\""))
        assertTrue(raw.contains("\"schema\": ${SkinCodec.SCHEMA}"))
        assertTrue(raw.contains("\"ansiManual\": true"))
        assertFalse("导出 JSON 不打包终端背景图文件名", raw.contains("bg_private"))

        val result = SkinCodec.decode(raw)
        assertTrue("应成功解析：$result", result is SkinCodec.DecodeResult.Success)
        val decoded = (result as SkinCodec.DecodeResult.Success).skin
        assertEquals(skin.name, decoded.name)
        assertEquals(skin.dark, decoded.dark)
        assertEquals(skin.shell, decoded.shell)
        assertEquals(skin.terminal, decoded.terminal)
        assertEquals(skin.texture, decoded.texture)
        assertEquals("", decoded.id)
        assertFalse(decoded.builtIn)
        assertFalse(decoded.adaptive)
        assertFalse(decoded.sunlight)
        assertEquals(
            "图片不随 JSON 导出，导入/解码后应回到纯色画布",
            TerminalBackgroundSpec.None,
            decoded.terminalBackground,
        )
    }

    @Test
    fun `decode rejects empty oversized and malformed json`() {
        assertEquals(
            SkinCodec.Reason.EMPTY,
            (SkinCodec.decode("  ") as SkinCodec.DecodeResult.Failure).reason,
        )
        assertEquals(
            SkinCodec.Reason.TOO_LARGE,
            (SkinCodec.decode("x".repeat(SkinCodec.MAX_CHARS + 1)) as SkinCodec.DecodeResult.Failure).reason,
        )
        assertEquals(
            SkinCodec.Reason.INVALID_JSON,
            (SkinCodec.decode("not json") as SkinCodec.DecodeResult.Failure).reason,
        )
    }

    @Test
    fun `decode rejects wrong kind schema and bad colors`() {
        val skin = sample()
        val root = JSONObject(SkinCodec.encode(skin))

        root.put("kind", "other").also {
            assertEquals(
                SkinCodec.Reason.WRONG_FORMAT,
                (SkinCodec.decode(it.toString()) as SkinCodec.DecodeResult.Failure).reason,
            )
        }
        root.put("kind", SkinCodec.KIND)
        root.put("schema", SkinCodec.SCHEMA + 1)
        assertEquals(
            SkinCodec.Reason.WRONG_FORMAT,
            (SkinCodec.decode(root.toString()) as SkinCodec.DecodeResult.Failure).reason,
        )
        root.put("schema", SkinCodec.SCHEMA)
        root.getJSONObject("shell").put("background", "#GGGGGG")
        assertEquals(
            SkinCodec.Reason.BAD_COLOR,
            (SkinCodec.decode(root.toString()) as SkinCodec.DecodeResult.Failure).reason,
        )
    }

    @Test
    fun `decode rejects incomplete ansi and invalid texture`() {
        val skin = sample()
        val root = JSONObject(SkinCodec.encode(skin))
        val terminal = root.getJSONObject("terminal")
        val original = terminal.getJSONArray("ansi")
        val shorter = JSONArray()
        for (i in 0 until 15) shorter.put(original.get(i))
        terminal.put("ansi", shorter)
        assertEquals(
            SkinCodec.Reason.BAD_ANSI,
            (SkinCodec.decode(root.toString()) as SkinCodec.DecodeResult.Failure).reason,
        )

        val root2 = JSONObject(SkinCodec.encode(skin))
        root2.getJSONObject("texture").put("pattern", "unknown")
        assertEquals(
            SkinCodec.Reason.BAD_TEXTURE,
            (SkinCodec.decode(root2.toString()) as SkinCodec.DecodeResult.Failure).reason,
        )
    }

    @Test
    fun `decode clamps texture opacity and accepts v1 missing texture`() {
        val skin = sample()
        val root = JSONObject(SkinCodec.encode(skin))
        root.getJSONObject("texture").put("opacity", 5.0)
        val tooStrong = (SkinCodec.decode(root.toString()) as SkinCodec.DecodeResult.Success).skin
        assertEquals(SkinTextureSpec.MAX_OPACITY, tooStrong.texture.opacity)

        root.remove("texture")
        val legacy = (SkinCodec.decode(root.toString()) as SkinCodec.DecodeResult.Success).skin
        assertEquals(SkinTextureSpec.None, legacy.texture)
        assertTrue(legacy.terminal.ansiManual)
    }

    @Test
    fun `decode accepts legacy shell missing dialog colors and rejects bad dialog color`() {
        val root = JSONObject(SkinCodec.encode(sample()))
        val shell = root.getJSONObject("shell")
        listOf(
            "dialogContainer", "onDialog", "onDialogMuted", "dialogAction",
            "onDialogAction", "dialogCancel", "onDialogCancel", "dialogOutline",
        ).forEach { shell.remove(it) }
        val legacy = (SkinCodec.decode(root.toString()) as SkinCodec.DecodeResult.Success).skin
        assertEquals(legacy.shell.error, legacy.shell.dialogAction)
        assertTrue(
            "旧皮肤缺少对话框色时应派生出可读正文",
            SkinColor.contrast(legacy.shell.onDialog, legacy.shell.dialogContainer) >= 7.0,
        )
        assertTrue(
            "旧皮肤缺少对话框色时应派生出可读按钮文字",
            SkinColor.contrast(legacy.shell.onDialogAction, legacy.shell.dialogAction) >= 4.5,
        )

        val bad = JSONObject(SkinCodec.encode(sample()))
        bad.getJSONObject("shell").put("dialogContainer", "#GGGGGG")
        assertEquals(
            SkinCodec.Reason.BAD_COLOR,
            (SkinCodec.decode(bad.toString()) as SkinCodec.DecodeResult.Failure).reason,
        )
    }

    @Test
    fun `decode accepts numeric argb colors for hand edited files`() {
        val skin = sample()
        val root = JSONObject(SkinCodec.encode(skin))
        root.getJSONObject("shell").put("background", 0xFFF8FAFC.toLong())
        val decoded = (SkinCodec.decode(root.toString()) as SkinCodec.DecodeResult.Success).skin
        assertEquals(0xFFF8FAFC.toInt(), decoded.shell.background)
    }

    @Test
    fun `export filename removes reserved characters and keeps extension`() {
        val name = SkinCodec.exportFileName("My/Skin: \"night\"?")
        assertTrue(name.startsWith("zhengdao-skin-"))
        assertTrue(name.endsWith(".json"))
        assertFalse(name.any { it in "\\/:*?\"<>|" })
        assertEquals("zhengdao-skin-skin.json", SkinCodec.exportFileName("  /.  "))
    }
}