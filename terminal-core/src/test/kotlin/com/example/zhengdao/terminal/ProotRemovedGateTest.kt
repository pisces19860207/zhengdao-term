// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.security.MessageDigest

/**
 * 2027-01-02 会话引擎彻底切割门禁：APK 不再包含 proot 与内核 PTY。
 *
 * - 判据 A：`libzd_proot.so` / 旧 Termux proot 四件套均已从生产与 QA jniLibs 移除；
 * - 判据 B：生产/QA 只保留虚径启动器 `libzd_sv_launch.so`，`VseatBinaries.PINNED` 与其
 *   SHA-256 一致；
 * - 判据 C：`ProotBinaries.kt` / `ProotExec.kt` / `ProotExecNative.kt` 已删除，Kotlin 生产
 *   源码不再引用旧 proot 执行器或 `libzd_proot.so`；
 * - 判据 D：JNI 桥改为 `guestExecStart/Cancel/Release`（无 `prootExec*`），构建脚本不再
 *   编译/安装 `libzd_proot.so`，打包器防御式排除旧库。
 */
class ProotRemovedGateTest {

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

    private fun stripped(src: String): String = src
        .replace(Regex("(?s)/\\*.*?\\*/"), "")
        .replace(Regex("(?m)//.*$"), "")

    @Test
    fun `门禁_proot 与旧四件套预编库已从 jniLibs 移除`() {
        val dirs = listOf(
            "terminal-core/src/main/jniLibs/arm64-v8a",
            "terminal-core/src/vseatqa/jniLibs/arm64-v8a",
        )
        val banned = setOf(
            "libzd_proot.so",
            "libproot.so",
            "libproot-loader.so",
            "libtalloc.so",
            "libandroid-shmem.so",
        )
        for (rel in dirs) {
            val left = File(repoRoot(), rel).listFiles().orEmpty().map { it.name }.filter { it in banned }
            assertTrue("$rel 仍有禁止打包的 proot 产物：$left", left.isEmpty())
        }
        val appGradle = File(repoRoot(), "app/build.gradle.kts").readText()
        assertTrue(
            "app packaging 应防御式排除 libzd_proot.so",
            appGradle.contains("excludes += \"**/libzd_proot.so\""),
        )
    }

    @Test
    fun `门禁_虚径启动器存在且与 VseatBinaries PINNED 哈希一致`() {
        val main = File(
            repoRoot(),
            "terminal-core/src/main/jniLibs/arm64-v8a/libzd_sv_launch.so",
        )
        val qa = File(
            repoRoot(),
            "terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so",
        )
        for ((label, so) in listOf("main" to main, "vseatqa" to qa)) {
            assertTrue("缺少 $label libzd_sv_launch.so", so.isFile && so.length() > 64 * 1024)
            val head = so.inputStream().use { it.readNBytes(20) }
            assertTrue("$label libzd_sv_launch.so 不是 ELF", head[0] == 0x7f.toByte() && head[1] == 'E'.code.toByte())
            val machine = (head[18].toInt() and 0xff) or ((head[19].toInt() and 0xff) shl 8)
            assertTrue("$label 应为 aarch64 ELF（e_machine=$machine）", machine == 183)
        }
        val binaries = File(
            repoRoot(),
            "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/VseatBinaries.kt",
        ).readText()
        assertTrue(
            "VseatBinaries 必须钉住 libzd_sv_launch.so 的 sha256",
            binaries.contains("\"libzd_sv_launch.so\" to \""),
        )
        assertTrue(
            "PINNED 里的 sha256 与生产 libzd_sv_launch.so 实际摘要不一致",
            binaries.contains(sha256(main)),
        )
        assertTrue(
            "PINNED 里的 sha256 与 QA libzd_sv_launch.so 实际摘要不一致",
            binaries.contains(sha256(qa)),
        )
    }

    @Test
    fun `门禁_旧 proot Kotlin 执行器与 Binaries 已删除且生产源码零引用`() {
        val removed = listOf(
            "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ProotBinaries.kt",
            "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ProotExec.kt",
            "native-core/src/main/kotlin/com/example/zhengdao/zdjni/ProotExecNative.kt",
        )
        for (rel in removed) {
            assertFalse("旧文件应已删除：$rel", File(repoRoot(), rel).exists())
        }
        val roots = listOf(
            "terminal-core/src/main/kotlin",
            "app/src/main/kotlin",
            "native-core/src/main/kotlin",
        )
        val needles = listOf(
            "ProotBinaries",
            "ProotExec",
            "ProotExecNative",
            "prootExecStart",
            "prootExecCancel",
            "prootExecRelease",
            "libzd_proot.so",
        )
        val hits = mutableListOf<String>()
        for (rel in roots) {
            File(repoRoot(), rel).walkTopDown().filter { it.isFile && it.extension == "kt" }.forEach { f ->
                val src = stripped(f.readText())
                for (n in needles) {
                    if (src.contains(n)) hits += "${f.relativeTo(repoRoot()).path}: $n"
                }
            }
        }
        assertTrue("Kotlin 生产源码仍有旧 proot 引用：$hits", hits.isEmpty())
        val launcher = File(
            repoRoot(),
            "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/ProotLauncher.kt",
        ).readText()
        assertFalse(
            "ProotLauncher 不应再组装 runtime.prepare_launch / proot 计划",
            stripped(launcher).contains("runtime.prepare_launch") ||
                stripped(launcher).contains("encodePayload("),
        )
        val session = File(
            repoRoot(),
            "terminal-core/src/main/kotlin/com/example/zhengdao/terminal/SessionManager.kt",
        ).readText()
        assertFalse(
            "SessionManager 不应再走 ProotLauncher.buildLaunchPlan 旧分支",
            stripped(session).contains("buildLaunchPlan(context)"),
        )
    }

    @Test
    fun `门禁_JNI 桥为 guestExec 且不含 prootExec`() {
        val kt = File(repoRoot(), "native-core/src/main/kotlin/com/example/zhengdao/zdjni/ZdJni.kt").readText()
        val s = stripped(kt)
        for (name in listOf("guestExecStart", "guestExecCancel", "guestExecRelease")) {
            assertTrue("ZdJni 缺少 $name", s.contains("fun $name("))
        }
        assertFalse("ZdJni 仍声明 prootExec 方法", s.contains("fun prootExec"))
        val tsv = File(repoRoot(), "tools/jni-bridge.tsv").readText()
        assertFalse("JNI 桥清单仍含 prootExec", tsv.contains("prootExec"))
        assertFalse(
            "guestexec_api.rs 缺失",
            !File(repoRoot(), "rust/zdjni/src/guestexec_api.rs").isFile,
        )
        assertFalse(
            "prootexec_api.rs 应已改名/删除",
            File(repoRoot(), "rust/zdjni/src/prootexec_api.rs").exists(),
        )
    }

    @Test
    fun `门禁_构建脚本与 CI 不再构建安装 libzd_proot_so`() {
        val build = File(repoRoot(), "rust/build-android.sh").readText()
        assertFalse("build-android.sh 不应再构建/安装 proot", build.contains("libzd_proot.so") || build.contains("rust/proot"))
        val ci = File(repoRoot(), ".github/workflows/ci.yml").readText()
        assertFalse("CI 不应再跑 proot 集成 job", ci.contains("proot-integration-arm64") || ci.contains("proot-integration-test.sh"))
        assertFalse("CI Rust 单测不应再跑 rust/proot", ci.contains("rust/proot"))
    }
}
