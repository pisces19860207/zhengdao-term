// 独立开发声明：本文件为本项目原创的规格驱动测试，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.zd.terminal.SemanticCommandTracker
import com.example.zhengdao.zd.terminal.TerminalCommandTimeline
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SemanticCommandTrackerTest {

    private val markA = SemanticCommandTracker.MARK_PROMPT_START
    private val markB = SemanticCommandTracker.MARK_PROMPT_END
    private val markC = SemanticCommandTracker.MARK_COMMAND_START
    private val markD = SemanticCommandTracker.MARK_COMMAND_END

    @Test
    fun `首个只有 D 的提示符被忽略且无 C 的 D 被忽略`() {
        var now = 100L
        val tracker = SemanticCommandTracker { now }
        // 会话启动时 PROMPT_COMMAND 可能先发一个 D；没有 C 也没有 A/B 的上下文
        assertNull(tracker.onMark(markD, paneId = 1, command = null, exitCode = 0))
        assertNull(tracker.onMark(markA, 1, null, -1))
        assertNull(tracker.onMark(markB, 1, null, -1))
        assertNull(tracker.onMark(markD, 1, null, 0))
    }

    @Test
    fun `A B C D 完整生命周期产出开始与结束事件`() {
        var now = 1_000L
        val tracker = SemanticCommandTracker { now }
        assertNull(tracker.onMark(markA, 1, "ignored", -1))
        assertNull(tracker.onMark(markB, 1, "ignored", -1))
        val started = tracker.onMark(markC, 1, "  echo hi  ", -1)
        assertTrue(started is SemanticCommandTracker.Event.CommandStarted)
        started as SemanticCommandTracker.Event.CommandStarted
        assertEquals(1, started.paneId)
        assertEquals("echo hi", started.command)
        assertEquals(1_000L, started.startedAtMs)

        now = 2_750L
        val finished = tracker.onMark(markD, 1, null, 7)
        assertTrue(finished is SemanticCommandTracker.Event.CommandFinished)
        finished as SemanticCommandTracker.Event.CommandFinished
        assertEquals(1, finished.paneId)
        assertEquals("echo hi", finished.command)
        assertEquals(1_750L, finished.durationMs)
        assertEquals(7, finished.exitCode)
        // 重复 D 不得再次产出事件
        assertNull(tracker.onMark(markD, 1, null, 0))
    }

    @Test
    fun `空白命令与缺少退出码的 D 均按口径处理`() {
        var now = 10L
        val tracker = SemanticCommandTracker { now }
        tracker.onMark(markB, 1, null, -1)
        // 用户空回车：C 到达但命令为空，不记
        assertNull(tracker.onMark(markC, 1, "   ", -1))
        assertNull(tracker.onMark(markD, 1, null, 0))

        tracker.onMark(markB, 1, null, -1)
        assertNotNull(tracker.onMark(markC, 1, "ls", -1))
        now = 20L
        val finished = tracker.onMark(markD, 1, null, -1) as SemanticCommandTracker.Event.CommandFinished
        assertNull("缺失退出码(-1)应归为 null", finished.exitCode)
        assertEquals(10L, finished.durationMs)
    }

    @Test
    fun `C 之前必须有提示符标记`() {
        val tracker = SemanticCommandTracker { 1L }
        // 没有 A/B 就来的 C（伪造或半截输出）不启动命令
        assertNull(tracker.onMark(markC, 1, "rm -rf /", -1))
        assertNull(tracker.onMark(markD, 1, null, 0))
    }

    @Test
    fun `主屏与分屏按 pane 独立记账`() {
        var now = 100L
        val tracker = SemanticCommandTracker { now }
        tracker.onMark(markB, 1, null, -1)
        tracker.onMark(markB, 2, null, -1)
        assertNotNull(tracker.onMark(markC, 1, "sleep 10", -1))
        now = 150L
        assertNotNull(tracker.onMark(markC, 2, "top", -1))
        // 分屏的 D 不得结束主屏命令
        now = 200L
        val secondary = tracker.onMark(markD, 2, null, 0) as SemanticCommandTracker.Event.CommandFinished
        assertEquals(2, secondary.paneId)
        assertEquals("top", secondary.command)
        assertEquals(50L, secondary.durationMs)
        // 主屏仍在运行，直到自己的 D 到达
        now = 400L
        val main = tracker.onMark(markD, 1, null, 130) as SemanticCommandTracker.Event.CommandFinished
        assertEquals(1, main.paneId)
        assertEquals("sleep 10", main.command)
        assertEquals(300L, main.durationMs)
        assertEquals(130, main.exitCode)
    }

    @Test
    fun `运行中收到伪造的 C 或提示符不打断当前命令`() {
        var now = 100L
        val tracker = SemanticCommandTracker { now }
        tracker.onMark(markB, 1, null, -1)
        assertNotNull(tracker.onMark(markC, 1, "vim", -1))
        now = 200L
        // 命令输出里打印了 OSC 133 A/B/C，不得覆盖正在运行的命令
        assertNull(tracker.onMark(markA, 1, null, -1))
        assertNull(tracker.onMark(markB, 1, null, -1))
        assertNull(tracker.onMark(markC, 1, "fake", -1))
        now = 300L
        val finished = tracker.onMark(markD, 1, null, 0) as SemanticCommandTracker.Event.CommandFinished
        assertEquals("vim", finished.command)
        assertEquals(200L, finished.durationMs)
    }

    @Test
    fun `forgetPane 与 reset 清理状态`() {
        var now = 100L
        val tracker = SemanticCommandTracker { now }
        tracker.onMark(markB, 1, null, -1)
        tracker.onMark(markB, 2, null, -1)
        tracker.onMark(markC, 1, "a", -1)
        tracker.onMark(markC, 2, "b", -1)
        tracker.forgetPane(2)
        // pane 2 已被忘掉，迟到的 D 不应产出事件；pane 1 仍能正常结束
        assertNull(tracker.onMark(markD, 2, null, 0))
        now = 250L
        val main = tracker.onMark(markD, 1, null, 0) as SemanticCommandTracker.Event.CommandFinished
        assertEquals("a", main.command)
        tracker.onMark(markB, 1, null, -1)
        tracker.onMark(markC, 1, "c", -1)
        tracker.reset()
        assertNull(tracker.onMark(markD, 1, null, 0))
    }

    @Test
    fun `时间线按最新在前保留上限并支持结束与清空`() {
        var now = 1_000L
        val timeline = TerminalCommandTimeline(maxEntries = 2) { now }
        val updates = mutableListOf<List<TerminalCommandTimeline.Entry>>()
        val off = timeline.addListener { updates.add(it) }

        timeline.start(paneId = 1, command = "one", startedAtMs = 1_000L)
        now = 1_500L
        timeline.start(paneId = 2, command = "two", startedAtMs = 1_500L)
        now = 2_000L
        timeline.start(paneId = 1, command = "three", startedAtMs = 2_000L)
        var snap = timeline.snapshot()
        assertEquals(listOf("three", "two"), snap.map { it.command })

        now = 2_400L
        val finished = timeline.finish(paneId = 2, endedAtMs = 2_400L, durationMs = 900L, exitCode = 3)
        assertNotNull(finished)
        assertEquals(3, finished!!.exitCode)
        assertEquals(900L, finished.durationMs)
        assertFalse(finished.running)
        snap = timeline.snapshot()
        assertEquals("three", snap[0].command)
        assertTrue(snap[0].running)
        assertEquals("two", snap[1].command)
        assertFalse(snap[1].running)
        assertEquals(3, snap[1].exitCode)

        // 没有运行中的 pane 1 命令 → abandonPane 不动已结束条目
        timeline.abandonPane(2)
        assertFalse(timeline.snapshot()[1].running)
        // pane 1 异常退出：运行中条目标成已结束、退出码未知
        now = 2_800L
        timeline.abandonPane(1)
        val abandoned = timeline.snapshot()[0]
        assertFalse(abandoned.running)
        assertNull(abandoned.exitCode)
        assertEquals(800L, abandoned.durationMs)

        timeline.clear()
        assertTrue(timeline.snapshot().isEmpty())
        assertTrue(updates.size >= 5)
        off()
        val before = updates.size
        timeline.start(1, "after-off", 3_000L)
        assertEquals(before, updates.size)
    }

    @Test
    fun `后台通知门槛与耗时格式`() {
        assertFalse(TerminalCommandNotifier.shouldNotify(inForeground = true, durationMs = 10_000L, exitCode = 1))
        assertFalse(TerminalCommandNotifier.shouldNotify(inForeground = false, durationMs = 1_000L, exitCode = 0))
        assertFalse(TerminalCommandNotifier.shouldNotify(inForeground = false, durationMs = 1_000L, exitCode = null))
        assertTrue(TerminalCommandNotifier.shouldNotify(inForeground = false, durationMs = 3_000L, exitCode = 0))
        assertTrue(TerminalCommandNotifier.shouldNotify(inForeground = false, durationMs = 200L, exitCode = 2))
        assertTrue(TerminalCommandNotifier.shouldNotify(inForeground = false, durationMs = 5_000L, exitCode = null))

        assertEquals("500ms", TerminalCommandNotifier.formatDuration(500L))
        assertEquals("1.5s", TerminalCommandNotifier.formatDuration(1_500L))
        assertEquals("1m5s", TerminalCommandNotifier.formatDuration(65_000L))
        assertEquals("0ms", TerminalCommandNotifier.formatDuration(-5L))
    }

    @Test
    fun `AppVisibility 默认前台与重置`() {
        AppVisibility.resetForTest(foreground = true)
        assertTrue(AppVisibility.isForeground)
        AppVisibility.resetForTest(foreground = false)
        assertFalse(AppVisibility.isForeground)
    }
}