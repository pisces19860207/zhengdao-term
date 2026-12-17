// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * P2 形态门禁：Rust 终端仿真核心（crate `zd_term` → `libzd_term.so`）已接入运行时。
 *
 * 判据：
 * - A：`rust/term` 源码模块齐全（含 `jni_api.rs`）、包名 `zd_term`、cdylib；
 * - B：预编 `jniLibs/arm64-v8a/libzd_term.so` 存在且为 aarch64 ELF；
 * - C：`TerminalEmulator.java` 是原生薄包装（调 `ZdTermNative.nativeNew`，不再带旧 VT 状态机字段）；
 * - D：`TerminalBuffer`/`TerminalRow` 走行快照桥；`ZdTermNative.java` 声明了桥接方法。
 */
class ZdTermGateTest {

    private fun repoRoot(): File {
        val candidates = listOf(File(".."), File("."))
        return candidates.firstOrNull { File(it, "PROVENANCE.md").isFile || File(it, "settings.gradle.kts").isFile }
            ?: error("找不到仓库根")
    }

    private fun read(rel: String): String = File(repoRoot(), rel).readText()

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
            "src/jni_api.rs",
            "src/tests.rs",
        )
        val missing = files.filterNot { File(root, it).isFile }
        assertTrue("缺少 zd_term 源码：$missing", missing.isEmpty())
        val cargo = File(root, "Cargo.toml").readText()
        assertTrue("Cargo.toml 包名应为 zd_term", cargo.contains("name = \"zd_term\""))
        assertTrue("应产出 cdylib", cargo.contains("\"cdylib\""))
    }

    @Test
    fun `门禁_libzd_term_so 存在且为 aarch64 ELF`() {
        val so = File(repoRoot(), "terminal-core/src/main/jniLibs/arm64-v8a/libzd_term.so")
        assertTrue("缺少预编 libzd_term.so", so.isFile && so.length() > 64 * 1024)
        val head = so.inputStream().use { it.readNBytes(20) }
        assertTrue("不是 ELF", head[0] == 0x7f.toByte() && head[1] == 'E'.code.toByte())
        val machine = (head[18].toInt() and 0xff) or ((head[19].toInt() and 0xff) shl 8)
        assertTrue("不是 aarch64（e_machine=$machine）", machine == 183)
    }

    @Test
    fun `门禁_main 源集不再有 Java 文件且无 com termux 目录`() {
        val mainJava = File(repoRoot(), "terminal-core/src/main/kotlin")
        val javaFiles = mainJava.walkTopDown().filter { it.isFile && it.extension == "java" }.toList()
        assertTrue("仍有 Java 文件：${javaFiles.map { it.name }}", javaFiles.isEmpty())
        assertFalse("com/termux 目录应已删除", File(mainJava, "com/termux").exists())
        val appJava = File(repoRoot(), "app/src/main/kotlin")
            .walkTopDown().filter { it.isFile && it.extension == "java" }.toList()
        assertTrue("app 仍有 Java 文件：${appJava.map { it.name }}", appJava.isEmpty())
    }

    @Test
    fun `门禁_TerminalEmulator 已切到 ZdTermNative 且无旧状态机残留`() {
        val bridge = read("terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/ZdTermNative.kt")
        assertTrue(bridge.contains("""loadLibrary("zd_term")"""))
        assertTrue(bridge.contains("nativeNew("))
        assertTrue(bridge.contains("nativeGetRowText("))

        val emulator = read("terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/TerminalEmulator.kt")
        assertTrue(emulator.contains("ZdTermNative.nativeNew("))
        assertTrue(emulator.contains("ZdTermNative.nativeAppend("))
        assertFalse(
            "旧 Java VT 状态机字段不该留在 TerminalEmulator 里（应已移入 Rust）",
            emulator.contains("mEscapeState") || emulator.contains("mOSCOrDeviceControlArgs")
        )
        val buffer = read("terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/TerminalBuffer.kt")
        assertTrue(buffer.contains("getRowSnapshot("))
        assertTrue(buffer.contains("nativeGetSelectedText("))
        val row = read("terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/TerminalRow.kt")
        assertTrue(row.contains("fromNative("))
    }
}
