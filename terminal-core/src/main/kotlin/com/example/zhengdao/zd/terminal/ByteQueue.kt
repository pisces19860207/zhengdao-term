// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/**
 * 单生产者 / 单消费者的环形字节缓冲，用于衔接 PTY 读取线程与主线程。
 *
 * 关闭后已缓冲的数据仍可读完，只有“已关闭且队列为空”才对外返回 EOF（-1）；
 * 写满时阻塞生产者，读线程消费后唤醒；关闭会同时唤醒读写双方。
 */
internal class ByteQueue(capacity: Int) {

    private val lock = Object()
    private val storage = ByteArray(capacity.coerceAtLeast(1))
    private var readCursor = 0
    private var writeCursor = 0
    private var buffered = 0
    private var closed = false

    init {
        require(capacity > 0) { "capacity must be positive: $capacity" }
    }

    fun close() {
        synchronized(lock) {
            closed = true
            lock.notifyAll()
        }
    }

    /** 当前已缓冲但尚未被消费的字节数（供超时诊断/测试）。 */
    fun size(): Int = synchronized(lock) { buffered }

    /**
     * 取出至多 `target.size` 个字节。
     * @return 读取字节数；队列已关闭且无数据时返回 -1；非阻塞空队列返回 0。
     */
    fun read(target: ByteArray, block: Boolean): Int {
        synchronized(lock) {
            while (buffered == 0 && !closed) {
                if (!block) return 0
                try {
                    lock.wait()
                } catch (_: InterruptedException) {
                    // 调用方线程被中断时继续按当前状态检查，避免吞掉关闭信号。
                }
            }
            if (buffered == 0) return if (closed) -1 else 0

            var copied = 0
            while (copied < target.size && buffered > 0) {
                val contiguous = minOf(storage.size - readCursor, buffered, target.size - copied)
                System.arraycopy(storage, readCursor, target, copied, contiguous)
                readCursor = (readCursor + contiguous) % storage.size
                buffered -= contiguous
                copied += contiguous
            }
            lock.notifyAll()
            return copied
        }
    }

    /**
     * 写入 `source[offset until offset + length]`，写满时阻塞直到有空间或队列关闭。
     * @return 全部写入返回 true；等待期间队列被关闭返回 false。
     */
    fun write(source: ByteArray, offset: Int, length: Int): Boolean {
        require(length > 0) { "length <= 0" }
        require(offset >= 0 && offset + length <= source.size) { "length + offset > source.length" }

        var remaining = length
        var cursor = offset
        synchronized(lock) {
            while (remaining > 0) {
                while (buffered == storage.size && !closed) {
                    try {
                        lock.wait()
                    } catch (_: InterruptedException) {
                        // 与 read 相同：只按队列状态决定继续或退出。
                    }
                }
                if (closed) return false
                val chunk = minOf(remaining, storage.size - buffered)
                repeat(chunk) {
                    storage[writeCursor] = source[cursor++]
                    writeCursor = (writeCursor + 1) % storage.size
                }
                buffered += chunk
                remaining -= chunk
                lock.notifyAll()
            }
        }
        return true
    }
}