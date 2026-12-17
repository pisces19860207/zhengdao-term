// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * P1/P5 形态门禁：PTY JNI 已由自研 Rust（`rust/pty` → 统一桥 `libzd_jni.so`）接管。
 *
 * 钉住四件事，防回潮：
 * - A：统一桥 `ZdJni` 只加载 `zd_jni`，不再出现 `loadLibrary("termux")` / `loadLibrary("zd_pty")`；
 * - B：`:terminal-core` 不再有 CMake / `externalNativeBuild` / `ndkVersion`，`src/main/cpp` 已删；
 * - C：`native-core/.../libzd_jni.so` 存在且是 aarch64 ELF，`libtermux.so` 不存在；
 * - D：`rust/pty/src` 五个源码文件齐全，统一桥 `rust/zdjni/src/pty_api.rs` 导出 5 个 `ZdJni_*` 符号
 *      （drop-in 契约：P4 迁包前 Kotlin 侧方法声明不改）。
 */
class ZdPtyGateTest {

    /** 仓库根：Gradle 单测 cwd 是模块目录（`terminal-core/`），也可能是仓根。 */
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

    // ── 判据纯函数 ──

    /** 判据 A：JNI.java 必须加载 zd_pty 且不再加载 termux。 */
    internal fun jniLoadsZdPtyOnly(src: String): Boolean {
        val s = stripped(src)
        return s.contains("""loadLibrary("zd_jni")""") && !s.contains("""loadLibrary("termux")""") && !s.contains("""loadLibrary("zd_pty")""")
    }

    /** 判据 B：构建脚本里不得再有 native 构建残留。 */
    internal fun noNativeBuildLeftover(gradle: String): Boolean {
        val s = stripped(gradle)
        return !s.contains("externalNativeBuild") && !s.contains("ndkVersion") && !s.contains("cmake")
    }

    // ── 正例（打真源码/真产物） ──

    @Test
    fun `门禁_JNI 只加载统一桥 zd_jni`() {
        val src = File(repoRoot(), "native-core/src/main/kotlin/com/example/zhengdao/zdjni/ZdJni.kt").readText()
        assertTrue(jniLoadsZdPtyOnly(src))
        val pty = read("src/main/kotlin/com/example/zhengdao/zd/terminal/ZdPtyJni.kt")
        assertTrue("ZdPtyJni 应转发到 ZdJni", pty.contains("ZdJni.createSubprocess("))
    }

    @Test
    fun `门禁_terminal-core 构建脚本无 CMake 残留`() {
        val gradle = read("build.gradle.kts")
        assertTrue("仍有 externalNativeBuild / ndkVersion / cmake 残留（剥注释后命中）", noNativeBuildLeftover(gradle))
    }

    @Test
    fun `门禁_src main cpp 已移除`() {
        val cpp = File(moduleRoot(), "src/main/cpp")
        assertFalse("terminal-core/src/main/cpp 应已删除", cpp.exists())
        val jniLibs = File(moduleRoot(), "src/main/jniLibs/arm64-v8a")
        val left = jniLibs.listFiles().orEmpty().filter {
            it.name == "libtermux.so"
        }
        assertTrue("jniLibs 里仍有旧产物：${left.map { it.name }}", left.isEmpty())
    }

    @Test
    fun `门禁_libzd_jni_so 存在且为 aarch64 ELF`() {
        val so = File(repoRoot(), "native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so")
        assertTrue("缺少预编的 libzd_jni.so", so.isFile && so.length() > 64 * 1024)
        val head = so.inputStream().use { it.readNBytes(20) }
        assertTrue("不是 ELF：魔数不符", head[0] == 0x7f.toByte() && head[1] == 'E'.code.toByte() &&
            head[2] == 'L'.code.toByte() && head[3] == 'F'.code.toByte())
        // e_machine 位于偏移 18（小端）：EM_AARCH64 = 183
        val machine = (head[18].toInt() and 0xff) or ((head[19].toInt() and 0xff) shl 8)
        assertTrue("该 .so 不是 aarch64（e_machine=$machine）", machine == 183)
    }

    @Test
    fun `门禁_rust pty 源码与导出符号齐全`() {
        val root = File(repoRoot(), "rust/pty")
        val files = listOf(
            "Cargo.toml",
            "src/lib.rs",
            "src/winsize.rs",
            "src/pty.rs",
                        "src/bin/zd_pty_selftest.rs",
        )
        val missing = files.filterNot { File(root, it).isFile }
        assertTrue("缺少 Rust 源码：$missing", missing.isEmpty())
        assertTrue("Cargo.toml 包名应为 zd_pty", File(root, "Cargo.toml").readText().contains("name = \"zd_pty\""))
        val jni = File(repoRoot(), "rust/zdjni/src/pty_api.rs").readText()
        val symbols = listOf(
            "Java_com_example_zhengdao_zdjni_ZdJni_createSubprocess",
            "Java_com_example_zhengdao_zdjni_ZdJni_setPtyWindowSize",
            "Java_com_example_zhengdao_zdjni_ZdJni_setPtyUTF8Mode",
            "Java_com_example_zhengdao_zdjni_ZdJni_waitFor",
            "Java_com_example_zhengdao_zdjni_ZdJni_close",
        )
        val absent = symbols.filterNot { jni.contains("fn $it") }
        assertTrue("zdjni/pty_api.rs 缺少导出符号：$absent", absent.isEmpty())
    }

    // ── 负例自证 ──

    @Test
    fun `负例一_加载旧库名必须不过判据A`() {
        val regressed = """
            package com.example.zhengdao.zd.terminal;
            final class JNI {
                static { System.loadLibrary("termux"); }
            }
        """.trimIndent()
        assertFalse(jniLoadsZdPtyOnly(regressed))
    }

    @Test
    fun `负例二_残留 externalNativeBuild 必须不过判据B`() {
        val regressed = """
            android {
                externalNativeBuild { cmake { path = file("CMakeLists.txt") } }
            }
        """.trimIndent()
        assertFalse(noNativeBuildLeftover(regressed))
    }
}
