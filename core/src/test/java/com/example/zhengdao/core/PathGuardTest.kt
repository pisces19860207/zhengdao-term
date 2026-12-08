// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.core

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * [PathGuard] 的越界判定单测（2026-12-08 补）。
 *
 * 钉住两件事：
 * 1. **同前缀兄弟目录不算"在根内"**——这是 E-085 的原始漏洞（裸字符串前缀比较）；
 * 2. [PathGuard.isStrictlyInside] **不把根自己算进去**——`isInside(root, root)` 为 true，
 *    而"整棵删掉白名单根本身"对动盘的调用点（`CacheCleaner.cleanAgentCaches`）是灾难。
 */
class PathGuardTest {

    private val root = File("/data/user/0/pkg/files")
    private val child = File("/data/user/0/pkg/files/home/.npm/_cacache")
    private val sibling = File("/data/user/0/pkg/files-evil/home/.npm/_cacache")
    private val outside = File("/data/user/0/pkg/cache/rootfs-cache")

    // ── isInside：按路径组件比较 ──────────────────────────────────────────

    @Test
    fun `根之下的路径算在根内`() {
        assertTrue(PathGuard.isInside(root, child))
    }

    @Test
    fun `同前缀兄弟目录不算在根内（E-085 的原始漏洞）`() {
        assertFalse(
            "…/files-evil 不是 …/files 的子目录",
            PathGuard.isInside(root, sibling),
        )
    }

    @Test
    fun `根之外的路径不算在根内`() {
        assertFalse(PathGuard.isInside(root, outside))
    }

    @Test
    fun `根自己是自己的前缀（isInside 为 true）`() {
        assertTrue(PathGuard.isInside(root, root))
    }

    // ── isStrictlyInside：动盘用的严格版 ──────────────────────────────────

    @Test
    fun `严格版对根之下的路径放行`() {
        assertTrue(PathGuard.isStrictlyInside(root, child))
    }

    @Test
    fun `严格版拒绝根自己`() {
        assertFalse(
            "整棵删掉白名单根本身不是调用方想要的",
            PathGuard.isStrictlyInside(root, root),
        )
    }

    @Test
    fun `严格版同样拒绝同前缀兄弟目录与根外路径`() {
        assertFalse(PathGuard.isStrictlyInside(root, sibling))
        assertFalse(PathGuard.isStrictlyInside(root, outside))
    }

    @Test
    fun `严格版对上级目录逃逸不放行`() {
        assertFalse(PathGuard.isStrictlyInside(root, File("/data/user/0/pkg/files/../cache/x")))
    }
}
