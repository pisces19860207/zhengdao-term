// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * `HostWritePump` 行为单测：虚席 `sessionHostWrite` 返回 0（队列满背压）/部分接受/负值/异常/
 * 非法值时的字节顺序与线程退出契约。
 */
class HostWritePumpTest {

    private fun bytes(n: Int): ByteArray = ByteArray(n) { ('a' + (it % 26)).code.toByte() }

    private fun tag(buf: ByteArray, offset: Int, length: Int): String =
        String(buf, offset, length, Charsets.UTF_8)

    @Test
    fun `0 背压后部分接受再 0 再剩余，字节按序不丢不重且 0 不推进 offset`() {
        val payload = "abcdefghij".toByteArray(Charsets.UTF_8)
        val accepted = StringBuilder()
        val callArgs = mutableListOf<Pair<Int, Int>>()
        val sleeps = mutableListOf<Long>()
        // 每次调用：0, 0(背压) → 接受 3 → 0(背压) → 接受 2 → 接受剩余 5。
        val script = ArrayDeque(listOf(0, 0, 3, 0, 2, 5))

        val result = HostWritePump.pump(
            buffer = payload,
            count = payload.size,
            isCancelled = { false },
            write = { data, offset, length ->
                callArgs += offset to length
                val w = script.removeFirst()
                if (w > 0) accepted.append(tag(data, offset, w))
                w
            },
            sleep = { sleeps += it },
        )

        assertEquals(HostWritePump.Outcome.COMPLETED, result.outcome)
        assertEquals(payload.size, result.bytesAccepted)
        assertEquals(3, result.backpressureRetries)
        assertEquals("abcdefghij", accepted.toString())
        // 0 不推进 offset：0 之后的请求仍从原 offset 开始；部分接受后余量从新 offset 继续。
        assertEquals(listOf(0 to 10, 0 to 10, 0 to 10, 3 to 7, 3 to 7, 5 to 5), callArgs)
        // 背压时确实睡眠退避；有进展后连续 0 计数归零，退避重新从 2ms 起步。
        assertEquals(listOf(2L, 4L, 2L), sleeps)
    }

    @Test
    fun `部分接受时余量继续写，每次只推进已接受字节`() {
        val payload = bytes(10)
        val accepted = StringBuilder()
        val script = ArrayDeque(listOf(1, 4, 5))

        val result = HostWritePump.pump(
            buffer = payload,
            count = payload.size,
            isCancelled = { false },
            write = { data, offset, length ->
                val w = script.removeFirst()
                assertTrue("请求长度不得超过余量: $length", length <= payload.size - offset)
                accepted.append(tag(data, offset, w))
                w
            },
            sleep = { throw AssertionError("无背压不应睡眠") },
        )

        assertEquals(HostWritePump.Outcome.COMPLETED, result.outcome)
        assertEquals(0, result.backpressureRetries)
        assertEquals(String(payload, Charsets.UTF_8), accepted.toString())
    }

    @Test
    fun `负值返回值按错误退出且不推进 offset`() {
        val payload = bytes(8)
        val result = HostWritePump.pump(
            buffer = payload,
            count = payload.size,
            isCancelled = { false },
            write = { _, _, _ -> -2 },
            sleep = { throw AssertionError("负值不应睡眠重试") },
        )
        assertEquals(HostWritePump.Outcome.ERROR, result.outcome)
        assertEquals(0, result.bytesAccepted)
    }

    @Test
    fun `写函数抛异常按错误退出`() {
        val payload = bytes(8)
        val result = HostWritePump.pump(
            buffer = payload,
            count = payload.size,
            isCancelled = { false },
            write = { _, _, _ -> throw IllegalStateException("closed") },
            sleep = { throw AssertionError("异常不应睡眠重试") },
        )
        assertEquals(HostWritePump.Outcome.ERROR, result.outcome)
        assertEquals(0, result.bytesAccepted)
    }

    @Test
    fun `非法返回值 written 大于余量按错误处理且不越界推进`() {
        val payload = bytes(8)
        var calls = 0
        val result = HostWritePump.pump(
            buffer = payload,
            count = payload.size,
            isCancelled = { false },
            write = { _, _, length ->
                calls++
                length + 1
            },
            sleep = { throw AssertionError("非法返回值不应重试") },
        )
        assertEquals(HostWritePump.Outcome.ERROR, result.outcome)
        assertEquals(0, result.bytesAccepted)
        assertEquals(1, calls)
    }

    @Test
    fun `resourcesCleaned 置位后取消退出，不再调用写`() {
        val payload = bytes(16)
        var cancelled = false
        var writeCalls = 0
        val result = HostWritePump.pump(
            buffer = payload,
            count = payload.size,
            isCancelled = { cancelled },
            write = { _, _, _ ->
                writeCalls++
                cancelled = true // 模拟第一次写返回 0 期间主线程完成清理
                0
            },
            sleep = { },
        )
        assertEquals(HostWritePump.Outcome.CANCELLED, result.outcome)
        assertEquals(0, result.bytesAccepted)
        assertEquals(1, writeCalls)
    }

    @Test
    fun `持续 0 背压有界退避不忙等，清理信号到达即可退出`() {
        val payload = bytes(16)
        val sleeps = mutableListOf<Long>()
        var cancelled = false
        val result = HostWritePump.pump(
            buffer = payload,
            count = payload.size,
            isCancelled = { cancelled },
            write = { _, _, _ -> 0 },
            sleep = { ms ->
                sleeps += ms
                if (sleeps.size >= 8) cancelled = true
            },
        )
        assertEquals(HostWritePump.Outcome.CANCELLED, result.outcome)
        assertEquals(0, result.bytesAccepted)
        assertEquals(8, result.backpressureRetries)
        // 退避 2,4,8,16,20,20... 有界，且每次等待均为毫秒级正数。
        assertEquals(listOf(2L, 4L, 8L, 16L, 20L, 20L, 20L, 20L), sleeps)
        assertTrue(sleeps.all { it in HostWritePump.INITIAL_BACKOFF_MS..HostWritePump.MAX_BACKOFF_MS })
    }

    @Test
    fun `持续 0 背压达到重试上限后退出，不无限循环`() {
        val payload = bytes(16)
        var writeCalls = 0
        val result = HostWritePump.pump(
            buffer = payload,
            count = payload.size,
            isCancelled = { false },
            write = { _, _, _ ->
                writeCalls++
                0
            },
            sleep = { },
            maxBackpressureRetries = 3,
        )
        assertEquals(HostWritePump.Outcome.ERROR, result.outcome)
        assertEquals(0, result.bytesAccepted)
        assertEquals(4, writeCalls) // 3 次重试 + 第 4 次确认超限
    }

    @Test
    fun `写入前已清理则立即退出不调用写`() {
        val result = HostWritePump.pump(
            buffer = bytes(4),
            count = 4,
            isCancelled = { true },
            write = { _, _, _ -> throw AssertionError("已取消不应再写") },
            sleep = { throw AssertionError("已取消不应睡眠") },
        )
        assertEquals(HostWritePump.Outcome.CANCELLED, result.outcome)
        assertEquals(0, result.bytesAccepted)
    }
}
