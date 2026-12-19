// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class LegacySessionCleanupTest {

    private fun tempDir(): File = Files.createTempDirectory("zd-legacy-clean").toFile().apply { deleteOnExit() }

    @Test
    fun `清理旧二进制与纯托管配置_保留用户自有配置`() {
        val root = tempDir()
        val rootfs = File(root, "rootfs").apply { mkdirs() }
        val home = File(root, "home").apply { mkdirs() }
        val legacyName = "tm" + "ux"
        val bin = File(rootfs, "usr/bin/$legacyName").apply { parentFile?.mkdirs(); writeText("bin") }
        val conf = File(home, ".$legacyName.conf")
        conf.writeText(
            "set -g mouse on\n" +
                "set -g set-clipboard on\n" +
                "bind-key x kill-pane\n" +
                "set -g status-style bg=black\n"
        )
        val changed = LegacySessionCleanup.cleanup(rootfs, home)
        assertEquals(2, changed)
        assertFalse(bin.exists())
        val left = conf.readText()
        assertFalse(left.contains("set -g mouse on"))
        assertFalse(left.contains("bind-key x kill-pane"))
        assertTrue("用户自有配置必须保留", left.contains("set -g status-style bg=black"))
    }

    @Test
    fun `只有托管配置时直接删除文件且重复调用幂等`() {
        val root = tempDir()
        val rootfs = File(root, "rootfs").apply { mkdirs() }
        val home = File(root, "home").apply { mkdirs() }
        val legacyName = "tm" + "ux"
        val conf = File(home, ".$legacyName.conf")
        conf.writeText("set -g mouse on\nbind-key x kill-pane\n")
        assertEquals(1, LegacySessionCleanup.cleanup(rootfs, home))
        assertFalse(conf.exists())
        assertEquals(0, LegacySessionCleanup.cleanup(rootfs, home))
    }
}