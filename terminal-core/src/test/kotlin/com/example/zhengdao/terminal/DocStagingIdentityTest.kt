// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * T14 审查回归：不同 SAF URI 的同名文档不得共用暂存文件；
 * SAF 写回失败的状态分类不得把“未知”说成“原文件未变”。
 */
class DocStagingIdentityTest {

    @Test
    fun `同名不同 URI 的暂存文件互不覆盖`() {
        val uriA = "content://com.android.providers.downloads.documents/document/1001"
        val uriB = "content://com.example.cloud.documents/document/相同文件名"
        val nameA = DocBridge.stagingFileName(uriA, "笔记.md")
        val nameB = DocBridge.stagingFileName(uriB, "笔记.md")
        assertNotEquals(nameA, nameB)
        assertTrue(nameA.endsWith("-笔记.md"))
        assertTrue(nameB.endsWith("-笔记.md"))
        // 同一 URI 多次打开必须映射到同一暂存路径，便于续用与恢复。
        assertEquals(nameA, DocBridge.stagingFileName(uriA, "笔记.md"))

        val dir = File(System.getProperty("java.io.tmpdir"), "zd-doc-staging-test-${System.nanoTime()}").apply { mkdirs() }
        try {
            val fileA = File(dir, nameA)
            val fileB = File(dir, nameB)
            fileA.writeText("第一份文档")
            fileB.writeText("第二份文档，内容不同但大小也不同")
            fileA.writeText("第一份文档") // 两份独立保存
            assertEquals("第一份文档", fileA.readText())
            assertEquals("第二份文档，内容不同但大小也不同", fileB.readText())
            assertFalse(fileA.canonicalPath == fileB.canonicalPath)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `写入失败分类区分已完整写入 未改变 已恢复与未知`() {
        val ok = DocBridge.classifyWriteFailure("new", "new", "old", false)
        assertEquals(DocBridge.SafWriteOutcome.OK, ok)
        val unchanged = DocBridge.classifyWriteFailure("new", "old", "old", false)
        assertEquals(DocBridge.SafWriteOutcome.FAILED_UNCHANGED, unchanged)
        val restored = DocBridge.classifyWriteFailure("new", "partial", "old", true)
        assertEquals(DocBridge.SafWriteOutcome.FAILED_RESTORED, restored)
        val unknown = DocBridge.classifyWriteFailure("new", "partial", "old", false)
        assertEquals(DocBridge.SafWriteOutcome.FAILED_UNKNOWN, unknown)
        val unreadable = DocBridge.classifyWriteFailure("new", null, "old", false)
        assertEquals(DocBridge.SafWriteOutcome.FAILED_UNKNOWN, unreadable)
        assertTrue(DocBridge.safWriteFailureMessage(DocBridge.SafWriteOutcome.FAILED_UNCHANGED).contains("未改变"))
        assertTrue(DocBridge.safWriteFailureMessage(DocBridge.SafWriteOutcome.FAILED_UNKNOWN, "/tmp/bak").contains("状态未知"))
        assertTrue(DocBridge.safWriteFailureMessage(DocBridge.SafWriteOutcome.FAILED_RESTORED).contains("恢复"))
    }
}