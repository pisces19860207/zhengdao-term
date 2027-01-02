// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * P2 Agent 管理页宿主侧薄桥：读写 `~/.zhengdao/installed.json`、按清单卸载、直下包解包校验。
 * 具体 JSON/路径安全/解包逻辑全在 Rust `agentstore.rs`；Rust 不可用时一律 fail-closed 返回 null。
 */
object AgentStore {

    data class Record(
        val channel: String,
        val version: String,
        val entry: String,
        val files: List<String>,
        val configs: List<String>,
    )

    private fun homeDir(home: File) = home.absolutePath

    fun get(home: File, id: String): Record? {
        val raw = CoreNative.op("agent.record.get", homeDir(home), id, null, null) ?: return null
        if (raw.isBlank()) return null
        val lines = raw.lines()
        val channel = lines.getOrNull(0).orEmpty()
        val version = lines.getOrNull(1).orEmpty()
        val entry = lines.getOrNull(2).orEmpty()
        val files = mutableListOf<String>()
        val configs = mutableListOf<String>()
        var section = 0
        for (i in 3 until lines.size) {
            val line = lines[i].trim()
            when (line) {
                "--files" -> section = 1
                "--configs" -> section = 2
                "" -> Unit
                else -> when (section) {
                    1 -> files += line
                    2 -> configs += line
                }
            }
        }
        return Record(channel, version, entry, files, configs)
    }

    fun put(home: File, id: String, rec: Record): Boolean {
        if (rec.channel !in setOf("apt", "direct", "script")) return false
        val payload = buildString {
            appendLine(rec.channel)
            appendLine(rec.version)
            appendLine(rec.entry)
            appendLine("--files")
            rec.files.forEach { appendLine(it) }
            appendLine("--configs")
            rec.configs.forEach { appendLine(it) }
        }
        return CoreNative.op("agent.record.put", homeDir(home), id, payload, null) != null
    }

    fun delete(home: File, id: String): Boolean =
        CoreNative.op("agent.record.delete", homeDir(home), id, null, null) != null

    /** 按记录卸载；clearConfig=false 时保留配置目录（默认保留用户配置）。返回删除条目文本或 null。 */
    fun uninstall(home: File, rootfs: File, id: String, clearConfig: Boolean): String? =
        CoreNative.op(
            "agent.uninstall",
            homeDir(home),
            rootfs.absolutePath,
            id,
            if (clearConfig) "1" else "0",
        )

    /**
     * direct 渠道入口软链：把 guest `entry`（如 /root/.local/bin/hermes）指向包内 wrapper。
     * 只创建/替换软链，拒绝覆盖普通文件；路径安全与 O_NOFOLLOW 遍历在 Rust 侧。
     */
    fun linkEntry(home: File, rootfs: File, entryGuest: String, targetGuest: String): String? =
        CoreNative.op(
            "agent.entry.link",
            homeDir(home),
            rootfs.absolutePath,
            entryGuest,
            targetGuest,
        )

    /**
     * 校验 sha256 并把直下归档解包到 guest 路径（/root/... 或系统目录）。
     * tar/tar.gz/tar.zst 直接解包；AppImage 需传 [launcherBin] 与共享目录参数，
     * 由 Rust 通过虚径启动器在 guest 内执行 --appimage-extract。成功返回汇报文本。
     */
    fun extractDirect(
        home: File,
        rootfs: File,
        archive: File,
        destGuest: String,
        sha256: String,
        launcherBin: String? = null,
        workspaceHost: String? = null,
        storeRoot: String? = null,
        sharedStorage: Boolean = false,
    ): String? =
        CoreNative.op(
            "agent.extract",
            homeDir(home),
            rootfs.absolutePath,
            archive.absolutePath,
            listOf(
                destGuest,
                sha256,
                launcherBin.orEmpty(),
                workspaceHost.orEmpty(),
                storeRoot.orEmpty(),
                if (sharedStorage) "1" else "0",
            ).joinToString("\n"),
        )
}