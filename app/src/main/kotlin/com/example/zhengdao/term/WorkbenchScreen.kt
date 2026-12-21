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
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.example.zhengdao.ComposeTerminalActivity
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
 * 通用工作台（2026-12-21 UI/UX 改版）：面向所有用户的工具箱，不绑定某个 Agent。
 * - 任务：会话保活开关 + 电池优化白名单 + 本应用 UID 进程列表（Rust `proc.snapshot`）
 * - 环境：环境快照/自检 + 配置快照导出/导入（设置、字号、配色、镜像覆盖）
 * - 文件/服务：应用私有区文件浏览（对应 guest `/root`）与 SAF 导入导出 + 本机监听端口
 * - 3D：Rust wgpu 离屏渲染，程序化人体换装/体型调节与 GLB 模型查看（`/root/3d/` 供 Agent 写入）
 * - Agent：Agent 安装卡（安装/启动）、剪贴板落盘到 `/root/import/` 供任意工具读取
 *
 * 视觉：固定顶栏 + 可横向滚动的胶囊页签（5 个页签在窄屏不再互相挤扁）+ 卡片化内容；
 * 逻辑/采集/权限判断保持原样，只改布局与样式。
 */
@Composable
fun WorkbenchScreen(
    onBack: () -> Unit,
    onOpenSettings: () -> Unit,
    onSchemeChange: (TerminalPrefs.Scheme) -> Unit = {},
) {
    var tab by remember { mutableStateOf(0) }
    val tabs = listOf("任务", "环境", "文件/服务", "3D", "Agent")

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background),
    ) {
        ZdTopBar(
            title = "工作台",
            onBack = onBack,
        )
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(start = 12.dp, end = 12.dp, bottom = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            tabs.forEachIndexed { index, label ->
                val selected = tab == index
                Surface(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .clickable { tab = index },
                    shape = RoundedCornerShape(999.dp),
                    color = if (selected) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.surface,
                    border = BorderStroke(
                        1.dp,
                        if (selected) MaterialTheme.colorScheme.primary
                        else MaterialTheme.colorScheme.outlineVariant,
                    ),
                    tonalElevation = if (selected) 0.dp else 1.dp,
                ) {
                    Text(
                        text = label,
                        color = if (selected) MaterialTheme.colorScheme.onPrimary
                        else MaterialTheme.colorScheme.onSurface,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                        maxLines = 1,
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 9.dp),
                    )
                }
            }
        }
        when (tab) {
            0 -> TaskCenterTab()
            1 -> EnvironmentTab(onOpenSettings = onOpenSettings, onSchemeChange = onSchemeChange)
            2 -> FilesAndServicesTab()
            3 -> Scene3DWorkbench()
            else -> AgentToolsTab()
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

    fun refresh() {
        scope.launch {
            running = SessionService.running
            keepAlive = SessionService.keepAliveOn
            sessionAlive = SessionManager.isAlive()
            batteryWhite = runCatching {
                (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
                    .isIgnoringBatteryOptimizations(context.packageName)
            }.getOrDefault(false)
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
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ZdCard {
            ZdSectionHeader(
                title = "会话与后台保活",
                subtitle = "终端在前台或后台运行时的保活状态",
            )
            InfoLine(
                "前台保活服务",
                if (running) "运行中" + if (keepAlive) "（保活开）" else "（保活已暂停）" else "未运行",
            )
            InfoLine("终端会话", if (sessionAlive) "存活（PID ${SessionManager.session?.pid ?: "?"}）" else "当前没有活动会话")
            InfoLine("电池优化白名单", if (batteryWhite) "已加入" else "未加入（后台可能被系统限制）")
            Text(
                text = "进程列表已收口到终端顶栏「管家」面板；这里只保留会话保活与电池白名单。",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(top = 2.dp),
            )
        }

        ZdCard(containerColor = MaterialTheme.colorScheme.surfaceVariant) {
            Row(
                modifier = Modifier.fillMaxWidth(),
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
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) { Text(if (!running) "先打开终端" else if (keepAlive) "暂停保活" else "恢复保活", fontSize = 13.sp, maxLines = 1) }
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
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) { Text(if (batteryWhite) "电池优化设置" else "加入白名单", fontSize = 13.sp, maxLines = 1) }
            }
        }
        Spacer(Modifier.height(12.dp))
    }
}

// ───────────────────────────── 环境管理 ─────────────────────────────

@Composable
private fun EnvironmentTab(
    onOpenSettings: () -> Unit,
    onSchemeChange: (TerminalPrefs.Scheme) -> Unit = {},
) {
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
            onSchemeChange(TerminalPrefs.scheme(context))
            refresh()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ZdCard {
            ZdSectionHeader(
                title = "环境体检",
                subtitle = "发行版、proot 引擎与权限状态一眼看清",
            )
            InfoLine("发行版", snapshot.distro ?: "未安装")
            InfoLine("环境", snapshot.env ?: "—")
            InfoLine("rootfs 占用", formatMb(snapshot.rootfsBytes / 1024))
            InfoLine("可清理缓存", formatMb(clearable / 1024))
            Spacer(Modifier.height(2.dp))
            Surface(
                shape = MaterialTheme.shapes.medium,
                color = MaterialTheme.colorScheme.surfaceVariant,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(5.dp),
                ) {
                    checks.forEach { line ->
                        val fail = line.startsWith("✗")
                        val warn = line.startsWith("!")
                        Text(
                            text = line,
                            color = when {
                                fail -> MaterialTheme.colorScheme.error
                                warn -> MaterialTheme.colorScheme.tertiary
                                else -> MaterialTheme.colorScheme.onSurface
                            },
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = { refresh() },
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(12.dp),
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            ) { Text("刷新自检", fontSize = 13.sp, maxLines = 1) }
            Button(
                onClick = onOpenSettings,
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(12.dp),
            ) { Text("环境维护与更新", fontSize = 13.sp, maxLines = 1) }
        }

        ZdCard {
            ZdSectionHeader(
                title = "配置快照",
                subtitle = "导出/恢复终端字号、行距、配色与镜像覆盖。只保存设置，不包含 rootfs 与个人文件。",
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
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
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) { Text("导出快照", fontSize = 13.sp, maxLines = 1) }
                OutlinedButton(
                    onClick = { importLauncher.launch(arrayOf("*/*")) },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) { Text("导入快照", fontSize = 13.sp, maxLines = 1) }
            }
            resultText?.let {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Box(
                        Modifier
                            .size(7.dp)
                            .background(
                                if (it.contains("失败")) MaterialTheme.colorScheme.error
                                else MaterialTheme.colorScheme.tertiary,
                                CircleShape,
                            ),
                    )
                    Text(
                        text = it,
                        color = if (it.contains("失败")) MaterialTheme.colorScheme.error
                        else MaterialTheme.colorScheme.onSurface,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
        Spacer(Modifier.height(12.dp))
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

    // 目录边界一律按「规范化后的真实路径」判断：软链接指到 /root 之外时直接不展示，
    // 避免 `File.isDirectory` 跟随符号链接把浏览/导出带出私有目录。
    fun isInsideBase(f: File): Boolean = runCatching {
        val base = baseDir.canonicalFile
        val real = f.canonicalFile
        real.path == base.path || real.path.startsWith(base.path + File.separator)
    }.getOrDefault(false)

    fun refreshDir() {
        scope.launch {
            entries = withContext(Dispatchers.IO) {
                currentDir.listFiles()
                    ?.filter { isInsideBase(it) }
                    ?.sortedWith(compareBy<File> { !it.isDirectory }.thenBy { it.name.lowercase() })
                    ?: emptyList()
            }
        }
    }
    LaunchedEffect(currentDir) { refreshDir() }

    val portsOwner = LocalLifecycleOwner.current
    LaunchedEffect(portsOwner) {
        while (true) {
            // 端口扫描同样跟生命周期走：后台不扫，省电也省 /proc。
            if (portsOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
                ports = withContext(Dispatchers.IO) {
                    runCatching { WorkbenchNative.listeningPorts() }.getOrDefault(emptyList())
                }
                delay(5000)
            } else {
                delay(15_000)
            }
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
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ZdCard {
            ZdSectionHeader(
                title = "文件",
                subtitle = "App 私有区，对应终端里的 /root",
            )
            Surface(
                shape = RoundedCornerShape(8.dp),
                color = MaterialTheme.colorScheme.surfaceVariant,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = "当前路径：/root" + currentDir.absolutePath.removePrefix(baseDir.absolutePath).replace('\\', '/'),
                    color = MaterialTheme.colorScheme.primary,
                    style = MaterialTheme.typography.labelMedium,
                    fontFamily = FontFamily.Monospace,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 7.dp),
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(
                    onClick = {
                        val parent = currentDir.parentFile
                        if (parent != null && isInsideBase(parent)) {
                            currentDir = parent
                        }
                    },
                    enabled = currentDir.canonicalPath != baseDir.canonicalPath,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) { Text("上级", fontSize = 13.sp) }
                OutlinedButton(
                    onClick = { importLauncher.launch(arrayOf("*/*")) },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) { Text("导入文件", fontSize = 13.sp) }
            }
            notice?.let {
                Text(
                    text = it,
                    color = MaterialTheme.colorScheme.primary,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            if (entries.isEmpty()) {
                Text(
                    text = "这个目录还是空的",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(vertical = 4.dp),
                )
            }
            entries.take(80).forEach { f ->
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .clickable {
                            if (f.isDirectory) {
                                if (isInsideBase(f)) {
                                    currentDir = f
                                } else {
                                    notice = "该目录指向 /root 之外，已阻止进入"
                                }
                            } else if (isInsideBase(f)) {
                                pendingExport = f
                                exportLauncher.launch(f.name)
                            } else {
                                notice = "该文件指向 /root 之外，已阻止导出"
                            }
                        },
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 10.dp, vertical = 9.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = if (f.isDirectory) "📁 ${f.name}/" else "📄 ${f.name}",
                            color = MaterialTheme.colorScheme.onSurface,
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.weight(1f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (!f.isDirectory) {
                            Spacer(Modifier.width(8.dp))
                            Text(
                                text = formatBytes(f.length()),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                    }
                }
            }
            Text(
                text = "点目录进入，点文件导出到系统「下载」或其他 App。",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }

        ZdCard {
            ZdSectionHeader(
                title = "本机监听端口（127.0.0.1）",
                subtitle = if (ports.isEmpty()) "当前没有检测到监听端口（在终端里起个服务再回来看）"
                else "共 ${ports.size} 个：点击复制地址，或输入端口用浏览器打开",
            )
            ports.take(24).forEach { p ->
                val url = "http://127.0.0.1:$p"
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .clickable {
                            val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                            cm.setPrimaryClip(android.content.ClipData.newPlainText("url", url))
                            Toast.makeText(context, "已复制 $url", Toast.LENGTH_SHORT).show()
                        },
                ) {
                    Text(
                        text = url,
                        color = MaterialTheme.colorScheme.primary,
                        style = MaterialTheme.typography.labelMedium,
                        fontFamily = FontFamily.Monospace,
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                    )
                }
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    modifier = Modifier.weight(1f),
                ) {
                    Box(modifier = Modifier.padding(horizontal = 10.dp, vertical = 11.dp)) {
                        if (portText.isEmpty()) {
                            Text(
                                "输入端口号，如 8080",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                fontSize = 12.sp,
                            )
                        }
                        BasicTextField(
                            value = portText,
                            onValueChange = { portText = it.filter(Char::isDigit).take(5) },
                            singleLine = true,
                            textStyle = TextStyle(color = MaterialTheme.colorScheme.onSurface, fontSize = 13.sp),
                            cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
                Button(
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
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier.padding(start = 8.dp),
                ) { Text("打开", fontSize = 13.sp) }
            }
        }
        Spacer(Modifier.height(12.dp))
    }
}

// ───────────────────────────── Agent 与 AI 工具 ─────────────────────────────

@Composable
private fun AgentToolsTab() {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    var tick by remember { mutableStateOf(0) }
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_RESUME) tick++ }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }
    val agents = remember(tick) { AppState.agents(context) }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ZdCard {
            ZdSectionHeader(
                title = "Agent（只保留打开入口）",
                subtitle = "安装、更新与卸载已收口到终端「管家」面板；工作台这里只保留打开入口。",
            )
            agents.forEach { agent ->
                Surface(
                    shape = MaterialTheme.shapes.medium,
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Box(
                            modifier = Modifier
                                .size(38.dp)
                                .background(MaterialTheme.colorScheme.primaryContainer, CircleShape),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                text = agent.name.trim().take(1).uppercase(Locale.ROOT).ifBlank { "A" },
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                        Spacer(Modifier.width(12.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = agent.name,
                                color = MaterialTheme.colorScheme.onSurface,
                                style = MaterialTheme.typography.titleSmall,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (agent.desc.isNotBlank()) {
                                Text(
                                    text = agent.desc,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    style = MaterialTheme.typography.bodySmall,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.padding(top = 2.dp),
                                )
                            }
                        }
                        Spacer(Modifier.width(8.dp))
                        Button(
                            onClick = {
                                val intent = Intent(context, ComposeTerminalActivity::class.java).apply {
                                    putExtra("agent_id", agent.id)
                                    if (!agent.launchCmd.isNullOrBlank()) putExtra("autocmd", agent.launchCmd)
                                }
                                context.startActivity(intent)
                            },
                            shape = RoundedCornerShape(12.dp),
                        ) { Text("打开", fontSize = 13.sp) }
                    }
                }
            }
        }
        Spacer(Modifier.height(12.dp))
    }
}

// ───────────────────────────── 通用小件 ─────────────────────────────

@Composable
private fun InfoLine(label: String, value: String) {
    ZdInfoRow(label = label, value = value, labelWidth = 112.dp)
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