// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class WorkbenchRulesTest {

    @Test
    fun 回滚搜索_忽略大小写并按行号返回() {
        val text = "root@debian:~# ls\nREADME.md  app\nroot@debian:~# cat ReadMe.md\nhello\n"
        val hits = TerminalScrollbackSearch.search(text, "readme", 10)
        assertEquals(2, hits.size)
        assertEquals(2, hits[0].lineNo)
        assertEquals(3, hits[1].lineNo)
        assertTrue(TerminalScrollbackSearch.search(text, "  ").isEmpty())
        assertTrue(TerminalScrollbackSearch.search(text, "not-there").isEmpty())
    }

    @Test
    fun 回滚搜索_遵守条数上限() {
        val text = (1..30).joinToString("\n") { "match $it" }
        assertEquals(5, TerminalScrollbackSearch.search(text, "match", 5).size)
        assertEquals(0, TerminalScrollbackSearch.search(text, "match", 0).size)
    }

    @Test
    fun 进程快照解析_跳过残缺行并按原顺序() {
        val raw = "101\tpython3\t2048\t12\tpython3 -m http.server\n" +
            "broken line\n" +
            "202\tnode\t512\t0\tnode app.js"
        val rows = WorkbenchNative.parseRows(raw)
        assertEquals(2, rows.size)
        assertEquals("python3", rows[0].name)
        assertEquals(2048L, rows[0].rssKb)
        assertEquals(202, rows[1].pid)
        assertTrue(WorkbenchNative.parseRows("").isEmpty())
    }

    @Test
    fun 危险命令回退识别与Rust同语义() {
        assertEquals("rm_root", WorkbenchNative.commandRiskKotlin("rm -rf /"))
        assertEquals("rm_root", WorkbenchNative.commandRiskKotlin("rm -rf ~"))
        assertEquals("disk_write", WorkbenchNative.commandRiskKotlin("mkfs.ext4 /dev/sda1"))
        assertEquals("disk_write", WorkbenchNative.commandRiskKotlin("sudo mkfs.ext4 /dev/sda1"))
        assertEquals("disk_write", WorkbenchNative.commandRiskKotlin("dd if=/dev/zero of=/dev/sda"))
        assertEquals("shutdown", WorkbenchNative.commandRiskKotlin("reboot"))
        assertEquals("fork_bomb", WorkbenchNative.commandRiskKotlin(":(){ :|:& };:"))
        assertEquals("", WorkbenchNative.commandRiskKotlin("rm -rf /tmp/demo"))
        assertEquals("", WorkbenchNative.commandRiskKotlin("ls -la /"))
        assertEquals("", WorkbenchNative.commandRiskKotlin(""))
    }

    @Test
    fun 风险码都有用户可读提示() {
        listOf("rm_root", "disk_write", "chmod_root", "shutdown", "fork_bomb").forEach {
            assertFalse(WorkbenchNative.riskMessage(it).isNullOrBlank())
        }
        assertEquals(null, WorkbenchNative.riskMessage(""))
    }

    @Test
    fun 监听端口回退解析只认LISTEN() {
        val root = File(System.getProperty("java.io.tmpdir"), "zd_wb_net_${System.nanoTime()}")
        File(root, "net").mkdirs()
        File(root, "net/tcp").writeText(
            "  sl  local_address rem_address   st\n" +
                " 0: 0100007F:1F90 00000000:0000 0A 0000 0\n" +
                " 1: 0100007F:0CEA 0100007F:1F90 01 0000 0\n" +
                " 2: 00000000:0050 00000000:0000 0A 0000 0\n",
        )
        assertEquals(listOf(80, 8080), WorkbenchNative.listeningPortsKotlin(root))
        root.deleteRecursively()
    }
}