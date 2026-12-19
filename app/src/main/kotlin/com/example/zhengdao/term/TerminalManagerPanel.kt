// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.widget.Toast
import androidx.compose.foundation.background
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
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

/**
 * 终端顶栏「管家」展开的全屏管理面板（覆盖顶栏以下的终端区域，不新建 Activity）。
 * 四个页签：进程（P1 全功能）/ 软件（P1 骨架，查询走 Rust ProotExec）/ Agent、模型（占位）。
 */
@Composable
internal fun TerminalManagerPanel(onClose: () -> Unit) {
    var tab by remember { mutableIntStateOf(0) }
    val tabs = listOf("进程", "软件", "Agent", "模型")

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xFF171614)),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "管家",
                color = Color(0xFFF2EFE6),
                fontSize = 17.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = "← 返回终端",
                color = Color(0xFF9ED8C7),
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
                            if (selected) Color(0xFF2C5F54) else Color(0xFF262422),
                            RoundedCornerShape(6.dp),
                        )
                        .clickable { tab = index }
                        .padding(vertical = 9.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        color = if (selected) Color(0xFFF7F4ED) else Color(0xFFB9B4A8),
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

@Composable
private fun PlaceholderTab(title: String, desc: String) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        Text(title, color = Color(0xFFF2EFE6), fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(8.dp))
        Text(desc, color = Color(0xFF9E9A90), fontSize = 12.sp)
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
                color = Color(0xFF9E9A90),
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = "刷新",
                color = Color(0xFF9ED8C7),
                fontSize = 12.sp,
                modifier = Modifier
                    .clickable { refreshKey++ }
                    .padding(6.dp),
            )
        }
        notice?.let {
            Text(it, color = Color(0xFFE5A84B), fontSize = 12.sp, modifier = Modifier.padding(vertical = 4.dp))
        }
        if (rows.isEmpty()) {
            Text(
                text = "暂无数据（环境运行后会出现属于本应用的进程）",
                color = Color(0xFF9E9A90),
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
                    .background(Color(0xFF211F1D), RoundedCornerShape(6.dp))
                    .clickable(enabled = !protected) {
                        pendingKill = p to false
                    }
                    .padding(horizontal = 10.dp, vertical = 8.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        text = processDisplayName(p),
                        color = Color(0xFFF2EFE6),
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = if (protected) "受保护" else "PID ${p.pid}",
                        color = if (protected) Color(0xFFE5A84B) else Color(0xFF9ED8C7),
                        fontSize = 11.sp,
                    )
                }
                Spacer(Modifier.height(2.dp))
                Text(
                    text = "PID ${p.pid} · PPID ${p.ppid} · PGID ${p.pgrp} · UID ${p.uid} · STAT ${p.state}",
                    color = Color(0xFFB9B4A8),
                    fontSize = 10.sp,
                )
                Text(
                    text = String.format(Locale.US, "CPU %.1f%% · RSS %.1f MB", cpuPct, p.rssKb / 1024.0),
                    color = Color(0xFF9E9A90),
                    fontSize = 10.sp,
                )
                if (p.cmdline.isNotBlank()) {
                    Text(
                        text = p.cmdline,
                        color = Color(0xFF8D887D),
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

@Composable
private fun SoftwareTab() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val mainHandler = remember { Handler(Looper.getMainLooper()) }
    var busy by remember { mutableStateOf(false) }
    var resultText by remember { mutableStateOf<String?>(null) }
    var output by remember { mutableStateOf("") }
    var hasQueried by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "软件（一次性命令通道：Rust ProotExec，不经过终端会话）",
                color = Color(0xFF9E9A90),
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(8.dp))
            OutlinedButton(
                enabled = !busy,
                onClick = {
                    busy = true
                    resultText = null
                    output = ""
                    val sb = StringBuilder()
                    val posted = AtomicBoolean(false)
                    scope.launch {
                        val res = ProotExec.run(
                            context,
                            listOf("/usr/bin/dpkg-query", "-W", "-f=\${binary:Package}\\t\${Version}\\n"),
                            timeoutMs = 30_000L,
                            onOutput = { chunk ->
                                synchronized(sb) { sb.append(chunk) }
                                if (posted.compareAndSet(false, true)) {
                                    mainHandler.post {
                                        posted.set(false)
                                        val text = synchronized(sb) { sb.toString() }
                                        output = text.takeLast(40_000)
                                    }
                                }
                            },
                        )
                        val text = synchronized(sb) { sb.toString() }
                        output = text.takeLast(40_000)
                        busy = false
                        hasQueried = true
                        resultText = when {
                            res.error != null -> res.error
                            res.timedOut -> "查询超时（30 秒）"
                            res.cancelled -> "已取消"
                            res.code != 0 -> "dpkg-query 退出码 ${res.code}"
                            else -> "查询完成（${text.lineSequence().count { it.isNotBlank() }} 个软件包）"
                        }
                    }
                },
            ) { Text(if (busy) "查询中…" else "读取已安装软件", fontSize = 12.sp) }
        }
        resultText?.let {
            Text(
                text = it,
                color = if (it.startsWith("查询完成")) Color(0xFF9ED8C7) else Color(0xFFE5A84B),
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 6.dp),
            )
        }
        if (!busy && !hasQueried) {
            Text(
                text = "点「读取已安装软件」通过 Rust ProotExec 执行 dpkg-query；安装、卸载、更新将在后续阶段开放。",
                color = Color(0xFF9E9A90),
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 8.dp),
            )
        }
        if (output.isNotBlank()) {
            Text(
                text = output,
                color = Color(0xFFD8D4C8),
                fontSize = 10.sp,
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color(0xFF211F1D), RoundedCornerShape(6.dp))
                    .padding(8.dp),
            )
        }
        Spacer(Modifier.height(24.dp))
    }
}