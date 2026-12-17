// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.security.MessageDigest

/**
 * P3 形态门禁：自研 Clean-room Rust proot（`rust/proot` → `libzd_proot.so`）已接管启动链。
 *
 * - 判据 A：`rust/proot` 六个源码文件齐全，Cargo 包名 `zd_proot`；
 * - 判据 B：预编 `jniLibs/arm64-v8a/libzd_proot.so` 存在、为 aarch64 ELF，且
 *   `ProotBinaries.PINNED["libzd_proot.so"]` 与实际文件 SHA-256 一致（防漂移）；
 * - 判据 C：旧 Termux proot 四件套（libproot/libproot-loader/libtalloc/libandroid-shmem）
 *   已从 jniLibs 移除，启动链不再引用它们；
 * - 判据 D：`ProotLauncher` 走自研单二进制（无 ensureRuntimeLibs / loader 校验）。
 */
class ZdProotGateTest {

    private fun repoRoot(): File {
        val candidates = listOf(File(".."), File("."))
        return candidates.firstOrNull { File(it, "PROVENANCE.md").isFile || File(it, "settings.gradle.kts").isFile }
            ?: error("找不到仓库根")
    }

    private fun sha256(file: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                md.update(buf, 0, n)
            }
        }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    @Test
    fun `门禁_rust proot 源码模块齐全`() {
        val root = File(repoRoot(), "rust/proot")
        val files = listOf(
            "Cargo.toml",
            "src/lib.rs",
            "src/main.rs",
            "src/path.rs",
            "src/elf.rs",
            "src/loader.rs",
            "src/tracer.rs",
        )
        val missing = files.filterNot { File(root, it).isFile }
        assertTrue("缺少 zd_proot 源码：$missing", missing.isEmpty())
        val cargo = File(root, "Cargo.toml").readText()
        assertTrue("Cargo.toml 包名应为 zd_proot", cargo.contains("name = \"zd_proot\""))
        assertTrue("应产出可执行 zd_proot", cargo.contains("name = \"zd_proot\"\npath = \"src/main.rs\"") || cargo.contains("[[bin]]"))
    }

    @Test
    fun `门禁_libzd_proot_so 存在且与 PINNED 哈希一致`() {
        val so = File(repoRoot(), "terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so")
        assertTrue("缺少预编 libzd_proot.so", so.isFile && so.length() > 64 * 1024)
        val head = so.inputStream().use { it.readNBytes(20) }
        assertTrue("不是 ELF", head[0] == 0x7f.toByte() && head[1] == 'E'.code.toByte())
        val machine = (head[18].toInt() and 0xff) or ((head[19].toInt() and 0xff) shl 8)
        assertEquals("应为 aarch64 ELF", 183, machine)

        val binaries = File(
            repoRoot(),
            "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ProotBinaries.kt",
        ).readText()
        assertTrue("ProotBinaries 必须钉住 libzd_proot.so 的 sha256", binaries.contains("\"libzd_proot.so\" to \""))
        assertTrue(
            "PINNED 里的 sha256 与 libzd_proot.so 实际摘要不一致（改二进制后忘更新 PINNED？）",
            binaries.contains(sha256(so))
        )
    }

    @Test
    fun `门禁_旧 proot 四件套已移除`() {
        val dir = File(repoRoot(), "terminal-core/src/main/jniLibs/arm64-v8a")
        val stale = dir.listFiles().orEmpty().map { it.name }.filter {
            it == "libproot.so" || it == "libproot-loader.so" || it == "libtalloc.so" || it == "libandroid-shmem.so"
        }
        assertTrue("旧 proot 四件套仍在 jniLibs：$stale", stale.isEmpty())

        val launcher = File(
            repoRoot(),
            "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ProotLauncher.kt",
        ).readText()
        assertFalse("ProotLauncher 不该再引用 loaderSo/ensureRuntimeLibs", launcher.contains("loaderSo") || launcher.contains("ensureRuntimeLibs"))
        val rules = File(
            repoRoot(),
            "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ProotLaunchRules.kt",
        ).readText()
        assertFalse("env 表不该再含 PROOT_LOADER 项", rules.contains("\"PROOT_LOADER="))
        assertFalse("env 表不该再含 LD_LIBRARY_PATH 项（talloc/shmem 定位用）", rules.contains("\"LD_LIBRARY_PATH="))
    }
}
