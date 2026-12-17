// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/**
 * `TerminalSession` 存活判据的单测。
 *
 * pid 哨兵：0 = 还没启动，-1 = 已经结束；只有 PID > 0 才算运行中。
 * 这样 [TerminalSession.finishIfRunning] 在尚未 spawn 时不会执行 `Os.kill(0, SIGKILL)`
 * （POSIX 中 pid 0 是调用者自己的进程组，等于 App 自杀）。
 */
class TerminalSessionTest {

    private fun freshSession() = TerminalSession(
        "/bin/sh", "/", emptyArray<String>(), emptyArray<String>(), 1000, null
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
}
