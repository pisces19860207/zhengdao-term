// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.example.zhengdao.terminal.ProotExec
import com.example.zhengdao.terminal.SessionManager
import com.example.zhengdao.terminal.WorkbenchNative
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

// 与壳页同一套「纸墨黛青」浅色主题（MainActivity TermTheme），管家面板不再用深色。
private val PanelPaper = Color(0xFFF7F4ED)
private val PanelCard = Color(0xFFFFFFFF)
private val PanelInk1 = Color(0xFF1F1E1B)
private val PanelInk2 = Color(0xFF57544C)
private val PanelInk3 = Color(0xFF8A857A)
private val PanelAccent = Color(0xFF2C5F54)
private val PanelSoftFill = Color(0xFFEDE8DC)
private val PanelOutline = Color(0xFFDCD7C9)
private val PanelWarn = Color(0xFF856018)
private val PanelError = Color(0xFFA8402B)

/**
 * 终端顶栏「管家」展开的全屏管理面板（覆盖顶栏以下的终端区域，不新建 Activity）。
 * 四个页签：进程（P1 全功能）/ 软件（P1 骨架，查询走 Rust ProotExec）/ Agent、模型（占位）。
 */
@Composable
internal fun TerminalManagerPanel(onClose: () -> Unit) {
    var tab by remember { mutableIntStateOf(0) }
    val tabs = listOf("进程", "软件", "Agent", "模型")

    MaterialTheme(
        colorScheme = lightColorScheme(
            primary = PanelAccent,
            onPrimary = Color.White,
            primaryContainer = Color(0xFFE3EDE7),
            onPrimaryContainer = PanelAccent,
            secondary = PanelInk2,
            onSecondary = Color.White,
            secondaryContainer = PanelSoftFill,
            onSecondaryContainer = PanelInk1,
            tertiary = PanelWarn,
            onTertiary = Color.White,
            error = PanelError,
            onError = Color.White,
            background = PanelPaper,
            onBackground = PanelInk1,
            surface = PanelCard,
            onSurface = PanelInk1,
            surfaceVariant = PanelSoftFill,
            onSurfaceVariant = PanelInk2,
            outline = PanelInk3,
            outlineVariant = PanelOutline,
        ),
    ) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(PanelPaper),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "管家",
                color = PanelInk1,
                fontSize = 17.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = "← 返回终端",
                color = PanelAccent,
                fontSize = 13.sp,
                modifier = Modifier
                    .clickable(onClick = onClose)
                    .padding(horizontal = 8.dp, vertical = 6.dp),
            )
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            tabs.forEachIndexed { index, label ->
                val selected = tab == index
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .background(
                            if (selected) PanelAccent else PanelSoftFill,
                            RoundedCornerShape(6.dp),
                        )
                        .clickable { tab = index }
                        .padding(vertical = 9.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        color = if (selected) Color.White else PanelInk2,
                        fontSize = 13.sp,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                    )
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        when (tab) {
            0 -> ProcessTab()
            1 -> SoftwareTab()
            2 -> PlaceholderTab("Agent 管理", "Agent 的安装、更新与卸载将在后续阶段接入；工作台保留「打开」入口。")
            else -> PlaceholderTab("模型管理", "模型下载、切换与删除将在后续阶段接入。")
        }
    }
    }
}

@Composable
private fun PlaceholderTab(title: String, desc: String) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        Text(title, color = PanelInk1, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(8.dp))
        Text(desc, color = PanelInk2, fontSize = 12.sp)
    }
}

private data class CpuSample(val ticks: Long, val atMs: Long)

/** 从自研 proot 经用户态 loader 启动的 guest 进程 cmdline 中还原 guest 程序名。 */
private fun processDisplayName(p: WorkbenchNative.ProcDetail): String {
    val cmd = p.cmdline
    val marker = "--zd-loader "
    val idx = cmd.indexOf(marker)
    if (idx >= 0) {
        val exe = cmd.substring(idx + marker.length).substringBefore(' ').substringAfterLast('/')
        if (exe.isNotBlank()) return exe
    }
    if (cmd.contains("--kill-on-exit")) return "环境引擎"
    return cmd.substringBefore(' ').substringAfterLast('/').ifBlank { "pid" }
}

@Composable
private fun ProcessTab() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val owner = LocalLifecycleOwner.current
    var rows by remember { mutableStateOf<List<WorkbenchNative.ProcDetail>>(emptyList()) }
    var cpu by remember { mutableStateOf<Map<Int, Double>>(emptyMap()) }
    var notice by remember { mutableStateOf<String?>(null) }
    var refreshKey by remember { mutableIntStateOf(0) }
    var pendingKill by remember { mutableStateOf<Pair<WorkbenchNative.ProcDetail, Boolean>?>(null) }
    var killing by remember { mutableStateOf(false) }

    fun protectedPids(all: List<WorkbenchNative.ProcDetail>): Set<Int> {
        val myPid = android.os.Process.myPid()
        fun engine(cmdline: String) = cmdline.contains("libzd_proot.so") || cmdline.contains("zd_proot")
        val roots = HashSet<Int>()
        // 会话宿主进程（ptty 直接子进程）与直接由本应用拉起的顶层引擎进程。
        listOfNotNull(SessionManager.session?.pid, SessionManager.secondarySession?.pid)
            .filter { it > 1 }
            .forEach { roots += it }
        all.filter { it.ppid == myPid && engine(it.cmdline) }.forEach { roots += it.pid }
        val out = HashSet<Int>(roots)
        // 根引擎的直接子进程是 guest shell 本体，必须保护；guest 普通命令是 shell 的孙进程，可结束。
        all.filter { it.ppid in roots && engine(it.cmdline) }.forEach { out += it.pid }
        return out
    }

    fun isProtected(p: WorkbenchNative.ProcDetail): Boolean {
        // guest 进程的 cmdline 都包含 libzd_proot.so，不能按 cmdline 直接判保护，只能按进程树位置。
        return p.pid in protectedPids(rows)
    }

    LaunchedEffect(refreshKey) {
        var prev = emptyMap<Int, CpuSample>()
        while (isActive) {
            if (owner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
                val list = withContext(Dispatchers.IO) {
                    runCatching { WorkbenchNative.listDetailed() }.getOrElse { emptyList() }
                }
                val now = SystemClock.elapsedRealtime()
                val nextCpu = HashMap<Int, Double>()
                val nextPrev = HashMap<Int, CpuSample>()
                for (p in list) {
                    val old = prev[p.pid]
                    val pct = if (old == null || now <= old.atMs) 0.0 else {
                        ((p.cpuTicks - old.ticks).coerceAtLeast(0L) * 1000.0 / (now - old.atMs))
                            .coerceIn(0.0, 800.0)
                    }
                    nextCpu[p.pid] = pct
                    nextPrev[p.pid] = CpuSample(p.cpuTicks, now)
                }
                rows = list.sortedWith(
                    compareByDescending<WorkbenchNative.ProcDetail> { nextCpu[it.pid] ?: 0.0 }
                        .thenByDescending { it.rssKb }
                        .thenBy { it.pid }
                )
                cpu = nextCpu
                prev = nextPrev
                delay(1000)
            } else {
                // 切后台/离开页面立即停止采样。
                delay(500)
            }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "共 ${rows.size} 个进程 · 前台每秒刷新",
                color = PanelInk2,
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = "刷新",
                color = PanelAccent,
                fontSize = 12.sp,
                modifier = Modifier
                    .clickable { refreshKey++ }
                    .padding(6.dp),
            )
        }
        notice?.let {
            Text(it, color = PanelWarn, fontSize = 12.sp, modifier = Modifier.padding(vertical = 4.dp))
        }
        if (rows.isEmpty()) {
            Text(
                text = "暂无数据（环境运行后会出现属于本应用的进程）",
                color = PanelInk2,
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 12.dp),
            )
        }
        rows.take(120).forEach { p ->
            val protected = isProtected(p)
            val cpuPct = cpu[p.pid] ?: 0.0
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(PanelCard, RoundedCornerShape(6.dp))
                    .border(1.dp, PanelOutline, RoundedCornerShape(6.dp))
                    .clickable(enabled = !protected) {
                        pendingKill = p to false
                    }
                    .padding(horizontal = 10.dp, vertical = 8.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        text = processDisplayName(p),
                        color = PanelInk1,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = if (protected) "受保护" else "PID ${p.pid}",
                        color = if (protected) PanelWarn else PanelAccent,
                        fontSize = 11.sp,
                    )
                }
                Spacer(Modifier.height(2.dp))
                Text(
                    text = "PID ${p.pid} · PPID ${p.ppid} · PGID ${p.pgrp} · UID ${p.uid} · STAT ${p.state}",
                    color = PanelInk2,
                    fontSize = 10.sp,
                )
                Text(
                    text = String.format(Locale.US, "CPU %.1f%% · RSS %.1f MB", cpuPct, p.rssKb / 1024.0),
                    color = PanelInk2,
                    fontSize = 10.sp,
                )
                if (p.cmdline.isNotBlank()) {
                    Text(
                        text = p.cmdline,
                        color = PanelInk3,
                        fontSize = 10.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Spacer(Modifier.height(6.dp))
        }
        Spacer(Modifier.height(24.dp))
    }

    val pending = pendingKill
    if (pending != null) {
        val (p, group) = pending
        AlertDialog(
            onDismissRequest = { if (!killing) pendingKill = null },
            title = { Text(if (group) "结束进程组？" else "结束进程？") },
            text = {
                Text(
                    (if (group) "将向进程组 ${p.pgrp} 先发送 SIGTERM，1.2 秒内未退出再发送 SIGKILL。\n\n"
                    else "将向 PID ${p.pid} 先发送 SIGTERM，1.2 秒内未退出再发送 SIGKILL。\n\n") +
                        p.cmdline,
                )
            },
            confirmButton = {
                Row {
                    if (!group && p.pgrp > 1 && p.pgrp != p.pid) {
                        TextButton(
                            enabled = !killing,
                            onClick = { pendingKill = p to true },
                        ) { Text("改为结束进程组") }
                    }
                    TextButton(
                        enabled = !killing,
                        onClick = {
                            killing = true
                            scope.launch {
                                val ok = withContext(Dispatchers.IO) {
                                    WorkbenchNative.kill(
                                        p.pid,
                                        group,
                                        protectedPids(rows).toList(),
                                    )
                                }
                                killing = false
                                pendingKill = null
                                val msg = if (ok) "已发送结束信号" else (WorkbenchNative.lastKillError ?: "结束进程失败")
                                Toast.makeText(context, msg, Toast.LENGTH_SHORT).show()
                                refreshKey++
                            }
                        },
                    ) { Text(if (group) "结束整组" else "结束进程") }
                }
            },
            dismissButton = {
                TextButton(enabled = !killing, onClick = { pendingKill = null }) { Text("取消") }
            },
        )
    }
}

private data class InstalledPackage(
    val name: String,
    val version: String,
    val essential: Boolean,
    val priority: String,
    val section: String,
)

private fun parseInstalledPackage(line: String): InstalledPackage? {
    val parts = line.split('\t')
    if (parts.size < 5 || parts[0].isBlank()) return null
    return InstalledPackage(
        name = parts[0].trim(),
        version = parts[1].trim(),
        essential = parts[2].trim().equals("yes", ignoreCase = true),
        priority = parts[3].trim().lowercase(Locale.ROOT),
        section = parts[4].trim().lowercase(Locale.ROOT),
    )
}

/** 读取 rootfs 里的「用户自装软件」判定基线：base-packages 清单与 apt 自动安装标记。 */
private fun loadPackageBaseline(context: Context): Pair<Set<String>, Set<String>?> {
    val rootfs = File(context.filesDir, "rootfs")
    val base = runCatching {
        File(rootfs, "var/lib/zhengdao/base-packages").readLines()
            .map { it.trim().substringBefore(':') }
            .filter { it.isNotEmpty() }
            .toSet()
    }.getOrDefault(emptySet())
    val states = File(rootfs, "var/lib/apt/extended_states")
    val auto = if (!states.isFile) null else runCatching {
        val out = HashSet<String>()
        var pkg: String? = null
        var autoInstalled = false
        fun flush() {
            val p = pkg
            if (p != null && autoInstalled) out += p
            pkg = null
            autoInstalled = false
        }
        states.forEachLine { raw ->
            val line = raw.trim()
            if (line.isEmpty()) {
                flush()
            } else if (line.startsWith("Package:")) {
                pkg = line.removePrefix("Package:").trim().substringBefore(':')
            } else if (line.startsWith("Auto-Installed:")) {
                autoInstalled = line.removePrefix("Auto-Installed:").trim() == "1"
            }
        }
        flush()
        out
    }.getOrNull()
    return base to auto
}

/** 默认像 Windows「已安装的应用」：基线与自动依赖、X11、lib*、*-dev 等系统组件都隐藏。 */
private fun isUserInstalledVisible(p: InstalledPackage, base: Set<String>, auto: Set<String>?): Boolean {
    val name = p.name.substringBefore(':')
    if (name in base) return false
    // extended_states 只记录自动安装的包：不在 auto 集合里的就是用户显式装的（apt-mark showmanual 口径）。
    if (auto != null && name in auto) return false
    if (p.essential) return false
    if (p.priority in setOf("required", "important", "standard")) return false
    if (p.section.startsWith("libs") || p.section.startsWith("x11") || p.section.startsWith("oldlibs")) return false
    if (name.startsWith("lib") || name.startsWith("x11") || name.startsWith("xfonts")) return false
    if (name.endsWith("-dev") || name.endsWith("-dbgsym") || name.endsWith("-dbg")) return false
    return true
}

@Composable
private fun SoftwareTab() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val mainHandler = remember { Handler(Looper.getMainLooper()) }
    var busy by remember { mutableStateOf(false) }
    var resultText by remember { mutableStateOf<String?>(null) }
    var allPackages by remember { mutableStateOf<List<InstalledPackage>>(emptyList()) }
    var basePackages by remember { mutableStateOf<Set<String>>(emptySet()) }
    var autoPackages by remember { mutableStateOf<Set<String>?>(null) }
    var showSystem by remember { mutableStateOf(false) }
    var hasQueried by remember { mutableStateOf(false) }

    val visiblePackages = remember(allPackages, basePackages, autoPackages, showSystem) {
        if (showSystem) allPackages else allPackages.filter { isUserInstalledVisible(it, basePackages, autoPackages) }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "软件（一次性命令通道：Rust ProotExec，不经过终端会话）",
                color = PanelInk2,
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(8.dp))
            OutlinedButton(
                enabled = !busy,
                onClick = {
                    busy = true
                    resultText = null
                    allPackages = emptyList()
                    val sb = StringBuilder()
                    val posted = AtomicBoolean(false)
                    scope.launch {
                        val (base, auto) = withContext(Dispatchers.IO) { loadPackageBaseline(context) }
                        basePackages = base
                        autoPackages = auto
                        val res = ProotExec.run(
                            context,
                            listOf(
                                "/usr/bin/dpkg-query", "-W",
                                "-f=\${binary:Package}\\t\${Version}\\t\${Essential}\\t\${Priority}\\t\${Section}\\n",
                            ),
                            timeoutMs = 30_000L,
                            onOutput = { chunk ->
                                synchronized(sb) { sb.append(chunk) }
                                if (posted.compareAndSet(false, true)) {
                                    mainHandler.post {
                                        posted.set(false)
                                        val text = synchronized(sb) { sb.toString() }
                                        allPackages = text.lineSequence().mapNotNull(::parseInstalledPackage)
                                            .sortedBy { it.name.lowercase(Locale.ROOT) }.toList()
                                    }
                                }
                            },
                        )
                        val text = synchronized(sb) { sb.toString() }
                        allPackages = text.lineSequence().mapNotNull(::parseInstalledPackage)
                            .sortedBy { it.name.lowercase(Locale.ROOT) }.toList()
                        busy = false
                        hasQueried = true
                        resultText = when {
                            res.error != null -> res.error
                            res.timedOut -> "查询超时（30 秒）"
                            res.cancelled -> "已取消"
                            res.code != 0 -> "dpkg-query 退出码 ${res.code}"
                            else -> "查询完成（共 ${allPackages.size} 个包）"
                        }
                    }
                },
            ) { Text(if (busy) "查询中…" else "读取已安装软件", fontSize = 12.sp) }
        }
        resultText?.let {
            Text(
                text = it,
                color = if (it.startsWith("查询完成")) PanelAccent else PanelError,
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 6.dp),
            )
        }
        if (hasQueried && allPackages.isNotEmpty()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = if (showSystem) "显示全部 ${visiblePackages.size} 个包"
                    else "仅显示用户自己装的软件 ${visiblePackages.size} 个（X11、lib*、依赖等已隐藏）",
                    color = PanelInk2,
                    fontSize = 11.sp,
                    modifier = Modifier.weight(1f),
                )
                OutlinedButton(onClick = { showSystem = !showSystem }, enabled = !busy) {
                    Text(if (showSystem) "隐藏系统组件" else "显示系统组件", fontSize = 11.sp)
                }
            }
        }
        if (!busy && !hasQueried) {
            Text(
                text = "点「读取已安装软件」通过 Rust ProotExec 执行 dpkg-query；默认只列用户自装软件，系统组件与依赖默认隐藏。安装、卸载、更新将在后续阶段开放。",
                color = PanelInk2,
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 8.dp),
            )
        }
        if (visiblePackages.isNotEmpty()) {
            Text(
                text = visiblePackages.joinToString("\n") { "${it.name}\t${it.version}" },
                color = PanelInk1,
                fontSize = 10.sp,
                modifier = Modifier
                    .fillMaxWidth()
                    .background(PanelCard, RoundedCornerShape(6.dp))
                    .border(1.dp, PanelOutline, RoundedCornerShape(6.dp))
                    .padding(8.dp),
            )
        }
        Spacer(Modifier.height(24.dp))
    }
}