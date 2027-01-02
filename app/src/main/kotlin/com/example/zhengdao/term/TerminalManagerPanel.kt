// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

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
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.ReadOnlyComposable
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
import com.example.zhengdao.terminal.GuestExec
import com.example.zhengdao.terminal.SessionManager
import com.example.zhengdao.terminal.SoftwareNative
import com.example.zhengdao.terminal.TerminalCommandNotifier
import com.example.zhengdao.terminal.WorkbenchNative
import java.text.SimpleDateFormat
import java.util.Date
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

// 管家面板不再自己写死一套浅色：全部跟随全局 MaterialTheme（设置页选中的主题）。
private val PanelPaper: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.background
private val PanelCard: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.surface
private val PanelInk1: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.onBackground
private val PanelInk2: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.onSurfaceVariant
private val PanelInk3: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.outline
private val PanelAccent: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.primary
private val PanelSoftFill: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.surfaceVariant
private val PanelOutline: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.outlineVariant
private val PanelWarn: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.tertiary
private val PanelError: Color
    @Composable
    @ReadOnlyComposable
    get() = MaterialTheme.colorScheme.error

/**
 * 终端顶栏「管家」展开的全屏管理面板（覆盖顶栏以下的终端区域，不新建 Activity）。
 * 五个页签：进程（P1 全功能）/ 命令（OSC 133 时间线）/ 软件（查询走 Rust GuestExec）/
 * Agent、模型（占位）。
 */
@Composable
internal fun TerminalManagerPanel(onClose: () -> Unit) {
    var tab by remember { mutableIntStateOf(0) }
    val tabs = listOf("进程", "命令", "软件", "Agent", "模型")

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(PanelPaper),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "管家",
                color = PanelInk1,
                fontSize = 17.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.weight(1f),
            )
            ZdCompactButton(
                text = "← 返回终端",
                onClick = onClose,
                small = true,
                height = 30.dp,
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
                        .padding(vertical = 6.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        color = if (selected) MaterialTheme.colorScheme.onPrimary else PanelInk2,
                        fontSize = 12.sp,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                    )
                }
            }
        }
        Spacer(Modifier.height(4.dp))
        when (tab) {
            0 -> ProcessTab()
            1 -> CommandTab()
            2 -> SoftwareTab()
            3 -> AgentManagerTab()
            else -> ModelProviderTab()
        }
    }
}

@Composable
private fun CommandTab() {
    val context = LocalContext.current
    val timeline = SessionManager.commandTimeline
    var entries by remember { mutableStateOf(timeline.snapshot()) }
    val timeFormat = remember { SimpleDateFormat("HH:mm:ss", Locale.getDefault()) }
    DisposableEffect(timeline) {
        val remove = timeline.addListener { entries = it }
        entries = timeline.snapshot()
        onDispose { remove() }
    }

    fun copyCommand(command: String) {
        runCatching {
            val clipboard = context.getSystemService(android.content.ClipboardManager::class.java)
            clipboard?.setPrimaryClip(android.content.ClipData.newPlainText("command", command))
        }
        Toast.makeText(context, "已复制命令", Toast.LENGTH_SHORT).show()
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "最近 ${entries.size} 条 · 点击命令可复制 · 最多保留 100 条",
                color = PanelInk2,
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            ZdCompactButton(
                text = "清空",
                onClick = {
                    timeline.clear()
                    Toast.makeText(context, "已清空命令时间线", Toast.LENGTH_SHORT).show()
                },
                enabled = entries.isNotEmpty(),
                small = true,
                height = 28.dp,
            )
        }
        Spacer(Modifier.height(4.dp))
        if (entries.isEmpty()) {
            Text(
                text = "还没有命令记录。终端 shell 通过 OSC 133 标记提示符与命令结束；" +
                    "执行命令后会显示在这里：主屏/分屏、运行中/退出码、耗时、开始时间，点一条即可复制。",
                color = PanelInk2,
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 12.dp),
            )
        }
        entries.forEach { entry ->
            val paneLabel = if (entry.paneId == 2) "分屏" else "主屏"
            val failed = entry.exitCode != null && entry.exitCode != 0
            val statusText = when {
                entry.running -> "运行中"
                entry.exitCode != null -> "退出码 ${entry.exitCode}"
                else -> "已结束"
            }
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 3.dp)
                    .background(PanelCard, RoundedCornerShape(6.dp))
                    .border(1.dp, PanelOutline, RoundedCornerShape(6.dp))
                    .clickable { copyCommand(entry.command) }
                    .padding(horizontal = 10.dp, vertical = 6.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        text = "$paneLabel · ${timeFormat.format(Date(entry.startedAtMs))}",
                        color = PanelInk2,
                        fontSize = 10.sp,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = statusText,
                        color = when {
                            entry.running -> PanelAccent
                            failed -> PanelError
                            else -> PanelInk2
                        },
                        fontSize = 10.sp,
                        fontWeight = FontWeight.Medium,
                    )
                }
                Spacer(Modifier.height(2.dp))
                Text(
                    text = entry.command,
                    color = PanelInk1,
                    fontSize = 13.sp,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )
                val meta = buildString {
                    if (entry.running) {
                        append("开始于 ")
                        append(timeFormat.format(Date(entry.startedAtMs)))
                    } else {
                        entry.durationMs?.let { append("用时 ${TerminalCommandNotifier.formatDuration(it)}") }
                        if (entry.exitCode != null) {
                            if (isNotEmpty()) append(" · ")
                            append("退出码 ${entry.exitCode}")
                        }
                    }
                }
                if (meta.isNotEmpty()) {
                    Spacer(Modifier.height(2.dp))
                    Text(text = meta, color = PanelInk2, fontSize = 10.sp)
                }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun AgentManagerTab() {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Text(
            text = "Agent 管理",
            color = PanelInk1,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
        )
        Spacer(Modifier.height(4.dp))
        Text(
            text = "安装/重试走签名清单与分阶段安装器；已安装后可在工作台「打开」进入终端。清单扩展渠道字段见 P2 台账。",
            color = PanelInk2,
            fontSize = 11.sp,
        )
        Spacer(Modifier.height(10.dp))
        AgentCardsContent()
        Spacer(Modifier.height(24.dp))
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
        fun engine(cmdline: String) = cmdline.contains("libzd_sv_launch.so") || cmdline.contains("zd_sv_launch")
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
        // guest 进程可能保留虚径启动器 cmdline，不能按 cmdline 直接判保护，只能按进程树位置。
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
            .padding(horizontal = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "共 ${rows.size} 个进程 · 前台每秒刷新",
                color = PanelInk2,
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            ZdCompactButton(
                text = "刷新",
                onClick = { refreshKey++ },
                small = true,
                height = 28.dp,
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
                    .padding(horizontal = 10.dp, vertical = 6.dp),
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
            Spacer(Modifier.height(4.dp))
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
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (!group && p.pgrp > 1 && p.pgrp != p.pid) {
                        ZdCompactButton(
                            text = "改为结束进程组",
                            enabled = !killing,
                            onClick = { pendingKill = p to true },
                            height = 34.dp,
                        )
                    }
                    ZdCompactButton(
                        text = if (group) "结束整组" else "结束进程",
                        enabled = !killing,
                        primary = true,
                        danger = true,
                        height = 34.dp,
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
                    )
                }
            },
            dismissButton = {
                ZdCompactButton(text = "取消", enabled = !killing, onClick = { pendingKill = null }, height = 34.dp)
            },
        )
    }
}

private data class PendingSoftwareOp(
    val action: String,
    val pkg: String,
    val title: String,
    val body: String,
    val confirm: String,
)

@Composable
private fun SoftwareTab() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val mainHandler = remember { Handler(Looper.getMainLooper()) }
    val rootfs = remember { File(context.filesDir, "rootfs") }

    var packages by remember { mutableStateOf<List<SoftwareNative.Pkg>>(emptyList()) }
    var loaded by remember { mutableStateOf(false) }
    var loadError by remember { mutableStateOf<String?>(null) }
    var showSystem by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }
    var refreshKey by remember { mutableIntStateOf(0) }
    var busy by remember { mutableStateOf(false) }
    var logText by remember { mutableStateOf("") }
    var statusMsg by remember { mutableStateOf<String?>(null) }
    var statusOk by remember { mutableStateOf(false) }
    var installInput by remember { mutableStateOf("") }
    var sourceResults by remember { mutableStateOf<List<String>>(emptyList()) }
    var pending by remember { mutableStateOf<PendingSoftwareOp?>(null) }

    suspend fun reload() {
        val result = withContext(Dispatchers.IO) {
            SoftwareNative.list(rootfs, showSystem, query)
        }
        if (result == null) {
            loadError = "读取已安装软件失败（Rust 核心不可用或 rootfs 未就绪）"
            loaded = false
        } else {
            loadError = null
            packages = result
            loaded = true
        }
    }

    LaunchedEffect(showSystem, query, refreshKey) {
        delay(180)
        reload()
    }

    fun startAction(label: String, action: String, arg: String, timeoutMs: Long = 900_000L) {
        if (busy) return
        val argv = SoftwareNative.plan(rootfs, action, arg)
        if (argv == null) {
            statusOk = false
            statusMsg = when {
                action == "uninstall" -> "无法卸载：该项可能是系统基线（已锁定）或包名非法"
                action == "update" -> "无法更新：未找到已安装的该软件包"
                action == "install" -> "无法安装：软件包名非法"
                action == "search" -> "无法搜索：关键词非法或 Rust 核心不可用"
                else -> "操作请求被拒绝（Rust 核心不可用或参数非法）"
            }
            return
        }
        busy = true
        statusOk = false
        statusMsg = "$label…"
        logText = ""
        if (action != "search") sourceResults = emptyList()
        scope.launch {
            val sb = StringBuilder()
            val posted = AtomicBoolean(false)
            val res = GuestExec.run(
                context,
                argv,
                timeoutMs = timeoutMs,
                onOutput = { chunk ->
                    synchronized(sb) { sb.append(chunk) }
                    if (posted.compareAndSet(false, true)) {
                        mainHandler.post {
                            posted.set(false)
                            logText = synchronized(sb) { sb.toString() }.takeLast(20_000)
                        }
                    }
                },
            )
            var recoveredNote = ""
            if (res.timedOut && action != "search") {
                val sentinel = "\n[恢复] 操作超时，尝试 dpkg --configure -a…\n"
                synchronized(sb) { sb.append(sentinel) }
                mainHandler.post { logText = synchronized(sb) { sb.toString() }.takeLast(20_000) }
                val recovered = SoftwareNative.recoverDpkgAfterTimeout(context, rootfs) { chunk ->
                    synchronized(sb) { sb.append(chunk) }
                }
                recoveredNote = if (recovered) "（已自动执行 dpkg --configure -a 恢复）" else "（dpkg --configure -a 恢复失败，可在终端手动执行）"
                synchronized(sb) { sb.append("\n[恢复] $recoveredNote\n") }
            }
            val out = synchronized(sb) { sb.toString() }
            logText = out.takeLast(20_000)
            busy = false
            statusOk = res.ok
            statusMsg = when {
                res.error != null -> "$label 失败：${res.error}${if (res.timedOut) recoveredNote else ""}"
                res.timedOut -> "$label 超时$recoveredNote"
                res.cancelled -> "$label 已取消"
                res.code != 0 -> "$label 失败（退出码 ${res.code}）"
                else -> "$label 完成"
            }
            if (action == "search") {
                if (res.ok) {
                    sourceResults = out.lineSequence().map { it.trim() }
                        .filter { it.isNotEmpty() }.take(80).toList()
                }
            } else if (res.ok) {
                refreshKey++
            }
        }
    }

    fun requestInstall(pkg: String) {
        val name = pkg.trim()
        if (name.isEmpty()) return
        pending = PendingSoftwareOp(
            action = "install",
            pkg = name,
            title = "安装 $name？",
            body = "将通过 apt-get install -y --no-install-recommends $name 安装。\n\n安装日志会实时显示在下方。",
            confirm = "安装",
        )
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "软件（Rust 筛选/规划 · GuestExec · 虚径启动器执行 · 不经过终端会话）",
                color = PanelInk2,
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(8.dp))
            ZdCompactButton(
                text = "刷新列表",
                enabled = !busy,
                onClick = { refreshKey++ },
                small = true,
                height = 30.dp,
            )
        }

        Spacer(Modifier.height(4.dp))
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            enabled = !busy,
            label = { Text("搜索已安装软件（名称/描述/版本）", fontSize = 11.sp) },
            textStyle = MaterialTheme.typography.bodySmall.copy(color = PanelInk1),
        )

        Spacer(Modifier.height(4.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = if (showSystem) "全部已安装 ${packages.size} 个"
                else "用户自装软件 ${packages.size} 个（基线/依赖/X11/lib 已隐藏）",
                color = PanelInk2,
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            ZdCompactButton(
                text = if (showSystem) "隐藏系统组件" else "显示系统组件",
                enabled = !busy,
                onClick = { showSystem = !showSystem },
                small = true,
                height = 28.dp,
            )
        }

        OutlinedTextField(
            value = installInput,
            onValueChange = { installInput = it },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            enabled = !busy,
            label = { Text("安装软件包名 / 搜索软件源关键词", fontSize = 11.sp) },
            textStyle = MaterialTheme.typography.bodySmall.copy(color = PanelInk1),
        )
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            ZdCompactButton(
                text = "安装",
                enabled = !busy && installInput.isNotBlank(),
                onClick = { requestInstall(installInput) },
                small = true,
                height = 32.dp,
            )
            ZdCompactButton(
                text = "搜索软件源",
                enabled = !busy && installInput.isNotBlank(),
                onClick = { startAction("搜索软件源", "search", installInput, 30_000L) },
                small = true,
                height = 32.dp,
            )
            ZdCompactButton(
                text = "刷新索引",
                enabled = !busy,
                onClick = { startAction("刷新软件源索引", "update_lists", "", 300_000L) },
                small = true,
                height = 32.dp,
            )
        }

        statusMsg?.let {
            Text(
                text = it,
                color = if (statusOk) PanelAccent else PanelError,
                fontSize = 12.sp,
                fontWeight = if (busy) FontWeight.Normal else FontWeight.Medium,
                modifier = Modifier.padding(vertical = 6.dp),
            )
        }
        loadError?.let {
            Text(it, color = PanelError, fontSize = 12.sp, modifier = Modifier.padding(vertical = 6.dp))
        }

        if (sourceResults.isNotEmpty()) {
            Text(
                text = "软件源搜索结果（点条目安装）",
                color = PanelInk2,
                fontSize = 11.sp,
                modifier = Modifier.padding(top = 4.dp, bottom = 4.dp),
            )
            sourceResults.forEach { line ->
                val pkgName = line.substringBefore(" - ").substringBefore(' ').trim()
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 3.dp)
                        .background(PanelCard, RoundedCornerShape(6.dp))
                        .border(1.dp, PanelOutline, RoundedCornerShape(6.dp))
                        .clickable(enabled = !busy && pkgName.isNotBlank()) { requestInstall(pkgName) }
                        .padding(horizontal = 10.dp, vertical = 7.dp),
                ) {
                    Text(line, color = PanelInk1, fontSize = 11.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            }
        }

        if (logText.isNotBlank()) {
            Text(
                text = logText,
                color = PanelInk1,
                fontSize = 10.sp,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 6.dp)
                    .background(PanelSoftFill, RoundedCornerShape(6.dp))
                    .border(1.dp, PanelOutline, RoundedCornerShape(6.dp))
                    .padding(8.dp),
            )
        }

        if (!loaded && !busy && loadError == null) {
            Text(
                text = "正在读取已安装软件…",
                color = PanelInk2,
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 8.dp),
            )
        }
        if (loaded && packages.isEmpty() && !busy) {
            Text(
                text = if (query.isBlank()) "没有符合条件的软件" else "没有匹配「$query」的已安装软件",
                color = PanelInk2,
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 8.dp),
            )
        }

        packages.take(200).forEach { p ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 4.dp)
                    .background(PanelCard, RoundedCornerShape(6.dp))
                    .border(1.dp, PanelOutline, RoundedCornerShape(6.dp))
                    .padding(horizontal = 10.dp, vertical = 6.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        text = p.name,
                        color = PanelInk1,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = p.version,
                        color = PanelInk2,
                        fontSize = 10.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(start = 6.dp),
                    )
                }
                Text(
                    text = buildString {
                        if (p.sizeKb > 0) append("${String.format(Locale.US, "%.1f", p.sizeKb / 1024.0)} MB")
                        if (p.section.isNotBlank()) {
                            if (isNotEmpty()) append(" · ")
                            append(p.section)
                        }
                        if (p.base) {
                            if (isNotEmpty()) append(" · ")
                            append("系统基线·锁定")
                        } else if (!p.userInstalled) {
                            if (isNotEmpty()) append(" · ")
                            append("系统组件")
                        }
                    },
                    color = if (p.base) PanelWarn else PanelInk3,
                    fontSize = 10.sp,
                )
                if (p.description.isNotBlank()) {
                    Text(
                        text = p.description,
                        color = PanelInk2,
                        fontSize = 10.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (!p.base) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End), modifier = Modifier.fillMaxWidth()) {
                        ZdCompactButton(
                            text = "更新",
                            enabled = !busy,
                            small = true,
                            height = 28.dp,
                            onClick = {
                                pending = PendingSoftwareOp(
                                    action = "update",
                                    pkg = p.name,
                                    title = "更新 ${p.name}？",
                                    body = "将执行 apt-get install -y --only-upgrade ${p.name}，仅升级该包。",
                                    confirm = "更新",
                                )
                            },
                        )
                        ZdCompactButton(
                            text = "卸载",
                            enabled = !busy,
                            danger = true,
                            small = true,
                            height = 28.dp,
                            onClick = {
                                pending = PendingSoftwareOp(
                                    action = "uninstall",
                                    pkg = p.name,
                                    title = "卸载 ${p.name}？",
                                    body = "将执行 apt-get purge -y ${p.name}，软件及其配置文件会被删除。\n\n依赖包不会自动批量删除；可在终端按需清理。",
                                    confirm = "卸载",
                                )
                            },
                        )
                    }
                }
            }
        }
        if (packages.size > 200) {
            Text(
                text = "已显示前 200 个（共 ${packages.size} 个），请输入搜索词缩小范围。",
                color = PanelInk2,
                fontSize = 11.sp,
                modifier = Modifier.padding(vertical = 6.dp),
            )
        }
        Spacer(Modifier.height(24.dp))
    }

    val op = pending
    if (op != null) {
        AlertDialog(
            onDismissRequest = { if (!busy) pending = null },
            title = { Text(op.title) },
            text = { Text(op.body) },
            confirmButton = {
                ZdCompactButton(
                    text = op.confirm,
                    enabled = !busy,
                    primary = true,
                    danger = op.action == "uninstall",
                    onClick = {
                        pending = null
                        val action = op.action
                        val label = when (action) {
                            "install" -> "安装 ${op.pkg}"
                            "update" -> "更新 ${op.pkg}"
                            else -> "卸载 ${op.pkg}"
                        }
                        startAction(label, action, op.pkg)
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(text = "取消", enabled = !busy, onClick = { pending = null })
            },
        )
    }
}