package com.example.zhengdao.zd.terminal

/** 单生产者/单消费者的环形字节队列（Termux ByteQueue 的 Kotlin 移植）。 */
internal class ByteQueue(size: Int) {

    private val mBuffer = ByteArray(size)
    private val lock = Object()
    private var mHead = 0
    private var mStoredBytes = 0
    private var mOpen = true

    fun close() {
        synchronized(lock) {
            mOpen = false
            lock.notify()
        }
    }

    /** 当前已缓冲但尚未被消费的字节数（供超时诊断/测试）。 */
    fun size(): Int = synchronized(lock) { mStoredBytes }

    fun read(buffer: ByteArray, block: Boolean): Int {
        synchronized(lock) {
            while (mStoredBytes == 0 && mOpen) {
                if (block) {
                    try {
                        lock.wait()
                    } catch (e: InterruptedException) {
                        // Ignore.
                    }
                } else {
                    return 0
                }
            }
            // 关闭后仍必须先排空残留数据，只有“已关闭且队列为空”才是 EOF。
            if (mStoredBytes == 0 && !mOpen) return -1

            var totalRead = 0
            val bufferLength = mBuffer.size
            val wasFull = bufferLength == mStoredBytes
            var length = buffer.size
            var offset = 0
            while (length > 0 && mStoredBytes > 0) {
                val oneRun = minOf(bufferLength - mHead, mStoredBytes)
                val bytesToCopy = minOf(length, oneRun)
                System.arraycopy(mBuffer, mHead, buffer, offset, bytesToCopy)
                mHead += bytesToCopy
                if (mHead >= bufferLength) mHead = 0
                mStoredBytes -= bytesToCopy
                length -= bytesToCopy
                offset += bytesToCopy
                totalRead += bytesToCopy
            }
            if (wasFull) lock.notify()
            return totalRead
        }
    }

    fun write(buffer: ByteArray, offset: Int, lengthToWrite: Int): Boolean {
        if (lengthToWrite + offset > buffer.size) {
            throw IllegalArgumentException("length + offset > buffer.length")
        } else if (lengthToWrite <= 0) {
            throw IllegalArgumentException("length <= 0")
        }
        var remaining = lengthToWrite
        var srcOffset = offset
        val bufferLength = mBuffer.size
        synchronized(lock) {
            while (remaining > 0) {
                while (bufferLength == mStoredBytes && mOpen) {
                    try {
                        lock.wait()
                    } catch (e: InterruptedException) {
                        // Ignore.
                    }
                }
                if (!mOpen) return false
                val wasEmpty = mStoredBytes == 0
                var toWrite = minOf(remaining, bufferLength - mStoredBytes)
                remaining -= toWrite
                while (toWrite > 0) {
                    var tail = mHead + mStoredBytes
                    val oneRun: Int
                    if (tail >= bufferLength) {
                        // Buffer: [.............]
                        // ________________H_______T
                        // =>
                        // Buffer: [.............]
                        // ___________T____H
                        tail -= bufferLength
                        oneRun = mHead - tail
                    } else {
                        oneRun = bufferLength - tail
                    }
                    val bytesToCopy = minOf(oneRun, toWrite)
                    System.arraycopy(buffer, srcOffset, mBuffer, tail, bytesToCopy)
                    srcOffset += bytesToCopy
                    toWrite -= bytesToCopy
                    mStoredBytes += bytesToCopy
                }
                if (wasEmpty) lock.notify()
            }
        }
        return true
    }
}
