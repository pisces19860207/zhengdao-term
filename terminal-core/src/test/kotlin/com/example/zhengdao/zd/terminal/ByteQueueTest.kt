// 独立开发声明：本文件为本项目原创。
package com.example.zhengdao.zd.terminal

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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
    fun `反复回绕读写仍保持字节顺序`() {
        val q = ByteQueue(5)
        assertTrue(q.write(byteArrayOf(1, 2, 3), 0, 3))
        val first = ByteArray(2)
        assertEquals(2, q.read(first, false))
        assertArrayEquals(byteArrayOf(1, 2), first)

        val rest = byteArrayOf(4, 5, 6, 7)
        assertTrue(q.write(rest, 0, rest.size))
        val all = ByteArray(5)
        assertEquals(5, q.read(all, false))
        assertArrayEquals(byteArrayOf(3, 4, 5, 6, 7), all)
        assertEquals(0, q.read(ByteArray(1), false))
    }

    @Test
    fun `满队列写阻塞并在消费后继续`() {
        val q = ByteQueue(4)
        assertTrue(q.write(byteArrayOf(1, 2, 3, 4), 0, 4))
        var writeResult = false
        val writer = Thread {
            writeResult = q.write(byteArrayOf(5, 6, 7, 8), 0, 4)
        }
        writer.start()
        Thread.sleep(80)
        assertTrue("队列满时写入方应阻塞", writer.isAlive)
        assertEquals(4, q.size())

        val first = ByteArray(4)
        assertEquals(4, q.read(first, false))
        assertArrayEquals(byteArrayOf(1, 2, 3, 4), first)
        writer.join(2_000)
        assertFalse("消费后写入方应被唤醒", writer.isAlive)
        assertTrue(writeResult)

        val second = ByteArray(4)
        assertEquals(4, q.read(second, false))
        assertArrayEquals(byteArrayOf(5, 6, 7, 8), second)
    }

    @Test
    fun `队列满时关闭会唤醒阻塞写入并返回 false`() {
        val q = ByteQueue(4)
        assertTrue(q.write(byteArrayOf(1, 2, 3, 4), 0, 4))
        var writeResult = true
        val writer = Thread {
            writeResult = q.write(byteArrayOf(5, 6, 7, 8), 0, 4)
        }
        writer.start()
        Thread.sleep(80)
        assertTrue(writer.isAlive)

        q.close()
        writer.join(2_000)
        assertFalse("关闭后阻塞写入方应被唤醒", writer.isAlive)
        assertFalse("关闭后写入应返回 false", writeResult)

        // 关闭前已缓冲的数据仍必须完整读出，之后才是 EOF。
        val out = ByteArray(4)
        assertEquals(4, q.read(out, false))
        assertArrayEquals(byteArrayOf(1, 2, 3, 4), out)
        assertEquals(-1, q.read(out, false))
    }

    @Test
    fun `阻塞读在写入后立即被唤醒`() {
        val q = ByteQueue(8)
        var received = 0
        val reader = Thread {
            received = q.read(ByteArray(4), true)
        }
        reader.start()
        Thread.sleep(80)
        assertTrue(reader.isAlive)
        assertTrue(q.write(byteArrayOf(9, 8, 7, 6), 0, 4))
        reader.join(2_000)
        assertFalse(reader.isAlive)
        assertEquals(4, received)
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