// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AcpNativeEventTest {

    @Test
    fun parsesMessageChunkAndToolCallWithFullColumns() {
        val chunk = AcpNative.parseEvent("chunk\t你好\\n世界")
        assertEquals(AcpNative.Event.MessageChunk("你好\n世界"), chunk)

        val tool = AcpNative.parseEvent(
            "tool\tt1\t读取文件\tpending\tread\t/root/a.rs\u001f3\u001e/root/b.rs\u001f\t" +
                "{\"cmd\":\"ls\"}\t{\"ok\":true}\ttext\u001fhi\u001ediff\u001fa.rs\u001fx\u001fy",
        ) as AcpNative.Event.ToolCall
        assertEquals("t1", tool.id)
        assertEquals("读取文件", tool.title)
        assertEquals("pending", tool.status)
        assertEquals("read", tool.kind)
        assertEquals(2, tool.locations.size)
        assertEquals("/root/a.rs", tool.locations[0].path)
        assertEquals(3, tool.locations[0].line)
        assertNull(tool.locations[1].line)
        assertEquals("{\"cmd\":\"ls\"}", tool.rawInput)
        assertEquals("{\"ok\":true}", tool.rawOutput)
        assertEquals(2, tool.content.size)
        assertEquals(AcpNative.ContentItem.Text("hi"), tool.content[0])
        assertEquals(AcpNative.ContentItem.Diff("a.rs", "x", "y"), tool.content[1])
    }

    @Test
    fun parsesToolUpdatePartialFieldsAndMediaItem() {
        val update = AcpNative.parseEvent("tool_update\tt1\t\tcompleted\t\t\t\t\t") as AcpNative.Event.ToolUpdate
        assertEquals("t1", update.id)
        assertEquals("completed", update.status)
        assertTrue(update.content.isEmpty())

        val media = AcpNative.parseEvent("media\timage\u001fm1\u001fimage/png\u001ffile:///root/a.png\u001f123")
        assertEquals(
            AcpNative.Event.Media(AcpNative.ContentItem.Image("m1", "image/png", "file:///root/a.png", 123)),
            media,
        )
        val link = AcpNative.parseEvent(
            "media\tresource_link\u001fdoc.docx\u001ffile:///root/doc.docx\u001fa/b\u001f说明\u001f456",
        ) as AcpNative.Event.Media
        assertEquals(
            AcpNative.ContentItem.ResourceLink("doc.docx", "file:///root/doc.docx", "a/b", "说明", 456),
            link.item,
        )
    }

    @Test
    fun parsesInitAuthMethodsWithUrlAndPromptCapabilities() {
        val raw = "init\tMock\t1\toauth\u001fOAuth\u001f浏览器登录\u001fhttps://example.com/auth\t1\t0\t1"
        val ev = AcpNative.parseEvent(raw)
        assertTrue(ev is AcpNative.Event.Init)
        ev as AcpNative.Event.Init
        assertEquals("Mock", ev.agentName)
        assertEquals(1, ev.authMethods.size)
        assertEquals("oauth", ev.authMethods[0].id)
        assertEquals("https://example.com/auth", ev.authMethods[0].url)
        assertTrue(ev.promptImage)
        assertFalse(ev.promptAudio)
        assertTrue(ev.promptEmbeddedContext)
    }

    @Test
    fun parsesPlanCommandsModesAndConfig() {
        val plan = AcpNative.parseEvent(
            "plan\t读代码\u001fhigh\u001fin_progress\u001e改代码\u001fmedium\u001fpending",
        ) as AcpNative.Event.Plan
        assertEquals(2, plan.entries.size)
        assertEquals("读代码", plan.entries[0].content)
        assertEquals("in_progress", plan.entries[0].status)

        val cmds = AcpNative.parseEvent(
            "commands\tcompact\u001f压缩上下文\u001f可选说明",
        ) as AcpNative.Event.Commands
        assertEquals("compact", cmds.commands[0].name)

        val modes = AcpNative.parseEvent(
            "modes\tcode\tcode\u001f编码\u001f写代码\u001eplan\u001f规划\u001f只读",
        ) as AcpNative.Event.Modes
        assertEquals("code", modes.currentModeId)
        assertEquals(2, modes.modes.size)
        assertEquals("规划", modes.modes[1].name)

        assertEquals(AcpNative.Event.ModeCurrent("plan"), AcpNative.parseEvent("mode_current\tplan"))
        assertEquals(AcpNative.Event.ConfigClear(), AcpNative.parseEvent("config_clear"))
        val item = AcpNative.parseEvent(
            "config_item\tmodel\t模型\t选择模型\tmodel\tgpt-5\tgpt-5\u001fGPT-5\u001f默认",
        ) as AcpNative.Event.ConfigItem
        assertEquals("model", item.option.id)
        assertEquals("gpt-5", item.option.currentValue)
        assertEquals("GPT-5", item.option.choices[0].name)
        assertEquals(AcpNative.Event.ConfigValue("model", "gpt-5"), AcpNative.parseEvent("config_value\tmodel\tgpt-5"))
    }

    @Test
    fun parsesPermissionOptionsAndEscapedText() {
        val raw = "perm\t7\tt1\t写入\\t文件\tedit\tallow\u001f允许\u001fallow_once\u001eden y\u001f拒绝\u001freject_once"
        val ev = AcpNative.parseEvent(raw) as AcpNative.Event.PermissionRequest
        assertEquals("7", ev.requestId)
        assertEquals("写入\t文件", ev.title)
        assertEquals("edit", ev.kind)
        assertEquals(2, ev.options.size)
        assertEquals("allow", ev.options[0].optionId)
        assertEquals("拒绝", ev.options[1].name)
    }

    @Test
    fun parsesExitAndWaitIsIgnoredByPoll() {
        assertEquals(AcpNative.Event.Exited(3), AcpNative.parseEvent("exit\t3"))
        assertEquals(AcpNative.Event.Done("cancelled"), AcpNative.parseEvent("done\tcancelled"))
        assertNull(AcpNative.parseEvent("wait"))
    }

    @Test
    fun encodesPromptAttachmentsAsTsvWithSanitizedFields() {
        val raw = AcpNative.encodeAttachments(
            listOf(
                AcpNative.PromptAttachment("image", "/root/a.png", "a\tb.png", "image/png", 10),
                AcpNative.PromptAttachment("file", "/workspace/doc.docx", "doc.docx", "application/msword", 20),
            ),
        )
        assertEquals(
            "image\t/root/a.png\ta b.png\timage/png\t10\nfile\t/workspace/doc.docx\tdoc.docx\tapplication/msword\t20",
            raw,
        )
    }
}