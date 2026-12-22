// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.example.zhengdao.ComposeTerminalActivity
import com.example.zhengdao.core.EnvironmentScope
import com.example.zhengdao.terminal.AppSkin
import com.example.zhengdao.terminal.Skins
import com.example.zhengdao.ui.AppState

/**
 * 证道终端的**真入口**（第二百四十八批：终端从主仓搬进来之后）。
 *
 * 它只做三件事，按顺序引导：
 * 1. **授权**：`MANAGE_EXTERNAL_STORAGE`（所有文件访问）—— proot 里的进程就是本 App 的 UID，
 *    没有它终端只能在私有目录里打转。这条**不能由 App 自己申请**，必须跳系统设置让用户单独开
 *    （系统没有普通运行时权限可申请，只能让用户单独授权，见 README「权限」）。
 * 2. **装环境**：rootfs 是否已装，用 `AppState.rootfsInstalled()` 判定（标记文件在即可）。
 *    ⚠️ 2026-12-08 修正：原先用 `RootfsMarker.installedEnv()`，那要求标记里必须有合法 `env=` 行，
 *    而 `env=` 在多条安装路径上故意不写 ⇒ 装好了也显示"未安装"。
 * 3. **打开终端**：进 [ComposeTerminalActivity]；环境没装时它自己会拉起下载/安装引导（那条流程
 *    是随终端一起从主仓搬来的，本页不重复实现一份）。
 *
 * 为什么不做"一键自动装"：装环境要下载约 200 MB，中途会弹系统对话框、要选本地包、要显示进度，
 * 那套交互在终端页里已经存在且被真机验证过；入口页再造一份只会分叉。
 *
 * 第二百六十六批（终端 2）另加一个「设置」入口：设置页是**同一个 Activity 里的一屏**
 * （`TermSettingsScreen`），不是第二个 Activity、更没有 LAUNCHER ⇒ 桌面仍然只有一个图标。
 */
class MainActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // P0：debug 包启动时在 App 进程内探一次内核能力，落 logcat（tag=ZdCapabilities）。
        // App 的 seccomp 策略与 adb shell 域不同，必须以 App 进程实测结果为准。
        if (BuildConfig.DEBUG) {
            Log.i("ZdCapabilities", com.example.zhengdao.terminal.ZdCapabilities.probe())
        }
        enableEdgeToEdge()
        setContent {
            val context = LocalContext.current
            val systemDark = isSystemInDarkTheme()
            var selectedSkin by remember { mutableStateOf(SkinStore.current(context)) }
            var sunlight by remember { mutableStateOf(SkinStore.sunlightEnabled(context)) }
            val scheme = remember(selectedSkin, sunlight, systemDark) {
                Skins.effective(selectedSkin, systemDark, sunlight)
            }
            val lifeOwner = LocalLifecycleOwner.current
            // 从终端页/系统设置回来时重新读一次，保证主题与持久化选择一致。
            DisposableEffect(lifeOwner) {
                val obs = LifecycleEventObserver { _, event ->
                    if (event == Lifecycle.Event.ON_RESUME) {
                        selectedSkin = SkinStore.current(context)
                        sunlight = SkinStore.sunlightEnabled(context)
                    }
                }
                lifeOwner.lifecycle.addObserver(obs)
                onDispose { lifeOwner.lifecycle.removeObserver(obs) }
            }
            val view = LocalView.current
            SideEffect {
                val controller = WindowCompat.getInsetsController(window, view)
                val light = AppThemes.isLight(scheme, systemDark)
                controller.isAppearanceLightStatusBars = light
                controller.isAppearanceLightNavigationBars = light
            }
            TermTheme(scheme, systemDark) {
                // 语言切换会触发系统重建 Activity：用 rememberSaveable 保住当前所在那一屏。
                var showSettings by rememberSaveable { mutableStateOf(false) }
                var showWorkbench by rememberSaveable { mutableStateOf(false) }
                // 返回键先给设置页 / 工作台（同一 Activity 里的一屏），再谈退出。
                if (showSettings) BackHandler { showSettings = false }
                if (showWorkbench) BackHandler { showWorkbench = false }
                Surface(
                    Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    Box(
                        Modifier
                            .fillMaxSize()
                            .skinTextureBackground(scheme)
                            .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.ime)),
                    ) {
                        when {
                            showSettings -> TermSettingsScreen(
                                onBack = { showSettings = false },
                                onSchemeChange = { selectedSkin = it },
                                onSunlightChange = { sunlight = it },
                            )
                            showWorkbench -> WorkbenchScreen(
                                onBack = { showWorkbench = false },
                                onOpenSettings = {
                                    showWorkbench = false
                                    showSettings = true
                                },
                                onSchemeChange = { selectedSkin = it },
                            )
                            else -> EntryScreen(
                                onGrant = ::openAllFilesAccessSettings,
                                onOpenTerminal = { startActivity(Intent(context, com.example.zhengdao.ComposeTerminalActivity::class.java)) },
                                onOpenSettings = { showSettings = true },
                                onOpenWorkbench = { showWorkbench = true },
                            )
                        }
                    }
                }
            }
        }
    }

    /** 跳到系统的「所有文件访问」页（本 App 的条目），让用户自己开。 */
    private fun openAllFilesAccessSettings() {
        val intent = Intent(
            Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
            Uri.parse("package:$packageName"),
        )
        runCatching { startActivity(intent) }
            .onFailure { startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)) }
    }
}

/**
 * 入口页（2026-12-21 UI/UX 改版）：品牌区 + 三步进度卡 + 主操作按钮 + 次级入口 + 关于卡。
 *
 * 状态在 `ON_RESUME` 时重算 —— 用户从系统设置页授权回来、或从终端页装完环境回来，
 * 页面要立刻反映"这一步已经过了"，而不是要杀进程重进。
 */
@Composable
private fun EntryScreen(
    onGrant: () -> Unit,
    onOpenTerminal: () -> Unit,
    onOpenSettings: () -> Unit,
    onOpenWorkbench: () -> Unit,
) {
    val context = LocalContext.current
    // remember 是必须的（lint: UnrememberedMutableState）：没有它，每次重组都会新建状态、
    // 把 ON_RESUME 里刷出来的授权结果冲掉。
    var granted by remember { mutableStateOf(EnvironmentScope.hasAllFilesAccess(context)) }
    // ⚠️ 2026-12-08：这里原先是 `RootfsMarker.installedEnv(context) != null`——**判据错了**。
    // `installedEnv` 只认标记里的 `env=` 行，而 `env=` 在多条安装路径上是**故意不写**的
    // （`RootfsInstaller.envForMarker`：索引取不到 / 索引 sha ≠ 实际校验 sha ⇒ 宁可少写一次）。
    // 于是"离线用本地包装完"的用户回到入口页，第 2、3 步仍显示未完成、主按钮写着"安装"，
    // 而环境其实已经装好、终端也能进——用户只会以为没装成功。
    // 全仓三套"已装"判据里，入口页该用最宽的那套（标记文件在即可），与
    // `AppState.rootfsInstalled` / `promptInstallOnce` / `ProotLaunchRules.rootfsReady` 对齐。
    var installed by remember { mutableStateOf(AppState.rootfsInstalled(context)) }

    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                granted = EnvironmentScope.hasAllFilesAccess(context)
                installed = AppState.rootfsInstalled(context)
            }
        }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }

    val currentStep = when {
        !granted -> 1
        !installed -> 2
        else -> 3
    }
    val stepDone = stringResource(R.string.entry_status_done)
    val stepTodo = stringResource(R.string.entry_status_todo)
    val stepReady = stringResource(R.string.entry_status_ready)

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp, vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Spacer(Modifier.weight(1f))
            TextButton(onClick = onOpenSettings) {
                Text(
                    text = stringResource(R.string.term_settings_entry),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
        }

        Spacer(Modifier.height(12.dp))
        Surface(
            shape = RoundedCornerShape(28.dp),
            color = MaterialTheme.colorScheme.surface,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            tonalElevation = 2.dp,
        ) {
            Image(
                painter = painterResource(R.drawable.ic_launcher_foreground),
                contentDescription = null,
                modifier = Modifier
                    .size(96.dp)
                    .padding(12.dp),
            )
        }
        Spacer(Modifier.height(16.dp))
        Text(
            text = stringResource(R.string.app_name),
            style = MaterialTheme.typography.headlineMedium,
            color = MaterialTheme.colorScheme.onBackground,
        )
        Spacer(Modifier.height(6.dp))
        Surface(
            shape = RoundedCornerShape(999.dp),
            color = MaterialTheme.colorScheme.primaryContainer,
        ) {
            Text(
                text = stringResource(R.string.about_version, BuildConfig.VERSION_NAME),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onPrimaryContainer,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 5.dp),
            )
        }

        Spacer(Modifier.height(28.dp))
        ZdCard {
            StepRow(
                index = 1,
                label = stringResource(R.string.entry_step_grant),
                done = granted,
                active = currentStep == 1,
                doneText = stepDone,
                todoText = stepTodo,
            )
            StepRow(
                index = 2,
                label = stringResource(R.string.entry_step_install),
                done = installed,
                active = currentStep == 2,
                doneText = stepDone,
                todoText = stepTodo,
            )
            StepRow(
                index = 3,
                label = stringResource(R.string.entry_step_open),
                done = false,
                active = currentStep == 3,
                doneText = stepDone,
                todoText = if (installed) stepReady else stepTodo,
            )
        }

        Button(
            onClick = if (granted) onOpenTerminal else onGrant,
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 20.dp)
                .height(54.dp),
            shape = RoundedCornerShape(16.dp),
        ) {
            Text(
                text = if (!granted) stringResource(R.string.entry_action_grant)
                else if (!installed) stringResource(R.string.entry_action_install)
                else stringResource(R.string.entry_action_open),
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.Bold,
            )
        }

        OutlinedButton(
            onClick = onOpenWorkbench,
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 10.dp)
                .height(50.dp),
            shape = RoundedCornerShape(16.dp),
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        ) {
            Text(
                text = stringResource(R.string.entry_action_workbench),
                style = MaterialTheme.typography.labelLarge,
            )
        }

        Text(
            text = stringResource(R.string.entry_hint),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 14.dp, start = 6.dp, end = 6.dp),
        )

        Spacer(Modifier.height(22.dp))
        ZdCard(containerColor = MaterialTheme.colorScheme.surfaceVariant) {
            Text(
                text = stringResource(R.string.about_scope),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Start,
                modifier = Modifier.fillMaxWidth(),
            )
            Text(
                text = stringResource(R.string.about_repo_label) + " · " + stringResource(R.string.about_repo),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.fillMaxWidth(),
            )
            Text(
                text = stringResource(R.string.about_license),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.fillMaxWidth(),
            )
        }
        Spacer(Modifier.height(16.dp))
    }
}

/** 一行「第几步 / 做什么 / 完成状态」。圆点 + 文案 + 状态胶囊，比裸文字清单更直观。 */
@Composable
private fun StepRow(
    index: Int,
    label: String,
    done: Boolean,
    active: Boolean,
    doneText: String,
    todoText: String,
) {
    val c = MaterialTheme.colorScheme
    val dotBg = when {
        done -> c.tertiaryContainer
        active -> c.primaryContainer
        else -> c.surfaceVariant
    }
    val dotFg = when {
        done -> c.onTertiaryContainer
        active -> c.onPrimaryContainer
        else -> c.onSurfaceVariant
    }
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.Top,
    ) {
        Box(
            modifier = Modifier
                .size(30.dp)
                .background(dotBg, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = if (done) "✓" else "$index",
                style = MaterialTheme.typography.labelLarge,
                color = dotFg,
            )
        }
        Spacer(Modifier.width(12.dp))
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            color = if (active || done) c.onSurface else c.onSurfaceVariant,
            fontWeight = if (active) FontWeight.Medium else FontWeight.Normal,
            modifier = Modifier
                .weight(1f)
                .padding(top = 4.dp),
        )
        Spacer(Modifier.width(8.dp))
        ZdStatusPill(
            text = if (done) doneText else todoText,
            tone = when {
                done -> ZdTone.OK
                active -> ZdTone.INFO
                else -> ZdTone.NEUTRAL
            },
            modifier = Modifier.padding(top = 3.dp),
        )
    }
}

/**
 * 全局主题：跟随设置页选中的 [AppSkin]（由 [AppThemes] 统一映射成 Material 配色）。
 * 壳页、设置页、工作台、终端顶栏与管家面板全部读取 MaterialTheme.colorScheme，不再各自写死颜色。
 */
@Composable
private fun TermTheme(
    scheme: AppSkin,
    systemDark: Boolean,
    content: @Composable () -> Unit,
) {
    MaterialTheme(
        colorScheme = AppThemes.colorScheme(scheme, systemDark),
        typography = AppThemes.typography(),
        shapes = AppThemes.shapes(),
        content = content,
    )
}