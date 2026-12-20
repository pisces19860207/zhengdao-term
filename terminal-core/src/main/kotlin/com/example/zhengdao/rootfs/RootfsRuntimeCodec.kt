// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

/**
 * T13 阶段 1：Kotlin 薄壳与 Rust `runtime.*` / `rootfsdelta.*` op 之间的字段编解码。
 *
 * 只做参数/返回值的十六进制编解码，不承载任何策略判断；所有决策规则唯一真源在
 * `rust/core/src/runtime_policy.rs` 与 `rust/core/src/rootfscache.rs`。
 */
internal object RootfsRuntimeCodec {

    fun hex(s: String): String {
        val bytes = s.toByteArray(Charsets.UTF_8)
        val out = StringBuilder(bytes.size * 2)
        for (b in bytes) {
            val v = b.toInt() and 0xff
            out.append(HEX[v ushr 4]).append(HEX[v and 0x0f])
        }
        return out.toString()
    }

    fun optHex(s: String?): String = s?.let { hex(it) } ?: "-"

    fun unhex(raw: String): String {
        if (raw.isEmpty()) return ""
        val bytes = ByteArray(raw.length / 2)
        var i = 0
        while (i + 1 < raw.length) {
            val hi = raw[i].digitToIntOrNull(16) ?: 0
            val lo = raw[i + 1].digitToIntOrNull(16) ?: 0
            bytes[i / 2] = ((hi shl 4) or lo).toByte()
            i += 2
        }
        return String(bytes, Charsets.UTF_8)
    }

    fun unhexOpt(raw: String): String? = if (raw == "-") null else unhex(raw)

    /**
     * 把 `RootfsIndexFetcher.FetchResult` 编成 Rust 可解析的行载荷（首行 kind，次行 source hex）。
     * 调用方可在末尾继续追加字段行。
     */
    fun fetchLines(result: RootfsIndexFetcher.FetchResult): MutableList<String> {
        val lines = mutableListOf<String>()
        when (result) {
            is RootfsIndexFetcher.FetchResult.Ok -> {
                lines += "ok"
                lines += hex(result.source)
                val idx = result.index
                lines += idx.schema.toString()
                lines += hex(idx.distro)
                lines += hex(idx.version)
                lines += optHex(idx.env)
                lines += hex(idx.url)
                lines += hex(idx.sha256)
                lines += idx.size.toString()
                lines += optHex(idx.manifestUrl)
                val p = idx.patch
                if (p == null) {
                    lines += "0"
                } else {
                    lines += "1"
                    lines += hex(p.from)
                    lines += hex(p.url)
                    lines += hex(p.sha256)
                    lines += p.size.toString()
                }
            }
            RootfsIndexFetcher.FetchResult.Unreachable -> {
                lines += "unreachable"
                lines += ""
            }
            is RootfsIndexFetcher.FetchResult.Unsigned -> {
                lines += "unsigned"
                lines += hex(result.source)
            }
            is RootfsIndexFetcher.FetchResult.BadSignature -> {
                lines += "bad_signature"
                lines += hex(result.source)
            }
            is RootfsIndexFetcher.FetchResult.Malformed -> {
                lines += "malformed"
                lines += hex(result.source)
            }
        }
        return lines
    }

    private const val HEX = "0123456789abcdef"
}