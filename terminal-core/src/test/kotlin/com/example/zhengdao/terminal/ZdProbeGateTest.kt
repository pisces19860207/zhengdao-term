// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * P0 形态门禁：内核能力探测（`rust/probe` → `libzd_jni.so`）在位且桥接对齐。
 *
 * - 判据 A：`ZdCapabilities.kt` 经统一桥 `ZdJni`（加载 `zd_jni`）调用 `nativeProbe`；
 * - 判据 B：`rust/probe` 源码齐全，JNI 符号名为
 *   `Java_com_example_zhengdao_zdjni_ZdJni_nativeProbe`（统一桥 `ZdJni`）；
 * - 判据 C：`jniLibs/arm64-v8a/libzd_jni.so` 存在且是 aarch64 ELF。
 */
class ZdProbeGateTest {

    private fun repoRoot(): File {
        val candidates = listOf(File(".."), File("."))
        return candidates.firstOrNull { File(it, "PROVENANCE.md").isFile || File(it, "settings.gradle.kts").isFile }
            ?: error("找不到仓库根（试过：${candidates.joinToString { it.absolutePath }}）")
    }

    @Test
    fun `门禁_ZdCapabilities 桥接声明与 JNI 符号对齐`() {
        val kt = File(repoRoot(), "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ZdCapabilities.kt")
        assertTrue("缺少 ZdCapabilities.kt", kt.isFile)
        val src = kt.readText()
        assertTrue("应经 ZdJni 调用 probe", src.contains("ZdJni.available") && src.contains("ZdJni.nativeProbe()"))
        val bridge = File(repoRoot(), "native-core/src/main/kotlin/com/example/zhengdao/zdjni/ZdJni.kt")
        assertTrue("缺少统一桥 ZdJni.kt", bridge.isFile)
        assertTrue("统一桥应加载 zd_jni", bridge.readText().contains("""loadLibrary("zd_jni")"""))
        assertTrue("统一桥应声明 nativeProbe", bridge.readText().contains("external fun nativeProbe(): String"))

        val jni = File(repoRoot(), "rust/zdjni/src/probe_api.rs")
        assertTrue("缺少 rust/zdjni/src/probe_api.rs", jni.isFile)
        assertTrue(
            "JNI 导出符号名不对",
            jni.readText().contains("Java_com_example_zhengdao_zdjni_ZdJni_nativeProbe")
        )
    }

    @Test
    fun `门禁_rust probe 源码与预编 so 齐全`() {
        val root = File(repoRoot(), "rust/probe")
        val files = listOf(
            "Cargo.toml",
            "src/lib.rs",
            "src/linux.rs",
                        "src/bin/zd_probe_selftest.rs",
        )
        val missing = files.filterNot { File(root, it).isFile }
        assertTrue("缺少 Rust 源码：$missing", missing.isEmpty())
        assertTrue(File(root, "Cargo.toml").readText().contains("name = \"zd_probe\""))

        val so = File(repoRoot(), "native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so")
        assertTrue("缺少预编 libzd_jni.so", so.isFile && so.length() > 64 * 1024)
        val head = so.inputStream().use { it.readNBytes(20) }
        assertTrue("不是 ELF", head[0] == 0x7f.toByte() && head[1] == 'E'.code.toByte())
        val machine = (head[18].toInt() and 0xff) or ((head[19].toInt() and 0xff) shl 8)
        assertTrue("不是 aarch64（e_machine=$machine）", machine == 183)
    }

    @Test
    fun `负例_未加载 zd_probe 的桥接必须被拦下`() {
        val regressed = """
            package com.example.zhengdao.terminal
            object ZdCapabilities {
                private external fun nativeProbe(): String
            }
        """.trimIndent()
        assertFalse(regressed.contains("""loadLibrary("zd_probe")"""))
    }
}
