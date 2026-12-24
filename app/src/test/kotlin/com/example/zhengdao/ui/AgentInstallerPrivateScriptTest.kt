// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.File
import java.nio.file.Files
import java.security.MessageDigest

/**
 * Agent 安装脚本私有副本的回归：执行副本必须以内存中下载文本的摘要为准，
 * 写临时文件校验后再原子改名，不能用共享存储文件当复制/校验来源。
 */
class AgentInstallerPrivateScriptTest {

    private fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    private fun tempDir(tag: String): File =
        Files.createTempDirectory("zd-agent-installer-$tag-").toFile()

    @Test
    fun `私有副本从内存文本写入并校验，成功后原子替换正式名`() {
        val dir = tempDir("ok")
        try {
            val text = "#!/bin/sh\necho safe\n"
            val dst = AgentInstaller.writePrivateScript(dir, "codex", text, ::sha256)
            assertTrue("正式脚本必须落盘", dst.isFile)
            assertEquals("落盘字节必须等于下载文本", text, dst.readText(Charsets.UTF_8))
            assertTrue(
                "校验后不能残留临时文件：${dir.list()?.toList()}",
                dir.listFiles().orEmpty().none { it.name.endsWith(".part") },
            )
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `落地字节与内存摘要不一致时失败且不覆盖旧脚本`() {
        val dir = tempDir("mismatch")
        try {
            val dst = File(dir, "codex-install.sh")
            dst.writeText("OLD", Charsets.UTF_8)
            var calls = 0
            try {
                AgentInstaller.writePrivateScript(dir, "codex", "NEW", {
                    calls += 1
                    if (calls == 1) "aa" else "bb"
                })
                fail("摘要不一致必须抛错")
            } catch (e: IllegalStateException) {
                assertTrue("错误应说明校验失败：${e.message}", e.message.orEmpty().contains("校验失败"))
            }
            assertEquals("失败时旧正式脚本必须保持原样", "OLD", dst.readText(Charsets.UTF_8))
            assertTrue(
                "失败后不能残留临时文件：${dir.list()?.toList()}",
                dir.listFiles().orEmpty().none { it.name.endsWith(".part") },
            )
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `安装入口不再把共享存储脚本当作私有副本来源`() {
        val roots = listOf(
            File("src/main/kotlin"),
            File("app/src/main/kotlin"),
            File("../app/src/main/kotlin"),
        )
        val src = roots.asSequence()
            .map { File(it, "com/example/zhengdao/ui/AgentInstaller.kt") }
            .firstOrNull { it.isFile }
            ?.readText()
            ?: fail("找不到 AgentInstaller.kt").let { "" }
        assertFalse("不得再按共享源文件哈希校验私有副本", src.contains("fingerprintOf(source)"))
        assertFalse("不得再从共享 script 文件复制私有副本", src.contains("copyToPrivateScripts("))
        assertTrue("私有副本应直接从内存文本写入", src.contains("writePrivateScripts(ctx, agent.id, it)"))
        assertTrue("应以内存文本 SHA-256 为基准", src.contains("CoreNative.sha256Hex"))
    }
}