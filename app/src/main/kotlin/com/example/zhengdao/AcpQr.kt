// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao

import android.graphics.Bitmap
import android.graphics.Color

/**
 * 第一方最小 QR 生成器（字节模式，纠错等级 L，版本 1–6，最长 134 个 UTF-8 字节）。
 *
 * 目的：登录引导里的设备码/浏览器 OAuth 链接可直接在会话页显示二维码，不引入
 * zxing 等第三方依赖。超长链接返回 null，界面退回“打开链接”按钮与文本。
 * 固定使用掩码 0；格式信息按 ISO/IEC 18004 的 BCH(15,5) 计算并异或 0x5412。
 */
internal object AcpQr {
    data class Qr(val version: Int, val size: Int, val modules: Array<BooleanArray>)

    private val byteCapacity = intArrayOf(0, 17, 32, 53, 78, 106, 134)
    private val totalCodewords = intArrayOf(0, 26, 44, 70, 100, 134, 172)
    private val eccPerBlock = intArrayOf(0, 7, 10, 15, 20, 26, 18)
    private val numBlocksL = intArrayOf(0, 1, 1, 1, 1, 1, 2)

    fun encode(text: String): Qr? {
        val bytes = text.toByteArray(Charsets.UTF_8)
        if (bytes.isEmpty()) return null
        var version = 0
        for (v in 1..6) {
            if (bytes.size <= byteCapacity[v]) {
                version = v
                break
            }
        }
        if (version == 0) return null
        val codewords = buildCodewords(bytes, version)
        return buildMatrix(version, codewords)
    }

    /** 生成带 4 模块静区的白底黑块图片；链接过长返回 null。 */
    fun renderBitmap(text: String, targetPx: Int): Bitmap? {
        val qr = encode(text) ?: return null
        val quiet = 4
        val n = qr.size + quiet * 2
        val bmp = Bitmap.createBitmap(targetPx, targetPx, Bitmap.Config.ARGB_8888)
        val canvas = android.graphics.Canvas(bmp)
        canvas.drawColor(Color.WHITE)
        val paint = android.graphics.Paint().apply {
            color = Color.BLACK
            isAntiAlias = false
        }
        val scale = targetPx.toFloat() / n
        for (y in 0 until qr.size) {
            for (x in 0 until qr.size) {
                if (qr.modules[y][x]) {
                    val left = ((x + quiet) * scale).toInt()
                    val top = ((y + quiet) * scale).toInt()
                    val right = ((x + quiet + 1) * scale + 0.999f).toInt()
                    val bottom = ((y + quiet + 1) * scale + 0.999f).toInt()
                    canvas.drawRect(left.toFloat(), top.toFloat(), right.toFloat(), bottom.toFloat(), paint)
                }
            }
        }
        return bmp
    }

    private fun buildCodewords(bytes: ByteArray, version: Int): ByteArray {
        val dataCodewords = totalCodewords[version] - eccPerBlock[version] * numBlocksL[version]
        val bits = ArrayList<Int>(dataCodewords * 8)
        fun appendBits(value: Int, len: Int) {
            for (i in len - 1 downTo 0) bits += ((value ushr i) and 1)
        }
        appendBits(0b0100, 4) // 字节模式
        appendBits(bytes.size, 8)
        for (b in bytes) appendBits(b.toInt() and 0xFF, 8)
        // 终止符最多 4 个 0
        val term = minOf(4, dataCodewords * 8 - bits.size)
        repeat(term) { bits += 0 }
        while (bits.size % 8 != 0) bits += 0
        val data = ByteArray(dataCodewords)
        var di = 0
        var bi = 0
        while (bi + 8 <= bits.size && di < dataCodewords) {
            var v = 0
            for (k in 0 until 8) v = (v shl 1) or bits[bi + k]
            data[di++] = v.toByte()
            bi += 8
        }
        var pad = 0xEC
        while (di < dataCodewords) {
            data[di++] = pad.toByte()
            pad = if (pad == 0xEC) 0x11 else 0xEC
        }

        val blocks = numBlocksL[version]
        val eccLen = eccPerBlock[version]
        val totalData = data.size
        val shortLen = totalData / blocks
        val numLong = totalData % blocks
        val dataBlocks = ArrayList<ByteArray>(blocks)
        val eccBlocks = ArrayList<ByteArray>(blocks)
        var off = 0
        for (i in 0 until blocks) {
            val len = shortLen + (if (i >= blocks - numLong) 1 else 0)
            val block = data.copyOfRange(off, off + len)
            off += len
            dataBlocks += block
            eccBlocks += reedSolomon(block, eccLen)
        }
        val out = ByteArray(totalCodewords[version])
        var p = 0
        val maxDataLen = dataBlocks.maxOf { it.size }
        for (i in 0 until maxDataLen) {
            for (b in dataBlocks) {
                if (i < b.size) out[p++] = b[i]
            }
        }
        for (i in 0 until eccLen) {
            for (b in eccBlocks) out[p++] = b[i]
        }
        return if (p == out.size) out else out.copyOf(p)
    }

    private fun reedSolomon(data: ByteArray, degree: Int): ByteArray {
        val divisor = ByteArray(degree)
        divisor[degree - 1] = 1
        var root = 1
        for (i in 0 until degree) {
            for (j in 0 until degree) {
                divisor[j] = gfMul(divisor[j].toInt() and 0xFF, root).toByte()
                if (j + 1 < degree) {
                    divisor[j] = ((divisor[j].toInt() and 0xFF) xor (divisor[j + 1].toInt() and 0xFF)).toByte()
                }
            }
            root = gfMul(root, 0x02)
        }
        val result = ByteArray(degree)
        for (b in data) {
            val factor = (b.toInt() and 0xFF) xor (result[0].toInt() and 0xFF)
            // 左移一位（丢弃首字节）
            for (i in 0 until degree - 1) result[i] = result[i + 1]
            result[degree - 1] = 0
            for (i in 0 until degree) {
                val v = (result[i].toInt() and 0xFF) xor gfMul(divisor[i].toInt() and 0xFF, factor)
                result[i] = v.toByte()
            }
        }
        return result
    }

    private fun gfMul(a: Int, b: Int): Int {
        var x = a
        var y = b
        var z = 0
        for (i in 7 downTo 0) {
            z = (z shl 1) xor (if ((z ushr 7) and 1 != 0) 0x11D else 0)
            if ((y ushr i) and 1 != 0) z = z xor x
        }
        return z and 0xFF
    }

    private fun buildMatrix(version: Int, codewords: ByteArray): Qr {
        val size = 17 + 4 * version
        val modules = Array(size) { BooleanArray(size) }
        val isFunc = Array(size) { BooleanArray(size) }

        fun setFunc(x: Int, y: Int, dark: Boolean) {
            if (x in 0 until size && y in 0 until size) {
                modules[y][x] = dark
                isFunc[y][x] = true
            }
        }

        fun drawFinder(cx: Int, cy: Int) {
            for (dy in -4..4) {
                for (dx in -4..4) {
                    val x = cx + dx
                    val y = cy + dy
                    if (x !in 0 until size || y !in 0 until size) continue
                    val dark = dx in -3..3 && dy in -3..3 &&
                        (dx == -3 || dx == 3 || dy == -3 || dy == 3 ||
                            (dx in -1..1 && dy in -1..1))
                    setFunc(x, y, dark)
                }
            }
        }

        fun drawAlignment(cx: Int, cy: Int) {
            for (dy in -2..2) {
                for (dx in -2..2) {
                    val ax = kotlin.math.abs(dx)
                    val ay = kotlin.math.abs(dy)
                    val dark = ax == 2 || ay == 2 || (dx == 0 && dy == 0)
                    setFunc(cx + dx, cy + dy, dark)
                }
            }
        }

        fun drawFormatBits(mask: Int) {
            // 纠错等级 L = 01，格式数据 5 bit = (01 << 3) | mask
            val data = (1 shl 3) or (mask and 7)
            var rem = data shl 10
            for (i in 14 downTo 10) {
                if (((rem ushr i) and 1) != 0) rem = rem xor (0x537 shl (i - 10))
            }
            val bits = ((data shl 10) or rem) xor 0x5412
            fun bit(i: Int) = ((bits ushr i) and 1) != 0
            for (i in 0..5) setFunc(8, i, bit(i))
            setFunc(8, 7, bit(6))
            setFunc(8, 8, bit(7))
            setFunc(7, 8, bit(8))
            for (i in 9..14) setFunc(14 - i, 8, bit(i))
            for (i in 0..7) setFunc(size - 1 - i, 8, bit(i))
            for (i in 8..14) setFunc(8, size - 15 + i, bit(i))
            setFunc(8, size - 8, true) // 固定暗模块
        }

        // 时序图案
        for (i in 0 until size) {
            setFunc(6, i, i % 2 == 0)
            setFunc(i, 6, i % 2 == 0)
        }
        drawFinder(3, 3)
        drawFinder(size - 4, 3)
        drawFinder(3, size - 4)
        if (version >= 2) drawAlignment(size - 7, size - 7)
        drawFormatBits(0) // 固定掩码 0

        // 数据区蛇形填充
        val totalBits = codewords.size * 8
        fun bitAt(idx: Int): Boolean {
            if (idx >= totalBits) return false
            return ((codewords[idx / 8].toInt() ushr (7 - (idx % 8))) and 1) != 0
        }
        var bitIdx = 0
        var right = size - 1
        while (right >= 1) {
            if (right == 6) right = 5
            val upward = ((right + 1) and 2) == 0
            for (vert in 0 until size) {
                val y = if (upward) size - 1 - vert else vert
                for (j in 0..1) {
                    val x = right - j
                    if (!isFunc[y][x]) {
                        var dark = bitAt(bitIdx)
                        bitIdx++
                        // 掩码 0：(x + y) % 2 == 0 时翻转
                        if ((x + y) % 2 == 0) dark = !dark
                        modules[y][x] = dark
                    }
                }
            }
            right -= 2
        }
        return Qr(version, size, modules)
    }
}