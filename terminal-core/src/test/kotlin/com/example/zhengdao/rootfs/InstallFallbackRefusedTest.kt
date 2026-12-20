// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

import com.example.zhengdao.SrcRoots
import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.testkit.TestAssume
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

/**
 * T1（2026-10-28）：**P1 去掉下载后那遍全量 sha ＋ P2 Rust 不可用时不静默回退**。
 *
 * 用户原话：「原先 rust 解压超级快，回退了超级慢」。旧行为是「Rust 不可用/失败 ⇒ 悄悄落回
 * commons-compress 慢路径」，代价有两条：用户端只看到"这次装得特别久"、一行解释都没有；
 * 而 Java 路径**根本不校验 sha256**，"回退成功"＝把一次校验过的安装悄悄换成一次没校验的安装。
 *
 * 本族测试分三层，因为三层能证的事不一样：
 * 1. **纯函数**（[RootfsInstaller.needsPreExtractVerify] / [RootfsInstaller.fallbackRefusedMessage]）
 *    —— 口径本身，任何机器都能跑，措辞逐字钉住；
 * 2. **行为** —— JVM 里 `libzd_jni.so` 天然加载不了，正好是 P2 的负例现场：
 *    证明它真的抛、真的一个条目都不落盘、真的不留半截 tmp 树；
 * 3. **源码门禁** —— 证明生产路径上再没有 `extractArchiveJava(` 这个调用点，
 *    且 `FALLBACK_REFUSED` 这个证据标记真的写在代码里（不是只写在交付报告里）。
 *
 * ⚠️ 第 2 层的前提是「Rust 不可用」。真机/仪器测试环境里它可能可用，那时用例按
 * [TestAssume] 的规矩记 **skipped**（并说清缺什么），不冒充通过。
 */
class InstallFallbackRefusedTest {

    // ── 1. 纯函数口径 ────────────────────────────────────────────────────────

    @Test
    fun `P1 口径：Rust 决定 pre-extract 校验策略`() {
        TestAssume.assume(CoreNative.isRustAvailable(), "需 Rust runtime.pre_extract_verify 可用")
        assertFalse(
            "Rust 可用时不该再整包哈希：解包流水线已对恰好被解压的字节做流式 sha256 对账",
            RootfsInstaller.needsPreExtractVerify(rustAvailable = true),
        )
        assertTrue(
            "Rust 不可用时调用方必须自己校验一遍（fail-closed）",
            RootfsInstaller.needsPreExtractVerify(rustAvailable = false),
        )
    }

    @Test
    fun `P1 口径：Rust 不可用时 pre-extract 校验 fail-closed`() {
        TestAssume.assume(!CoreNative.isRustAvailable(), "需验证 Rust 核心不可用时的 fail-closed 分支")
        assertTrue(
            "Rust 核心不可用时必须由调用方补校验，随后安装主路仍会拒绝回退",
            RootfsInstaller.needsPreExtractVerify(rustAvailable = false),
        )
    }

    @Test
    fun `P2 文案：拒绝回退时必须说清「没装成」、原因、以及下一步动作`() {
        val text = RootfsInstaller.fallbackRefusedMessage(
            why = "解包组件未加载：libzd_jni.so 不可用",
            hint = "重装 App 后再试",
        )
        assertTrue("要带上具体原因，否则用户与排障都不知道发生了什么：$text", text.contains("解包组件未加载"))
        assertTrue("要明说没装成，不能让人以为装好了：$text", text.contains("本次安装未生效"))
        assertTrue("要明说拒绝的是哪条路：$text", text.contains("已拒绝回退慢速 Java 解包路径"))
        assertTrue("要给出下一步动作：$text", text.contains("重装 App 后再试"))
    }

    @Test
    fun `P2 文案：不传提示时用默认的「重进 App 可再试」，整句逐字钉住`() {
        val why = "Rust 解包流水线失败：tar: 意外的文件结尾"
        val text = RootfsInstaller.fallbackRefusedMessage(why)
        assertEquals(
            "这句话是直接给用户看的（终端页横幅 / 安装失败弹窗），改措辞要过眼睛 ⇒ 逐字钉住",
            "环境解包失败（$why）：已拒绝回退慢速 Java 解包路径，本次安装未生效（重进 App 可再试）",
            text,
        )
    }

    // ── 2. 行为：JVM 里 Rust 天然不可用，正好是 P2 的负例现场 ─────────────────

    @Test
    fun `P2 行为：installInto 拒绝回退时不留半截 tmp 树，也不碰现有环境`() {
        TestAssume.assume(
            !CoreNative.isRustAvailable(),
            "本机 JVM 里 Rust 核心居然可用 ⇒「拒绝回退」的负例前提不成立",
        )
        val root = Files.createTempDirectory("zd-t1-install").toFile()
        try {
            val archive = File(root, "pkg.tar.zst").apply { writeText("不是真归档") }
            val rootfsDir = File(root, "rootfs")
            val tmpDir = File(root, RootfsInstaller.TMP_NAME)
            val trace = InstallTrace()

            val e = assertThrows(RootfsInstaller.InstallFailed::class.java) {
                RootfsInstaller.installInto(
                    rootfsDir = rootfsDir,
                    tmpDir = tmpDir,
                    archive = archive,
                    env = null,
                    archiveSha256 = null,
                    ensureSpace = {},
                    trace = trace,
                    onEntry = { },
                )
            }
            assertTrue(e.message ?: "", (e.message ?: "").contains("本次安装未生效"))
            assertFalse("R-07：失败路径必须清干净——半截 tmp 树既白占 1–2GB，又像「有环境」", tmpDir.exists())
            assertFalse("拒绝发生在解包之前 ⇒ 现有环境一个字节都不该被动", rootfsDir.exists())
            assertEquals("计时汇总里的解包路径没被写成 Java（T1 之后没有第二条路）", "", trace.extractionPath)
            assertEquals("一条都没解出来", 0L, trace.entries)
            assertEquals("一次哈希都没发生（拒绝在读归档之前）", 0, trace.hashPasses)
        } finally {
            root.deleteRecursively()
        }
    }

    // ── 3. 源码门禁 ─────────────────────────────────────────────────────────

    private val installerSrc =
        SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/RootfsInstaller.kt").readText()

    @Test
    fun `门禁：FALLBACK_REFUSED 真的写在代码里，并且落进 logcat 与 RunLog 两条通道`() {
        assertTrue(
            "证据标记要能在 logcat 里 grep 到",
            installerSrc.contains("const val FALLBACK_REFUSED = \"FALLBACK_REFUSED\""),
        )
        assertTrue(
            "release 包里 RunLog 不镜像进 logcat（N-4）⇒ 必须有一条 Log.e 才能被 adb 捞到",
            installerSrc.contains("Log.e(TAG, \"\$FALLBACK_REFUSED"),
        )
        assertTrue(
            "App 内「导出日志」那一份走 RunLog",
            installerSrc.contains("RunLog.log(\"\$FALLBACK_REFUSED"),
        )
    }

    @Test
    fun `门禁：安装路径只剩 Rust runtime 状态机，旧 Kotlin 解包入口已删除`() {
        assertTrue(
            "全量安装必须走 Rust runtime.rootfs_install_local",
            installerSrc.contains("runtime.rootfs_install_local") &&
                installerSrc.contains("CoreNative.opResult("),
        )
        assertFalse(
            "旧的 Kotlin extractArchive 包装必须在阶段 4 删除（解包/校验只有 Rust 一条路）",
            installerSrc.contains("internal fun extractArchive(") ||
                installerSrc.contains("fun extractArchive(") ||
                installerSrc.contains("extractArchiveJava("),
        )
        assertFalse(
            "旧 Kotlin 锁/换树包装已删除，互斥只在 Rust Gate",
            installerSrc.contains("withInstallLock(") ||
                installerSrc.contains("swapIntoPlace(") ||
                installerSrc.contains("swapLocked("),
        )
        assertTrue(
            "拒绝回退证据仍在：流水线失败经 refuseFallback 落 logcat + RunLog",
            installerSrc.contains("refuseFallback(") && installerSrc.contains("FALLBACK_REFUSED"),
        )
        assertFalse(
            "不再保留第二个伪路径入口（Runtime 统一只在 Rust）",
            installerSrc.contains("Rust 解包流水线失败："),
        )
    }

    @Test
    fun `门禁：Java 解包兜底（extractArchiveJava、openTar、commons-compress）已彻底删除`() {
        assertFalse(
            "做过 Rust 化的解包兜底不允许留在仓里（用户 2026-12 明确不做 Java tar 兜底）",
            installerSrc.contains("extractArchiveJava"),
        )
        assertFalse("openTar 已删除", installerSrc.contains("openTar"))
        assertFalse("commons-compress 已从 RootfsInstaller 移除", installerSrc.contains("org.apache.commons.compress"))
        val delta = SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/RootfsDelta.kt").readText()
        assertFalse("增量侧也不许再引 commons-compress", delta.contains("org.apache.commons.compress"))
        val buildCandidates = listOf(
            java.io.File("build.gradle.kts"),
            java.io.File("../terminal-core/build.gradle.kts"),
            java.io.File("terminal-core/build.gradle.kts"),
        )
        val build = buildCandidates.first { it.isFile }.readText()
        assertFalse("commons-compress 依赖已移除", build.contains("commons.compress"))
        assertFalse("commons-lang3 依赖已移除", build.contains("commons.lang3"))
    }

    @Test
    fun `门禁：增量补丁也走同一条 Rust 路（拒绝回退对补丁同样生效）`() {
        val delta = SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/RootfsDelta.kt").readText()
        assertTrue(
            "T13 阶段 3c：补丁全流程必须由 Rust runtime.rootfs_apply_delta 接管（基线/克隆/解包/删除/标记/换树）",
            delta.contains("runtime.rootfs_apply_delta") && delta.contains("CoreNative.opResult("),
        )
        assertFalse(
            "Kotlin 侧不得再保留自己的补丁落盘编排（解包/换树/写标记）",
            delta.contains("RootfsInstaller.extractArchive(") ||
                delta.contains("RootfsInstaller.swapLocked(") ||
                delta.contains("RootfsMarker.write("),
        )
        assertFalse(
            "增量路径不许自己绕一条 Java 解包出来",
            delta.contains("extractArchiveJava("),
        )
    }

    @Test
    fun `门禁：增量补丁已接入联网安装路径，失败后无缝回退全量`() {
        val delta = SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/RootfsDelta.kt").readText()
        assertTrue("RootfsDelta 需要提供 tryUpdateFromIndex 生产入口", delta.contains("fun tryUpdateFromIndex("))
        assertFalse("RootfsDelta 不应再是死代码", delta.contains("目前是死代码"))
        val appSrc = listOf(
            File("../app/src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt"),
            File("app/src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt"),
        ).firstOrNull { it.isFile }?.readText()
            ?: error("找不到 ComposeTerminalActivity.kt")
        assertTrue(
            "联网安装必须先尝试增量补丁",
            appSrc.contains("RootfsDelta.tryUpdateFromIndex("),
        )
        val deltaAt = appSrc.indexOf("RootfsDelta.tryUpdateFromIndex(")
        val fallbackAt = appSrc.indexOf("val expectedSha = allow.sha256", deltaAt)
        assertTrue("增量失败后必须继续走全量下载安装", fallbackAt > deltaAt)
        assertTrue("增量成功分支应直接结束安装线程", appSrc.contains("if (updated) {"))
    }

    @Test
    fun `门禁：T13 阶段 3c、3d 下载与增量补丁入口均接线 Rust 状态机`() {
        val delta = SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/RootfsDelta.kt").readText()
        val downloader = SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/RootfsDownloader.kt").readText()
        assertTrue(
            "增量补丁必须调用 runtime.rootfs_apply_delta，且通过 UI 镜像避免与 Rust 安装 Gate 重入",
            delta.contains("runtime.rootfs_apply_delta") && delta.contains("withUiInstallMirror("),
        )
        assertTrue(
            "下载编排必须调用 runtime.rootfs_ensure_archive，进度读取由 Rust runtime.rootfs_archive_progress 计算",
            downloader.contains("runtime.rootfs_ensure_archive") &&
                downloader.contains("runtime.rootfs_archive_progress"),
        )
        assertFalse(
            "Kotlin 不得再直接调用旧的单次 httpDownload 编排多轮/重试/SHA 逻辑",
            downloader.contains("CoreNative.httpDownload("),
        )
        assertFalse(
            "Kotlin 下载进度不得再自己扫 .part/分片文件",
            downloader.contains("SEGMENT_PARTS") || downloader.contains("part.name + \".s\$i\""),
        )
    }

    @Test
    fun `门禁：T13 阶段 4 清理边界——tmp 只由 Rust 清理，旧树删除不回退 Kotlin`() {
        val installer = SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/RootfsInstaller.kt").readText()
        assertFalse(
            "安装失败路径不得由 Kotlin 直接 deleteRecursively tmp（busy 时会误删另一安装/补丁的临时树）",
            installer.contains("tmpDir.deleteRecursively()"),
        )
        val oldTree = SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/OldTreeCleaner.kt").readText()
        assertFalse(
            "旧树递归删除必须只走 Rust CacheCleaner.deleteTreeCounted，不得保留 Kotlin walkFileTree 回退",
            oldTree.contains("Files.walkFileTree(") ||
                oldTree.contains("Files.deleteIfExists(") ||
                oldTree.contains("java.nio.file.Files"),
        )
        assertTrue(
            "OldTreeCleaner 删除底层仍调用 Rust 实现",
            oldTree.contains("CacheCleaner.deleteTreeCounted(root)"),
        )
    }

    @Test
    fun `门禁：T13 阶段 4 剩余三处策略已迁 Rust，Kotlin 只转发`() {
        val installer = SrcRoots.find("src/main/kotlin/com/example/zhengdao/rootfs/RootfsInstaller.kt").readText()
        assertTrue(
            "envForMarker 必须转发 Rust runtime.rootfs_marker_env",
            installer.contains("\"runtime.rootfs_marker_env\""),
        )
        assertTrue(
            "needsPreExtractVerify 必须转发 Rust runtime.pre_extract_verify",
            installer.contains("\"runtime.pre_extract_verify\""),
        )
        assertFalse(
            "Kotlin 不得再保留 envForReinstall 纯策略（重装沿用 env 由 Rust resolve_reinstall_env 负责）",
            installer.contains("fun envForReinstall("),
        )
        assertFalse(
            "envForMarker 不得在 Kotlin 本地比较 sha 字符串",
            installer.contains("equals(actualSha256.trim(), ignoreCase = true)"),
        )
        val actions = listOf(
            File("../app/src/main/kotlin/com/example/zhengdao/term/TermSettingsActions.kt"),
            File("app/src/main/kotlin/com/example/zhengdao/term/TermSettingsActions.kt"),
        ).firstOrNull { it.isFile }?.readText()
            ?: error("找不到 TermSettingsActions.kt")
        assertTrue(
            "重装沿用旧标记 env 必须经 RootfsInstaller.install 的 reuseReinstallEnv 标志进入 Rust",
            actions.contains("reuseReinstallEnv = true"),
        )
        assertFalse(
            "重装路径不得再构造 Kotlin envForReinstall 回调",
            actions.contains("envForReinstall"),
        )
    }
}
