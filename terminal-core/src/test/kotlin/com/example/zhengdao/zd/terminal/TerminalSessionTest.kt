// 独立开发声明：本文件为本项目原创。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.nio.charset.StandardCharsets

/**
 * `TerminalSession` 存活判据与退出收尾状态机单测。
 *
 * pid 哨兵：0 = 还没启动，-1 = 已经结束；只有 PID > 0 才算运行中。
 * 这样 [TerminalSession.finishIfRunning] 在尚未 spawn 时不会执行 `Os.kill(0, SIGKILL)`
 * （POSIX 中 pid 0 是调用者自己的进程组，等于 App 自杀）。
 */
class TerminalSessionTest {

    private class FakeClient : TerminalSessionClient {
        var finishedCount = 0
        var textChangedCount = 0
        val warnings = mutableListOf<String>()
        val errors = mutableListOf<String>()

        override fun onTextChanged(changedSession: TerminalSession) { textChangedCount++ }
        override fun onTitleChanged(changedSession: TerminalSession) = Unit
        override fun onSessionFinished(finishedSession: TerminalSession) { finishedCount++ }
        override fun onCopyTextToClipboard(session: TerminalSession, text: String) = Unit
        override fun onPasteTextFromClipboard(session: TerminalSession?) = Unit
        override fun onBell(session: TerminalSession) = Unit
        override fun onColorsChanged(session: TerminalSession) = Unit
        override fun onTerminalCursorStateChange(state: Boolean) = Unit
        override fun setTerminalShellPid(session: TerminalSession, pid: Int) = Unit
        override fun getTerminalCursorStyle(): Int? = null
        override fun logError(tag: String, message: String) { errors += message }
        override fun logWarn(tag: String, message: String) { warnings += message }
        override fun logInfo(tag: String, message: String) = Unit
        override fun logDebug(tag: String, message: String) = Unit
        override fun logVerbose(tag: String, message: String) = Unit
        override fun logStackTraceWithMessage(tag: String, message: String, e: Exception) {
            errors += "$message:${e.message}"
        }
        override fun logStackTrace(tag: String, e: Exception) { errors += e.toString() }
    }

    private fun freshSession(client: TerminalSessionClient? = null) = TerminalSession(
        "/bin/sh", "/", emptyArray<String>(), emptyArray<String>(), 1000, client
    )

    @Test
    fun `还没 spawn 的会话 PID 是 0 且不算在跑`() {
        val session = freshSession()
        assertEquals(0, session.pid)
        assertFalse(session.isRunning)
    }

    @Test
    fun `还没 spawn 时 finishIfRunning 不得发信号`() {
        val session = freshSession()
        // 旧代码：isRunning() 为 true ⇒ 走 Os.kill(0, SIGKILL)。单测里 android.jar 的
        // Os.kill 是桩（抛 "not mocked"/"Stub!"），所以这条用例在旧代码上必然失败；
        // 修好后它只是一次"什么都不做"的早返回。真机上的表现是整页 FATAL。
        session.finishIfRunning()
        assertEquals(0, session.pid)
        assertFalse(session.isRunning)
    }

    @Test
    fun `进程先退出、读线程后 EOF 时等两边都到齐才收尾`() {
        val client = FakeClient()
        val session = freshSession(client)

        session.onProcessExited(7)
        assertEquals(0, client.finishedCount)
        assertEquals(0, session.forcedEofTimeoutCount)

        session.onReaderReachedEof()
        assertEquals(1, client.finishedCount)
        assertEquals(7, session.getExitStatus())
        assertFalse(session.isRunning)
    }

    @Test
    fun `读线程先 EOF、进程后退出时也能收尾且重复 EOF 只通知一次`() {
        val client = FakeClient()
        val session = freshSession(client)

        session.onReaderReachedEof()
        assertEquals(0, client.finishedCount)
        session.onReaderReachedEof()

        session.onProcessExited(-9)
        session.onReaderReachedEof()
        assertEquals(1, client.finishedCount)
        assertEquals(-9, session.getExitStatus())
        assertEquals(0, session.forcedEofTimeoutCount)
    }

    @Test
    fun `进程退出后读线程超时会被强制收尾并记录告警`() {
        val client = FakeClient()
        val session = freshSession(client)

        session.onProcessExited(1)
        assertEquals(0, client.finishedCount)

        session.onForceFinishTimeout()
        assertEquals(1, session.forcedEofTimeoutCount)
        assertEquals(1, client.finishedCount)
        assertEquals(1, session.getExitStatus())
        assertTrue(client.warnings.any { it.contains("did not reach EOF") })

        // 超时后再来的 EOF 不得重复收尾或累加计数。
        session.onReaderReachedEof()
        assertEquals(1, session.forcedEofTimeoutCount)
        assertEquals(1, client.finishedCount)
    }

    @Test
    fun `启动失败回滚会清理资源、记录原因并通知客户端`() {
        val client = FakeClient()
        val session = freshSession(client)

        session.rollbackStartup(null, 0, IOException("spawn failed"))
        assertEquals("spawn failed", session.startupError)
        assertFalse(session.isRunning)
        assertEquals(1, client.finishedCount)
        assertTrue(client.errors.any { it.contains("spawn failed") })

        // 回滚后资源已标记清理，再调用 initializeEmulator 必须直接返回。
        session.initializeEmulator(80, 24, 10, 20)
        assertNotNull(session.startupError)
        assertEquals(1, client.finishedCount)
    }

    @Test
    fun `重复 cleanup 安全且保留首次退出码`() {
        val client = FakeClient()
        val session = freshSession(client)

        session.cleanupResources(3)
        assertFalse(session.isRunning)
        assertEquals(3, session.getExitStatus())

        session.cleanupResources(9)
        assertEquals(3, session.getExitStatus())

        session.maybeFinishSession()
        assertEquals(0, client.finishedCount)
    }

    @Test
    fun `收尾前排空队列保证尾部输出不丢`() {
        val session = freshSession()
        val captured = StringBuilder()
        session.outputObserver = { buffer, count ->
            captured.append(String(buffer, 0, count, StandardCharsets.UTF_8))
        }
        val tail = "tail-output-before-exit"
        assertTrue(session.enqueuePtyOutputForTest(tail.toByteArray(StandardCharsets.UTF_8)))

        session.onProcessExited(0)
        session.onReaderReachedEof()

        val output = captured.toString()
        assertTrue("尾部输出丢失：$output", output.contains(tail))
        assertTrue("缺少收尾提示：$output", output.contains("[Process completed"))
    }
}