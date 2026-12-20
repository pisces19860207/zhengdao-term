// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

/**
 * T13 阶段 2：`runtime.prepare_launch` 的纯字段编解码。
 *
 * 本文件不承载任何启动策略、路径判断或磁盘副作用；所有规则唯一真源在
 * `rust/core/src/runtime_launch.rs`。这里只做十六进制字段打包与回执解码。
 */
internal object RuntimeLaunchCodec {

    sealed interface Event {
        data class Log(val text: String) : Event
        data class Resolve(val id: String) : Event
        data class Report(
            val id: String,
            val title: String,
            val detail: String,
            val actionLabel: String?,
            val actionId: String?,
        ) : Event
        data object KbRefresh : Event
    }

    data class DecodedPlan(
        val cmd: String,
        val args: List<String>,
        val env: List<String>,
        val isFallback: Boolean,
        val events: List<Event>,
        val fatalKind: String?,
        val fatal: String?,
    )

    fun hex(s: String): String {
        val bytes = s.toByteArray(Charsets.UTF_8)
        val out = StringBuilder(bytes.size * 2)
        for (b in bytes) {
            val v = b.toInt() and 0xff
            out.append(HEX[v ushr 4]).append(HEX[v and 0x0f])
        }
        return out.toString()
    }

    private fun optHex(s: String?): String = if (s == null) "-" else hex(s)

    fun unhex(raw: String): String {
        require(raw.length % 2 == 0) { "非法十六进制长度: ${raw.length}" }
        val bytes = ByteArray(raw.length / 2)
        var i = 0
        while (i < raw.length) {
            val hi = raw[i].digitToIntOrNull(16) ?: error("非法十六进制字符")
            val lo = raw[i + 1].digitToIntOrNull(16) ?: error("非法十六进制字符")
            bytes[i / 2] = ((hi shl 4) or lo).toByte()
            i += 2
        }
        return String(bytes, Charsets.UTF_8)
    }

    private fun unhexOpt(raw: String): String? = if (raw == "-") null else unhex(raw)

    fun encodePayload(
        filesDir: String,
        cacheDir: String,
        nativeDir: String,
        rootfsDir: String,
        homeDir: String,
        prootBin: String,
        wsHost: String,
        storeRoot: String,
        guestRoot: String,
        wsShared: Boolean,
        storageGranted: Boolean,
        memLimitRaw: String?,
        pinned: Map<String, String>,
    ): String {
        val lines = mutableListOf<String>()
        lines += "files=${hex(filesDir)}"
        lines += "cache=${hex(cacheDir)}"
        lines += "native=${hex(nativeDir)}"
        lines += "rootfs=${hex(rootfsDir)}"
        lines += "home=${hex(homeDir)}"
        lines += "proot_bin=${hex(prootBin)}"
        lines += "ws_host=${hex(wsHost)}"
        lines += "store_root=${hex(storeRoot)}"
        lines += "guest_root=${hex(guestRoot)}"
        lines += "ws_shared=${if (wsShared) "1" else "0"}"
        lines += "storage_granted=${if (storageGranted) "1" else "0"}"
        lines += "mem_limit=${optHex(memLimitRaw)}"
        for ((name, sha) in pinned) {
            lines += "pinned=${hex("$name\t$sha")}"
        }
        return lines.joinToString("\n")
    }

    fun decode(raw: String): DecodedPlan {
        var cmd = ""
        val args = mutableListOf<String>()
        val env = mutableListOf<String>()
        var isFallback = false
        val events = mutableListOf<Event>()
        var fatalKind: String? = null
        var fatal: String? = null
        for (line in raw.split('\n')) {
            if (line.isEmpty()) continue
            val eq = line.indexOf('=')
            check(eq > 0) { "非法回执行: $line" }
            val key = line.substring(0, eq)
            val value = line.substring(eq + 1)
            when (key) {
                "cmd" -> cmd = unhex(value)
                "arg" -> args += unhex(value)
                "env" -> env += unhex(value)
                "is_fallback" -> isFallback = value == "1"
                "fatal_kind" -> fatalKind = value
                "fatal" -> fatal = unhex(value)
                "event.log" -> events += Event.Log(unhex(value))
                "event.resolve" -> events += Event.Resolve(unhex(value))
                "event.kb_refresh" -> events += Event.KbRefresh
                "event.issue" -> {
                    val f = value.split('\t')
                    check(f.size == 5) { "非法 issue 事件: $value" }
                    events += Event.Report(
                        id = unhex(f[0]),
                        title = unhex(f[1]),
                        detail = unhex(f[2]),
                        actionLabel = unhexOpt(f[3]),
                        actionId = unhexOpt(f[4]),
                    )
                }
                else -> error("未知回执字段: $key")
            }
        }
        return DecodedPlan(cmd, args, env, isFallback, events, fatalKind, fatal)
    }

    private const val HEX = "0123456789abcdef"
}