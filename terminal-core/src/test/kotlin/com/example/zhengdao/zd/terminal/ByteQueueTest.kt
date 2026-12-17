// 独立开发声明：本文件为本项目原创。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream

/**
 * 退出路径的队列语义：
 * - `close()` 之后必须先读完残留数据，只有“已关闭且为空”才返回 EOF `-1`；
 * - 生产者写完后立即 close，消费者仍能完整读到全部字节（大输出回归）。
 */
class ByteQueueTest {

    @Test
    fun `关闭后仍先读完已缓冲数据再返回 EOF`() {
        val q = ByteQueue(16)
        val data = byteArrayOf(1, 2, 3, 4, 5)
        assertTrue(q.write(data, 0, data.size))
        q.close()

        val out = ByteArray(16)
        assertEquals(5, q.read(out, false))
        assertArrayEquals(data, out.copyOf(5))
        assertEquals(-1, q.read(out, false))
    }

    @Test
    fun `空队列关闭后直接返回 EOF`() {
        val q = ByteQueue(16)
        q.close()
        assertEquals(-1, q.read(ByteArray(16), false))
    }

    @Test
    fun `阻塞读在关闭后被唤醒并返回 EOF`() {
        val q = ByteQueue(16)
        var result = 0
        val reader = Thread {
            result = q.read(ByteArray(16), true)
        }
        reader.start()
        Thread.sleep(50)
        q.close()
        reader.join(2_000)
        assertEquals(-1, result)
    }

    @Test
    fun `大输出写完立即关闭也不丢尾部字节`() {
        val q = ByteQueue(64 * 1024)
        val total = 10 * 1024 * 1024
        val produced = ByteArray(total) { (it % 251).toByte() }
        val writer = Thread {
            var off = 0
            while (off < total) {
                val n = minOf(4096, total - off)
                q.write(produced, off, n)
                off += n
            }
            q.close()
        }
        val received = ByteArrayOutputStream(total)
        val buf = ByteArray(64 * 1024)
        writer.start()
        while (true) {
            val n = q.read(buf, true)
            if (n == -1) break
            if (n > 0) received.write(buf, 0, n)
        }
        writer.join(5_000)
        assertArrayEquals(produced, received.toByteArray())
    }
}