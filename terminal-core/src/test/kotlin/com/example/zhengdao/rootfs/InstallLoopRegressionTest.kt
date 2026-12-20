package com.example.zhengdao.rootfs

import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.testkit.TestAssume
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/**
 * 「打开 App 就反复装环境、永远进不了 Debian」的回归测试（2026-12-08）。
 *
 * 症状链条：`promptInstallOnce` 只看标记在不在 ⇒ 标记不在就自动装 ⇒ 安装每次都拿不到
 * 校验值（`IndexTrust.gateForLocal` → `Deny`）⇒ 标记永远写不出来 ⇒ 下次启动再来一遍。
 *
 * 这里钉住三处修法：
 *  - (A) `remembered` 兜底必须能在**环境已被清掉**时取到（[RootfsMarker.rememberedArchiveSha]）；
 *  - (B) 主选校验值错的时候必须有备选可试（[RootfsCache.pickExpectedSha] 的 `alternates`）；
 *  - (C) 备选链的优先级与去重口径。
 */
class InstallLoopRegressionTest {

    @Before
    fun requireRust() {
        TestAssume.assume(
            CoreNative.isRustAvailable(),
            "标记读写/校验值候选链已迁到 Rust；JVM 单测需 libzd_jni.so，纯策略断言由 Rust host 测试覆盖",
        )
    }

    @get:Rule
    val tmp = TemporaryFolder()

    private val shaA = "a".repeat(64)
    private val shaB = "b".repeat(64)
    private val shaC = "c".repeat(64)

    // ── (A) 根外副本 ────────────────────────────────────────────────

    @Test
    fun `环境被清掉后 remembered 仍然拿得到`() {
        val files = tmp.newFolder("files")
        val rootfs = File(files, "rootfs").apply { mkdirs() }
        RootfsMarker.write(rootfs, "debian-13.7", null, archiveSha256 = shaA)
        RootfsMarker.writeLastArchiveSha(files, shaA)

        // 环境还在：两个落点一致
        assertEquals(shaA, RootfsMarker.rememberedArchiveSha(files))

        // 环境没了（唯一需要重装的场景）：标记跟着没了，但根外副本还在
        rootfs.deleteRecursively()
        assertNull("标记住在 rootfs 里，环境没了它必然一起没", RootfsMarker.installedArchiveSha256(rootfs))
        assertEquals("根外副本必须仍然可读，否则重装永远拿不到校验值", shaA, RootfsMarker.rememberedArchiveSha(files))
    }

    @Test
    fun `根外副本形态不对就当没有`() {
        val files = tmp.newFolder("files2")
        assertTrue(RootfsMarker.writeLastArchiveSha(files, shaA))
        assertEquals(shaA, RootfsMarker.readLastArchiveSha(files))

        // 短串 / 空 / null 一律不写、不认（宁可少一条，不可记一个假 sha）
        assertTrue("形态不对不该被接受", !RootfsMarker.writeLastArchiveSha(files, "deadbeef"))
        assertTrue(!RootfsMarker.writeLastArchiveSha(files, null))
        assertEquals("写失败不得破坏已有的正确值", shaA, RootfsMarker.readLastArchiveSha(files))
    }

    @Test
    fun `两个落点都没有时返回 null`() {
        val files = tmp.newFolder("files3")
        assertNull(RootfsMarker.rememberedArchiveSha(files))
    }

    // ── (B)(C) 备选链 ───────────────────────────────────────────────

    @Test
    fun `索引不可用时边车是主选、remembered 进备选`() {
        val choice = RootfsCache.pickExpectedSha(
            localName = "debian-13.7-base-arm64.tar.zst",
            localSize = 100L,
            indexUrl = null, // 离线：索引取不到
            indexSize = 0L,
            indexSha = null,
            sidecar = shaB,
            onlineSha = null,
            rememberedSha = shaA,
        )
        assertEquals("主选口径不变：边车优先于 remembered", shaB, choice.sha)
        assertEquals("本地 .sha256", choice.source)
        assertEquals(
            "边车错了必须还有 remembered 可试，否则安装被永久卡死",
            listOf(shaA to "上次装过的包"),
            choice.alternates,
        )
    }

    @Test
    fun `索引可用时索引是主选、边车与 remembered 都进备选`() {
        val choice = RootfsCache.pickExpectedSha(
            localName = "debian-13.7-base-arm64.tar.zst",
            localSize = 100L,
            indexUrl = "https://example.invalid/debian-13.7-base-arm64.tar.zst",
            indexSize = 100L,
            indexSha = shaC,
            sidecar = shaB,
            onlineSha = null,
            rememberedSha = shaA,
        )
        assertEquals(shaC, choice.sha)
        assertEquals("索引", choice.source)
        assertTrue("边车与索引不一致 ⇒ 标记为过期", choice.staleSidecar)
        assertEquals(
            listOf(shaB to "本地 .sha256", shaA to "上次装过的包"),
            choice.alternates,
        )
    }

    @Test
    fun `候选链去重且不因大小写重复`() {
        val choice = RootfsCache.pickExpectedSha(
            localName = "pkg.tar.zst",
            localSize = 10L,
            indexUrl = null,
            indexSize = 0L,
            indexSha = null,
            sidecar = shaA.uppercase(),
            onlineSha = null,
            rememberedSha = shaA, // 与边车同一个值（大小写不同）
        )
        assertEquals(shaA.uppercase(), choice.sha)
        assertTrue("同一个值不该在备选里再出现一次", choice.alternates.isEmpty())
    }

    @Test
    fun `一个来源都没有时仍然是无`() {
        val choice = RootfsCache.pickExpectedSha(
            localName = "pkg.tar.zst",
            localSize = 10L,
            indexUrl = null,
            indexSize = 0L,
            indexSha = null,
            sidecar = null,
            onlineSha = null,
            rememberedSha = null,
        )
        assertNull(choice.sha)
        assertEquals("无", choice.source)
        assertTrue(choice.alternates.isEmpty())
    }

    @Test
    fun `gateForLocal 把备选链透传出来且只放行形态正确的值`() {
        val gate = IndexTrust.gateForLocal(
            result = RootfsIndexFetcher.FetchResult.Unreachable,
            localName = "pkg.tar.zst",
            localSize = 10L,
            sidecar = shaB,
            remembered = shaA,
        )
        assertTrue(gate is InstallGate.Allow)
        gate as InstallGate.Allow
        assertEquals(shaB, gate.sha256)
        assertEquals(listOf(shaA to "上次装过的包"), gate.alternates)
    }
}
