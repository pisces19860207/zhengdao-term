// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.zd.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TerminalCommandLineTest {

    private val prompt = "root@zhengdao:~# "

    @Test
    fun `提取提示符后的普通命令行`() {
        val rows = listOf(
            "root@zhengdao:~# ls -la",
            "",
        )
        assertEquals("ls -la", TerminalCommandLine.extract(rows, cursorRow = 0, prompt = prompt))
    }

    @Test
    fun `提示符被补全重绘到新行后取最后一条`() {
        val rows = listOf(
            "root@zhengdao:~# xsh",
            "xshutdown  xshared",
            "root@zhengdao:~# xshutdown ",
            "",
        )
        assertEquals("xshutdown", TerminalCommandLine.extract(rows, cursorRow = 2, prompt = prompt))
    }

    @Test
    fun `方向键与 DEL 编辑后的屏幕文本就是当前命令`() {
        // 输入 xshutdown 后 Home + DEL → 屏幕只剩 shutdown；App 旧 inputLine 仍可能是 xshutdown。
        val rows = listOf("root@zhengdao:~# shutdown")
        assertEquals("shutdown", TerminalCommandLine.extract(rows, cursorRow = 0, prompt = prompt))
    }

    @Test
    fun `超长命令折行后连续拼接`() {
        val rows = listOf(
            "root@zhengdao:~# rm -rf /tmp/some-long-file-name",
            "and-more/child",
            "",
        )
        assertEquals(
            "rm -rf /tmp/some-long-file-nameand-more/child",
            TerminalCommandLine.extract(rows, cursorRow = 1, prompt = prompt),
        )
    }

    @Test
    fun `找不到提示符时返回 null 以退回本地缓冲`() {
        val rows = listOf("some TUI status line")
        assertNull(TerminalCommandLine.extract(rows, cursorRow = 0, prompt = prompt))
        assertNull(TerminalCommandLine.extract(rows, cursorRow = 0, prompt = null))
    }
}