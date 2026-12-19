package com.example.zhengdao.term

import com.example.zhengdao.ui.AgentManifest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * AgentManifest.parse 的输入校验回归（2026-12-08）。
 *
 * 背景：id 来自清单文本（数据，不是常量），却被直接拼进
 * `Regex("\"id\"\\s*:\\s*\"$id\"[^\\}]*\\}")`。id 含正则元字符时：
 *  - 抛 PatternSyntaxException → cached() 的 try/catch 吞掉 → **整份清单静默回退出厂版**；
 *  - 或匹配到别的块，把 A 的字段安到 B 头上。
 * id 还被拼进 shell 命令（install-<id>.rc）与文件路径（AgentRepository.rcFile）。
 * npmPackage 则直接拼进宿主路径（installedVersion）。
 */
class AgentManifestIdGuardTest {

    private fun manifest(vararg entries: String): String =
        entries.joinToString(",\n", prefix = "{\"agents\":[", postfix = "]}") { it }

    private fun entry(
        id: String,
        name: String = "N",
        install: String = "echo i",
        extra: String = "",
    ) = """{"id":"$id","name":"$name","desc":"d","launchCmd":"$id","installCmd":"$install"$extra}"""

    @Test
    fun `正常 id 仍能解析`() {
        val out = AgentManifest.parse(manifest(entry("claude-code"), entry("codex")))
        assertEquals(listOf("claude-code", "codex"), out.map { it.id })
    }

    @Test
    fun `带正则元字符的 id 被丢弃而不是让整份清单炸掉`() {
        // 未加白名单前：'a(' 会让 Regex 抛 PatternSyntaxException → cached() 吞掉 → 返回 null，
        // 也就是下面这条健康条目**也一起消失**。
        val out = AgentManifest.parse(manifest(entry("a(b"), entry("codex")))
        assertEquals(listOf("codex"), out.map { it.id })
    }

    @Test
    fun `元字符 id 不会劫持别的条目`() {
        // `.*` 形态的 id 未加白名单前会让块锚点贪婪匹配到别的块。
        val out = AgentManifest.parse(manifest(entry(".*"), entry("codex")))
        assertEquals(listOf("codex"), out.map { it.id })
    }

    @Test
    fun `含 shell 元字符的 id 被拒绝`() {
        val out = AgentManifest.parse(manifest(entry("x;rm -rf /"), entry("codex")))
        assertEquals(listOf("codex"), out.map { it.id })
    }

    @Test
    fun `含路径分隔符逃逸的 id 被拒绝`() {
        val out = AgentManifest.parse(manifest(entry("../../etc"), entry("codex")))
        assertEquals(listOf("codex"), out.map { it.id })
    }

    @Test
    fun `npmPackage 里的路径穿越被丢弃`() {
        val out = AgentManifest.parse(
            manifest(entry("codex", extra = ",\"npmPackage\":\"../../../../etc/passwd\"")),
        )
        assertNull(out.single().npmPackage)
    }

    @Test
    fun `正常 npmPackage 保留`() {
        val out = AgentManifest.parse(
            manifest(entry("codex", extra = ",\"npmPackage\":\"@anthropic-ai/claude-code\"")),
        )
        assertEquals("@anthropic-ai/claude-code", out.single().npmPackage)
    }

    @Test
    fun `单条坏 id 不会让解析整体抛异常`() {
        // 直接对 parse 断言"不抛"——cached() 的 catch 会把异常变成 null，
        // 那正是最难排查的形态，所以在这里钉死。
        val out = AgentManifest.parse(manifest(entry("a("), entry("b["), entry("c*")))
        assertTrue(out.isEmpty())
    }

    @Test
    fun `apt 与 direct 渠道允许无 installCmd 并解析清单字段`() {
        val apt = """{"id":"ripgrep","name":"rg","desc":"d","launchCmd":"rg","channel":"apt","aptPackage":"ripgrep","version":"14.1.0","files":["/usr/bin/rg"],"configs":["/root/.config/rg"]}"""
        val direct = """{"id":"tool","name":"T","desc":"d","launchCmd":"tool","channel":"direct","version":"2.0","url":"https://example.com/tool.tar.gz","sha256":"${"a".repeat(64)}","entry":"/root/.local/bin/tool","installDir":"/root/.zhengdao/tool","files":["/root/.zhengdao/tool"]}"""
        val bad = """{"id":"evil","name":"E","desc":"d","launchCmd":"e","channel":"direct","url":"https://example.com/e.tar.gz","sha256":"${"b".repeat(64)}","installDir":"/root/../etc","files":["/root/../etc/passwd"]}"""
        val out = AgentManifest.parse(manifest(apt, direct, bad)).associateBy { it.id }
        val rg = out.getValue("ripgrep")
        assertEquals("apt", rg.channel)
        assertEquals("ripgrep", rg.aptPackage)
        assertEquals(listOf("/usr/bin/rg"), rg.files)
        assertEquals(listOf("/root/.config/rg"), rg.configs)
        assertEquals("", rg.installCmd)
        val tool = out.getValue("tool")
        assertEquals("direct", tool.channel)
        assertEquals("/root/.zhengdao/tool", tool.installDir)
        assertEquals("a".repeat(64), tool.sha256)
        val evil = out.getValue("evil")
        assertNull(evil.installDir)
        assertTrue(evil.files.isEmpty())
    }
}
