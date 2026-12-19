// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * P0 去 tmux 门禁：生产代码 / 构建脚本 / 字符串资源里不得再出现 tmux 或 termux。
 *
 * 扫描范围仅限会进入安装包或构建产物的源码、脚本、资源与 CI 配置；测试、文档、许可证和
 * 历史台账不在范围内（许可证里的“已移除”声明与历史研究文档允许保留旧名称）。
 * 注释先剥掉再匹配，避免普通说明文字误报；代码、字符串字面量、资源文本和脚本命令照常检查。
 */
class LegacyManagerGrepGateTest {

    private val forbidden = Regex("(?i)tmux|termux")

    private fun repoRoot(): File {
        var cur: File? = File("").absoluteFile
        while (cur != null) {
            if (File(cur, "settings.gradle.kts").isFile && File(cur, ".github/workflows/ci.yml").isFile) return cur
            cur = cur.parentFile
        }
        error("找不到仓库根目录")
    }

    private fun stripComments(text: String, kind: Kind): String {
        var s = text
        when (kind) {
            Kind.MARKUP -> s = s.replace(Regex("(?s)<!--.*?-->"), "")
            Kind.SHA -> s = s.lineSequence().filterNot { it.trimStart().startsWith("#") }.joinToString("\n")
            Kind.C_STYLE -> {
                s = s.replace(Regex("(?s)/\\*.*?\\*/"), "")
                s = s.replace(Regex("(?m)//.*$"), "")
            }
        }
        return s
    }

    private enum class Kind { C_STYLE, SHA, MARKUP }

    private fun kindOf(name: String): Kind = when {
        name.endsWith(".sh") || name.endsWith(".yml") || name.endsWith(".yaml") -> Kind.SHA
        name.endsWith(".xml") -> Kind.MARKUP
        else -> Kind.C_STYLE
    }

    @Test
    fun `生产代码与构建资源不得再出现旧会话管理器名称`() {
        val root = repoRoot()
        val roots = listOf(
            "app/src/main",
            "terminal-core/src/main",
            "core/src/main",
            "native-core/src/main",
            "rust",
            "rootfs",
            ".github/workflows",
        )
        val exts = setOf("kt", "java", "rs", "c", "h", "sh", "xml", "yml", "yaml", "properties")
        val hits = mutableListOf<String>()
        for (rel in roots) {
            val dir = File(root, rel)
            if (!dir.isDirectory) continue
            dir.walkTopDown()
                .onEnter { it.name !in setOf("build", "target", ".gradle", "node_modules") }
                .filter { it.isFile && it.extension.lowercase() in exts }
                .forEach { f ->
                    val kind = kindOf(f.name)
                    val text = stripComments(f.readText(), kind)
                    text.lineSequence().forEachIndexed { i, line ->
                        if (forbidden.containsMatchIn(line)) {
                            hits += "${f.relativeTo(root).path}:${i + 1}: ${line.trim()}"
                        }
                    }
                }
        }
        assertTrue(
            "P0 去 tmux 门禁失败：以下生产代码/脚本/资源仍引用 tmux/termux：\n" + hits.joinToString("\n"),
            hits.isEmpty(),
        )
    }
}