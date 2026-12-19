// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import android.os.Process
import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * 通用工作台的原生桥：优先走 Rust Core（`proc.snapshot` / `net.listen_ports` /
 * `term.command_risk`），native 不可用或旧 .so 缺 op 时回退 Kotlin 实现，调用方无感知。
 */
object WorkbenchNative {

    data class ProcRow(
        val pid: Int,
        val name: String,
        val rssKb: Long,
        val cpuTicks: Long,
        val cmdline: String,
    )

    /** 当前应用 UID 的全部进程（除自身进程），按 RSS 从高到低。 */
    fun snapshot(
        procRoot: File = File("/proc"),
        uid: Int = Process.myUid(),
        selfPid: Int = Process.myPid(),
    ): List<ProcRow> {
        val raw = CoreNative.op("proc.snapshot", procRoot.absolutePath, uid.toString(), selfPid.toString())
            ?: return snapshotKotlin(procRoot, uid, selfPid)
        return parseRows(raw)
    }

    fun parseRows(raw: String): List<ProcRow> {
        if (raw.isBlank()) return emptyList()
        return raw.lineSequence().mapNotNull { line ->
            val c = line.split('\t')
            if (c.size < 5) return@mapNotNull null
            val pid = c[0].toIntOrNull() ?: return@mapNotNull null
            ProcRow(pid, c[1], c[2].toLongOrNull() ?: 0L, c[3].toLongOrNull() ?: 0L, c[4])
        }.toList()
    }

    fun listeningPorts(procRoot: File = File("/proc")): List<Int> {
        val raw = CoreNative.op("net.listen_ports", procRoot.absolutePath)
            ?: return listeningPortsKotlin(procRoot)
        return raw.lineSequence().mapNotNull { it.trim().toIntOrNull() }.sorted().distinct().toList()
    }

    data class ProcDetail(
        val pid: Int,
        val ppid: Int,
        val pgrp: Int,
        val uid: Int,
        val state: String,
        val cpuTicks: Long,
        val rssKb: Long,
        val cmdline: String,
    )

    /** 管理面板进程页：完整字段（PID/PPID/PGRP/UID/STAT/CPU ticks/RSS/cmdline）。 */
    fun listDetailed(
        procRoot: File = File("/proc"),
        uid: Int = Process.myUid(),
        selfPid: Int = Process.myPid(),
    ): List<ProcDetail> {
        val raw = CoreNative.op("proc.list", procRoot.absolutePath, uid.toString(), selfPid.toString())
            ?: return listDetailedKotlin(procRoot, uid, selfPid)
        return parseDetailed(raw)
    }

    fun parseDetailed(raw: String): List<ProcDetail> {
        if (raw.isBlank()) return emptyList()
        return raw.lineSequence().mapNotNull { line ->
            val c = line.split('\t')
            if (c.size < 8) return@mapNotNull null
            val pid = c[0].toIntOrNull() ?: return@mapNotNull null
            ProcDetail(
                pid = pid,
                ppid = c[1].toIntOrNull() ?: 0,
                pgrp = c[2].toIntOrNull() ?: 0,
                uid = c[3].toIntOrNull() ?: -1,
                state = c[4],
                cpuTicks = c[5].toLongOrNull() ?: 0L,
                rssKb = c[6].toLongOrNull() ?: 0L,
                cmdline = c.subList(7, c.size).joinToString("\t"),
            )
        }.toList()
    }

    internal fun listDetailedKotlin(procRoot: File, uid: Int, selfPid: Int): List<ProcDetail> {
        val dirs = procRoot.listFiles() ?: return emptyList()
        val rows = ArrayList<ProcDetail>()
        for (dir in dirs) {
            val pid = dir.name.toIntOrNull() ?: continue
            if (pid <= 1 || pid == selfPid) continue
            val stat = runCatching { File(dir, "stat").readText() }.getOrNull() ?: continue
            val end = stat.lastIndexOf(')')
            if (end < 0) continue
            val parts = stat.substring(end + 1).trim().split(Regex("\\s+"))
            if (parts.size < 13) continue
            val ppid = parts[1].toIntOrNull() ?: 0
            val pgrp = parts[2].toIntOrNull() ?: 0
            val ticks = (parts[11].toLongOrNull() ?: 0L) + (parts[12].toLongOrNull() ?: 0L)
            val status = runCatching { File(dir, "status").readText() }.getOrNull() ?: continue
            var rss = 0L
            var procUid: Int? = null
            for (line in status.lineSequence()) {
                when {
                    line.startsWith("VmRSS:") ->
                        rss = line.substringAfter(':').trim().substringBefore(' ').toLongOrNull() ?: 0L
                    line.startsWith("Uid:") ->
                        procUid = line.substringAfter(':').trim().substringBefore(' ').toIntOrNull()
                }
            }
            if (procUid != uid) continue
            val cmdline = runCatching {
                String(File(dir, "cmdline").readBytes(), Charsets.UTF_8)
                    .split('\u0000')
                    .filter { it.isNotEmpty() }
                    .joinToString(" ")
            }.getOrNull()?.takeIf { it.isNotBlank() }
                ?: stat.substringAfter('(').substringBeforeLast(')')
            rows += ProcDetail(pid, ppid, pgrp, uid, parts[0], ticks, rss, cmdline.take(300))
        }
        return rows.sortedWith(compareByDescending<ProcDetail> { it.rssKb }.thenBy { it.pid })
    }

    /**
     * 结束本应用 UID 的进程/进程组（Rust 侧二次校验保护名单与 UID）。
     * @return 成功返回 "TERM"/"KILL"；失败返回 null（调用方可读 `lastKillError`）。
     */
    @Volatile
    var lastKillError: String? = null

    fun kill(pid: Int, group: Boolean, protectedPids: List<Int>, procRoot: File = File("/proc")): Boolean {
        lastKillError = null
        val raw = CoreNative.op(
            "proc.kill",
            procRoot.absolutePath,
            pid.toString(),
            if (group) "1" else "0",
            protectedPids.filter { it > 1 }.joinToString(","),
        )
        if (raw == null) {
            lastKillError = if (CoreNative.isRustAvailable()) "结束进程失败（需更新原生库或进程已退出）" else "Rust 核心不可用"
            return false
        }
        return true
    }

    /** 返回风险码（`rm_root`/`disk_write`/...），安全命令返回空串。 */
    fun commandRisk(command: String): String {
        val raw = CoreNative.op("term.command_risk", command)
        if (raw != null) return raw
        return commandRiskKotlin(command)
    }

    /** 风险码对应的可读提示（界面展示用）。 */
    fun riskMessage(code: String): String? = when (code) {
        "rm_root" -> "这条命令会递归强删根目录或主目录"
        "disk_write" -> "这条命令会写块设备或格式化磁盘"
        "chmod_root" -> "这条命令会递归改写根目录权限"
        "shutdown" -> "这条命令会关机或重启系统"
        "fork_bomb" -> "这条命令疑似 Fork 炸弹"
        else -> null
    }

    // ── Kotlin 回退（与 Rust workbench.rs 保持同语义）────────────────────

    internal fun snapshotKotlin(procRoot: File, uid: Int, selfPid: Int): List<ProcRow> {
        val dirs = procRoot.listFiles() ?: return emptyList()
        val rows = ArrayList<ProcRow>()
        for (dir in dirs) {
            val pid = dir.name.toIntOrNull() ?: continue
            if (pid <= 1 || pid == selfPid) continue
            val status = runCatching { File(dir, "status").readText() }.getOrNull() ?: continue
            var name = ""
            var rss = 0L
            var procUid: Int? = null
            for (line in status.lineSequence()) {
                when {
                    line.startsWith("Name:") -> name = line.substringAfter(':').trim()
                    line.startsWith("VmRSS:") ->
                        rss = line.substringAfter(':').trim().substringBefore(' ').toLongOrNull() ?: 0L
                    line.startsWith("Uid:") ->
                        procUid = line.substringAfter(':').trim().substringBefore(' ').toIntOrNull()
                }
            }
            if (procUid != uid) continue
            val ticks = readCpuTicks(File(dir, "stat"))
            val cmdline = runCatching {
                String(File(dir, "cmdline").readBytes(), Charsets.UTF_8)
                    .split('\u0000')
                    .filter { it.isNotEmpty() }
                    .joinToString(" ")
            }.getOrNull()?.takeIf { it.isNotBlank() } ?: name
            rows += ProcRow(pid, name, rss, ticks, cmdline.take(200))
        }
        return rows.sortedWith(compareByDescending<ProcRow> { it.rssKb }.thenBy { it.pid })
    }

    private fun readCpuTicks(stat: File): Long {
        val text = runCatching { stat.readText() }.getOrNull() ?: return 0L
        val end = text.lastIndexOf(')')
        if (end < 0) return 0L
        val parts = text.substring(end + 1).trim().split(Regex("\\s+"))
        val utime = parts.getOrNull(11)?.toLongOrNull() ?: 0L
        val stime = parts.getOrNull(12)?.toLongOrNull() ?: 0L
        return utime + stime
    }

    internal fun listeningPortsKotlin(procRoot: File): List<Int> {
        val ports = sortedSetOf<Int>()
        for (name in listOf("tcp", "tcp6")) {
            val text = runCatching { File(File(procRoot, "net"), name).readText() }.getOrNull() ?: continue
            for (line in text.lineSequence().drop(1)) {
                val cols = line.trim().split(Regex("\\s+"))
                if (cols.size < 4 || cols[3] != "0A") continue
                val hex = cols[1].substringAfterLast(':')
                hex.toIntOrNull(16)?.takeIf { it > 0 }?.let { ports += it }
            }
        }
        return ports.toList()
    }

    internal fun commandRiskKotlin(command: String): String {
        val trimmed = command.trim()
        if (trimmed.isEmpty()) return ""
        if (trimmed.replace(Regex("\\s+"), "").contains(":(){")) return "fork_bomb"
        for (raw in trimmed.lowercase().split(Regex("[;&|\\n]"))) {
            val seg = raw.trim()
            if (seg.isEmpty()) continue
            val toks = seg.split(Regex("\\s+")).toMutableList()
            while (toks.isNotEmpty() && toks[0] in setOf("sudo", "doas", "env")) {
                toks.removeAt(0)
                while (toks.isNotEmpty() && toks[0].startsWith("-")) toks.removeAt(0)
            }
            val first = toks.firstOrNull() ?: continue
            val hasRootTarget = toks.any { it.trim('"', '\'') in setOf("/", "/*", "~", "~/") } ||
                seg.contains("\$home")
            if (first == "rm" || first.endsWith("/rm")) {
                val recursive = toks.drop(1).any { it.startsWith("-") && it.contains('r') }
                val force = toks.drop(1).any { it.startsWith("-") && it.contains('f') }
                if (recursive && force && hasRootTarget) return "rm_root"
            }
            if (first.startsWith("mkfs") || first.endsWith("/mkfs")) return "disk_write"
            if (first in setOf("shutdown", "reboot", "poweroff", "halt", "init")) return "shutdown"
            if ((seg.contains("dd ") || seg.contains("dd\t")) && seg.contains("of=/dev/")) return "disk_write"
            if ((first == "chmod" || first.endsWith("/chmod")) &&
                toks.drop(1).any { it.startsWith("-") && it.contains('r') } &&
                toks.any { it in setOf("/", "/*", "~") }
            ) return "chmod_root"
            if (seg.contains("> /dev/sd") || seg.contains(">/dev/sd")) return "disk_write"
        }
        return ""
    }
}