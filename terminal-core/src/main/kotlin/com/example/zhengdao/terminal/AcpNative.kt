// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * P4 ACP 原生会话薄桥：进程、JSON-RPC 协议状态机、登录状态落盘全部在 Rust `acpsession.rs`。
 * Rust 不可用时一律 fail-closed（返回 null / false / 空列表），Kotlin 不保留回退实现。
 */
object AcpNative {

    data class RegistryEntry(
        val id: String,
        val label: String,
        val installed: Boolean,
        val cmd: String,
        val agentIds: List<String>,
    )

    data class AuthMethod(
        val id: String,
        val name: String,
        val description: String,
        val url: String,
    )

    data class PermissionOption(
        val optionId: String,
        val name: String,
        val kind: String,
    )

    sealed interface Event {
        data class Init(val agentName: String, val protocol: String, val authMethods: List<AuthMethod>) : Event
        data class AuthOk(val method: String) : Event
        data class SessionReady(val sessionId: String) : Event
        data class MessageChunk(val text: String) : Event
        data class ThoughtChunk(val text: String) : Event
        data class ToolCall(val id: String, val title: String, val status: String, val kind: String) : Event
        data class ToolUpdate(val id: String, val status: String, val detail: String) : Event
        data class Plan(val text: String) : Event
        data class PermissionRequest(
            val requestId: String,
            val toolCallId: String,
            val title: String,
            val kind: String,
            val options: List<PermissionOption>,
        ) : Event
        data class Done(val stopReason: String) : Event
        data class Failure(val phase: String, val message: String) : Event
        data class Stderr(val text: String) : Event
        data class Exited(val code: Int) : Event
        data class Info(val kind: String, val detail: String) : Event
    }

    private fun unescape(raw: String): String {
        if (!raw.contains('\\')) return raw
        val out = StringBuilder(raw.length)
        var i = 0
        while (i < raw.length) {
            val c = raw[i]
            if (c == '\\' && i + 1 < raw.length) {
                when (val n = raw[i + 1]) {
                    'n' -> out.append('\n')
                    'r' -> out.append('\r')
                    't' -> out.append('\t')
                    '\\' -> out.append('\\')
                    else -> out.append('\\').append(n)
                }
                i += 2
            } else {
                out.append(c)
                i++
            }
        }
        return out.toString()
    }

    fun registry(rootfs: File, home: File): List<RegistryEntry>? {
        val raw = CoreNative.op("acp.registry", rootfs.absolutePath, home.absolutePath, null, null) ?: return null
        if (raw.isBlank()) return emptyList()
        return raw.lines().filter { it.isNotBlank() }.mapNotNull { line ->
            val c = line.split('\t')
            if (c.size < 5) return@mapNotNull null
            RegistryEntry(
                id = c[0],
                label = c[1],
                installed = c[2] == "1",
                cmd = c[3],
                agentIds = c[4].split(',').filter { it.isNotBlank() },
            )
        }
    }

    fun start(prootBin: File, rootfs: File, home: File, appId: String, cwd: String = "/root"): Long? =
        CoreNative.op(
            "acp.start",
            prootBin.absolutePath,
            rootfs.absolutePath,
            home.absolutePath,
            "$appId\n$cwd",
        )?.trim()?.toLongOrNull()

    fun initialize(handle: Long, clientName: String = "zhengdao-term"): Boolean =
        CoreNative.op("acp.initialize", handle.toString(), clientName, null, null) == "ok"

    fun newSession(handle: Long, cwd: String = "/root"): Boolean =
        CoreNative.op("acp.new_session", handle.toString(), cwd, null, null) == "ok"

    fun prompt(handle: Long, text: String): Boolean =
        CoreNative.op("acp.prompt", handle.toString(), text, null, null) == "ok"

    fun cancelPrompt(handle: Long): Boolean =
        CoreNative.op("acp.cancel_prompt", handle.toString(), null, null, null) == "ok"

    fun authenticate(handle: Long, methodId: String): Boolean =
        CoreNative.op("acp.authenticate", handle.toString(), methodId, null, null) == "ok"

    fun permission(handle: Long, requestId: String, optionId: String?): Boolean =
        CoreNative.op("acp.permission", handle.toString(), requestId, optionId ?: "", null) == "ok"

    fun stop(handle: Long): Boolean =
        CoreNative.op("acp.stop", handle.toString(), null, null, null) == "ok"

    fun release(handle: Long) {
        CoreNative.op("acp.release", handle.toString(), null, null, null)
    }

    fun loginGet(home: File, appId: String): String? =
        CoreNative.op("acp.login_get", home.absolutePath, appId, null, null)

    fun loginSet(home: File, appId: String, json: String): Boolean =
        CoreNative.op("acp.login_set", home.absolutePath, appId, json, null) == "1"

    /** 轮询下一次输出的语义事件；wait / 无效行返回 null。 */
    fun poll(handle: Long): Event? {
        val raw = CoreNative.op("acp.poll", handle.toString(), null, null, null) ?: return null
        if (raw.isBlank() || raw == "wait") return null
        return parseEvent(raw)
    }

    internal fun parseEvent(raw: String): Event? {
        val c = raw.split('\t')
        return when (c.firstOrNull()) {
            "init" -> {
                val methods = if (c.size >= 4 && c[3].isNotEmpty()) {
                    c[3].split('\u001e').mapNotNull { rec ->
                        val f = rec.split('\u001f')
                        if (f.isEmpty() || f[0].isEmpty()) null else AuthMethod(
                            id = unescape(f[0]),
                            name = unescape(f.getOrElse(1) { "" }),
                            description = unescape(f.getOrElse(2) { "" }),
                            url = unescape(f.getOrElse(3) { "" }),
                        )
                    }
                } else emptyList()
                Event.Init(
                    agentName = unescape(c.getOrElse(1) { "ACP Agent" }),
                    protocol = unescape(c.getOrElse(2) { "" }),
                    authMethods = methods,
                )
            }
            "auth" -> Event.AuthOk(unescape(c.getOrElse(2) { "" }))
            "session" -> Event.SessionReady(unescape(c.getOrElse(1) { "" }))
            "chunk" -> Event.MessageChunk(unescape(c.getOrElse(1) { "" }))
            "thought" -> Event.ThoughtChunk(unescape(c.getOrElse(1) { "" }))
            "tool" -> Event.ToolCall(
                id = unescape(c.getOrElse(1) { "" }),
                title = unescape(c.getOrElse(2) { "工具调用" }),
                status = unescape(c.getOrElse(3) { "pending" }),
                kind = unescape(c.getOrElse(4) { "" }),
            )
            "tool_update" -> Event.ToolUpdate(
                id = unescape(c.getOrElse(1) { "" }),
                status = unescape(c.getOrElse(2) { "" }),
                detail = unescape(c.getOrElse(3) { "" }),
            )
            "plan" -> Event.Plan(unescape(c.getOrElse(1) { "" }))
            "perm" -> {
                val options = if (c.size >= 6 && c[5].isNotEmpty()) {
                    c[5].split('\u001e').mapNotNull { rec ->
                        val f = rec.split('\u001f')
                        if (f.isEmpty() || f[0].isEmpty()) null else PermissionOption(
                            optionId = unescape(f[0]),
                            name = unescape(f.getOrElse(1) { f[0] }),
                            kind = unescape(f.getOrElse(2) { "" }),
                        )
                    }
                } else emptyList()
                Event.PermissionRequest(
                    requestId = unescape(c.getOrElse(1) { "" }),
                    toolCallId = unescape(c.getOrElse(2) { "" }),
                    title = unescape(c.getOrElse(3) { "工具调用需要确认" }),
                    kind = unescape(c.getOrElse(4) { "" }),
                    options = options,
                )
            }
            "done" -> Event.Done(unescape(c.getOrElse(1) { "end_turn" }))
            "error" -> Event.Failure(
                phase = unescape(c.getOrElse(1) { "error" }),
                message = unescape(c.getOrElse(2) { "ACP 错误" }),
            )
            "stderr" -> Event.Stderr(unescape(c.getOrElse(1) { "" }))
            "exit" -> Event.Exited(c.getOrElse(1) { "-1" }.toIntOrNull() ?: -1)
            "update" -> Event.Info(
                kind = unescape(c.getOrElse(1) { "update" }),
                detail = unescape(c.getOrElse(2) { "" }),
            )
            "response" -> Event.Info("response", unescape(c.getOrElse(1) { "" }))
            else -> null
        }
    }
}