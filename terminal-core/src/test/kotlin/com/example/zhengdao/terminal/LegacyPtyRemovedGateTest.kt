// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * 2027-01-02 会话引擎切割门禁：内核 PTY（`zd_pty` / `zd_session`）与 proot 会话回退已从
 * 生产 `libzd_jni.so` 切离，终端会话只走 Rust 虚径（`zd_sv`）+ 虚席（`zd_vseat`）。
 *
 * 钉住四件事，防回潮：
 * - A：统一桥 `ZdJni` 只加载 `zd_jni`，且不再声明 PTY 5 个外部方法；
 * - B：`:terminal-core` 不再有 CMake / `externalNativeBuild` / `ndkVersion`，`src/main/cpp` 已删；
 * - C：`libzd_jni.so` 存在且是 aarch64 ELF，`libtermux.so` 不存在；
 * - D：`rust/zdjni` 不再依赖 `zd_pty`/`zd_session`、不再编译 `legacy-pty` 特性，
 *      `pty_api.rs` 与 Kotlin `ZdPtyJni.kt` 已删除，预编 `libzd_jni.so` 不再导出 PTY 符号。
 */
class LegacyPtyRemovedGateTest {

    private fun repoRoot(): File {
        val candidates = listOf(File(".."), File("."))
        return candidates.firstOrNull { File(it, "PROVENANCE.md").isFile || File(it, "settings.gradle.kts").isFile }
            ?: error("找不到仓库根（试过：${candidates.joinToString { it.absolutePath }}）")
    }

    private fun moduleRoot(): File = File(repoRoot(), "terminal-core")

    private fun read(rel: String): String = File(moduleRoot(), rel).readText()

    /** 去注释（KDoc 里提到旧名字不算违例）。 */
    private fun stripped(src: String): String = src
        .replace(Regex("(?s)/\\*.*?\\*/"), "")
        .replace(Regex("(?m)//.*$"), "")

    private fun jniLoadsZdJniOnly(src: String): Boolean {
        val s = stripped(src)
        return s.contains("""loadLibrary("zd_jni")""") &&
            !s.contains("""loadLibrary("termux")""") &&
            !s.contains("""loadLibrary("zd_pty")""")
    }

    private fun noNativeBuildLeftover(gradle: String): Boolean {
        val s = stripped(gradle)
        return !s.contains("externalNativeBuild") && !s.contains("ndkVersion") && !s.contains("cmake")
    }

    private val ptyExports = listOf(
        "Java_com_example_zhengdao_zdjni_ZdJni_createSubprocess",
        "Java_com_example_zhengdao_zdjni_ZdJni_setPtyWindowSize",
        "Java_com_example_zhengdao_zdjni_ZdJni_setPtyUTF8Mode",
        "Java_com_example_zhengdao_zdjni_ZdJni_waitFor",
        "Java_com_example_zhengdao_zdjni_ZdJni_close",
    )

    @Test
    fun `门禁_JNI 只加载统一桥 zd_jni 且不再声明旧 PTY 方法`() {
        val src = File(repoRoot(), "native-core/src/main/kotlin/com/example/zhengdao/zdjni/ZdJni.kt").readText()
        assertTrue(jniLoadsZdJniOnly(src))
        val s = stripped(src)
        for (name in listOf("createSubprocess", "setPtyWindowSize", "setPtyUTF8Mode", "waitFor")) {
            assertFalse("ZdJni 不应再声明旧 PTY 方法：$name", s.contains("fun $name("))
        }
        assertFalse(
            "ZdPtyJni.kt 应已删除",
            File(moduleRoot(), "src/main/kotlin/com/example/zhengdao/zd/terminal/ZdPtyJni.kt").exists(),
        )
    }

    @Test
    fun `门禁_terminal-core 构建脚本无 CMake 残留`() {
        val gradle = read("build.gradle.kts")
        assertTrue("仍有 externalNativeBuild / ndkVersion / cmake 残留（剥注释后命中）", noNativeBuildLeftover(gradle))
        val s = stripped(gradle)
        val debugBlock = Regex("""getByName\("debug"\)\s*\{([^}]*)\}""").find(s)?.groupValues?.get(1) ?: ""
        assertTrue(
            "debug 必须走虚席（VSEAT_PROD=true）",
            debugBlock.contains(""""VSEAT_PROD", "true""""),
        )
    }

    @Test
    fun `门禁_src main cpp 与旧 termux 库已移除`() {
        val cpp = File(moduleRoot(), "src/main/cpp")
        assertFalse("terminal-core/src/main/cpp 应已删除", cpp.exists())
        val jniLibs = File(moduleRoot(), "src/main/jniLibs/arm64-v8a")
        val left = jniLibs.listFiles().orEmpty().filter { it.name == "libtermux.so" }
        assertTrue("jniLibs 里仍有旧产物：${left.map { it.name }}", left.isEmpty())
    }

    @Test
    fun `门禁_libzd_jni_so 存在且为 aarch64 ELF 且不含旧 PTY 导出`() {
        val so = File(repoRoot(), "native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so")
        assertTrue("缺少预编的 libzd_jni.so", so.isFile && so.length() > 64 * 1024)
        val bytes = so.readBytes()
        val head = bytes.copyOfRange(0, 20)
        assertTrue(
            "不是 ELF：魔数不符",
            head[0] == 0x7f.toByte() && head[1] == 'E'.code.toByte() &&
                head[2] == 'L'.code.toByte() && head[3] == 'F'.code.toByte(),
        )
        val machine = (head[18].toInt() and 0xff) or ((head[19].toInt() and 0xff) shl 8)
        assertTrue("该 .so 不是 aarch64（e_machine=$machine）", machine == 183)
        val text = String(bytes, Charsets.ISO_8859_1)
        val found = ptyExports.filter { text.contains(it) }
        assertTrue("生产 libzd_jni.so 仍导出旧 PTY 符号：$found", found.isEmpty())
    }

    @Test
    fun `门禁_zdjni 已移除内核 PTY 依赖与 legacy-pty 特性`() {
        // TOML 注释里可记录“已切离 zd_pty / zd_session”的说明，门禁只看有效配置行。
        val cargo = File(repoRoot(), "rust/zdjni/Cargo.toml").readText()
            .lines().filterNot { it.trimStart().startsWith("#") }.joinToString("\n")
        assertFalse("Cargo.toml 不应再含 legacy-pty", cargo.contains("legacy-pty"))
        assertFalse("Cargo.toml 不应再依赖 zd_pty", cargo.contains("zd_pty"))
        assertFalse("Cargo.toml 不应再依赖 zd_session", cargo.contains("zd_session"))
        assertFalse(
            "rust/zdjni/src/pty_api.rs 应已删除",
            File(repoRoot(), "rust/zdjni/src/pty_api.rs").exists(),
        )
        val tsv = File(repoRoot(), "tools/jni-bridge.tsv").readText()
        val ptyRows = tsv.lines().filter { it.contains("pty_api.rs") || it.endsWith("\tpty") }
        assertTrue("JNI 桥清单仍有 PTY 条目：$ptyRows", ptyRows.isEmpty())
    }

    @Test
    fun `负例_加载旧库名必须不过判据A`() {
        val regressed = """
            package com.example.zhengdao.zd.terminal;
            final class JNI {
                static { System.loadLibrary("termux"); }
            }
        """.trimIndent()
        assertFalse(jniLoadsZdJniOnly(regressed))
    }

    @Test
    fun `负例_残留 externalNativeBuild 必须不过判据B`() {
        val regressed = """
            android {
                externalNativeBuild { cmake { path = file("CMakeLists.txt") } }
            }
        """.trimIndent()
        assertFalse(noNativeBuildLeftover(regressed))
    }
}
