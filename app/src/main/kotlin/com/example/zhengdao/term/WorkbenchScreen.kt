// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.PowerManager
import android.provider.OpenableColumns
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.example.zhengdao.ComposeTerminalActivity
import com.example.zhengdao.EXTRA_CHECK_ENV_UPDATE
import com.example.zhengdao.core.EnvironmentScope
import com.example.zhengdao.terminal.ProotBinaries
import com.example.zhengdao.terminal.SessionManager
import com.example.zhengdao.terminal.SessionService
import com.example.zhengdao.terminal.TerminalPrefs
import com.example.zhengdao.terminal.WorkbenchNative
import com.example.zhengdao.ui.AppState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * 通用工作台：面向所有用户的工具箱，不绑定某个 Agent。
 * - 任务：会话保活开关 + 电池优化白名单 + 本应用 UID 进程列表（Rust `proc.snapshot`）
 * - 环境：环境快照/自检 + 配置快照导出/导入（设置、字号、配色、镜像覆盖）
 * - 文件/服务：应用私有区文件浏览（对应 guest `/root`）与 SAF 导入导出 + 本机监听端口
 * - AI：已安装 Agent 快捷启动、剪贴板落盘到 `/root/import/` 供任意工具读取
 */
@Composable
fun WorkbenchScreen(
    onBack: () -> Unit,
    onOpenAgents: () -> Unit,
    onOpenTerminal: () -> Unit,
) {
    val context = LocalContext.current
    var tab by remember { mutableStateOf(0) }
    val tabs = listOf("任务", "环境", "文件/服务", "AI")

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "← 返回",
                color = MaterialTheme.colorScheme.primary,
                fontSize = 14.sp,
                modifier = Modifier
                    .clickable(onClick = onBack)
                    .padding(8.dp),
            )
            Text(
                text = "工作台",
                color = MaterialTheme.colorScheme.onBackground,
                fontSize = 18.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier
                    .weight(1f)
                    .padding(start = 8.dp),
            )
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp),
        ) {
            tabs.forEachIndexed { index, label ->
                val selected = tab == index
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .padding(horizontal = 2.dp)
                        .background(
                            if (selected) MaterialTheme.colorScheme.primaryContainer
                            else MaterialTheme.colorScheme.surfaceVariant,
                            RoundedCornerShape(6.dp),
                        )
                        .clickable { tab = index }
                        .padding(vertical = 9.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        color = if (selected) MaterialTheme.colorScheme.primary
                        else MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 13.sp,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                    )
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        when (tab) {
            0 -> TaskCenterTab()
            1 -> EnvironmentTab()
            2 -> FilesAndServicesTab()
            else -> AiToolsTab(onOpenAgents = onOpenAgents, onOpenTerminal = onOpenTerminal)
        }
    }
}

// ───────────────────────────── 任务中心 ─────────────────────────────

@Composable
private fun TaskCenterTab() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var running by remember { mutableStateOf(SessionService.running) }
    var keepAlive by remember { mutableStateOf(SessionService.keepAliveOn) }
    var sessionAlive by remember { mutableStateOf(SessionManager.isAlive()) }
    var batteryWhite by remember {
        mutableStateOf(
            runCatching {
                (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
                    .isIgnoringBatteryOptimizations(context.packageName)
            }.getOrDefault(false),
        )
    }
    var procs by remember { mutableStateOf<List<WorkbenchNative.ProcRow>>(emptyList()) }
    var errorText by remember { mutableStateOf<String?>(null) }
    var lastRefresh by remember { mutableStateOf(0L) }

    fun refresh() {
        scope.launch {
            val list = withContext(Dispatchers.IO) {
                runCatching { WorkbenchNative.snapshot() }.getOrElse { emptyList() }
            }
            procs = list
            lastRefresh = System.currentTimeMillis()
            running = SessionService.running
            keepAlive = SessionService.keepAliveOn
            sessionAlive = SessionManager.isAlive()
            batteryWhite = runCatching {
                (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
                    .isIgnoringBatteryOptimizations(context.packageName)
            }.getOrDefault(false)
        }
    }

    LaunchedEffect(Unit) {
        while (true) {
            refresh()
            delay(2500)
        }
    }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_RESUME) refresh() }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
    ) {
        SectionTitle("会话与后台保活")
        InfoLine(
            "前台保活服务",
            if (running) "运行中" + if (keepAlive) "（保活开）" else "（保活已暂停）" else "未运行",
        )
        InfoLine("终端会话", if (sessionAlive) "存活（PID ${SessionManager.session?.pid ?: "?"}）" else "当前没有活动会话")
        InfoLine("电池优化白名单", if (batteryWhite) "已加入" else "未加入（后台可能被系统限制）")

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = {
                    if (running) {
                        runCatching {
                            context.startService(
                                Intent(context, SessionService::class.java)
                                    .setAction(SessionService.ACTION_TOGGLE_KEEPALIVE),
                            )
                        }
                        Toast.makeText(context, "已切换保活开关", Toast.LENGTH_SHORT).show()
                        refresh()
                    } else {
                        Toast.makeText(context, "会话服务还没启动：先打开一次终端", Toast.LENGTH_SHORT).show()
                    }
                },
                modifier = Modifier.weight(1f),
            ) { Text(if (!running) "先打开终端" else if (keepAlive) "暂停保活" else "恢复保活", fontSize = 13.sp) }
            OutlinedButton(
                onClick = {
                    val intent = if (batteryWhite) {
                        Intent(android.provider.Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
                    } else {
                        Intent(
                            android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                            Uri.parse("package:${context.packageName}"),
                        )
                    }
                    runCatching { context.startActivity(intent) }
                        .onFailure { Toast.makeText(context, "无法打开系统电池优化设置", Toast.LENGTH_SHORT).show() }
                },
                modifier = Modifier.weight(1f),
            ) { Text(if (batteryWhite) "电池优化设置" else "加入白名单", fontSize = 13.sp) }
        }

        SectionTitle("本应用的进程（按内存排序）")
        Text(
            text = if (procs.isEmpty()) "暂无数据（环境装好后运行 Agent 即会出现）"
            else "共 ${procs.size} 个进程 · 每 2.5 秒刷新" +
                " · 最近刷新 " + SimpleDateFormat("HH:mm:ss", Locale.getDefault()).format(Date(lastRefresh)),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 11.sp,
        )
        errorText?.let {
            Text(it, color = MaterialTheme.colorScheme.error, fontSize = 12.sp)
            TextButton(onClick = { errorText = null }) { Text("知道了") }
        }
        procs.take(40).forEach { p ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 5.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        text = p.name,
                        color = MaterialTheme.colorScheme.onBackground,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                        modifier = Modifier.weight(1f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = "${formatMb(p.rssKb)} · PID ${p.pid}",
                        color = MaterialTheme.colorScheme.primary,
                        fontSize = 11.sp,
                    )
                }
                if (p.cmdline.isNotBlank() && p.cmdline != p.name) {
                    Text(
                        text = p.cmdline,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 10.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

// ───────────────────────────── 环境管理 ─────────────────────────────

@Composable
private fun EnvironmentTab() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var snapshot by remember { mutableStateOf(TermSettingsActions.snapshot(context)) }
    var clearable by remember { mutableStateOf(0L) }
    var checks by remember { mutableStateOf<List<String>>(emptyList()) }
    var resultText by remember { mutableStateOf<String?>(null) }
    var pendingExportFile by remember { mutableStateOf<File?>(null) }

    fun refresh() {
        scope.launch {
            val data = withContext(Dispatchers.IO) {
                val snap = TermSettingsActions.snapshot(context)
                val cache = TermSettingsActions.clearableBytes(context)
                val proot = ProotBinaries.prootSo(context)
                val pinned = ProotBinaries.PINNED["libzd_proot.so"]
                val actual = runCatching {
                    com.example.zhengdao.rust.CoreNative.sha256File(proot)
                }.getOrNull()
                val hashOk = pinned != null && actual != null && actual == pinned
                val lines = buildList {
                    add(if (snap.installed) "✓ 运行环境已安装：${snap.distro ?: "debian"} / ${snap.env ?: "未知环境"}"
                    else "✗ 运行环境未安装")
                    if (snap.installedAt != null) add("  安装时间：${snap.installedAt}")
                    add("  rootfs 占用：${formatMb(snap.rootfsBytes / 1024)}")
                    add(if (proot.isFile && hashOk) "✓ 自研 proot 引擎存在且哈希一致"
                    else if (proot.isFile) "! proot 引擎存在，但哈希未校验通过"
                    else "✗ 缺少 proot 引擎 libzd_proot.so")
                    add(
                        if (EnvironmentScope.hasAllFilesAccess(context)) "✓ 已授予所有文件访问权限"
                        else "✗ 未授予所有文件访问权限（终端只能访问私有目录）",
                    )
                    val battery = runCatching {
                        (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
                            .isIgnoringBatteryOptimizations(context.packageName)
                    }.getOrDefault(false)
                    add(if (battery) "✓ 已加入电池优化白名单" else "! 未加入电池优化白名单，切后台可能被限制")
                    add("可清理缓存：${formatMb(cache / 1024)}（只清缓存与残件，不动 rootfs）")
                }
                Triple(snap, cache, lines)
            }
            snapshot = data.first
            clearable = data.second
            checks = data.third
        }
    }

    LaunchedEffect(Unit) { refresh() }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_RESUME) refresh() }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }

    val exportLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        val file = pendingExportFile
        pendingExportFile = null
        if (uri != null && file != null) {
            scope.launch {
                val ok = withContext(Dispatchers.IO) {
                    runCatching {
                        context.contentResolver.openOutputStream(uri)?.use { out ->
                            file.inputStream().use { it.copyTo(out) }
                        } ?: error("无法写入")
                    }.isSuccess
                }
                resultText = if (ok) "配置快照已导出" else "配置快照导出失败"
            }
        }
    }

    val importLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val msg = withContext(Dispatchers.IO) {
                runCatching {
                    val text = context.contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() }
                        ?: error("读取失败")
                    val json = JSONObject(text)
                    require(json.optInt("version", 0) == 1) { "版本不支持" }
                    val dp = json.optInt("terminalSizeDp", TerminalPrefs.sizeDp(context))
                        .coerceIn(6, 48)
                    TerminalPrefs.saveSize(context, dp)
                    val spacingId = json.optString("terminalSpacing", TerminalPrefs.spacing(context).id)
                    TerminalPrefs.saveSpacing(context, TerminalPrefs.Spacing.of(spacingId))
                    val schemeId = json.optString("terminalScheme", TerminalPrefs.scheme(context).id)
                    TerminalPrefs.saveScheme(context, TerminalPrefs.Scheme.of(schemeId))
                    val apt = json.optString("aptMirror", "")
                    val pip = json.optString("pipIndex", "")
                    val saved = TermSettingsActions.saveMirrorOverride(context, apt, pip)
                    if (saved) "配置快照已导入：字号/间距/配色/镜像已恢复" else "镜像覆盖未保存（值可能非法）"
                }.getOrElse { "导入失败：${it.message ?: "文件格式不对"}" }
            }
            resultText = msg
            refresh()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
    ) {
        SectionTitle("环境体检")
        InfoLine("发行版", snapshot.distro ?: "未安装")
        InfoLine("环境", snapshot.env ?: "—")
        InfoLine("rootfs 占用", formatMb(snapshot.rootfsBytes / 1024))
        InfoLine("可清理缓存", formatMb(clearable / 1024))
        Spacer(Modifier.height(6.dp))
        checks.forEach { line ->
            Text(
                text = line,
                color = if (line.startsWith("✗")) MaterialTheme.colorScheme.error
                else MaterialTheme.colorScheme.onBackground,
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 2.dp),
            )
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(onClick = { refresh() }, modifier = Modifier.weight(1f)) {
                Text("刷新自检", fontSize = 13.sp)
            }
            OutlinedButton(
                onClick = {
                    if (!snapshot.installed) {
                        Toast.makeText(context, "环境还没安装，先打开终端完成安装", Toast.LENGTH_SHORT).show()
                    } else {
                        val intent = Intent(context, ComposeTerminalActivity::class.java).apply {
                            putExtra(EXTRA_CHECK_ENV_UPDATE, true)
                        }
                        context.startActivity(intent)
                    }
                },
                modifier = Modifier.weight(1f),
            ) { Text("检查环境更新", fontSize = 13.sp) }
        }

        SectionTitle("配置快照")
        Text(
            text = "导出/恢复终端字号、行距、配色与镜像覆盖。只保存设置，不包含 rootfs 与个人文件。",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 11.sp,
        )
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = {
                    scope.launch {
                        val file = withContext(Dispatchers.IO) {
                            val json = JSONObject().apply {
                                put("version", 1)
                                put("createdAt", System.currentTimeMillis())
                                put("terminalSizeDp", TerminalPrefs.sizeDp(context))
                                put("terminalSpacing", TerminalPrefs.spacing(context).id)
                                put("terminalScheme", TerminalPrefs.scheme(context).id)
                                val (apt, pip) = TermSettingsActions.mirrorOverride(context)
                                put("aptMirror", apt)
                                put("pipIndex", pip)
                            }
                            val f = File(context.cacheDir, "zhengdao-config-snapshot.json")
                            f.writeText(json.toString(2))
                            f
                        }
                        pendingExportFile = file
                        exportLauncher.launch("zhengdao-snapshot.json")
                    }
                },
                modifier = Modifier.weight(1f),
            ) { Text("导出快照", fontSize = 13.sp) }
            OutlinedButton(
                onClick = { importLauncher.launch(arrayOf("*/*")) },
                modifier = Modifier.weight(1f),
            ) { Text("导入快照", fontSize = 13.sp) }
        }
        resultText?.let {
            Text(
                text = it,
                color = MaterialTheme.colorScheme.primary,
                fontSize = 12.sp,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
        Spacer(Modifier.height(24.dp))
    }
}

// ───────────────────────────── 文件与服务 ─────────────────────────────

@Composable
private fun FilesAndServicesTab() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val baseDir = remember { File(context.filesDir, "home").apply { mkdirs() } }
    var currentDir by remember { mutableStateOf(baseDir) }
    var entries by remember { mutableStateOf<List<File>>(emptyList()) }
    var notice by remember { mutableStateOf<String?>(null) }
    var ports by remember { mutableStateOf<List<Int>>(emptyList()) }
    var portText by remember { mutableStateOf("") }
    var pendingExport by remember { mutableStateOf<File?>(null) }

    fun refreshDir() {
        scope.launch {
            entries = withContext(Dispatchers.IO) {
                currentDir.listFiles()?.sortedWith(
                    compareBy<File> { !it.isDirectory }.thenBy { it.name.lowercase() },
                ) ?: emptyList()
            }
        }
    }
    LaunchedEffect(currentDir) { refreshDir() }

    LaunchedEffect(Unit) {
        while (true) {
            ports = withContext(Dispatchers.IO) {
                runCatching { WorkbenchNative.listeningPorts() }.getOrDefault(emptyList())
            }
            delay(5000)
        }
    }

    val exportLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("*/*"),
    ) { uri ->
        val src = pendingExport
        pendingExport = null
        if (uri != null && src != null) {
            scope.launch {
                val ok = withContext(Dispatchers.IO) {
                    runCatching {
                        context.contentResolver.openOutputStream(uri)?.use { out ->
                            src.inputStream().use { it.copyTo(out) }
                        } ?: error("无法写入")
                    }.isSuccess
                }
                notice = if (ok) "已导出 ${src.name}" else "导出失败"
            }
        }
    }

    val importLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            scope.launch {
                val msg = withContext(Dispatchers.IO) {
                    runCatching {
                        val name = queryDisplayName(context, uri)
                            ?: "import-${System.currentTimeMillis()}.bin"
                        val target = uniqueChild(currentDir, name)
                        context.contentResolver.openInputStream(uri)?.use { input ->
                            target.outputStream().use { input.copyTo(it) }
                        } ?: error("读取失败")
                        "已导入 ${target.name}"
                    }.getOrElse { "导入失败：${it.message ?: "无法读取"}" }
                }
                notice = msg
                refreshDir()
            }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
    ) {
        SectionTitle("文件（App 私有区，对应终端里的 /root）")
        Text(
            text = "当前路径：/root" + currentDir.absolutePath.removePrefix(baseDir.absolutePath).replace('\\', '/'),
            color = MaterialTheme.colorScheme.primary,
            fontSize = 12.sp,
        )
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = {
                    val parent = currentDir.parentFile
                    if (parent != null && parent.absolutePath.startsWith(baseDir.absolutePath)) {
                        currentDir = parent
                    }
                },
                enabled = currentDir.absolutePath != baseDir.absolutePath,
                modifier = Modifier.weight(1f),
            ) { Text("上级", fontSize = 13.sp) }
            OutlinedButton(
                onClick = { importLauncher.launch(arrayOf("*/*")) },
                modifier = Modifier.weight(1f),
            ) { Text("导入文件", fontSize = 13.sp) }
        }
        notice?.let {
            Text(
                text = it,
                color = MaterialTheme.colorScheme.primary,
                fontSize = 12.sp,
                modifier = Modifier.padding(top = 6.dp),
            )
        }
        if (entries.isEmpty()) {
            Text(
                text = "这个目录还是空的",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 12.sp,
                modifier = Modifier.padding(top = 10.dp),
            )
        }
        entries.take(80).forEach { f ->
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable {
                        if (f.isDirectory) {
                            currentDir = f
                        } else {
                            pendingExport = f
                            exportLauncher.launch(f.name)
                        }
                    }
                    .padding(vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (f.isDirectory) "📁 ${f.name}/" else "📄 ${f.name}",
                    color = MaterialTheme.colorScheme.onBackground,
                    fontSize = 13.sp,
                    modifier = Modifier.weight(1f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (!f.isDirectory) {
                    Text(
                        text = formatBytes(f.length()),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 11.sp,
                    )
                }
            }
        }
        Text(
            text = "点目录进入，点文件导出到系统「下载」或其他 App。",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 11.sp,
            modifier = Modifier.padding(top = 4.dp),
        )

        SectionTitle("本机监听端口（127.0.0.1）")
        Text(
            text = if (ports.isEmpty()) "当前没有检测到监听端口（在终端里起个服务再回来看）"
            else "共 ${ports.size} 个：点击复制地址，或输入端口用浏览器打开",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 11.sp,
        )
        ports.take(24).forEach { p ->
            val url = "http://127.0.0.1:$p"
            Text(
                text = url,
                color = MaterialTheme.colorScheme.primary,
                fontSize = 13.sp,
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable {
                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                        cm.setPrimaryClip(android.content.ClipData.newPlainText("url", url))
                        Toast.makeText(context, "已复制 $url", Toast.LENGTH_SHORT).show()
                    }
                    .padding(vertical = 6.dp),
            )
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .weight(1f)
                    .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(4.dp))
                    .padding(horizontal = 8.dp, vertical = 8.dp),
            ) {
                if (portText.isEmpty()) {
                    Text("输入端口号，如 8080", color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 12.sp)
                }
                BasicTextField(
                    value = portText,
                    onValueChange = { portText = it.filter(Char::isDigit).take(5) },
                    singleLine = true,
                    textStyle = TextStyle(color = MaterialTheme.colorScheme.onBackground, fontSize = 13.sp),
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            OutlinedButton(
                onClick = {
                    val port = portText.toIntOrNull()
                    if (port == null || port !in 1..65535) {
                        Toast.makeText(context, "端口号要在 1~65535 之间", Toast.LENGTH_SHORT).show()
                    } else {
                        val url = "http://127.0.0.1:$port"
                        runCatching {
                            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                        }.onFailure {
                            Toast.makeText(context, "没有可用的浏览器打开 $url", Toast.LENGTH_SHORT).show()
                        }
                    }
                },
                modifier = Modifier.padding(start = 8.dp),
            ) { Text("打开", fontSize = 13.sp) }
        }
        Spacer(Modifier.height(24.dp))
    }
}

// ───────────────────────────── 通用 AI 工具 ─────────────────────────────

@Composable
private fun AiToolsTab(onOpenAgents: () -> Unit, onOpenTerminal: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var agents by remember { mutableStateOf(emptyList<AppState.AgentInfo>()) }
    var notice by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(Unit) {
        agents = withContext(Dispatchers.IO) {
            runCatching { AppState.agents(context) }.getOrDefault(emptyList())
        }
    }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                scope.launch {
                    agents = withContext(Dispatchers.IO) {
                        runCatching { AppState.agents(context) }.getOrDefault(emptyList())
                    }
                }
            }
        }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
    ) {
        SectionTitle("已安装的 Agent（通用，不限 Hermes）")
        val installed = agents.filter { it.installed }
        if (installed.isEmpty()) {
            Text(
                text = "还没有安装 Agent。去「Agent 安装卡」挑一个装上；装好后这里可以直接启动。",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 12.sp,
            )
        }
        installed.forEach { a ->
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(
                        text = a.name,
                        color = MaterialTheme.colorScheme.onBackground,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Medium,
                    )
                    Text(
                        text = listOfNotNull(a.installedVersion?.let { "v$it" }, a.launchCmd.takeIf { it.isNotBlank() })
                            .joinToString(" · "),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 11.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                TextButton(
                    onClick = {
                        val intent = Intent(context, ComposeTerminalActivity::class.java).apply {
                            putExtra("agent_id", a.id)
                            putExtra("autocmd", a.launchCmd)
                        }
                        context.startActivity(intent)
                    },
                ) { Text("启动", fontSize = 13.sp) }
            }
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(onClick = onOpenAgents, modifier = Modifier.weight(1f)) {
                Text("Agent 安装卡", fontSize = 13.sp)
            }
            OutlinedButton(onClick = onOpenTerminal, modifier = Modifier.weight(1f)) {
                Text("打开终端", fontSize = 13.sp)
            }
        }

        SectionTitle("AI 助手快捷输入")
        Text(
            text = "把手机剪贴板里的文字存到 /root/import/，任何在终端里运行的工具（Agent、脚本、Python）都能直接读取；文件页也能把文件导出给其他 App。",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 12.sp,
        )
        OutlinedButton(
            onClick = {
                val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                val text = cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
                if (text.isNullOrBlank()) {
                    Toast.makeText(context, "剪贴板是空的", Toast.LENGTH_SHORT).show()
                } else {
                    scope.launch {
                        val path = withContext(Dispatchers.IO) {
                            runCatching {
                                val dir = File(context.filesDir, "home/import").apply { mkdirs() }
                                val stamp = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())
                                val file = uniqueChild(dir, "clipboard-$stamp.txt")
                                file.writeText(text)
                                "/root/import/${file.name}"
                            }.getOrNull()
                        }
                        notice = if (path != null) "已保存到 $path" else "保存失败"
                    }
                }
            },
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 8.dp),
        ) { Text("剪贴板另存到 /root/import/", fontSize = 13.sp) }
        notice?.let {
            Text(
                text = it,
                color = MaterialTheme.colorScheme.primary,
                fontSize = 12.sp,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
        Text(
            text = "回到终端后可直接把刚才的路径贴给任何 Agent 或命令使用。",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 11.sp,
            modifier = Modifier.padding(top = 4.dp),
        )
        Spacer(Modifier.height(24.dp))
    }
}

// ───────────────────────────── 通用小件 ─────────────────────────────

@Composable
private fun SectionTitle(text: String) {
    Text(
        text = text,
        color = MaterialTheme.colorScheme.onBackground,
        fontSize = 15.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = Modifier.padding(top = 14.dp, bottom = 6.dp),
    )
}

@Composable
private fun InfoLine(label: String, value: String) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 3.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 12.sp,
            modifier = Modifier.widthIn(min = 108.dp),
        )
        Text(
            text = value,
            color = MaterialTheme.colorScheme.onBackground,
            fontSize = 13.sp,
            modifier = Modifier.weight(1f),
        )
    }
}

private fun formatMb(kb: Long): String =
    if (kb >= 1024) String.format(Locale.US, "%.1f MB", kb / 1024.0) else "$kb KB"

private fun formatBytes(bytes: Long): String = when {
    bytes >= 1024 * 1024 -> String.format(Locale.US, "%.1f MB", bytes / (1024.0 * 1024.0))
    bytes >= 1024 -> String.format(Locale.US, "%.1f KB", bytes / 1024.0)
    else -> "$bytes B"
}

private fun queryDisplayName(context: Context, uri: Uri): String? {
    return runCatching {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        }
    }.getOrNull()?.takeIf { it.isNotBlank() }
}

private fun uniqueChild(dir: File, name: String): File {
    val safe = name.replace('/', '_').replace('\\', '_').takeIf { it.isNotBlank() } ?: "file"
    var target = File(dir, safe)
    if (!target.exists()) return target
    val dot = safe.lastIndexOf('.')
    val stem = if (dot > 0) safe.substring(0, dot) else safe
    val ext = if (dot > 0) safe.substring(dot) else ""
    var i = 1
    while (target.exists()) {
        target = File(dir, "$stem-$i$ext")
        i++
    }
    return target
}