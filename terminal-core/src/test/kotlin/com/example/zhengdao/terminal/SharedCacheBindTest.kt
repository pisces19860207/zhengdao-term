// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.testkit.TestAssume
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import com.example.zhengdao.core.ZhengdaoDirs

/**
 * 公共区包缓存挂载清单的**回归闸门**（ERRATA E-056，2026-10-09）。
 *
 * 背景：2.0.0 把 uv 的缓存也挂进了 `Download/证道/cache/uv`，而公共区在 guest 里是
 * **FUSE**（`/dev/fuse … fuse, noexec`）。真机实测 FUSE 上：
 *  - `ln -s` ⇒ `Permission denied`（uv 要在 `wheels-v6/pypi/<pkg>/<wheel>` 建软链指向
 *    `archive-v0/<hash>`）⇒ `failed to symlink file … (os error 13)`；
 *  - `flock` ⇒ `Function not implemented`（uv 要锁 `sdists-v9/editable/<hash>/.lock`）
 *    ⇒ `failed to lock … (os error 38)`。
 *
 * 两条都会让 `uv sync` 退出 1，而 hermes 的依赖安装正是 `uv sync` ⇒ 用户点了三次安装
 * 全是「失败（退出码 1）」。所以「uv 不许进这张表」值得用测试钉住 —— 这不是风格偏好，
 * 是一条踩过的文件系统约束。
 */
class SharedCacheBindTest {

    @Before
    fun requireRust() {
        TestAssume.assume(
            CoreNative.isRustAvailable(),
            "共享缓存清单已迁到 Rust runtime.shared_cache_bindings；JVM 无 libzd_jni 时由 Rust golden 覆盖",
        )
    }

    @Test
    fun `挂载清单为空_npm与pip缓存都留在私有区`() {
        // 2026-12-22 真机实测：npm/npx 全局安装与 pnpm 依赖缓存里的软链、flock、chmod+x，
        // 在共享存储 FUSE 上全部失败；npm/pip 缓存也必须留在 rootfs 私有 f2fs，绝不挂共享区。
        assertEquals(emptyList<Pair<String, String>>(), ProotLauncher.sharedCacheBindings())
    }

    @Test
    fun `uv 绝不在挂载清单里`() {
        val hits = ProotLauncher.sharedCacheBindings().filter { (kind, rel) ->
            kind.contains("uv", ignoreCase = true) || rel.contains("uv", ignoreCase = true)
        }
        assertTrue(
            "uv 的缓存一旦被挂到共享存储（FUSE），软链与 flock 都会失败：$hits",
            hits.isEmpty(),
        )
    }

    @Test
    fun `每条落点都是 home 内的相对路径且 kind 合法`() {
        for ((kind, rel) in ProotLauncher.sharedCacheBindings()) {
            assertTrue("kind 必须能安全拼进用户可见目录名: $kind", ZhengdaoDirs.isLegalKind(kind))
            assertFalse("rel 必须是相对路径（会被拼到 /root/ 之后）: $rel", rel.startsWith("/"))
            assertFalse("rel 不许出现 ..: $rel", rel.split('/').contains(".."))
            assertFalse("rel 不许为空: $kind", rel.isBlank())
        }
    }
}
