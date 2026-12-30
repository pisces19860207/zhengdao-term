// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/**
 * 虚席宿主写线程的「背压重试」循环（纯逻辑，可注入写函数与睡眠函数，便于 JVM 单测）。
 *
 * 契约（对应 `SessionHostNative.write` / `sessionHostWrite`）：
 * - `write > 0`：本次实际接受的字节数（可小于请求），仅此时推进 `offset`；
 * - `write == 0`：队列满背压，可重试；不推进 `offset`、不丢弃 `buffer[offset..count)` 余量、不退出；
 * - `write < 0`：无效 handle / 队列关闭 / 错误，按退出处理；
 * - 抛出异常：同错误处理，退出；
 * - `write > count - offset`：非法返回值，按错误处理，不得越界推进；
 * - [isCancelled] 为真（资源已清理/会话关闭）时立即退出，等待有界，不忙等也不无界阻塞。
 */
internal object HostWritePump {

    /** 首次背压退避时长（毫秒）。 */
    const val INITIAL_BACKOFF_MS = 2L

    /** 背压退避上限（毫秒），保证清理/取消后写线程能在有界时间内退出。 */
    const val MAX_BACKOFF_MS = 20L

    private const val BACKOFF_SHIFT_CAP = 4

    enum class Outcome {
        /** 当前 buffer 已全部被宿主接受。 */
        COMPLETED,

        /** 清理/取消信号到达，未写完的余量由调用方整体放弃（会话已结束）。 */
        CANCELLED,

        /** 收到负值、非法返回值或异常。 */
        ERROR,
    }

    data class Result(val outcome: Outcome, val bytesAccepted: Int, val backpressureRetries: Int)

    /**
     * 将 `buffer[0 until count]` 按序交给 [write]，直到全部接受、取消或出错。
     *
     * @param write 返回实际接受字节数；`0` 表示队列满背压；负数表示错误。
     * @param sleep 注入的睡眠函数（单测可借此断言退避且不真实等待）。
     * @param maxBackpressureRetries 连续背压重试上限（防御性上界；生产用默认值，由取消信号收敛）。
     */
    fun pump(
        buffer: ByteArray,
        count: Int,
        isCancelled: () -> Boolean,
        write: (ByteArray, Int, Int) -> Int,
        sleep: (Long) -> Unit = { ms -> Thread.sleep(ms) },
        maxBackpressureRetries: Int = Int.MAX_VALUE,
    ): Result {
        require(count in 0..buffer.size) { "count out of bounds: $count (buffer=${buffer.size})" }

        var offset = 0
        var retries = 0
        var consecutiveZero = 0

        while (offset < count) {
            if (isCancelled()) return Result(Outcome.CANCELLED, offset, retries)

            val remaining = count - offset
            val written = try {
                write(buffer, offset, remaining)
            } catch (_: Throwable) {
                return Result(Outcome.ERROR, offset, retries)
            }

            if (written > remaining || written < 0) {
                return Result(Outcome.ERROR, offset, retries)
            }
            if (written > 0) {
                offset += written
                consecutiveZero = 0
                continue
            }

            // written == 0：队列满背压，可重试状态（不是 EOF/错误）。
            if (retries >= maxBackpressureRetries) return Result(Outcome.ERROR, offset, retries)
            retries++
            val backoff = minOf(
                INITIAL_BACKOFF_MS shl minOf(consecutiveZero, BACKOFF_SHIFT_CAP),
                MAX_BACKOFF_MS,
            )
            consecutiveZero++
            try {
                sleep(backoff)
            } catch (_: InterruptedException) {
                Thread.currentThread().interrupt()
                return Result(Outcome.CANCELLED, offset, retries)
            }
        }
        return Result(Outcome.COMPLETED, offset, retries)
    }
}
