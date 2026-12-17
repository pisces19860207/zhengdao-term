// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * P2/P5 形态门禁：Rust 终端仿真核心（crate `zd_vt` → 统一桥 `libzd_jni.so`）已接入运行时。
 *
 * 判据：
 * - A：`rust/vt` 源码模块齐全、包名 `zd_vt`、纯 `rlib`；
 * - B：预编 `native-core/.../libzd_jni.so` 存在且为 aarch64 ELF；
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
    fun `门禁_rust vt 源码模块齐全`() {
        val root = File(repoRoot(), "rust/vt")
        val files = listOf(
            "Cargo.toml",
            "src/lib.rs",
            "src/parser.rs",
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
        assertTrue("缺少 zd_vt 源码：$missing", missing.isEmpty())
        val cargo = File(root, "Cargo.toml").readText()
        assertTrue("Cargo.toml 包名应为 zd_vt", cargo.contains("name = \"zd_vt\""))
        assertTrue("JNI 已统一收口到 zdjni，vt 应为纯 rlib", cargo.contains("\"rlib\""))
        assertFalse("旧 zd_term 遗留目录应已删除", File(repoRoot(), "rust/term").exists())
    }

    @Test
    fun `门禁_libzd_jni_so 存在且为 aarch64 ELF`() {
        val so = File(repoRoot(), "native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so")
        assertTrue("缺少预编 libzd_jni.so", so.isFile && so.length() > 64 * 1024)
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
        assertTrue(bridge.contains("ZdJni.nativeNew("))
        assertTrue(bridge.contains("ZdJni.nativeGetRowText("))
        val jniBridge = read("native-core/src/main/kotlin/com/example/zhengdao/zdjni/ZdJni.kt")
        assertTrue(jniBridge.contains("""loadLibrary("zd_jni")"""))
        assertTrue(jniBridge.contains("external fun nativeGetRowText("))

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
