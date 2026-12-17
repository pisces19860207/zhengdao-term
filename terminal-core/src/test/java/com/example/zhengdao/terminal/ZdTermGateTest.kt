// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * P2 形态门禁：Rust 终端仿真核心（crate `zd_term`，`rust/term`）在位、模块齐全、测试随仓。
 * 行为契约由 Rust 侧 `cargo test` 验证；本门禁只防「文件被误删/改名」。
 */
class ZdTermGateTest {

    private fun repoRoot(): File {
        val candidates = listOf(File(".."), File("."))
        return candidates.firstOrNull { File(it, "PROVENANCE.md").isFile || File(it, "settings.gradle.kts").isFile }
            ?: error("找不到仓库根")
    }

    @Test
    fun `门禁_rust term 源码模块齐全`() {
        val root = File(repoRoot(), "rust/term")
        val files = listOf(
            "Cargo.toml",
            "src/lib.rs",
            "src/style.rs",
            "src/colors.rs",
            "src/wcwidth.rs",
            "src/wcwidth_tables.rs",
            "src/row.rs",
            "src/buffer.rs",
            "src/termcap.rs",
            "src/emulator.rs",
            "src/tests.rs",
        )
        val missing = files.filterNot { File(root, it).isFile }
        assertTrue("缺少 zd_term 源码：$missing", missing.isEmpty())
        assertTrue(
            "Cargo.toml 包名应为 zd_term",
            File(root, "Cargo.toml").readText().contains("name = \"zd_term\"")
        )
    }
}
