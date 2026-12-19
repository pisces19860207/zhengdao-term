// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.util.Log
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Image
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.example.zhengdao.ComposeTerminalActivity
import com.example.zhengdao.core.EnvironmentScope
import com.example.zhengdao.terminal.TerminalPrefs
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
            var scheme by remember { mutableStateOf(TerminalPrefs.scheme(context)) }
            val lifeOwner = LocalLifecycleOwner.current
            // 从终端页/系统设置回来时重新读一次，保证主题与持久化选择一致。
            DisposableEffect(lifeOwner) {
                val obs = LifecycleEventObserver { _, event ->
                    if (event == Lifecycle.Event.ON_RESUME) {
                        scheme = TerminalPrefs.scheme(context)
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
                var showSettings by remember { mutableStateOf(false) }
                var showWorkbench by remember { mutableStateOf(false) }
                // 返回键先给设置页 / 工作台（同一 Activity 里的一屏），再谈退出。
                if (showSettings) BackHandler { showSettings = false }
                if (showWorkbench) BackHandler { showWorkbench = false }
                Surface(
                    Modifier
                        .fillMaxSize()
                        .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.ime)),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    when {
                        showSettings -> TermSettingsScreen(
                            onBack = { showSettings = false },
                            onSchemeChange = { scheme = it },
                        )
                        showWorkbench -> WorkbenchScreen(
                            onBack = { showWorkbench = false },
                            onOpenSettings = {
                                showWorkbench = false
                                showSettings = true
                            },
                            onSchemeChange = { scheme = it },
                        )
                        else -> EntryScreen(
                            onGrant = ::openAllFilesAccessSettings,
                            onOpenTerminal = { startActivity(Intent(this, com.example.zhengdao.ComposeTerminalActivity::class.java)) },
                            onOpenSettings = { showSettings = true },
                            onOpenWorkbench = { showWorkbench = true },
                        )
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
 * 入口页：图标 + 名称 + 版本 + 三步清单 + 一个主按钮。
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
    val context = androidx.compose.ui.platform.LocalContext.current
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

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 32.dp, vertical = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Image(
            painter = painterResource(R.drawable.ic_launcher_foreground),
            contentDescription = null,
            modifier = Modifier.size(112.dp),
        )
        Text(
            text = stringResource(R.string.app_name),
            style = MaterialTheme.typography.headlineMedium,
            color = MaterialTheme.colorScheme.onBackground,
            modifier = Modifier.padding(top = 12.dp),
        )
        Text(
            text = stringResource(R.string.about_version, BuildConfig.VERSION_NAME),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.primary,
            modifier = Modifier.padding(top = 4.dp),
        )

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 36.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            StepRow(1, stringResource(R.string.entry_step_grant), granted)
            StepRow(2, stringResource(R.string.entry_step_install), installed)
            StepRow(3, stringResource(R.string.entry_step_open), installed)
        }

        Button(
            onClick = if (granted) onOpenTerminal else onGrant,
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 32.dp),
        ) {
            Text(
                text = if (!granted) stringResource(R.string.entry_action_grant)
                else if (!installed) stringResource(R.string.entry_action_install)
                else stringResource(R.string.entry_action_open),
            )
        }

        OutlinedButton(
            onClick = onOpenWorkbench,
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 12.dp),
        ) {
            Text(stringResource(R.string.entry_action_workbench))
        }

        Text(
            text = stringResource(R.string.entry_hint),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 16.dp),
        )

        Text(
            text = stringResource(R.string.about_scope),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 40.dp),
        )
        Text(
            text = stringResource(R.string.about_repo_label) + " · " + stringResource(R.string.about_repo),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.primary,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 6.dp),
        )
        TextButton(
            onClick = onOpenSettings,
            modifier = Modifier.padding(top = 8.dp),
        ) {
            Text(
                text = stringResource(R.string.term_settings_entry),
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

/** 一行"第几步 / 做什么 / 过了没"。 */
@Composable
private fun StepRow(index: Int, label: String, done: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Text(
            text = if (done) "✓" else "$index.",
            style = MaterialTheme.typography.bodyLarge,
            color = if (done) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(end = 12.dp),
        )
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            color = if (done) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onBackground,
        )
    }
}

/**
 * 全局主题：跟随设置页选中的 [TerminalPrefs.Scheme]（由 [AppThemes] 统一映射成 Material 配色）。
 * 壳页、设置页、工作台、终端顶栏与管家面板全部读取 MaterialTheme.colorScheme，不再各自写死颜色。
 */
@Composable
private fun TermTheme(
    scheme: TerminalPrefs.Scheme,
    systemDark: Boolean,
    content: @Composable () -> Unit,
) {
    MaterialTheme(
        colorScheme = AppThemes.colorScheme(scheme, systemDark),
        content = content,
    )
}
