// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

/**
 * T13 阶段 1/3b：Kotlin 薄壳与 Rust `runtime.*` / `rootfsdelta.*` op 之间的字段编解码。
 *
 * 只做参数/返回值的十六进制编解码与密封类还原，不承载任何策略判断；所有决策规则唯一真源在
 * `rust/core/src/runtime_policy.rs`、`runtime_rootfs.rs` 与 `rootfscache.rs`。
 */
internal object RootfsRuntimeCodec {

    data class LogEvent(val level: String, val message: String)

    data class CheckResponse(
        val fetch: RootfsIndexFetcher.FetchResult,
        val events: List<LogEvent>,
        val decision: EnvUpdatePolicy.Decision,
        val marker: RootfsMarker.Data?,
    )

    /** 顺序读取 Rust 行协议响应；缺行时返回 null，由调用方 fail-closed。 */
    class LineCursor(raw: String) {
        private val lines = raw.split('\n')
        private var pos = 0
        fun next(): String? = lines.getOrNull(pos++)
        fun expect(token: String): Boolean = next() == token
    }

    fun hex(s: String): String {
        val bytes = s.toByteArray(Charsets.UTF_8)
        val out = StringBuilder(bytes.size * 2)
        for (b in bytes) {
            val v = b.toInt() and 0xff
            out.append(HEX[v ushr 4]).append(HEX[v and 0x0f])
        }
        return out.toString()
    }

    fun hexBytes(bytes: ByteArray): String {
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

    /** 新行协议的严格解码：长度必须为偶数且每字符均为十六进制，否则返回 null。 */
    fun unhexStrict(raw: String): String? {
        if (raw.isEmpty()) return ""
        if (raw.length % 2 != 0) return null
        if (raw.any { it.digitToIntOrNull(16) == null }) return null
        return unhex(raw)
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

    private data class OptLine(val value: String?)

    /** 从游标读一行可选十六进制（`-` 表示缺失）；缺行或格式非法返回 null。 */
    private fun decodeOptLine(c: LineCursor): OptLine? {
        val raw = c.next() ?: return null
        if (raw == "-") return OptLine(null)
        val v = unhexStrict(raw) ?: return null
        return OptLine(v)
    }

    /** 解 Rust `runtime.rootfs_fetch_index` / `runtime.rootfs_check_update` 的 FETCH 段。 */
    private fun decodeFetch(c: LineCursor): RootfsIndexFetcher.FetchResult? {
        val kind = c.next() ?: return null
        val source = unhexStrict(c.next() ?: return null) ?: return null
        return when (kind) {
            "ok" -> {
                val schema = c.next()?.toIntOrNull() ?: return null
                val distro = unhexStrict(c.next() ?: return null) ?: return null
                val version = unhexStrict(c.next() ?: return null) ?: return null
                val envLine = decodeOptLine(c) ?: return null
                val env = envLine.value?.lowercase()
                val url = unhexStrict(c.next() ?: return null) ?: return null
                val sha256 = unhexStrict(c.next() ?: return null) ?: return null
                val size = c.next()?.toLongOrNull() ?: return null
                val manifestLine = decodeOptLine(c) ?: return null
                val hasPatch = c.next() ?: return null
                val patch = when (hasPatch) {
                    "0" -> null
                    "1" -> {
                        val from = unhexStrict(c.next() ?: return null) ?: return null
                        val purl = unhexStrict(c.next() ?: return null) ?: return null
                        val psha = unhexStrict(c.next() ?: return null) ?: return null
                        val psize = c.next()?.toLongOrNull() ?: return null
                        PatchRef(from.lowercase(), purl, psha, psize)
                    }
                    else -> return null
                }
                RootfsIndexFetcher.FetchResult.Ok(
                    RootfsIndex(
                        schema = schema,
                        distro = distro,
                        version = version,
                        env = env,
                        url = url,
                        sha256 = sha256,
                        size = size,
                        manifestUrl = manifestLine.value,
                        patch = patch,
                    ),
                    source,
                )
            }
            "unreachable" -> RootfsIndexFetcher.FetchResult.Unreachable
            "unsigned" -> RootfsIndexFetcher.FetchResult.Unsigned(source)
            "bad_signature" -> RootfsIndexFetcher.FetchResult.BadSignature(source)
            "malformed" -> RootfsIndexFetcher.FetchResult.Malformed(source)
            else -> null
        }
    }

    private fun decodeEvents(c: LineCursor): List<LogEvent>? {
        if (!c.expect("EVENTS")) return null
        val n = c.next()?.toIntOrNull()?.takeIf { it >= 0 } ?: return null
        val out = ArrayList<LogEvent>(n)
        repeat(n) {
            val line = c.next() ?: return null
            val tab = line.indexOf('\t')
            if (tab <= 0) return null
            val level = line.substring(0, tab)
            if (level != "info" && level != "warn" && level != "runlog") return null
            val msg = unhexStrict(line.substring(tab + 1)) ?: return null
            out += LogEvent(level, msg)
        }
        return out
    }

    /** 解 Rust `runtime_policy::encode_decision` 行；损坏返回 null。 */
    fun decodeDecision(c: LineCursor): EnvUpdatePolicy.Decision? {
        return when (c.next()) {
            "UP_TO_DATE" -> {
                val distro = unhexStrict(c.next() ?: return null) ?: return null
                val env = unhexStrict(c.next() ?: return null) ?: return null
                val backfill = decodeOptLine(c) ?: return null
                EnvUpdatePolicy.Decision.UpToDate(distro, env, backfill.value)
            }
            "UPDATE" -> {
                val distro = unhexStrict(c.next() ?: return null) ?: return null
                val latest = unhexStrict(c.next() ?: return null) ?: return null
                val installed = decodeOptLine(c) ?: return null
                val canDeltaRaw = c.next() ?: return null
                val legacyRaw = c.next() ?: return null
                if ((canDeltaRaw != "0" && canDeltaRaw != "1") ||
                    (legacyRaw != "0" && legacyRaw != "1")
                ) return null
                val canDelta = canDeltaRaw == "1"
                val legacy = legacyRaw == "1"
                val fullSize = c.next()?.toLongOrNull() ?: return null
                val patchSize = c.next()?.toLongOrNull() ?: return null
                EnvUpdatePolicy.Decision.UpdateAvailable(
                    distro, latest, installed.value, canDelta, legacy, fullSize, patchSize,
                )
            }
            "UNAVAILABLE" -> {
                val message = unhexStrict(c.next() ?: return null) ?: return null
                val log = unhexStrict(c.next() ?: return null) ?: return null
                EnvUpdatePolicy.Decision.Unavailable(message, log)
            }
            else -> null
        }
    }

    fun decodeFetchResponse(raw: String): Pair<RootfsIndexFetcher.FetchResult, List<LogEvent>>? {
        val c = LineCursor(raw)
        if (!c.expect("V1") || !c.expect("FETCH")) return null
        val fetch = decodeFetch(c) ?: return null
        val events = decodeEvents(c) ?: return null
        return fetch to events
    }

    fun decodeCheckResponse(raw: String): CheckResponse? {
        val c = LineCursor(raw)
        if (!c.expect("V1") || !c.expect("FETCH")) return null
        val fetch = decodeFetch(c) ?: return null
        val events = decodeEvents(c) ?: return null
        if (!c.expect("DECISION")) return null
        val decision = decodeDecision(c) ?: return null
        if (!c.expect("MARKER")) return null
        val tag = c.next() ?: return null
        val marker: RootfsMarker.Data? = when (tag) {
            "0" -> null
            "1" -> {
                val distro = decodeOptLine(c) ?: return null
                val env = decodeOptLine(c) ?: return null
                val at = decodeOptLine(c) ?: return null
                val sha = decodeOptLine(c) ?: return null
                RootfsMarker.Data(distro.value, env.value, at.value, sha.value)
            }
            else -> return null
        }
        return CheckResponse(fetch, events, decision, marker)
    }

    private const val HEX = "0123456789abcdef"
}