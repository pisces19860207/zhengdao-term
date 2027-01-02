// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * P4 ACP 原生会话薄桥：进程、JSON-RPC 协议状态机、fs/terminal 能力、媒体表、登录状态落盘
 * 全部在 Rust `acpsession.rs` / `acpfs.rs` / `acpterm.rs`。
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

    data class Location(val path: String, val line: Int?)

    data class PlanEntry(
        val content: String,
        val priority: String,
        val status: String,
    )

    data class AvailableCommand(
        val name: String,
        val description: String,
        val inputHint: String,
    )

    data class ModeOption(
        val id: String,
        val name: String,
        val description: String,
    )

    data class ConfigChoice(
        val value: String,
        val name: String,
        val description: String,
    )

    data class ConfigOption(
        val id: String,
        val name: String,
        val description: String,
        val category: String,
        val currentValue: String,
        val choices: List<ConfigChoice>,
    )

    sealed interface ContentItem {
        data class Text(val text: String) : ContentItem
        data class Diff(val path: String, val oldText: String, val newText: String) : ContentItem
        data class Terminal(val terminalId: String) : ContentItem
        data class Image(val mediaId: String, val mime: String, val uri: String, val size: Long) : ContentItem
        data class Audio(val mediaId: String, val mime: String, val uri: String, val size: Long) : ContentItem
        data class ResourceLink(
            val name: String,
            val uri: String,
            val mime: String,
            val description: String,
            val size: Long?,
        ) : ContentItem
        data class ResourceText(val uri: String, val mime: String, val text: String) : ContentItem
        data class ResourceBlob(val mediaId: String, val mime: String, val uri: String, val size: Long) : ContentItem
        data class Unknown(val type: String) : ContentItem
    }

    data class TerminalSnapshot(
        val output: String,
        val truncated: Boolean,
        val exitCode: Int?,
        val released: Boolean,
    )

    data class PromptAttachment(
        val kind: String,
        val guestPath: String,
        val name: String,
        val mime: String,
        val size: Long,
    )

    sealed interface Event {
        data class Init(
            val agentName: String,
            val protocol: String,
            val authMethods: List<AuthMethod>,
            val promptImage: Boolean = false,
            val promptAudio: Boolean = false,
            val promptEmbeddedContext: Boolean = false,
        ) : Event

        data class AuthOk(val method: String) : Event
        data class SessionReady(val sessionId: String) : Event
        data class MessageChunk(val text: String) : Event
        data class ThoughtChunk(val text: String) : Event

        data class ToolCall(
            val id: String,
            val title: String,
            val status: String,
            val kind: String,
            val locations: List<Location> = emptyList(),
            val rawInput: String = "",
            val rawOutput: String = "",
            val content: List<ContentItem> = emptyList(),
        ) : Event

        data class ToolUpdate(
            val id: String,
            val title: String = "",
            val status: String = "",
            val kind: String = "",
            val locations: List<Location> = emptyList(),
            val rawInput: String = "",
            val rawOutput: String = "",
            val content: List<ContentItem> = emptyList(),
        ) : Event

        data class Plan(val entries: List<PlanEntry>) : Event
        data class Commands(val commands: List<AvailableCommand>) : Event
        data class Modes(val currentModeId: String, val modes: List<ModeOption>) : Event
        data class ModeCurrent(val modeId: String) : Event
        data class ConfigClear(val placeholder: Int = 0) : Event
        data class ConfigItem(val option: ConfigOption) : Event
        data class ConfigValue(val configId: String, val value: String) : Event
        data class Media(val item: ContentItem) : Event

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

    internal fun unescape(raw: String): String {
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

    private fun records(raw: String): List<String> =
        if (raw.isEmpty()) emptyList() else raw.split('\u001e')

    private fun fields(record: String): List<String> = record.split('\u001f')

    private fun parseLocations(raw: String): List<Location> = records(raw).mapNotNull { rec ->
        val f = fields(rec)
        val path = unescape(f.getOrElse(0) { "" })
        if (path.isEmpty()) return@mapNotNull null
        Location(path, f.getOrElse(1) { "" }.toIntOrNull())
    }

    internal fun parseContentItem(record: String): ContentItem? {
        val f = fields(record)
        if (f.isEmpty()) return null
        val type = f[0]
        fun str(i: Int): String = unescape(f.getOrElse(i) { "" })
        fun num(i: Int): Long = f.getOrElse(i) { "0" }.toLongOrNull() ?: 0L
        return when (type) {
            "text" -> ContentItem.Text(str(1))
            "diff" -> ContentItem.Diff(str(1), str(2), str(3))
            "terminal" -> ContentItem.Terminal(str(1))
            "image" -> ContentItem.Image(str(1), str(2), str(3), num(4))
            "audio" -> ContentItem.Audio(str(1), str(2), str(3), num(4))
            "resource_link" -> ContentItem.ResourceLink(
                name = str(1),
                uri = str(2),
                mime = str(3),
                description = str(4),
                size = f.getOrElse(5) { "" }.toLongOrNull(),
            )
            "resource_text" -> ContentItem.ResourceText(str(1), str(2), str(3))
            "resource_blob" -> ContentItem.ResourceBlob(str(1), str(2), str(3), num(4))
            else -> ContentItem.Unknown(type)
        }
    }

    internal fun parseContentList(raw: String): List<ContentItem> =
        records(raw).mapNotNull { parseContentItem(it) }

    private fun parsePlan(raw: String): List<PlanEntry> = records(raw).map { rec ->
        val f = fields(rec)
        PlanEntry(
            content = unescape(f.getOrElse(0) { "" }),
            priority = unescape(f.getOrElse(1) { "" }),
            status = unescape(f.getOrElse(2) { "" }),
        )
    }

    private fun parseCommands(raw: String): List<AvailableCommand> = records(raw).mapNotNull { rec ->
        val f = fields(rec)
        val name = unescape(f.getOrElse(0) { "" })
        if (name.isEmpty()) return@mapNotNull null
        AvailableCommand(
            name = name,
            description = unescape(f.getOrElse(1) { "" }),
            inputHint = unescape(f.getOrElse(2) { "" }),
        )
    }

    private fun parseModes(raw: String): List<ModeOption> = records(raw).mapNotNull { rec ->
        val f = fields(rec)
        val id = unescape(f.getOrElse(0) { "" })
        if (id.isEmpty()) return@mapNotNull null
        ModeOption(id, unescape(f.getOrElse(1) { id }), unescape(f.getOrElse(2) { "" }))
    }

    private fun parseConfigChoices(raw: String): List<ConfigChoice> = records(raw).mapNotNull { rec ->
        val f = fields(rec)
        if (f.isEmpty()) return@mapNotNull null
        val value = unescape(f[0])
        ConfigChoice(
            value = value,
            name = unescape(f.getOrElse(1) { value }),
            description = unescape(f.getOrElse(2) { "" }),
        )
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

    fun start(
        launcherBin: File,
        rootfs: File,
        home: File,
        appId: String,
        cwd: String = "/root",
        workspaceHost: String? = null,
        storeRoot: String? = null,
        sharedStorage: Boolean = false,
    ): Long? {
        val payload = buildString {
            append(appId).append('\n')
            append(cwd).append('\n')
            append(workspaceHost ?: "").append('\n')
            append(storeRoot ?: "").append('\n')
            append(if (sharedStorage) "1" else "0")
        }
        return CoreNative.op("acp.start", launcherBin.absolutePath, rootfs.absolutePath, home.absolutePath, payload)
            ?.trim()?.toLongOrNull()
    }

    fun initialize(handle: Long, clientName: String = "zhengdao-term"): Boolean =
        CoreNative.op("acp.initialize", handle.toString(), clientName, null, null) == "ok"

    fun newSession(handle: Long, cwd: String = "/root"): Boolean =
        CoreNative.op("acp.new_session", handle.toString(), cwd, null, null) == "ok"

    private fun sanitizeAttachmentField(raw: String): String = raw
        .replace('\t', ' ')
        .replace('\n', ' ')
        .replace('\r', ' ')
        .replace('\u0000', ' ')
        .trim()

    fun encodeAttachments(attachments: List<PromptAttachment>): String =
        attachments.joinToString("\n") { a ->
            listOf(a.kind, a.guestPath, a.name, a.mime, a.size.toString())
                .joinToString("\t") { sanitizeAttachmentField(it) }
        }

    fun prompt(handle: Long, text: String, attachments: List<PromptAttachment> = emptyList()): Boolean =
        CoreNative.op(
            "acp.prompt",
            handle.toString(),
            text,
            if (attachments.isEmpty()) "" else encodeAttachments(attachments),
            null,
        ) == "ok"

    fun setMode(handle: Long, modeId: String): Boolean =
        CoreNative.op("acp.set_mode", handle.toString(), modeId, null, null) == "ok"

    fun setConfigOption(handle: Long, configId: String, value: String): Boolean =
        CoreNative.op("acp.set_config_option", handle.toString(), configId, value, null) == "ok"

    fun readTextPreview(handle: Long, path: String, line: Int? = null, limit: Int? = null): String? =
        CoreNative.op(
            "acp.read_text",
            handle.toString(),
            path,
            line?.toString(),
            limit?.toString(),
        )

    fun termRead(handle: Long, terminalId: String): TerminalSnapshot? {
        val raw = CoreNative.op("acp.term_read", handle.toString(), terminalId, null, null) ?: return null
        val c = raw.split('\t', limit = 4)
        if (c.size < 4) return null
        return TerminalSnapshot(
            truncated = c[0] == "1",
            exitCode = c[1].trim().toIntOrNull(),
            released = c[2] == "1",
            output = unescape(c[3]),
        )
    }

    fun mediaGet(handle: Long, mediaId: String): String? {
        if (mediaId.isEmpty()) return null
        return CoreNative.op("acp.media_get", handle.toString(), mediaId, null, null)
    }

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
                    promptImage = c.getOrElse(4) { "0" } == "1",
                    promptAudio = c.getOrElse(5) { "0" } == "1",
                    promptEmbeddedContext = c.getOrElse(6) { "0" } == "1",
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
                locations = parseLocations(c.getOrElse(5) { "" }),
                rawInput = unescape(c.getOrElse(6) { "" }),
                rawOutput = unescape(c.getOrElse(7) { "" }),
                content = parseContentList(c.getOrElse(8) { "" }),
            )
            "tool_update" -> Event.ToolUpdate(
                id = unescape(c.getOrElse(1) { "" }),
                title = unescape(c.getOrElse(2) { "" }),
                status = unescape(c.getOrElse(3) { "" }),
                kind = unescape(c.getOrElse(4) { "" }),
                locations = parseLocations(c.getOrElse(5) { "" }),
                rawInput = unescape(c.getOrElse(6) { "" }),
                rawOutput = unescape(c.getOrElse(7) { "" }),
                content = parseContentList(c.getOrElse(8) { "" }),
            )
            "plan" -> Event.Plan(parsePlan(c.getOrElse(1) { "" }))
            "commands" -> Event.Commands(parseCommands(c.getOrElse(1) { "" }))
            "modes" -> Event.Modes(
                currentModeId = unescape(c.getOrElse(1) { "" }),
                modes = parseModes(c.getOrElse(2) { "" }),
            )
            "mode_current" -> Event.ModeCurrent(unescape(c.getOrElse(1) { "" }))
            "config_clear" -> Event.ConfigClear()
            "config_item" -> {
                val choices = parseConfigChoices(c.getOrElse(6) { "" })
                val value = unescape(c.getOrElse(5) { "" })
                Event.ConfigItem(
                    ConfigOption(
                        id = unescape(c.getOrElse(1) { "" }),
                        name = unescape(c.getOrElse(2) { "" }),
                        description = unescape(c.getOrElse(3) { "" }),
                        category = unescape(c.getOrElse(4) { "" }),
                        currentValue = value,
                        choices = choices,
                    )
                )
            }
            "config_value" -> Event.ConfigValue(
                configId = unescape(c.getOrElse(1) { "" }),
                value = unescape(c.getOrElse(2) { "" }),
            )
            "media" -> parseContentItem(c.getOrElse(1) { "" })?.let { Event.Media(it) }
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