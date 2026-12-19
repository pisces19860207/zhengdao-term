// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AcpNativeEventTest {

    @Test
    fun parsesMessageChunkAndToolCall() {
        val chunk = AcpNative.parseEvent("chunk\t你好\\n世界")
        assertEquals(AcpNative.Event.MessageChunk("你好\n世界"), chunk)

        val tool = AcpNative.parseEvent("tool\tt1\t读取文件\tpending\tread")
        assertEquals(AcpNative.Event.ToolCall("t1", "读取文件", "pending", "read"), tool)
    }

    @Test
    fun parsesInitAuthMethodsWithUrl() {
        val raw = "init\tMock\t1\toauth\u001fOAuth\u001f浏览器登录\u001fhttps://example.com/auth"
        val ev = AcpNative.parseEvent(raw)
        assertTrue(ev is AcpNative.Event.Init)
        ev as AcpNative.Event.Init
        assertEquals("Mock", ev.agentName)
        assertEquals(1, ev.authMethods.size)
        assertEquals("oauth", ev.authMethods[0].id)
        assertEquals("https://example.com/auth", ev.authMethods[0].url)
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
        assertEquals(null, AcpNative.parseEvent("wait"))
    }
}