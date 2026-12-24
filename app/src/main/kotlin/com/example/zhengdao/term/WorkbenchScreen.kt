// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.Manifest
import android.app.Activity
import android.content.ClipboardManager
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.runtime.saveable.rememberSaveable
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
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.example.zhengdao.ComposeTerminalActivity
import com.example.zhengdao.core.EnvironmentScope
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.terminal.AppSkin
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
import java.nio.file.Files
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * 通用工作台（2026-12-21 UI/UX 改版，2026-12-22 撤下 3D 页签）：面向所有用户的工具箱，不绑定某个 Agent。
 * - 任务：权限申请（通知 → 所有文件访问 → 电池优化白名单）+ 会话保活开关
 * - 环境：环境快照/自检 + 配置快照导出/导入（设置、字号、配色、镜像覆盖）
 * - 文件/服务：SD 卡文件管理（App 内浏览/打开/重命名/删除/新建文件夹/导出）+ 本机监听端口
 * - 文档：md/txt 阅读、编辑与保存
 *
 * 视觉：固定顶栏 + 可横向滚动的胶囊页签（4 个页签在窄屏不再互相挤扁）+ 卡片化内容；
 * 逻辑/采集/权限判断保持原样，只改布局与样式。
 */
@Composable
fun WorkbenchScreen(
    onBack: () -> Unit,
    onOpenSettings: () -> Unit,
    onSchemeChange: (AppSkin) -> Unit = {},
) {
    var tab by remember { mutableStateOf(0) }
    var pendingDocPath by remember { mutableStateOf<String?>(null) }
    val tabs = listOf("任务", "环境", "文件/服务", "文档")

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
                .padding(start = 10.dp, end = 10.dp, bottom = 4.dp),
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
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                    )
                }
            }
        }
        when (tab) {
            0 -> TaskCenterTab()
            1 -> EnvironmentTab(onOpenSettings = onOpenSettings, onSchemeChange = onSchemeChange)
            2 -> FilesAndServicesTab(
                onOpenDoc = { file ->
                    pendingDocPath = file.absolutePath
                    tab = 3
                },
            )
            else -> DocTab(
                initialHostPath = pendingDocPath,
                onInitialPathHandled = { pendingDocPath = null },
            )
        }
    }
}

// ───────────────────────────── 任务中心 ─────────────────────────────

@Composable
private fun TaskCenterTab() {
    val context = LocalContext.current
    var running by remember { mutableStateOf(SessionService.running) }
    var keepAlive by remember { mutableStateOf(SessionService.keepAliveOn) }
    var sessionAlive by remember { mutableStateOf(SessionManager.isAlive()) }
    var notifGranted by remember { mutableStateOf(hasNotificationPermission(context)) }
    var notifAskOnce by rememberSaveable { mutableStateOf(false) }
    var allFilesGranted by remember { mutableStateOf(EnvironmentScope.hasAllFilesAccess(context)) }
    var batteryWhite by remember {
        mutableStateOf(
            runCatching {
                (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
                    .isIgnoringBatteryOptimizations(context.packageName)
            }.getOrDefault(false),
        )
    }

    val notifLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        notifGranted = granted
        if (granted) {
            SessionService.refresh(context)
        } else {
            Toast.makeText(context, "通知权限未开启，可在「通知设置」里允许", Toast.LENGTH_SHORT).show()
        }
    }

    fun refresh() {
        running = SessionService.running
        keepAlive = SessionService.keepAliveOn
        sessionAlive = SessionManager.isAlive()
        notifGranted = hasNotificationPermission(context)
        allFilesGranted = EnvironmentScope.hasAllFilesAccess(context)
        batteryWhite = runCatching {
            (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
                .isIgnoringBatteryOptimizations(context.packageName)
        }.getOrDefault(false)
        if (notifGranted && running) SessionService.refresh(context)
    }

    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_RESUME) refresh() }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }

    val activity = context.findActivity()
    val canAskNotification = !notifGranted && (
        !notifAskOnce ||
            activity?.shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS) == true
        )
    val notifActionLabel = when {
        notifGranted -> "通知设置"
        canAskNotification -> "允许通知"
        else -> "前往通知设置"
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 2.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        ZdCard {
            ZdSectionHeader(
                title = "权限申请",
                subtitle = "新装默认未授予；请按顺序逐项允许，未授权时对应能力会受限",
            )
            PermissionItem(
                title = "通知权限",
                summary = if (notifGranted) {
                    "已允许：前台会话可在通知栏常驻，并可直接从通知栏停止会话"
                } else {
                    "未允许：前台服务仍会运行，但通知栏看不到会话通知和「停止会话」入口"
                },
                granted = notifGranted,
                grantedText = "已允许",
                deniedText = "未允许",
                actionLabel = notifActionLabel,
                onAction = {
                    if (notifGranted) {
                        openNotificationSettings(context)
                    } else if (canAskNotification) {
                        notifAskOnce = true
                        notifLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                    } else {
                        openNotificationSettings(context)
                    }
                },
            )
            PermissionItem(
                title = "所有文件访问",
                summary = if (allFilesGranted) {
                    "已允许：终端可读写 Download/证道 等共享目录"
                } else {
                    "未允许：终端只能访问 App 私有目录，共享存储里的文件读写会失败"
                },
                granted = allFilesGranted,
                grantedText = "已允许",
                deniedText = "未允许",
                actionLabel = if (allFilesGranted) "权限设置" else "去授权",
                onAction = { openAllFilesAccessPage(context) },
            )
            PermissionItem(
                title = "电池优化白名单",
                summary = if (batteryWhite) {
                    "已加入：锁屏或切后台时系统较少限制终端会话"
                } else {
                    "未加入：锁屏或长时间后台运行可能被系统限制；建议最后再允许"
                },
                granted = batteryWhite,
                grantedText = "已加入",
                deniedText = "未加入",
                actionLabel = if (batteryWhite) "电池优化设置" else "加入白名单",
                onAction = {
                    val intent = if (batteryWhite) {
                        Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
                    } else {
                        Intent(
                            Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                            Uri.parse("package:${context.packageName}"),
                        )
                    }
                    runCatching { context.startActivity(intent) }
                        .onFailure { Toast.makeText(context, "无法打开系统电池优化设置", Toast.LENGTH_SHORT).show() }
                },
            )
        }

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
            Text(
                text = "进程列表已收口到终端顶栏「管家」面板；这里只保留权限申请与会话保活。",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(top = 2.dp),
            )
        }

        ZdCard(containerColor = MaterialTheme.colorScheme.surfaceVariant) {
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
                modifier = Modifier.fillMaxWidth().height(36.dp),
                shape = RoundedCornerShape(10.dp),
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            ) {
                Text(
                    if (!running) "先打开终端" else if (keepAlive) "暂停保活" else "恢复保活",
                    fontSize = 12.sp,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun PermissionItem(
    title: String,
    summary: String,
    granted: Boolean,
    grantedText: String,
    deniedText: String,
    actionLabel: String,
    onAction: () -> Unit,
) {
    val c = MaterialTheme.colorScheme
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        color = c.surfaceVariant,
        border = BorderStroke(1.dp, c.outlineVariant),
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleSmall,
                    color = c.onSurface,
                    modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.width(8.dp))
                ZdStatusPill(
                    text = if (granted) grantedText else deniedText,
                    tone = if (granted) ZdTone.OK else ZdTone.WARN,
                )
            }
            Text(
                text = summary,
                style = MaterialTheme.typography.bodySmall,
                color = c.onSurfaceVariant,
            )
            ZdCompactButton(
                text = actionLabel,
                onClick = onAction,
                primary = !granted,
                modifier = Modifier.fillMaxWidth(),
                height = 36.dp,
            )
        }
    }
}

private fun hasNotificationPermission(context: Context): Boolean =
    ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
        PackageManager.PERMISSION_GRANTED

private fun Context.findActivity(): Activity? {
    var current: Context = this
    while (current is ContextWrapper) {
        if (current is Activity) return current
        current = current.baseContext
    }
    return null
}

private fun openNotificationSettings(context: Context) {
    val intent = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
        .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
    runCatching { context.startActivity(intent) }.onFailure {
        val fallback = Intent(
            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
            Uri.parse("package:${context.packageName}"),
        )
        runCatching { context.startActivity(fallback) }
            .onFailure { Toast.makeText(context, "无法打开通知设置", Toast.LENGTH_SHORT).show() }
    }
}

private fun openAllFilesAccessPage(context: Context) {
    val intent = Intent(
        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
        Uri.parse("package:${context.packageName}"),
    )
    runCatching { context.startActivity(intent) }.onFailure {
        runCatching { context.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)) }
            .onFailure { Toast.makeText(context, "无法打开所有文件访问设置", Toast.LENGTH_SHORT).show() }
    }
}

// ───────────────────────────── 环境管理 ─────────────────────────────

@Composable
private fun EnvironmentTab(
    onOpenSettings: () -> Unit,
    onSchemeChange: (AppSkin) -> Unit = {},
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
                    val schemeId = json.optString("terminalScheme", SkinStore.current(context).id)
                    SkinStore.selectById(context, schemeId)
                    val apt = json.optString("aptMirror", "")
                    val pip = json.optString("pipIndex", "")
                    val saved = TermSettingsActions.saveMirrorOverride(context, apt, pip)
                    if (saved) "配置快照已导入：字号/间距/配色/镜像已恢复" else "镜像覆盖未保存（值可能非法）"
                }.getOrElse { "导入失败：${it.message ?: "文件格式不对"}" }
            }
            resultText = msg
            onSchemeChange(SkinStore.current(context))
            refresh()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 2.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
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
                modifier = Modifier.weight(1f).height(36.dp),
                shape = RoundedCornerShape(10.dp),
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            ) { Text("刷新自检", fontSize = 12.sp, maxLines = 1) }
            Button(
                onClick = onOpenSettings,
                modifier = Modifier.weight(1f).height(36.dp),
                shape = RoundedCornerShape(10.dp),
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
            ) { Text("环境维护与更新", fontSize = 12.sp, maxLines = 1) }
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
                                    put("terminalScheme", SkinStore.current(context).id)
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
                    modifier = Modifier.weight(1f).height(36.dp),
                    shape = RoundedCornerShape(10.dp),
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) { Text("导出快照", fontSize = 12.sp, maxLines = 1) }
                OutlinedButton(
                    onClick = { importLauncher.launch(arrayOf("*/*")) },
                    modifier = Modifier.weight(1f).height(36.dp),
                    shape = RoundedCornerShape(10.dp),
                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) { Text("导入快照", fontSize = 12.sp, maxLines = 1) }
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
    }
}

// ───────────────────────────── 文件与服务 ─────────────────────────────

private const val WORKBENCH_SD_ROOT = "/storage/emulated/0"

private fun isUnderSdRoot(root: File, target: File): Boolean = runCatching {
    val r = root.canonicalFile.path
    val p = target.canonicalFile.path
    p == r || p.startsWith(r + File.separator)
}.getOrDefault(false)

/** 把私有目录（guest `/root` 的宿主侧 `filesDir/home`）里的文件或目录复制进 SD 卡当前目录，遇到同名自动加序号。 */
private fun copyPrivateEntry(src: File, destDir: File): File {
    if (Files.isSymbolicLink(src.toPath())) error("不支持导入符号链接")
    val dst = uniqueChild(destDir, src.name)
    fun copyOne(from: File, to: File): Int {
        if (Files.isSymbolicLink(from.toPath())) return 0
        if (from.isDirectory) {
            if (!to.isDirectory && !to.mkdirs()) error("创建目录失败：${to.name}")
            var count = 0
            from.listFiles()?.forEach { child -> count += copyOne(child, File(to, child.name)) }
            return count
        }
        if (from.isFile) {
            from.inputStream().use { input -> to.outputStream().use { input.copyTo(it) } }
            return 1
        }
        return 0
    }
    return try {
        val count = copyOne(src, dst)
        if (count == 0) {
            dst.deleteRecursively()
            error("没有可导入的文件")
        }
        dst
    } catch (t: Throwable) {
        runCatching { dst.deleteRecursively() }
        throw t
    }
}

@Composable
private fun FilesAndServicesTab(onOpenDoc: (File) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val owner = LocalLifecycleOwner.current
    val root = remember { File(WORKBENCH_SD_ROOT) }
    var storageGranted by remember { mutableStateOf(ZhengdaoDirs.storageGranted(context)) }
    var currentDir by remember { mutableStateOf(root) }
    var entries by remember { mutableStateOf<List<File>>(emptyList()) }
    var loading by remember { mutableStateOf(false) }
    var refreshTick by remember { mutableStateOf(0) }
    var notice by remember { mutableStateOf<String?>(null) }
    var ports by remember { mutableStateOf<List<Int>>(emptyList()) }
    var portText by remember { mutableStateOf("") }
    var pendingExport by remember { mutableStateOf<File?>(null) }
    var actionTarget by remember { mutableStateOf<File?>(null) }
    var newFolderOpen by remember { mutableStateOf(false) }
    var newFolderName by remember { mutableStateOf("") }
    var newFolderError by remember { mutableStateOf<String?>(null) }
    var renameTarget by remember { mutableStateOf<File?>(null) }
    var renameText by remember { mutableStateOf("") }
    var renameError by remember { mutableStateOf<String?>(null) }
    var deleteTarget by remember { mutableStateOf<File?>(null) }
    val privateRoot = remember { File(context.filesDir, "home") }
    var privateOpen by remember { mutableStateOf(false) }
    var privateDir by remember { mutableStateOf(privateRoot) }
    var privateEntries by remember { mutableStateOf<List<File>>(emptyList()) }
    var privateLoading by remember { mutableStateOf(false) }
    var privateBusy by remember { mutableStateOf(false) }
    var privateNotice by remember { mutableStateOf<String?>(null) }
    var privateTick by remember { mutableStateOf(0) }

    fun refreshDir() {
        refreshTick++
    }

    fun openAllFilesAccessSettings() {
        openAllFilesAccessPage(context)
    }

    fun openWithSystem(f: File) {
        val mime = MimeTypeMap.getSingleton()
            .getMimeTypeFromExtension(f.extension.lowercase(Locale.ROOT)) ?: "*/*"
        runCatching {
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", f)
            val intent = Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, mime)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            context.startActivity(Intent.createChooser(intent, "打开 ${f.name}"))
        }.onFailure {
            notice = "没有可打开此文件的应用，可用「操作」里的「导出到…」"
        }
    }

    fun openEntry(f: File) {
        if (!isUnderSdRoot(root, f)) {
            notice = "该路径不在 SD 卡范围内，已阻止访问"
            return
        }
        if (f.isDirectory) {
            currentDir = f
            notice = null
        } else {
            val lower = f.name.lowercase(Locale.ROOT)
            if (lower.endsWith(".txt") || lower.endsWith(".md")) {
                onOpenDoc(f)
            } else {
                openWithSystem(f)
            }
        }
    }

    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                val granted = ZhengdaoDirs.storageGranted(context)
                storageGranted = granted
                if (granted && !isUnderSdRoot(root, currentDir)) currentDir = root
                refreshTick++
            }
        }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }

    LaunchedEffect(currentDir, storageGranted, refreshTick) {
        if (!storageGranted) {
            entries = emptyList()
            loading = false
            return@LaunchedEffect
        }
        val dir = if (isUnderSdRoot(root, currentDir)) currentDir else root
        if (dir != currentDir) {
            currentDir = dir
            return@LaunchedEffect
        }
        loading = true
        try {
            entries = withContext(Dispatchers.IO) {
                runCatching {
                    dir.listFiles()
                        ?.filter { f ->
                            if (f.name.startsWith(".")) return@filter false
                            if (f.isDirectory) isUnderSdRoot(root, f) else f.isFile
                        }
                        ?.sortedWith(compareBy<File> { !it.isDirectory }.thenBy { it.name.lowercase(Locale.ROOT) })
                        ?: emptyList()
                }.getOrDefault(emptyList())
            }
        } finally {
            loading = false
        }
    }

    LaunchedEffect(owner) {
        while (true) {
            // 端口扫描同样跟生命周期走：后台不扫，省电也省 /proc。
            if (owner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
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

    LaunchedEffect(privateOpen, privateDir, privateTick) {
        if (!privateOpen) return@LaunchedEffect
        val dir = privateDir
        privateLoading = true
        privateEntries = withContext(Dispatchers.IO) {
            runCatching {
                dir.listFiles()
                    ?.filter { f ->
                        if (f.name.startsWith(".")) return@filter false
                        if (Files.isSymbolicLink(f.toPath())) return@filter false
                        f.isDirectory || f.isFile
                    }
                    ?.sortedWith(compareBy<File> { !it.isDirectory }.thenBy { it.name.lowercase(Locale.ROOT) })
                    ?: emptyList()
            }.getOrDefault(emptyList())
        }
        privateLoading = false
    }

    fun startPrivateImport(src: File) {
        if (privateBusy) return
        privateBusy = true
        privateNotice = null
        scope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    val destDir = if (isUnderSdRoot(root, currentDir)) currentDir else root
                    if (!destDir.isDirectory) error("目标目录不存在")
                    val canonicalPrivate = privateRoot.canonicalFile.path
                    val canonicalSrc = src.canonicalFile.path
                    if (!canonicalSrc.startsWith(canonicalPrivate + File.separator)) error("只能从私有目录导入")
                    copyPrivateEntry(src, destDir)
                }
            }
            privateBusy = false
            res.fold(
                { imported ->
                    privateOpen = false
                    notice = if (imported.isDirectory) {
                        "已从私有目录导入目录 ${imported.name}"
                    } else {
                        "已从私有目录导入 ${imported.name}"
                    }
                    refreshDir()
                },
                { privateNotice = "导入失败：${it.message ?: "未知错误"}" },
            )
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 2.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        ZdCard {
            ZdSectionHeader(
                title = "文件",
                subtitle = "SD 卡文件管理（App 内直接浏览，不用跳手机文件管理器）",
            )
            if (!storageGranted) {
                Text(
                    text = "需要「所有文件访问权限」才能浏览 SD 卡；授权后回到这里会自动刷新。",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
                Spacer(Modifier.height(8.dp))
                Button(
                    onClick = { openAllFilesAccessSettings() },
                    shape = RoundedCornerShape(10.dp),
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 0.dp),
                    modifier = Modifier.height(36.dp),
                ) { Text("去授权", fontSize = 12.sp) }
            } else {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ZdCompactButton(
                        text = "刷新",
                        onClick = { refreshDir() },
                        small = true,
                        height = 28.dp,
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    OutlinedButton(
                        onClick = {
                            val parent = currentDir.parentFile
                            if (parent != null && isUnderSdRoot(root, parent)) {
                                currentDir = parent
                                notice = null
                            }
                        },
                        enabled = runCatching { currentDir.canonicalPath != root.canonicalPath }.getOrDefault(true),
                        modifier = Modifier.weight(1f).height(36.dp),
                        shape = RoundedCornerShape(10.dp),
                        contentPadding = PaddingValues(horizontal = 4.dp, vertical = 0.dp),
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                    ) { Text("上级", fontSize = 12.sp, maxLines = 1) }
                    OutlinedButton(
                        onClick = {
                            newFolderName = ""
                            newFolderError = null
                            newFolderOpen = true
                        },
                        modifier = Modifier.weight(1f).height(36.dp),
                        shape = RoundedCornerShape(10.dp),
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                        contentPadding = PaddingValues(horizontal = 4.dp, vertical = 0.dp),
                    ) { Text("新建文件夹", fontSize = 12.sp, maxLines = 1) }
                    OutlinedButton(
                        onClick = {
                            privateDir = privateRoot
                            privateNotice = null
                            privateTick++
                            privateOpen = true
                        },
                        modifier = Modifier.weight(1f).height(36.dp),
                        shape = RoundedCornerShape(10.dp),
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                        contentPadding = PaddingValues(horizontal = 4.dp, vertical = 0.dp),
                    ) { Text("从私有导入", fontSize = 12.sp, maxLines = 1) }
                }
                notice?.let {
                    Text(
                        text = it,
                        color = MaterialTheme.colorScheme.primary,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (loading) {
                    Text(
                        text = "读取中…",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(vertical = 4.dp),
                    )
                } else if (entries.isEmpty()) {
                    Text(
                        text = "这个目录还是空的",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(vertical = 4.dp),
                    )
                }
                entries.take(500).forEach { f ->
                    val isDir = f.isDirectory
                    Surface(
                        shape = RoundedCornerShape(10.dp),
                        color = MaterialTheme.colorScheme.surfaceVariant,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .clickable { openEntry(f) },
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 10.dp, end = 2.dp, top = 1.dp, bottom = 1.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = if (isDir) "📁 ${f.name}/" else "📄 ${f.name}",
                                color = MaterialTheme.colorScheme.onSurface,
                                style = MaterialTheme.typography.bodyMedium,
                                modifier = Modifier.weight(1f),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (!isDir) {
                                Spacer(Modifier.width(6.dp))
                                Text(
                                    text = formatBytes(f.length()),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    style = MaterialTheme.typography.labelSmall,
                                )
                            }
                            ZdCompactButton(
                                text = "操作",
                                onClick = { actionTarget = f },
                                small = true,
                                height = 30.dp,
                            )
                        }
                    }
                }
                if (entries.size > 500) {
                    Text(
                        text = "仅显示前 500 项，其余文件可用终端或更窄的目录查看。",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                Text(
                    text = "点目录进入，点文件打开：txt/md 用本 App「文档」页签打开，其它文件交给系统应用；点「操作」可重命名、删除或导出。",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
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
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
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
                    shape = RoundedCornerShape(10.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
                    modifier = Modifier.padding(start = 8.dp).height(38.dp),
                ) { Text("打开", fontSize = 12.sp) }
            }
        }
    }

    actionTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { actionTarget = null },
            title = {
                Text(
                    text = target.name,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    ZdCompactButton(
                        text = if (target.isDirectory) "打开目录" else "打开",
                        onClick = {
                            actionTarget = null
                            openEntry(target)
                        },
                        modifier = Modifier.fillMaxWidth(),
                        primary = true,
                        height = 38.dp,
                    )
                    if (!target.isDirectory) {
                        ZdCompactButton(
                            text = "用其他应用打开",
                            onClick = {
                                actionTarget = null
                                openWithSystem(target)
                            },
                            modifier = Modifier.fillMaxWidth(),
                            height = 38.dp,
                        )
                        ZdCompactButton(
                            text = "导出到…",
                            onClick = {
                                actionTarget = null
                                pendingExport = target
                                exportLauncher.launch(target.name)
                            },
                            modifier = Modifier.fillMaxWidth(),
                            height = 38.dp,
                        )
                    }
                    ZdCompactButton(
                        text = "重命名",
                        onClick = {
                            actionTarget = null
                            renameTarget = target
                            renameText = target.name
                            renameError = null
                        },
                        modifier = Modifier.fillMaxWidth(),
                        height = 38.dp,
                    )
                    ZdCompactButton(
                        text = "删除",
                        onClick = {
                            actionTarget = null
                            deleteTarget = target
                        },
                        modifier = Modifier.fillMaxWidth(),
                        danger = true,
                        height = 38.dp,
                    )
                }
            },
            confirmButton = {
                ZdCompactButton(text = "关闭", onClick = { actionTarget = null })
            },
        )
    }

    if (newFolderOpen) {
        AlertDialog(
            onDismissRequest = { newFolderOpen = false },
            title = { Text("新建文件夹") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(
                        value = newFolderName,
                        onValueChange = {
                            newFolderName = it
                            newFolderError = null
                        },
                        singleLine = true,
                        label = { Text("文件夹名称") },
                        isError = newFolderError != null,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    newFolderError?.let {
                        Text(
                            text = it,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            },
            confirmButton = {
                ZdCompactButton(
                    text = "创建",
                    primary = true,
                    onClick = {
                        val name = newFolderName.trim()
                        when {
                            name.isEmpty() || name == "." || name == ".." ||
                                name.contains('/') || name.contains('\\') -> {
                                newFolderError = "名称不合法"
                            }
                            !isUnderSdRoot(root, currentDir) -> {
                                newFolderError = "当前目录不在 SD 卡内"
                            }
                            else -> {
                                val dir = currentDir
                                scope.launch {
                                    val res = withContext(Dispatchers.IO) {
                                        runCatching {
                                            val target = File(dir, name)
                                            if (target.exists()) error("已有同名项目")
                                            if (!target.mkdirs() && !target.isDirectory) error("创建失败")
                                            target
                                        }
                                    }
                                    res.fold(
                                        {
                                            notice = "已新建文件夹 ${it.name}"
                                            newFolderOpen = false
                                            newFolderError = null
                                            refreshDir()
                                        },
                                        { newFolderError = it.message ?: "创建失败" },
                                    )
                                }
                            }
                        }
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(text = "取消", onClick = { newFolderOpen = false })
            },
        )
    }

    renameTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { renameTarget = null },
            title = { Text("重命名") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(
                        value = renameText,
                        onValueChange = {
                            renameText = it
                            renameError = null
                        },
                        singleLine = true,
                        label = { Text("新名称") },
                        isError = renameError != null,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    renameError?.let {
                        Text(
                            text = it,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            },
            confirmButton = {
                ZdCompactButton(
                    text = "确定",
                    primary = true,
                    onClick = {
                        val name = renameText.trim()
                        when {
                            name.isEmpty() || name == "." || name == ".." ||
                                name.contains('/') || name.contains('\\') -> {
                                renameError = "名称不合法"
                            }
                            !isUnderSdRoot(root, target) -> {
                                renameError = "路径不在 SD 卡范围内"
                            }
                            else -> {
                                scope.launch {
                                    val res = withContext(Dispatchers.IO) {
                                        runCatching {
                                            if (name == target.name) {
                                                target
                                            } else {
                                                val dest = File(target.parentFile, name)
                                                if (dest.exists()) error("已有同名项目")
                                                if (!target.renameTo(dest)) error("重命名失败（可能被占用或存储限制）")
                                                dest
                                            }
                                        }
                                    }
                                    res.fold(
                                        {
                                            notice = "已重命名为 ${it.name}"
                                            renameTarget = null
                                            renameError = null
                                            refreshDir()
                                        },
                                        { renameError = it.message ?: "重命名失败" },
                                    )
                                }
                            }
                        }
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(text = "取消", onClick = { renameTarget = null })
            },
        )
    }

    deleteTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { deleteTarget = null },
            title = { Text("删除确认") },
            text = {
                Text(
                    if (target.isDirectory) "删除目录「${target.name}」及其中所有文件？此操作不可恢复。"
                    else "删除文件「${target.name}」？此操作不可恢复。",
                )
            },
            confirmButton = {
                ZdCompactButton(
                    text = "删除",
                    primary = true,
                    danger = true,
                    onClick = {
                        deleteTarget = null
                        scope.launch {
                            val res = withContext(Dispatchers.IO) {
                                runCatching {
                                    if (!isUnderSdRoot(root, target) || target.canonicalFile == root.canonicalFile) {
                                        error("不能删除此目录")
                                    }
                                    val ok = if (target.isDirectory) target.deleteRecursively() else target.delete()
                                    if (!ok) error("删除失败（可能被占用或无权限）")
                                }
                            }
                            notice = res.fold(
                                { "已删除 ${target.name}" },
                                { "删除失败：${it.message ?: "未知错误"}" },
                            )
                            refreshDir()
                        }
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(text = "取消", onClick = { deleteTarget = null })
            },
        )
    }

    if (privateOpen) {
        val relPath = privateDir.absolutePath.removePrefix(privateRoot.absolutePath).replace('\\', '/')
        val canGoUp = privateDir.parentFile?.let { parent ->
            runCatching {
                val p = parent.canonicalFile.path
                val r = privateRoot.canonicalFile.path
                p == r || p.startsWith(r + File.separator)
            }.getOrDefault(false)
        } ?: false
        AlertDialog(
            onDismissRequest = { if (!privateBusy) privateOpen = false },
            title = { Text("从私有目录导入") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        text = "位置：/root$relPath",
                        color = MaterialTheme.colorScheme.primary,
                        style = MaterialTheme.typography.labelSmall,
                        fontFamily = FontFamily.Monospace,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = "点文件导入到当前 SD 卡目录；点目录进入；右侧「导入」可整目录复制。",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodySmall,
                    )
                    privateNotice?.let {
                        Text(
                            text = it,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    when {
                        privateBusy -> Text(
                            text = "导入中…",
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodySmall,
                        )
                        privateLoading -> Text(
                            text = "读取中…",
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodySmall,
                        )
                        privateEntries.isEmpty() -> Text(
                            text = "这个私有目录是空的（隐藏目录与符号链接不显示）",
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodySmall,
                        )
                        else -> Column(
                            modifier = Modifier
                                .heightIn(max = 320.dp)
                                .verticalScroll(rememberScrollState()),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            privateEntries.take(500).forEach { f ->
                                val isDir = f.isDirectory
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(8.dp))
                                        .clickable(enabled = !privateBusy) {
                                            if (isDir) {
                                                privateDir = f
                                                privateNotice = null
                                            } else {
                                                startPrivateImport(f)
                                            }
                                        }
                                        .padding(start = 8.dp, end = 2.dp, top = 2.dp, bottom = 2.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        text = if (isDir) "📁 ${f.name}/" else "📄 ${f.name}",
                                        modifier = Modifier.weight(1f),
                                        style = MaterialTheme.typography.bodySmall,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    if (isDir) {
                                        ZdCompactButton(
                                            text = "导入",
                                            onClick = { startPrivateImport(f) },
                                            enabled = !privateBusy,
                                            small = true,
                                            height = 28.dp,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            },
            confirmButton = {
                ZdCompactButton(
                    text = "上一级",
                    onClick = {
                        val parent = privateDir.parentFile
                        if (parent != null) {
                            privateDir = parent
                            privateNotice = null
                        }
                    },
                    enabled = canGoUp && !privateBusy,
                )
            },
            dismissButton = {
                ZdCompactButton(
                    text = "关闭",
                    enabled = !privateBusy,
                    onClick = { privateOpen = false },
                )
            },
        )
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
            .padding(horizontal = 12.dp, vertical = 2.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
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