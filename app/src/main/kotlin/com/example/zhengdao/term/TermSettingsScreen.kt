// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.app.LocaleManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.LocaleList
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.zhengdao.ComposeTerminalActivity
import com.example.zhengdao.rootfs.RootfsInstaller
import com.example.zhengdao.terminal.AppSkin
import com.example.zhengdao.terminal.Skins
import com.example.zhengdao.terminal.TerminalPrefs
import com.example.zhengdao.ui.InstallFlow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream

/**
 * 设置页（2026-12-21 UI/UX 改版）：固定顶栏 + 卡片分组（主题、环境、缓存、镜像、日志、关于）。
 *
 * 三条硬约定（派工单 2026-10-28）：
 * 1. 它**不是**第二个桌面图标：本页是 [MainActivity] 里的一屏（没有新 Activity、没有 LAUNCHER）。
 * 2. 文案全部走 `strings_term.xml`：本文件不出现中文字面量（门禁测试扫描字面量）。
 * 3. 安装链路只调公开入口：重装走 [TermSettingsActions.reinstall] → `InstallFlow` + `RootfsInstaller`，
 *    没有第二套解压实现。
 *
 * 所有用户可见字符串都在**组合期**用 [stringResource] 解析好再传给回调（不在回调里 `getString`）。
 */
private data class Notice(val resId: Int, val arg: String? = null)

private sealed interface DialogState {
    data object None : DialogState
    data object NoLocalArchive : DialogState
    data class ConfirmReinstall(val archiveBytes: Long) : DialogState
    data class ConfirmDeleteSkin(val skinId: String, val skinName: String) : DialogState
}

@Composable
internal fun TermSettingsScreen(
    onBack: () -> Unit,
    onSchemeChange: (AppSkin) -> Unit = {},
    onSunlightChange: (Boolean) -> Unit = {},
) {
    val context = LocalContext.current
    var licenseOpen by remember { mutableStateOf(false) }
    BackHandler { onBack() }
    if (licenseOpen) {
        LicenseScreen(onBack = { licenseOpen = false })
        return
    }

    val systemDark = isSystemInDarkTheme()
    var skin by remember { mutableStateOf(SkinStore.current(context)) }
    var sunlight by remember { mutableStateOf(SkinStore.sunlightEnabled(context)) }
    var customSkins by remember { mutableStateOf(SkinStore.customSkins(context)) }
    var editingSkin by remember { mutableStateOf<AppSkin?>(null) }
    var notice by remember { mutableStateOf<Notice?>(null) }
    val editing = editingSkin
    if (editing != null) {
        SkinEditorScreen(
            initial = editing,
            onCancel = { editingSkin = null },
            onSave = { saved ->
                SkinStore.saveCustom(context, saved)
                customSkins = SkinStore.customSkins(context)
                skin = SkinStore.current(context)
                onSchemeChange(skin)
                editingSkin = null
                notice = Notice(R.string.term_settings_theme_saved)
            },
        )
        return
    }
    var spacingId by remember { mutableStateOf(TerminalPrefs.spacing(context).id) }
    var languageTag by remember { mutableStateOf(readAppLanguageTag(context)) }
    var env by remember { mutableStateOf<TermSettingsActions.EnvSnapshot?>(null) }
    var cacheBytes by remember { mutableLongStateOf(-1L) }
    var envBusy by remember { mutableStateOf(false) }
    var cacheBusy by remember { mutableStateOf(false) }
    var logBusy by remember { mutableStateOf(false) }
    var logTail by remember { mutableStateOf("") }
    var logExpanded by remember { mutableStateOf(false) }
    val logDir = remember { TermSettingsActions.logDirPath(context) }
    var dialog by remember { mutableStateOf<DialogState>(DialogState.None) }

    // 导出走 SAF：日志在私有目录，用户自己打不开；让他选一个自己看得见的位置。
    // 内容在写出前已逐行过 RunLog.redact（私有路径与口令类字段被替换）。
    val logExportLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.CreateDocument("text/plain"),
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        logBusy = true
        notice = null
        TermSettingsActions.exportLogs(context, uri) { ok, err ->
            logBusy = false
            notice = if (ok) Notice(R.string.term_settings_log_exported)
            else Notice(R.string.term_settings_log_export_error, err.orEmpty())
        }
    }

    // 皮肤导入导出（v2）：同样走 SAF，不申请存储权限；导入的文件先过 SkinCodec 校验。
    var pendingExportSkin by remember { mutableStateOf<AppSkin?>(null) }
    var pendingImportUri by remember { mutableStateOf<Uri?>(null) }
    val skinExportLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        val target = pendingExportSkin
        pendingExportSkin = null
        if (uri == null || target == null) return@rememberLauncherForActivityResult
        val ok = runCatching {
            val output = context.contentResolver.openOutputStream(uri, "wt") ?: error("open failed")
            output.use { it.write(SkinCodec.encode(target).toByteArray(Charsets.UTF_8)) }
        }.isSuccess
        notice = if (ok) Notice(R.string.term_settings_theme_exported)
        else Notice(R.string.term_settings_theme_export_error)
    }
    val skinImportLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        pendingImportUri = uri
    }
    LaunchedEffect(pendingImportUri) {
        val uri = pendingImportUri ?: return@LaunchedEffect
        try {
            val raw = withContext(Dispatchers.IO) { readSkinFile(context, uri) }
            if (raw == null) {
                notice = Notice(R.string.term_settings_theme_import_error_read)
                return@LaunchedEffect
            }
            when (val result = SkinCodec.decode(raw)) {
                is SkinCodec.DecodeResult.Success -> {
                    val imported = SkinStore.importCustom(context, result.skin)
                    SkinStore.select(context, imported)
                    skin = imported
                    customSkins = SkinStore.customSkins(context)
                    onSchemeChange(imported)
                    notice = Notice(R.string.term_settings_theme_imported, imported.name)
                }
                is SkinCodec.DecodeResult.Failure -> {
                    val resId = when (result.reason) {
                        SkinCodec.Reason.EMPTY,
                        SkinCodec.Reason.INVALID_JSON,
                        SkinCodec.Reason.WRONG_FORMAT,
                        -> R.string.term_settings_theme_import_error_format
                        SkinCodec.Reason.TOO_LARGE -> R.string.term_settings_theme_import_error_size
                        SkinCodec.Reason.BAD_COLOR -> R.string.term_settings_theme_import_error_color
                        SkinCodec.Reason.BAD_ANSI -> R.string.term_settings_theme_import_error_ansi
                        SkinCodec.Reason.BAD_TEXTURE -> R.string.term_settings_theme_import_error_texture
                    }
                    notice = Notice(resId)
                }
            }
        } finally {
            // 读完再清 URI：提前清空会改变 LaunchedEffect 的 key，把正在读文件的协程取消掉。
            pendingImportUri = null
        }
    }

    val overridePair = remember { TermSettingsActions.mirrorOverride(context) }
    var aptInput by remember { mutableStateOf(overridePair.first) }
    var pipInput by remember { mutableStateOf(overridePair.second) }

    fun refreshEnv() {
        TermSettingsActions.loadSnapshot(context, onDone = { env = it })
    }

    fun refreshCache() {
        TermSettingsActions.loadCacheBytes(context, onDone = { cacheBytes = it })
    }

    LaunchedEffect(Unit) {
        refreshEnv()
        refreshCache()
        TermSettingsActions.loadLogTail(context) { logTail = it }
    }

    val runningText = stringResource(R.string.term_settings_reinstall_running)
    val doneText = stringResource(R.string.term_settings_reinstall_done)
    val failText = stringResource(R.string.term_settings_reinstall_fail)

    Column(modifier = Modifier.fillMaxSize()) {
        ZdTopBar(
            title = stringResource(R.string.term_settings_title),
            onBack = onBack,
            backLabel = stringResource(R.string.term_settings_back),
        )
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(start = 12.dp, end = 12.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            notice?.let { n ->
                Surface(
                    shape = MaterialTheme.shapes.medium,
                    color = MaterialTheme.colorScheme.primaryContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = if (n.arg == null) stringResource(n.resId) else stringResource(n.resId, n.arg),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                    )
                }
            }

            // ── 主题工坊与行高 ────────────────────────────────────────────
            ZdCard {
                ZdSectionHeader(title = stringResource(R.string.term_settings_section_font))
                val currentName = builtInSkinNameRes(skin.id)?.let { stringResource(it) } ?: skin.name
                val copyName = stringResource(R.string.term_settings_theme_copy_name, currentName)
                Text(
                    text = stringResource(R.string.term_settings_theme),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Skins.builtIns.chunked(2).forEach { rowSkins ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        rowSkins.forEach { item ->
                            val preview = remember(item, sunlight, systemDark) {
                                Skins.effective(item, systemDark, sunlight)
                            }
                            SkinPreviewCard(
                                skin = preview,
                                label = builtInSkinNameRes(item.id)?.let { stringResource(it) } ?: item.name,
                                selected = item.id == skin.id,
                                modifier = Modifier.weight(1f),
                                onClick = {
                                    SkinStore.select(context, item)
                                    skin = item
                                    onSchemeChange(item)
                                },
                            )
                        }
                        if (rowSkins.size == 1) Spacer(Modifier.weight(1f))
                    }
                }
                if (customSkins.isNotEmpty()) {
                    Text(
                        text = stringResource(R.string.term_settings_theme_custom_section),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    customSkins.chunked(2).forEach { rowSkins ->
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            rowSkins.forEach { item ->
                                val preview = remember(item, sunlight, systemDark) {
                                    Skins.effective(item, systemDark, sunlight)
                                }
                                SkinPreviewCard(
                                    skin = preview,
                                    label = item.name,
                                    selected = item.id == skin.id,
                                    modifier = Modifier.weight(1f),
                                    onClick = {
                                        SkinStore.select(context, item)
                                        skin = item
                                        onSchemeChange(item)
                                    },
                                )
                            }
                            if (rowSkins.size == 1) Spacer(Modifier.weight(1f))
                        }
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = stringResource(R.string.term_settings_theme_sunlight),
                            style = MaterialTheme.typography.labelLarge,
                            color = MaterialTheme.colorScheme.onSurface,
                        )
                        Text(
                            text = stringResource(R.string.term_settings_theme_sunlight_desc),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Spacer(Modifier.width(8.dp))
                    Switch(
                        checked = sunlight,
                        onCheckedChange = { checked ->
                            SkinStore.setSunlightEnabled(context, checked)
                            sunlight = checked
                            onSunlightChange(checked)
                        },
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    ZdCompactButton(
                        text = stringResource(R.string.term_settings_theme_copy),
                        onClick = {
                            val copy = SkinStore.duplicate(context, skin, copyName)
                            SkinStore.select(context, copy)
                            skin = copy
                            customSkins = SkinStore.customSkins(context)
                            onSchemeChange(copy)
                            editingSkin = copy
                        },
                        modifier = Modifier.weight(1f),
                    )
                    ZdCompactButton(
                        text = stringResource(R.string.term_settings_theme_reset),
                        onClick = {
                            SkinStore.resetToDefault(context)
                            skin = SkinStore.current(context)
                            sunlight = false
                            onSchemeChange(skin)
                            onSunlightChange(false)
                            notice = Notice(R.string.term_settings_theme_reset_done)
                        },
                        modifier = Modifier.weight(1f),
                    )
                }
                if (!skin.builtIn) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        ZdCompactButton(
                            text = stringResource(R.string.term_settings_theme_edit),
                            onClick = { editingSkin = skin },
                            modifier = Modifier.weight(1f),
                        )
                        ZdCompactButton(
                            text = stringResource(R.string.term_settings_theme_delete),
                            onClick = { dialog = DialogState.ConfirmDeleteSkin(skin.id, currentName) },
                            modifier = Modifier.weight(1f),
                            danger = true,
                        )
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    ZdCompactButton(
                        text = stringResource(R.string.term_settings_theme_import),
                        onClick = { skinImportLauncher.launch(arrayOf("*/*")) },
                        modifier = Modifier.weight(1f),
                    )
                    ZdCompactButton(
                        text = stringResource(R.string.term_settings_theme_export),
                        onClick = {
                            pendingExportSkin = skin
                            skinExportLauncher.launch(SkinCodec.exportFileName(skin.name))
                        },
                        modifier = Modifier.weight(1f),
                    )
                }
                Hint(stringResource(R.string.term_settings_theme_hint))
                Text(
                    text = stringResource(R.string.term_settings_line_height),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 4.dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OptionButton(
                        text = stringResource(R.string.term_settings_line_height_comfortable),
                        selected = spacingId == TerminalPrefs.Spacing.COMFORTABLE.id,
                        enabled = true,
                        modifier = Modifier.weight(1f),
                        onClick = {
                            TerminalPrefs.saveSpacing(context, TerminalPrefs.Spacing.COMFORTABLE)
                            spacingId = TerminalPrefs.Spacing.COMFORTABLE.id
                        },
                    )
                    OptionButton(
                        text = stringResource(R.string.term_settings_line_height_compact),
                        selected = spacingId == TerminalPrefs.Spacing.COMPACT.id,
                        enabled = true,
                        modifier = Modifier.weight(1f),
                        onClick = {
                            TerminalPrefs.saveSpacing(context, TerminalPrefs.Spacing.COMPACT)
                            spacingId = TerminalPrefs.Spacing.COMPACT.id
                        },
                    )
                }
                Hint(stringResource(R.string.term_settings_font_hint))
            }

            // ── 界面语言 ──────────────────────────────────────────────────
            ZdCard {
                ZdSectionHeader(title = stringResource(R.string.term_settings_section_language))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    OptionButton(
                        text = stringResource(R.string.term_settings_language_system),
                        selected = languageTag == APP_LANGUAGE_FOLLOW_SYSTEM,
                        enabled = true,
                        modifier = Modifier.weight(1f),
                        onClick = {
                            applyAppLanguage(context, APP_LANGUAGE_FOLLOW_SYSTEM)
                            languageTag = APP_LANGUAGE_FOLLOW_SYSTEM
                        },
                    )
                    OptionButton(
                        text = stringResource(R.string.term_settings_language_zh),
                        selected = languageTag == APP_LANGUAGE_ZH_CN,
                        enabled = true,
                        modifier = Modifier.weight(1f),
                        onClick = {
                            applyAppLanguage(context, APP_LANGUAGE_ZH_CN)
                            languageTag = APP_LANGUAGE_ZH_CN
                        },
                    )
                    OptionButton(
                        text = stringResource(R.string.term_settings_language_en),
                        selected = languageTag == APP_LANGUAGE_EN,
                        enabled = true,
                        modifier = Modifier.weight(1f),
                        onClick = {
                            applyAppLanguage(context, APP_LANGUAGE_EN)
                            languageTag = APP_LANGUAGE_EN
                        },
                    )
                }
                Hint(stringResource(R.string.term_settings_language_hint))
            }

            // ── 重装 / 修复环境 ──────────────────────────────────────────
            ZdCard {
                ZdSectionHeader(title = stringResource(R.string.term_settings_section_env))
                val snapshot = env
                if (snapshot == null || !snapshot.installed) {
                    InfoRow(
                        label = stringResource(R.string.term_settings_env_version),
                        value = stringResource(R.string.term_settings_env_not_installed),
                    )
                } else {
                    InfoRow(
                        label = stringResource(R.string.term_settings_env_version),
                        value = snapshot.distro ?: stringResource(R.string.term_settings_env_unrecorded),
                    )
                    InfoRow(
                        label = stringResource(R.string.term_settings_env_fingerprint),
                        value = snapshot.env ?: stringResource(R.string.term_settings_env_unrecorded),
                        monospace = true,
                    )
                    InfoRow(
                        label = stringResource(R.string.term_settings_env_installed_at),
                        value = snapshot.installedAt ?: stringResource(R.string.term_settings_env_unrecorded),
                    )
                    InfoRow(
                        label = stringResource(R.string.term_settings_env_size),
                        value = TermSettingsLogic.formatMb(snapshot.rootfsBytes),
                    )
                }
                InfoRow(
                    label = stringResource(R.string.term_settings_env_archive),
                    value = if ((snapshot?.archiveBytes ?: 0L) > 0L) {
                        stringResource(
                            R.string.term_settings_env_archive_value,
                            TermSettingsLogic.formatMb(snapshot!!.archiveBytes),
                        )
                    } else {
                        stringResource(R.string.term_settings_env_archive_missing)
                    },
                )
                Hint(stringResource(R.string.term_settings_env_hint))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedButton(
                        onClick = { refreshEnv() },
                        enabled = !envBusy,
                        shape = RoundedCornerShape(10.dp),
                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                        modifier = Modifier.weight(1f).height(36.dp),
                    ) {
                        Text(stringResource(R.string.term_settings_env_refresh), maxLines = 1)
                    }
                    OutlinedButton(
                        enabled = !envBusy,
                        shape = RoundedCornerShape(10.dp),
                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                        modifier = Modifier.weight(1f).height(36.dp),
                        onClick = {
                            if (RootfsInstaller.isInstalling()) {
                                notice = Notice(R.string.term_settings_reinstall_busy)
                            } else {
                                context.startActivity(
                                    Intent(context, ComposeTerminalActivity::class.java)
                                        .putExtra(com.example.zhengdao.EXTRA_CHECK_ENV_UPDATE, true),
                                )
                            }
                        },
                    ) {
                        Text(stringResource(R.string.term_settings_check_update), maxLines = 1)
                    }
                }
                Button(
                    // 快照还没到就不知道有没有本地包，先禁着（否则会误报"没有安装包"）。
                    enabled = !envBusy && env != null,
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(38.dp)
                        .padding(top = 2.dp),
                    shape = RoundedCornerShape(10.dp),
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 0.dp),
                    onClick = {
                        val decision = ReinstallGate.decide(
                            installing = RootfsInstaller.isInstalling(),
                            archiveBytes = env?.archiveBytes,
                            confirmed = false,
                        )
                        when (decision) {
                            ReinstallGate.Decision.Busy ->
                                notice = Notice(R.string.term_settings_reinstall_busy)
                            ReinstallGate.Decision.NoLocalArchive ->
                                dialog = DialogState.NoLocalArchive
                            ReinstallGate.Decision.NeedConfirm ->
                                dialog = DialogState.ConfirmReinstall(env?.archiveBytes ?: 0L)
                            // 未确认时闸门不给 Proceed；这里留空是"结构上到不了"的兜底。
                            ReinstallGate.Decision.Proceed -> Unit
                        }
                    },
                ) {
                    Text(stringResource(R.string.term_settings_reinstall))
                }
                // 安装进度行复用终端页那一条（InstallProgress 单一状态 + 通知栏），不另做一套进度。
                InstallFlow.StatusLine()
            }

            // ── 清缓存 ────────────────────────────────────────────────────
            ZdCard {
                ZdSectionHeader(title = stringResource(R.string.term_settings_section_cache))
                Hint(stringResource(R.string.term_settings_cache_desc))
                InfoRow(
                    label = stringResource(R.string.term_settings_cache_cleanable),
                    value = when {
                        cacheBytes < 0L -> ""
                        cacheBytes == 0L -> stringResource(R.string.term_settings_cache_none)
                        else -> TermSettingsLogic.formatMb(cacheBytes)
                    },
                )
                Button(
                    enabled = !cacheBusy,
                    shape = RoundedCornerShape(10.dp),
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 0.dp),
                    modifier = Modifier.height(36.dp),
                    onClick = {
                        cacheBusy = true
                        notice = null
                        TermSettingsActions.clearCache(context) { freed, err ->
                            cacheBusy = false
                            notice = if (err == null) {
                                Notice(
                                    R.string.term_settings_cache_freed,
                                    TermSettingsLogic.formatMb(freed),
                                )
                            } else {
                                Notice(R.string.term_settings_cache_error, err)
                            }
                            refreshCache()
                        }
                    },
                ) {
                    Text(
                        stringResource(
                            if (cacheBusy) R.string.term_settings_cache_cleaning
                            else R.string.term_settings_cache_clean
                        )
                    )
                }
            }

            // ── 镜像与源 ──────────────────────────────────────────────────
            ZdCard {
                ZdSectionHeader(title = stringResource(R.string.term_settings_section_mirror))
                InfoRow(
                    label = stringResource(R.string.term_settings_mirror_current) + " " +
                        stringResource(R.string.term_settings_mirror_apt),
                    value = env?.aptMirror ?: TermSettingsLogic.DEFAULT_APT_MIRROR,
                    monospace = true,
                )
                InfoRow(
                    label = stringResource(R.string.term_settings_mirror_current) + " " +
                        stringResource(R.string.term_settings_mirror_pip),
                    value = env?.pipIndex ?: TermSettingsLogic.DEFAULT_PIP_INDEX,
                    monospace = true,
                )
                Hint(stringResource(R.string.term_settings_mirror_override))
                OutlinedTextField(
                    value = aptInput,
                    onValueChange = { aptInput = it },
                    label = { Text(stringResource(R.string.term_settings_mirror_apt_label)) },
                    singleLine = true,
                    enabled = env?.installed == true,
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
                Hint(stringResource(R.string.term_settings_mirror_apt_hint))
                OutlinedTextField(
                    value = pipInput,
                    onValueChange = { pipInput = it },
                    label = { Text(stringResource(R.string.term_settings_mirror_pip_label)) },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ZdCompactButton(
                        text = stringResource(R.string.term_settings_mirror_save),
                        primary = true,
                        onClick = {
                            val ok = TermSettingsActions.saveMirrorOverride(context, aptInput, pipInput)
                            notice = if (ok) Notice(R.string.term_settings_mirror_saved)
                            else Notice(R.string.term_settings_mirror_error, aptInput.trim())
                        },
                    )
                    ZdCompactButton(
                        text = stringResource(R.string.term_settings_mirror_reset),
                        onClick = {
                            aptInput = ""
                            pipInput = ""
                            val ok = TermSettingsActions.saveMirrorOverride(context, "", "")
                            notice = if (ok) Notice(R.string.term_settings_mirror_cleared)
                            else Notice(R.string.term_settings_mirror_error, "")
                        },
                    )
                }
            }

            // ── 关于 ──────────────────────────────────────────────────────
            ZdCard {
                ZdSectionHeader(title = stringResource(R.string.term_settings_section_about))
                Hint(stringResource(R.string.term_settings_about_summary))
                InfoRow(
                    label = stringResource(R.string.term_settings_about_version),
                    value = BuildConfig.VERSION_NAME,
                )
                InfoRow(
                    label = stringResource(R.string.term_settings_about_app_id),
                    value = BuildConfig.APPLICATION_ID,
                    monospace = true,
                )
                InfoRow(
                    label = stringResource(R.string.term_settings_about_core),
                    value = stringResource(R.string.term_settings_about_core_value),
                )
                Hint(stringResource(R.string.about_repo_label) + " · " + stringResource(R.string.about_repo))
                ZdCompactButton(
                    text = stringResource(R.string.term_settings_about_license_open),
                    onClick = { licenseOpen = true },
                    height = 34.dp,
                    modifier = Modifier.fillMaxWidth(),
                )
                Hint(stringResource(R.string.term_settings_about_license))
            }

            // ── 运行日志 ──────────────────────────────────────────────────
            ZdCard {
                ZdSectionHeader(title = stringResource(R.string.term_settings_section_log))
                Hint(stringResource(R.string.term_settings_log_desc))
                InfoRow(
                    label = stringResource(R.string.term_settings_log_path),
                    value = logDir,
                    monospace = true,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OptionButton(
                        text = stringResource(R.string.term_settings_log_refresh),
                        selected = false,
                        enabled = !logBusy,
                        modifier = Modifier.weight(1f),
                        onClick = {
                            logBusy = true
                            TermSettingsActions.loadLogTail(context) {
                                logTail = it
                                logBusy = false
                            }
                        },
                    )
                    OptionButton(
                        text = stringResource(R.string.term_settings_log_export),
                        selected = false,
                        enabled = !logBusy,
                        modifier = Modifier.weight(1f),
                        onClick = { logExportLauncher.launch("zhengdao-log.txt") },
                    )
                }
                Hint(
                    stringResource(
                        R.string.term_settings_log_tail_lines,
                        TermSettingsActions.LOG_TAIL_LINES,
                    )
                )
                if (logTail.isBlank()) {
                    Hint(stringResource(R.string.term_settings_log_empty))
                } else {
                    // 日志默认收起：点标题行展开，在定高框内上下滑动；再点一次收回——否则页面越拉越长。
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceVariant,
                        shape = MaterialTheme.shapes.medium,
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable { logExpanded = !logExpanded }
                                    .padding(horizontal = 12.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    text = stringResource(
                                        if (logExpanded) R.string.term_settings_log_toggle_collapse
                                        else R.string.term_settings_log_toggle_expand,
                                    ),
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurface,
                                    modifier = Modifier.weight(1f),
                                )
                                Text(
                                    text = if (logExpanded) "▾" else "▸",
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            if (logExpanded) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(start = 12.dp, end = 12.dp, bottom = 10.dp)
                                        .height(220.dp)
                                        .verticalScroll(rememberScrollState()),
                                ) {
                                    Text(
                                        text = logTail,
                                        style = MaterialTheme.typography.bodySmall,
                                        fontFamily = FontFamily.Monospace,
                                        textAlign = TextAlign.Start,
                                        // 与页面其它正文同一白色（不是次墨灰），保证可读性一致
                                        color = MaterialTheme.colorScheme.onBackground,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    when (val d = dialog) {
        DialogState.None -> Unit
        DialogState.NoLocalArchive -> AlertDialog(
            onDismissRequest = { dialog = DialogState.None },
            title = { Text(stringResource(R.string.term_settings_reinstall_no_archive_title)) },
            text = { Text(stringResource(R.string.term_settings_reinstall_no_archive_message)) },
            confirmButton = {
                ZdCompactButton(
                    text = stringResource(R.string.term_settings_reinstall_go_terminal),
                    primary = true,
                    onClick = {
                        dialog = DialogState.None
                        context.startActivity(Intent(context, ComposeTerminalActivity::class.java))
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(
                    text = stringResource(R.string.common_cancel),
                    onClick = { dialog = DialogState.None },
                )
            },
        )
        is DialogState.ConfirmReinstall -> AlertDialog(
            onDismissRequest = { dialog = DialogState.None },
            title = { Text(stringResource(R.string.term_settings_reinstall_title)) },
            text = {
                Text(
                    stringResource(
                        R.string.term_settings_reinstall_message,
                        TermSettingsLogic.formatMb(d.archiveBytes),
                    )
                )
            },
            confirmButton = {
                ZdCompactButton(
                    text = stringResource(R.string.term_settings_reinstall_confirm),
                    primary = true,
                    onClick = {
                        dialog = DialogState.None
                        envBusy = true
                        notice = null
                        TermSettingsActions.reinstall(
                            ctx = context,
                            runningText = runningText,
                            doneText = doneText,
                            failText = failText,
                        ) { ok, err ->
                            envBusy = false
                            notice = when {
                                ok -> Notice(R.string.term_settings_reinstall_done)
                                err != null -> Notice(R.string.term_settings_reinstall_error, err)
                                else -> Notice(R.string.term_settings_reinstall_busy)
                            }
                            refreshEnv()
                            refreshCache()
                        }
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(
                    text = stringResource(R.string.common_cancel),
                    onClick = { dialog = DialogState.None },
                )
            },
        )
        is DialogState.ConfirmDeleteSkin -> AlertDialog(
            onDismissRequest = { dialog = DialogState.None },
            title = { Text(stringResource(R.string.term_settings_theme_delete_title)) },
            text = {
                Text(stringResource(R.string.term_settings_theme_delete_message, d.skinName))
            },
            confirmButton = {
                ZdCompactButton(
                    text = stringResource(R.string.term_settings_theme_delete_confirm),
                    primary = true,
                    danger = true,
                    onClick = {
                        dialog = DialogState.None
                        val wasSelected = SkinStore.deleteCustom(context, d.skinId)
                        customSkins = SkinStore.customSkins(context)
                        if (wasSelected) {
                            skin = SkinStore.current(context)
                            onSchemeChange(skin)
                            notice = Notice(R.string.term_settings_theme_deleted)
                        }
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(
                    text = stringResource(R.string.common_cancel),
                    onClick = { dialog = DialogState.None },
                )
            },
        )
    }
}

/** 随包许可证正文（assets 里的副本；第一方 `LICENSE` 与第三方清单/正文均由门禁钉住一致性）。 */
@Composable
private fun LicenseScreen(onBack: () -> Unit) {
    BackHandler { onBack() }
    val context = LocalContext.current
    val assets = remember { TermSettingsActions.licenseAssets() }
    val labels = listOf(
        stringResource(R.string.term_settings_license_tab_first),
        stringResource(R.string.term_settings_license_tab_third),
        stringResource(R.string.term_settings_license_tab_apache),
        stringResource(R.string.term_settings_license_tab_unicode),
        stringResource(R.string.term_settings_license_tab_notices),
        stringResource(R.string.term_settings_license_tab_font),
    )
    val docs = assets.zip(labels).take(minOf(assets.size, labels.size))
    var selected by remember { mutableStateOf(docs.firstOrNull()?.first.orEmpty()) }
    var cache by remember { mutableStateOf(mapOf<String, String>()) }
    val missing = stringResource(R.string.term_settings_license_missing)
    val loading = stringResource(R.string.term_settings_license_loading)
    LaunchedEffect(selected) {
        if (selected.isNotEmpty() && selected !in cache) {
            val text = TermSettingsActions.licenseDocument(context, selected) ?: missing
            cache = cache + (selected to text)
        }
    }
    // 版式与微澜许可页一致：整页滚动 + 分页 tabs + 单份正文卡片，不再把全部许可拼成一页长文。
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp),
    ) {
        ZdTopBar(
            title = stringResource(R.string.term_settings_license_title),
            subtitle = stringResource(R.string.term_settings_license_subtitle),
            onBack = onBack,
            backLabel = stringResource(R.string.term_settings_back),
        )
        Spacer(Modifier.height(4.dp))
        ZdSegmentedTabs(
            options = docs,
            selected = selected,
            onSelect = { selected = it },
            perRow = 3,
        )
        Spacer(Modifier.height(10.dp))
        ZdCard(
            modifier = Modifier.fillMaxWidth(),
            contentPadding = PaddingValues(0.dp),
        ) {
            SelectionContainer {
                Text(
                    text = if (selected.isEmpty()) missing else cache[selected] ?: loading,
                    fontSize = 12.sp,
                    lineHeight = 19.sp,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(14.dp),
                )
            }
        }
        Spacer(Modifier.height(28.dp))
    }
}

@Composable
private fun Hint(text: String) {
    Text(
        text = text,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun InfoRow(label: String, value: String, monospace: Boolean = false) {
    ZdInfoRow(label = label, value = value, monospace = monospace)
}

/** 空串 = 跟随系统；其余为 localeConfig 中声明的语言标签。 */
private const val APP_LANGUAGE_FOLLOW_SYSTEM = ""
private const val APP_LANGUAGE_ZH_CN = "zh-CN"
private const val APP_LANGUAGE_EN = "en"

private fun readAppLanguageTag(context: Context): String {
    val locales = context.getSystemService(LocaleManager::class.java)?.applicationLocales
        ?: return APP_LANGUAGE_FOLLOW_SYSTEM
    if (locales.isEmpty) return APP_LANGUAGE_FOLLOW_SYSTEM
    val tag = locales[0].toLanguageTag()
    return when {
        tag.startsWith("en") -> APP_LANGUAGE_EN
        tag.startsWith("zh") -> APP_LANGUAGE_ZH_CN
        else -> tag
    }
}

private fun applyAppLanguage(context: Context, tag: String) {
    val manager = context.getSystemService(LocaleManager::class.java) ?: return
    manager.applicationLocales = if (tag == APP_LANGUAGE_FOLLOW_SYSTEM) {
        LocaleList.getEmptyLocaleList()
    } else {
        LocaleList.forLanguageTags(tag)
    }
}

/**
 * 读取导入的皮肤文件：最多读 4×[SkinCodec.MAX_CHARS] 字节；
 * 超出上限时截断出的字符串长度必然大于 MAX_CHARS，交给 [SkinCodec.decode] 报 TOO_LARGE。
 */
private fun readSkinFile(context: Context, uri: Uri): String? = runCatching {
    val input = context.contentResolver.openInputStream(uri) ?: return null
    input.use { stream ->
        val limit = SkinCodec.MAX_CHARS * 4 + 4
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(8192)
        var total = 0
        while (total < limit) {
            val want = minOf(buffer.size, limit - total)
            val read = stream.read(buffer, 0, want)
            if (read <= 0) break
            out.write(buffer, 0, read)
            total += read
        }
        out.toString(Charsets.UTF_8.name())
    }
}.getOrNull()

@Composable
private fun LanguageOptionRow(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .selectable(selected = selected, onClick = onClick, role = Role.RadioButton)
            .padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = selected, onClick = null)
        Spacer(Modifier.width(8.dp))
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface,
        )
    }
}

@Composable
private fun OptionButton(
    text: String,
    selected: Boolean,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val shape = RoundedCornerShape(10.dp)
    val padding = PaddingValues(horizontal = 6.dp, vertical = 0.dp)
    val content: @Composable () -> Unit = {
        Text(
            text = text,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
    if (selected) {
        Button(
            onClick = onClick,
            modifier = modifier.height(36.dp),
            enabled = enabled,
            shape = shape,
            contentPadding = padding,
        ) { content() }
    } else {
        OutlinedButton(
            onClick = onClick,
            modifier = modifier.height(36.dp),
            enabled = enabled,
            shape = shape,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            contentPadding = padding,
        ) { content() }
    }
}