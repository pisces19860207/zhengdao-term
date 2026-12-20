// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.testkit.TestAssume
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File
import java.nio.file.Files

/**
 * RootfsDelta 专项测试矩阵：
 * 元数据解析（完整/截断/非法头/缺失字段）、删除清单规整、基线校验、
 * cloneTree 文件树复制、deletePath 越界拒绝、applyTo 基线不匹配与失败清理。
 */
class RootfsDeltaTest {

    @Before
    fun requireRust() {
        TestAssume.assume(
            CoreNative.isRustAvailable(),
            "补丁元数据/基线/文件树操作已迁到 Rust；JVM 单测需 libzd_jni.so，纯策略断言由 Rust host 测试覆盖",
        )
    }

    // ── 补丁元数据解析 ────────────────────────────────────────────────

    @Test
    fun `parsePatchInfo 解析完整元数据与删除清单`() {
        val text = listOf(
            "zhengdao-patch v1",
            "base=0123456789ABCDEF",
            "new=fedcba9876543210",
            "deletes=3",
            "./usr/bin/old-tool",
            "etc/obsolete/",
            "usr/bin/old-tool",
            "",
        ).joinToString("\n")
        val info = RootfsDelta.parsePatchInfo(text)!!
        assertEquals("0123456789abcdef", info.base)
        assertEquals("fedcba9876543210", info.new)
        assertEquals(listOf("usr/bin/old-tool", "etc/obsolete"), info.deletes)
    }

    @Test
    fun `parsePatchInfo 拒绝截断删除列表`() {
        val text = "zhengdao-patch v1\nbase=0123456789abcdef\nnew=fedcba9876543210\ndeletes=2\nonly/one\n"
        assertNull("声明 2 条只到 1 条 = 补丁截断，必须回退全量", RootfsDelta.parsePatchInfo(text))
    }

    @Test
    fun `parsePatchInfo 拒绝非法头缺失字段与负计数`() {
        val cases = listOf(
            "",
            "zhengdao-patch v2\nbase=0123456789abcdef\nnew=fedcba9876543210\ndeletes=0",
            "zhengdao-patch v1\nnew=fedcba9876543210\ndeletes=0",
            "zhengdao-patch v1\nbase=0123456789abcdef\ndeletes=0",
            "zhengdao-patch v1\nbase=0123456789abcdef\nnew=fedcba9876543210",
            "zhengdao-patch v1\nbase=0123456789abcdef\nnew=fedcba9876543210\ndeletes=-1",
            "zhengdao-patch v1\nbase=0123456789abcdef\nunknown=1\nnew=fedcba9876543210\ndeletes=0",
        )
        cases.forEach { assertNull("应拒绝: ${it.replace("\n", " | ")}", RootfsDelta.parsePatchInfo(it)) }
    }

    @Test
    fun `parseDeletes 去注释前缀尾斜杠并保序去重`() {
        val got = RootfsDelta.parseDeletes(
            listOf("", "# comment", "./usr/bin/tool/", "usr/bin/tool", " etc/a ", ".", "./")
        )
        assertEquals(listOf("usr/bin/tool", "etc/a"), got)
    }

    @Test
    fun `canApplyTo 基线大小写不敏感且缺失基线拒绝`() {
        val patch = PatchRef(url = "https://example.invalid/p.tar.zst", sha256 = "0".repeat(64), size = 1, from = "ABCDEF0123456789")
        assertTrue(RootfsDelta.canApplyTo("abcdef0123456789", patch))
        assertFalse(RootfsDelta.canApplyTo("1111111111111111", patch))
        assertFalse(RootfsDelta.canApplyTo(null, patch))
        assertFalse(RootfsDelta.canApplyTo(" ", patch))
    }

    // ── cloneTree 文件树复制 ──────────────────────────────────────────

    @Test
    fun `cloneTree 复制嵌套目录文件与内容且不修改源树`() {
        val root = Files.createTempDirectory("zd-delta-clone").toFile()
        try {
            val src = File(root, "rootfs")
            File(src, "etc/deep").mkdirs()
            File(src, "etc/deep/a.conf").writeText("hello")
            File(src, "usr/bin").mkdirs()
            File(src, "usr/bin/tool").writeText("bin")
            val dst = File(root, RootfsInstaller.TMP_NAME)

            RootfsDelta.cloneTree(src, dst)

            assertEquals("hello", File(dst, "etc/deep/a.conf").readText())
            assertEquals("bin", File(dst, "usr/bin/tool").readText())
            assertEquals("hello", File(src, "etc/deep/a.conf").readText())
            // 克隆优先硬链接省空间；补丁落盘走「删除旧文件 → 写新文件」以断开硬链接。
            // 这里模拟同样的安全覆盖语义：直接截断硬链接文件才会改到源树。
            File(dst, "etc/deep/a.conf").delete()
            File(dst, "etc/deep/a.conf").writeText("new")
            assertEquals("hello", File(src, "etc/deep/a.conf").readText())
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun `cloneTree 源目录缺失时必须失败而不是静默成功`() {
        TestAssume.assume(CoreNative.isRustAvailable(), "需要 Rust fs.clone_tree 的严格错误语义")
        val root = Files.createTempDirectory("zd-delta-clone-missing").toFile()
        try {
            val dst = File(root, "dst")
            val missing = File(root, "does-not-exist")
            val err = runCatching { RootfsDelta.cloneTree(missing, dst) }.exceptionOrNull()
            assertTrue("缺失源树应抛错，实际=${err ?: "无异常"}", err != null)
        } finally {
            root.deleteRecursively()
        }
    }

    // ── deletePath 越界与删除 ─────────────────────────────────────────

    @Test
    fun `deletePath 拒绝绝对路径与越界段`() {
        val root = Files.createTempDirectory("zd-delta-delete-guard").toFile()
        try {
            listOf("/etc/passwd", "../x", "a/../../b", "a//b", "./a/./b", "C:/windows").forEach { bad ->
                assertThrows("应拒绝非法删除路径: $bad", IllegalArgumentException::class.java) {
                    RootfsDelta.deletePath(root, bad)
                }
            }
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun `deletePath 递归删除目录且不影响兄弟文件`() {
        val root = Files.createTempDirectory("zd-delta-delete").toFile()
        try {
            File(root, "usr/lib/old").mkdirs()
            File(root, "usr/lib/old/a.so").writeText("a")
            File(root, "usr/lib/keep.so").writeText("keep")
            RootfsDelta.deletePath(root, "usr/lib/old")
            assertFalse(File(root, "usr/lib/old").exists())
            assertTrue(File(root, "usr/lib/keep.so").isFile)
            // 不存在路径按幂等处理
            RootfsDelta.deletePath(root, "usr/lib/not-there")
        } finally {
            root.deleteRecursively()
        }
    }

    // ── applyTo 基线失败与清理 ────────────────────────────────────────

    @Test
    fun `applyTo 基线不匹配必须在动任何文件之前失败`() {
        val root = Files.createTempDirectory("zd-delta-baseline").toFile()
        try {
            val rootfs = File(root, "rootfs")
            RootfsMarker.write(rootfs, "debian-13.7", "1111111111111111")
            val keep = File(rootfs, "user-data.txt").apply { writeText("keep-me") }
            val tmp = File(root, RootfsInstaller.TMP_NAME)
            tmp.mkdirs()
            val tmpSentinel = File(tmp, "unfinished").apply { writeText("x") }
            val patch = File(root, "patch.tar.zst").apply { writeText("not-an-archive") }

            val info = RootfsDelta.PatchInfo("2222222222222222", "3333333333333333", listOf("etc/old"))
            assertThrows(RootfsDelta.BaseMismatch::class.java) {
                RootfsDelta.applyTo(rootfs, tmp, patch, info)
            }
            assertEquals("keep-me", keep.readText())
            assertTrue("基线失败发生在克隆/清理之前，tmp 不应被动", tmpSentinel.isFile)
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun `applyTo 解包失败时抛出异常且清理半成品保留旧环境`() {
        TestAssume.assume(!CoreNative.isRustAvailable(), "需要验证 Rust 解包不可用时的失败清理")
        val root = Files.createTempDirectory("zd-delta-fail").toFile()
        try {
            val rootfs = File(root, "rootfs")
            RootfsMarker.write(rootfs, "debian-13.7", "1111111111111111")
            val keep = File(rootfs, "user-data.txt").apply { writeText("keep-me") }
            val tmp = File(root, RootfsInstaller.TMP_NAME)
            val patch = File(root, "patch.tar.zst").apply { writeText("not-an-archive") }
            val info = RootfsDelta.PatchInfo("1111111111111111", "3333333333333333", listOf("etc/old"))

            assertThrows(RootfsInstaller.InstallFailed::class.java) {
                RootfsDelta.applyTo(rootfs, tmp, patch, info)
            }
            assertFalse("失败必须丢弃半成品 tmp", tmp.exists())
            assertEquals("旧环境必须原样保留", "keep-me", keep.readText())
        } finally {
            root.deleteRecursively()
        }
    }
}