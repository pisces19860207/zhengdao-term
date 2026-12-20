// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.testkit.TestAssume
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/**
 * 「检查环境更新」纯决策矩阵：
 * - 索引抓取失败四类都不得判成"有更新"（否则会 kill 会话并误触发重装）；
 * - env 相同 / 旧标记可凭 archive-sha256 证明是最新时不得重装；
 * - env 不同时只有命中 patch.from 才走增量，旧标记缺 env 必须标记 legacyMarker。
 */
class EnvUpdatePolicyTest {

    @Before
    fun requireRust() {
        TestAssume.assume(
            CoreNative.isRustAvailable(),
            "策略唯一真源已迁到 Rust runtime_policy.rs；JVM 单测需 libzd_jni.so，纯策略断言由 Rust host 测试覆盖",
        )
    }

    private val latestEnv = "64e5e26d4fbe48f3"
    private val oldEnv = "04c641b0f3ec4825"
    private val fullSha = "da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db"
    private val patchSha = "74585db384808d96ecd2982c9fb726ddf5db0cfe0d36fff2da53234ec5afb538"

    private fun index(
        env: String? = latestEnv,
        sha: String = fullSha,
        size: Long = 201_999_860L,
        patch: PatchRef? = PatchRef("f29b58512d083c96", "https://example.invalid/p.tar.zst", patchSha, 59_503_051L),
    ) = RootfsIndex(
        schema = 2,
        distro = "debian-13.8",
        version = "13.8",
        env = env,
        url = "https://example.invalid/debian-13.8-base-arm64.tar.zst",
        sha256 = sha,
        size = size,
        manifestUrl = null,
        patch = patch,
    )

    private fun ok(idx: RootfsIndex = index()) = RootfsIndexFetcher.FetchResult.Ok(idx, "test")

    private fun marker(env: String? = null, archiveSha: String? = fullSha) =
        RootfsMarker.Data("debian-13.8", env, "2026-12-18T20:49:18+08:00", archiveSha)

    @Test
    fun `四种索引失败一律判 Unavailable 且文案各不相同`() {
        val results = listOf(
            RootfsIndexFetcher.FetchResult.Unreachable,
            RootfsIndexFetcher.FetchResult.Unsigned("u"),
            RootfsIndexFetcher.FetchResult.BadSignature("s"),
            RootfsIndexFetcher.FetchResult.Malformed("m"),
        )
        val messages = results.map { r ->
            val d = EnvUpdatePolicy.decide(r, oldEnv, marker(env = oldEnv))
            assertTrue("预期 Unavailable，实际 $d", d is EnvUpdatePolicy.Decision.Unavailable)
            (d as EnvUpdatePolicy.Decision.Unavailable).message
        }
        assertEquals("四类失败的提示文案必须可区分", 4, messages.toSet().size)
    }

    @Test
    fun `索引 env 非法时判 Unavailable 不猜版本`() {
        listOf(null, "", "not-hex", "64e5e26d4fbe48f").forEach { bad ->
            val d = EnvUpdatePolicy.decide(ok(index(env = bad)), oldEnv, marker(env = oldEnv))
            assertTrue("env=$bad 应拒绝判断，实际 $d", d is EnvUpdatePolicy.Decision.Unavailable)
        }
    }

    @Test
    fun `已装 env 与索引相同忽略大小写判最新`() {
        val d = EnvUpdatePolicy.decide(ok(), latestEnv.uppercase(), marker(env = latestEnv))
        assertTrue(d is EnvUpdatePolicy.Decision.UpToDate)
        d as EnvUpdatePolicy.Decision.UpToDate
        assertEquals(latestEnv, d.env)
        assertEquals("debian-13.8", d.distro)
        assertNull("已有 env 不需要补写", d.backfillEnv)
    }

    @Test
    fun `旧标记缺 env 但 archive-sha256 与索引全量包一致时判最新并允许补写 env`() {
        val d = EnvUpdatePolicy.decide(ok(), null, marker(env = null, archiveSha = fullSha.uppercase()))
        assertTrue("同包必须判最新而不是重装，实际 $d", d is EnvUpdatePolicy.Decision.UpToDate)
        d as EnvUpdatePolicy.Decision.UpToDate
        assertEquals(latestEnv, d.backfillEnv)
    }

    @Test
    fun `旧标记缺 env 且无法证明同包时判 UpdateAvailable 并标 legacyMarker`() {
        val d = EnvUpdatePolicy.decide(ok(), null, marker(env = null, archiveSha = "b".repeat(64)))
        assertTrue(d is EnvUpdatePolicy.Decision.UpdateAvailable)
        d as EnvUpdatePolicy.Decision.UpdateAvailable
        assertTrue(d.legacyMarker)
        assertFalse("缺 env 不能直接走增量", d.canUseDelta)
        assertEquals(201_999_860L, d.fullSize)
    }

    @Test
    fun `env 不同且命中 patch_from 才判可走增量`() {
        val patch = PatchRef(
            from = oldEnv.uppercase(),
            url = "https://example.invalid/p.tar.zst",
            sha256 = patchSha,
            size = 59_503_051L,
        )
        val hit = EnvUpdatePolicy.decide(ok(index(patch = patch)), oldEnv, marker(env = oldEnv))
        assertTrue(hit is EnvUpdatePolicy.Decision.UpdateAvailable)
        hit as EnvUpdatePolicy.Decision.UpdateAvailable
        assertTrue(hit.canUseDelta)
        assertFalse(hit.legacyMarker)

        val miss = EnvUpdatePolicy.decide(ok(index(patch = patch)), "1111111111111111", marker(env = "1111111111111111"))
        assertTrue(miss is EnvUpdatePolicy.Decision.UpdateAvailable)
        assertFalse((miss as EnvUpdatePolicy.Decision.UpdateAvailable).canUseDelta)
    }

    @Test
    fun `patch 缺校验值或缺 url 时不得判可增量`() {
        val badPatches = listOf(
            PatchRef(oldEnv, "https://example.invalid/p.tar.zst", "", 1),
            PatchRef(oldEnv, "", patchSha, 1),
            PatchRef(oldEnv, "https://example.invalid/p.tar.zst", "xyz", 1),
        )
        badPatches.forEach { p ->
            val d = EnvUpdatePolicy.decide(ok(index(patch = p)), oldEnv, marker(env = oldEnv))
            d as EnvUpdatePolicy.Decision.UpdateAvailable
            assertFalse("坏补丁引用不得判增量: $p", d.canUseDelta)
        }
    }

    @Test
    fun `更新确认文案覆盖旧标记全量与增量回退三种情况`() {
        fun msg(env: String?, patch: PatchRef?) = EnvUpdatePolicy.dialogMessage(
            EnvUpdatePolicy.decide(
                ok(index(patch = patch)),
                env,
                marker(env = env, archiveSha = if (env == null) "b".repeat(64) else fullSha),
            ) as EnvUpdatePolicy.Decision.UpdateAvailable,
        )
        val legacy = msg(null, null)
        assertTrue(legacy.contains("缺少版本指纹"))
        assertTrue(legacy.contains("192 MB"))

        val full = msg(oldEnv, null)
        assertTrue(full.contains("完整环境包"))
        assertTrue(full.contains(oldEnv))

        val delta = msg(
            oldEnv,
            PatchRef(oldEnv, "https://example.invalid/p.tar.zst", patchSha, 59_503_051L),
        )
        assertTrue(delta.contains("增量补丁"))
        assertTrue(delta.contains("回退完整环境包"))
    }
}