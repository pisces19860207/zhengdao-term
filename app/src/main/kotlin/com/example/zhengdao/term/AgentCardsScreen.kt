// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Intent
import android.os.Handler
import android.os.Looper
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.example.zhengdao.ComposeTerminalActivity
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.rootfs.RootfsDownloader
import com.example.zhengdao.terminal.AgentStore
import com.example.zhengdao.terminal.GuestExec
import com.example.zhengdao.terminal.ProotLaunchRules
import com.example.zhengdao.terminal.ProotLauncher
import com.example.zhengdao.terminal.SoftwareNative
import com.example.zhengdao.terminal.VseatBinaries
import com.example.zhengdao.terminal.Workspace
import com.example.zhengdao.ui.AgentInstaller
import com.example.zhengdao.ui.AgentManifest
import com.example.zhengdao.ui.AgentRepository
import com.example.zhengdao.ui.AppState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.file.Files
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Agent 安装卡（2026-12-16 恢复）。
 *
 * 它是 [MainActivity] 里的一屏（与设置页同款，没有第二个桌面图标）：列出
 * `AppState.agents`（Hermes / Claude Code / Codex CLI / AGY CLI），每张卡显示状态与主按钮：
 * - 未安装 → 安装：走 [AgentInstaller.prepareInstall]（Host 侧下载脚本 → 私有副本 →
 *   hermes 走 `--stage` 阶段梯子 + 每阶段前重包 uv），完成后把命令注入终端执行；
 * - 安装中 → 看进度：只带 `agent_id` 进终端，不做会话切换；
 * - 失败 → 重试安装，并把 [AgentRepository.failureReason] 显示在卡上；
 * - 已安装 → 启动：带 `autocmd = launchCmd` + `agent_id` 进终端。
 *
 * 刷新时机：ON_RESUME（从终端装完返回）+ 有「安装中」时每秒轮询一次。
 */
@Composable
internal fun AgentCardsScreen(onBack: () -> Unit) {
    BackHandler { onBack() }
    Column(modifier = Modifier.fillMaxSize()) {
        ZdTopBar(
            title = stringResource(R.string.agent_cards_title),
            onBack = onBack,
            backLabel = stringResource(R.string.agent_cards_back),
        )
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 12.dp, vertical = 4.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            AgentCardsContent()
        }
    }
}

/** 可嵌入工作台等页面的纯卡片内容（不含返回栏与滚动容器）。 */
@Composable
internal fun AgentCardsContent() {
    val context = LocalContext.current

    var tick by remember { mutableIntStateOf(0) }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) tick++
        }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }

    val snapshot = remember(tick) {
        val env = AppState.rootfsInstalled(context)
        val list = AppState.agents(context)
        Triple(env, list, list.associate { it.id to AgentRepository.stateOf(context, it) })
    }
    val envInstalled = snapshot.first
    val agents = snapshot.second
    val states = snapshot.third
    val records = remember(tick, agents) {
        agents.associate { it.id to AgentRepository.installedRecord(context, it.id) }
    }

    val anyInstalling = states.values.any { it == AgentRepository.State.Installing }
    LaunchedEffect(anyInstalling) {
        while (anyInstalling) {
            delay(1000)
            tick++
        }
    }

    var preparingId by remember { mutableStateOf<String?>(null) }
    var busyId by remember { mutableStateOf<String?>(null) }
    var statusLine by remember { mutableStateOf<String?>(null) }
    var logText by remember { mutableStateOf("") }
    var uninstallTarget by remember { mutableStateOf<AppState.AgentInfo?>(null) }
    val scope = rememberCoroutineScope()
    val mainHandler = remember { Handler(Looper.getMainLooper()) }
    val home = remember { AgentRepository.homeDir(context) }
    val rootfs = remember { AgentRepository.rootfsDir(context) }

    // 进入 Agent 卡片页时按 TTL 再核对一次签名清单；成功写缓存后重算卡片。
    LaunchedEffect(Unit) {
        AgentManifest.refresh(context) { applied ->
            if (applied) mainHandler.post { tick++ }
        }
    }

    fun launchTerminal(agentId: String?, autocmd: String?) {
        val intent = Intent(context, ComposeTerminalActivity::class.java).apply {
            if (agentId != null) putExtra("agent_id", agentId)
            if (autocmd != null) putExtra("autocmd", autocmd)
        }
        context.startActivity(intent)
    }

    fun runChannelAction(agent: AppState.AgentInfo, isUpdate: Boolean) {
        if (busyId != null) return
        busyId = agent.id
        logText = ""
        statusLine = (if (isUpdate) "正在更新 " else "正在安装 ") + agent.name + "…"
        scope.launch {
            try {
                when (agent.channel) {
                    "apt" -> {
                        val pkg = agent.aptPackage?.takeIf { it.isNotBlank() }
                            ?: error("清单缺少 aptPackage")
                        // 第三方官方源（如 Claude Code 的 Anthropic apt 仓）先由 Rust 下载密钥、
                        // 校验 OpenPGP 指纹并写入受控 keyring/source，失败直接上抛不降级。
                        withContext(Dispatchers.IO) {
                            val changed = SoftwareNative.ensureAptRepo(rootfs, pkg)
                            if (changed) {
                                mainHandler.post {
                                    logText = (logText + "[apt] 已写入 $pkg 官方签名源与密钥\n").takeLast(12_000)
                                }
                            }
                        }
                        // 先刷新软件包索引：rootfs 镜像默认不带完整 apt lists，且新源必须 update 才可见。
                        val updateLists = SoftwareNative.plan(rootfs, "update_lists")
                            ?: error("无法生成 apt 更新软件源命令")
                        mainHandler.post {
                            statusLine = "正在刷新软件源…"
                            logText = (logText + "$ ${updateLists.joinToString(" ")}\n").takeLast(12_000)
                        }
                        val updateRes = GuestExec.run(context, updateLists, 300_000L) { out ->
                            mainHandler.post { logText = (logText + out).takeLast(12_000) }
                        }
                        if (!updateRes.ok) {
                            error(
                                updateRes.error ?: "apt-get update 失败（退出码 ${updateRes.code}" +
                                    "${if (updateRes.timedOut) "，超时" else ""}）"
                            )
                        }
                        mainHandler.post {
                            statusLine = (if (isUpdate) "正在更新 " else "正在安装 ") + agent.name + "…"
                        }
                        // 旧版脚本安装没有 dpkg 记录：此时「更新」应是首次 apt 安装，不是 --only-upgrade。
                        val pkgInstalled = withContext(Dispatchers.IO) {
                            SoftwareNative.installedVersion(rootfs, pkg) != null
                        }
                        val action = if (isUpdate && pkgInstalled) "update" else "install"
                        val argv = SoftwareNative.plan(rootfs, action, pkg)
                            ?: error("无法生成 apt 命令（$action $pkg）")
                        mainHandler.post { logText = (logText + "$ ${argv.joinToString(" ")}\n").takeLast(12_000) }
                        val res = GuestExec.run(context, argv, 900_000L) { out ->
                            mainHandler.post { logText = (logText + out).takeLast(12_000) }
                        }
                        if (res.timedOut) {
                            mainHandler.post { logText = (logText + "\n[恢复] 安装超时，尝试 dpkg --configure -a…\n").takeLast(12_000) }
                            val recovered = SoftwareNative.recoverDpkgAfterTimeout(context, rootfs) { chunk ->
                                mainHandler.post { logText = (logText + chunk).takeLast(12_000) }
                            }
                            mainHandler.post {
                                logText = (logText + if (recovered) "[恢复] dpkg --configure -a 完成\n" else "[恢复] dpkg --configure -a 失败，可在终端手动执行\n").takeLast(12_000)
                            }
                        }
                        if (!res.ok) {
                            error(res.error ?: "apt 执行失败（退出码 ${res.code}${if (res.timedOut) "，超时" else ""}）")
                        }
                        val installedVer = withContext(Dispatchers.IO) {
                            SoftwareNative.installedVersion(rootfs, pkg)
                        } ?: error("apt 已退出 0，但 dpkg 未发现 $pkg（安装未生效）")
                        if (agent.id == "claude-code") {
                            val cleaned = withContext(Dispatchers.IO) { cleanupLegacyClaudeScript(home) }
                            if (cleaned.isNotBlank()) {
                                mainHandler.post { logText = (logText + cleaned + "\n").takeLast(12_000) }
                            }
                        }
                        val cmdName = agent.launchCmd.substringBefore(' ').trim().substringAfterLast('/')
                        val rec = AgentStore.Record(
                            channel = "apt",
                            version = agent.version ?: installedVer,
                            entry = agent.entry ?: "/usr/bin/$cmdName",
                            // apt 包的文件归 dpkg 管理；卸载只由 apt purge 负责，不交给 AgentStore 删。
                            files = emptyList(),
                            configs = agent.configs,
                        )
                        if (!AgentStore.put(home, agent.id, rec)) error("写入安装记录失败")
                    }
                    "direct" -> {
                        val url = agent.url?.takeIf { it.startsWith("https://") || it.startsWith("http://") }
                            ?: error("清单缺少直链 url")
                        val sha = agent.sha256?.takeIf { Regex("[0-9a-f]{64}").matches(it) }
                            ?: error("清单缺少或非法 sha256")
                        val destGuest = agent.installDir ?: "/root/.zhengdao/agents/${agent.id}"
                        val fileName = (agent.id + "-" + (url.substringBefore('?').substringAfterLast('/')
                            .takeIf { it.isNotBlank() } ?: "download"))
                            .replace(Regex("[^A-Za-z0-9._-]"), "_")
                        val archive = File(File(home, ".zhengdao/downloads").apply { mkdirs() }, fileName)
                        mainHandler.post { logText += "下载 $url\n" }
                        withContext(Dispatchers.IO) {
                            // Agent 直链同样走镜像候选链（ghfast/gh-proxy…）：Hermes 1.1.3 起包体 535MB，
                        // 直连 GitHub 在国内网络会慢到像卡死；多源/分片/续传都在 Rust 下载内核里。
                        RootfsDownloader.download(RootfsDownloader.withMirrorFallback(url), archive, onProgress = { done, total ->
                                val pct = if (total > 0) (done * 100 / total).toInt() else -1
                                mainHandler.post {
                                    statusLine = if (pct >= 0) "下载 ${agent.name} $pct%" else "下载 ${agent.name}…"
                                }
                            })
                            val workspaceHost = runCatching { Workspace.hostDir(context).absolutePath }.getOrDefault("")
                            val storeRoot = runCatching { ZhengdaoDirs.root(context).absolutePath }.getOrDefault("")
                            val sharedAllowed = runCatching {
                                ProotLaunchRules.sharedStorageAllowed(
                                    ProotLauncher.storageGranted(context),
                                    Workspace.isShared(context),
                                )
                            }.getOrDefault(false)
                            val out = AgentStore.extractDirect(
                                home,
                                rootfs,
                                archive,
                                destGuest,
                                sha,
                                VseatBinaries.launcherSo(context).absolutePath,
                                workspaceHost,
                                storeRoot,
                                sharedAllowed,
                            ) ?: error("校验或解包失败（sha256 不匹配、归档格式不支持或 AppImage 自解包失败）")
                            mainHandler.post { logText = (logText + "解包完成：$out\n").takeLast(12_000) }
                        }
                        val rec = AgentStore.Record(
                            channel = "direct",
                            version = agent.version ?: "installed",
                            entry = agent.entry ?: destGuest,
                            files = agent.files.ifEmpty { listOf(destGuest) },
                            configs = agent.configs,
                        )
                        if (!AgentStore.put(home, agent.id, rec)) error("写入安装记录失败")
                        // 离线包布局约定：包根为 installDir，入口在 bin/<name>；若清单 entry 在包外
                        // （如 /root/.local/bin/hermes），创建符号链接供 PATH 检测与启动共用。
                        val entry = agent.entry
                        if (!entry.isNullOrBlank() &&
                            entry.startsWith("/root/.local/bin/") &&
                            !entry.startsWith(destGuest.trimEnd('/') + "/")
                        ) {
                            val target = destGuest.trimEnd('/') + "/bin/" + entry.substringAfterLast('/')
                            val linkOut = withContext(Dispatchers.IO) {
                                AgentStore.linkEntry(home, rootfs, entry, target)
                            } ?: error("安装文件已解包，但创建入口软链失败（$entry）；可卸载后重试")
                            mainHandler.post { logText = (logText + linkOut + "\n").takeLast(12_000) }
                        }
                    }
                    else -> error("未知渠道 ${agent.channel}")
                }
                mainHandler.post {
                    statusLine = (if (isUpdate) "已更新 " else "已安装 ") + agent.name
                    busyId = null
                    tick++
                }
            } catch (t: Throwable) {
                val msg = t.message ?: t::class.java.simpleName
                RunLog.log("Agent 卡操作失败（${agent.id}）：$msg")
                mainHandler.post {
                    statusLine = "失败：$msg"
                    logText = (logText + "错误：$msg\n").takeLast(12_000)
                    busyId = null
                }
            }
        }
    }

    fun performUninstall(agent: AppState.AgentInfo, clearConfig: Boolean) {
        if (busyId != null) return
        busyId = agent.id
        logText = ""
        statusLine = "正在卸载 ${agent.name}…"
        scope.launch {
            try {
                if (agent.channel == "apt" && !agent.aptPackage.isNullOrBlank()) {
                    val pkg = agent.aptPackage
                    val pkgInstalled = withContext(Dispatchers.IO) {
                        SoftwareNative.installedVersion(rootfs, pkg) != null
                    }
                    if (pkgInstalled) {
                        val argv = SoftwareNative.plan(rootfs, "uninstall", pkg)
                            ?: error("无法生成 apt 卸载命令")
                        mainHandler.post { logText += "$ ${argv.joinToString(" ")}\n" }
                        val res = GuestExec.run(context, argv, 900_000L) { out ->
                            mainHandler.post { logText = (logText + out).takeLast(12_000) }
                        }
                        if (res.timedOut) {
                            mainHandler.post { logText = (logText + "\n[恢复] 卸载超时，尝试 dpkg --configure -a…\n").takeLast(12_000) }
                            val recovered = SoftwareNative.recoverDpkgAfterTimeout(context, rootfs) { chunk ->
                                mainHandler.post { logText = (logText + chunk).takeLast(12_000) }
                            }
                            mainHandler.post {
                                logText = (logText + if (recovered) "[恢复] dpkg --configure -a 完成\n" else "[恢复] dpkg --configure -a 失败，可在终端手动执行\n").takeLast(12_000)
                            }
                        }
                        if (!res.ok) error(res.error ?: "apt 卸载失败（退出码 ${res.code}）")
                    } else {
                        mainHandler.post {
                            logText = (logText + "dpkg 中未发现 $pkg（可能是旧脚本安装），跳过 apt 卸载\n").takeLast(12_000)
                        }
                    }
                    // 卸载成功后移除本应用写入的官方源/密钥，避免之后每次 apt update 都被第三方源拖累。
                    withContext(Dispatchers.IO) { SoftwareNative.removeAptRepo(rootfs, pkg) }
                    if (agent.id == "claude-code") {
                        val cleaned = withContext(Dispatchers.IO) { cleanupLegacyClaudeScript(home) }
                        if (cleaned.isNotBlank()) {
                            mainHandler.post { logText = (logText + cleaned + "\n").takeLast(12_000) }
                        }
                    }
                    if (clearConfig) {
                        withContext(Dispatchers.IO) { AgentStore.uninstall(home, rootfs, agent.id, true) }
                            ?: error("按清单清理配置失败")
                    } else if (!AgentStore.delete(home, agent.id)) {
                        error("删除安装记录失败")
                    }
                } else {
                    val out = withContext(Dispatchers.IO) {
                        AgentStore.uninstall(home, rootfs, agent.id, clearConfig)
                    } ?: error("按清单卸载失败（安装记录缺失或清单路径非法）")
                    mainHandler.post { logText = (logText + out + "\n").takeLast(12_000) }
                }
                mainHandler.post {
                    statusLine = "已卸载 " + agent.name + if (clearConfig) "（已清理配置）" else "（已保留配置）"
                    busyId = null
                    tick++
                }
            } catch (t: Throwable) {
                val msg = t.message ?: t::class.java.simpleName
                RunLog.log("Agent 卸载失败（${agent.id}）：$msg")
                mainHandler.post {
                    statusLine = "卸载失败：$msg"
                    logText = (logText + "错误：$msg\n").takeLast(12_000)
                    busyId = null
                }
            }
        }
    }

    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (!envInstalled) {
            Text(
                text = stringResource(R.string.agent_cards_env_hint),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        ZdCompactButton(
            text = "ACP 原生会话（stdio JSON-RPC）",
            onClick = {
                context.startActivity(Intent(context, com.example.zhengdao.AcpSessionActivity::class.java))
            },
            modifier = Modifier.fillMaxWidth(),
        )

        agents.forEach { agent ->
            val state = states[agent.id] ?: AgentRepository.State.NotInstalled
            val record = records[agent.id]
            val hasUpdate = state == AgentRepository.State.Installed &&
                !agent.version.isNullOrBlank() && record != null && record.version != agent.version
            AgentCardItem(
                agent = agent,
                state = state,
                envInstalled = envInstalled,
                preparing = preparingId == agent.id || busyId == agent.id,
                hasUpdate = hasUpdate,
                onUpdate = {
                    if (busyId == null) {
                        if (agent.channel == "script") {
                            preparingId = agent.id
                            AgentInstaller.prepareInstall(context, agent) { cmd ->
                                preparingId = null
                                launchTerminal(agent.id, cmd)
                            }
                        } else {
                            runChannelAction(agent, isUpdate = true)
                        }
                    }
                },
                onUninstall = { uninstallTarget = agent },
                onAction = { action ->
                    when (action) {
                        AgentCardAction.Install, AgentCardAction.RetryInstall -> {
                            if (agent.channel != "script") {
                                runChannelAction(agent, isUpdate = false)
                            } else {
                                preparingId = agent.id
                                AgentInstaller.prepareInstall(context, agent) { cmd ->
                                    preparingId = null
                                    launchTerminal(agent.id, cmd)
                                }
                            }
                        }
                        AgentCardAction.Launch -> launchTerminal(agent.id, agent.launchCmd)
                        AgentCardAction.ViewProgress -> launchTerminal(agent.id, null)
                        AgentCardAction.InstallEnvFirst -> launchTerminal(null, null)
                        AgentCardAction.Unavailable -> Unit
                    }
                },
            )
        }

        if (statusLine != null || logText.isNotBlank()) {
            Surface(
                color = MaterialTheme.colorScheme.surfaceVariant,
                shape = RoundedCornerShape(12.dp),
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    statusLine?.let { line ->
                        Text(
                            text = line,
                            style = MaterialTheme.typography.bodyMedium,
                            color = if (line.startsWith("失败") || line.startsWith("卸载失败")) {
                                MaterialTheme.colorScheme.error
                            } else MaterialTheme.colorScheme.primary,
                        )
                    }
                    if (logText.isNotBlank()) {
                        Text(
                            text = logText,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }

        Text(
            text = stringResource(R.string.agent_cards_footer),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 4.dp),
        )
    }

    uninstallTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { if (busyId == null) uninstallTarget = null },
            title = { Text("卸载 ${target.name}？") },
            text = {
                val cfgHint = if (target.configs.isNotEmpty()) {
                    "选择「保留配置」会保留账号与配置文件；选择「连同配置」会一并删除清单列出的配置目录。"
                } else {
                    "该 Agent 没有登记额外配置目录，仅删除程序文件。"
                }
                val lead = if (target.channel == "apt" && !target.aptPackage.isNullOrBlank()) {
                    "将用 apt 卸载软件包 ${target.aptPackage} 并移除本应用写入的官方软件源。"
                } else {
                    "将按 installed.json 清单删除已安装文件。"
                }
                Text(lead + cfgHint)
            },
            confirmButton = {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    ZdCompactButton(
                        text = "保留配置卸载",
                        onClick = {
                            uninstallTarget = null
                            performUninstall(target, clearConfig = false)
                        },
                        enabled = busyId == null,
                        height = 34.dp,
                    )
                    ZdCompactButton(
                        text = "连同配置卸载",
                        onClick = {
                            uninstallTarget = null
                            performUninstall(target, clearConfig = true)
                        },
                        enabled = busyId == null,
                        danger = true,
                        height = 34.dp,
                    )
                }
            },
            dismissButton = {
                ZdCompactButton(
                    text = "取消",
                    onClick = { uninstallTarget = null },
                    enabled = busyId == null,
                    height = 34.dp,
                )
            },
        )
    }
}

/**
 * 迁移清理：旧版官方脚本把入口与版本二进制放在 /root/.local/bin/claude 与
 * /root/.local/share/claude；切到 apt 后清掉它们，避免 PATH 抢先旧二进制或重复占盘。
 * 只动这两个固定位置，不碰 ~/.claude 配置；软链不跟随删除。
 */
private fun cleanupLegacyClaudeScript(home: File): String {
    val cleaned = ArrayList<String>()
    val entry = File(home, ".local/bin/claude")
    if (runCatching { Files.deleteIfExists(entry.toPath()) }.getOrDefault(false)) {
        cleaned += "/root/.local/bin/claude"
    }
    val data = File(home, ".local/share/claude")
    val path = data.toPath()
    when {
        Files.isSymbolicLink(path) -> {
            if (runCatching { Files.deleteIfExists(path) }.getOrDefault(false)) {
                cleaned += "/root/.local/share/claude（旧链接）"
            }
        }
        Files.isDirectory(path, java.nio.file.LinkOption.NOFOLLOW_LINKS) -> {
            if (runCatching { data.deleteRecursively() }.getOrDefault(false)) {
                cleaned += "/root/.local/share/claude"
            }
        }
    }
    return if (cleaned.isEmpty()) "" else "已清理旧版 Claude 脚本安装：${cleaned.joinToString("、")}"
}

@Composable
private fun AgentCardItem(
    agent: AppState.AgentInfo,
    state: AgentRepository.State,
    envInstalled: Boolean,
    preparing: Boolean,
    hasUpdate: Boolean,
    onUpdate: () -> Unit,
    onUninstall: () -> Unit,
    onAction: (AgentCardAction) -> Unit,
) {
    val context = LocalContext.current
    val hasInstallSource = !agent.installCmd.isNullOrBlank() ||
        (agent.channel == "apt" && !agent.aptPackage.isNullOrBlank()) ||
        (agent.channel == "direct" && !agent.url.isNullOrBlank())
    val action = AgentCardRules.action(
        state = state,
        envInstalled = envInstalled,
        hasInstallCmd = hasInstallSource,
    )
    val statusText = when (state) {
        AgentRepository.State.NotInstalled -> stringResource(R.string.agent_status_not_installed)
        AgentRepository.State.Installing -> stringResource(R.string.agent_status_installing)
        AgentRepository.State.Installed -> stringResource(R.string.agent_status_installed)
        AgentRepository.State.Failed -> stringResource(R.string.agent_status_failed)
    }
    val statusColor = when (state) {
        AgentRepository.State.Installed -> MaterialTheme.colorScheme.primary
        AgentRepository.State.Installing -> MaterialTheme.colorScheme.primary
        AgentRepository.State.Failed -> MaterialTheme.colorScheme.error
        AgentRepository.State.NotInstalled -> MaterialTheme.colorScheme.onSurfaceVariant
    }
    val versionLine = if (agent.installedVersion != null) {
        stringResource(R.string.agent_version_label, agent.installedVersion)
    } else null
    val sizeLine = if (agent.sizeHint != null) {
        stringResource(R.string.agent_size_suffix, agent.sizeHint)
    } else null
    val manifestLine = buildString {
        if (agent.channel != "script") append("渠道 ${agent.channel}")
        if (!agent.version.isNullOrBlank()) {
            if (isNotEmpty()) append(" · ")
            append("清单版本 ${agent.version}")
        }
    }.ifEmpty { null }
    val metaLine = listOfNotNull(versionLine, sizeLine, manifestLine).joinToString(" · ")

    Surface(
        color = MaterialTheme.colorScheme.surface,
        shape = RoundedCornerShape(12.dp),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.Top,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = agent.name,
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onBackground,
                    )
                    if (agent.desc.isNotBlank()) {
                        Text(
                            text = agent.desc,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                }
                Text(
                    text = statusText,
                    style = MaterialTheme.typography.labelMedium,
                    color = statusColor,
                    modifier = Modifier.padding(start = 8.dp, top = 2.dp),
                )
            }

            if (metaLine.isNotEmpty()) {
                Text(
                    text = metaLine,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            if (state == AgentRepository.State.Failed) {
                Text(
                    text = AgentRepository.failureReason(context, agent.id),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (state == AgentRepository.State.Installed) {
                    if (hasUpdate) {
                        ZdCompactButton(
                            text = stringResource(R.string.agent_action_update),
                            onClick = onUpdate,
                            enabled = !preparing,
                            height = 34.dp,
                        )
                    }
                    ZdCompactButton(
                        text = stringResource(R.string.agent_action_uninstall),
                        onClick = onUninstall,
                        enabled = !preparing,
                        danger = true,
                        height = 34.dp,
                    )
                }
                ZdCompactButton(
                    text = if (preparing) {
                        stringResource(R.string.agent_action_preparing)
                    } else {
                        actionLabel(action)
                    },
                    onClick = { onAction(action) },
                    enabled = action != AgentCardAction.Unavailable && !preparing,
                    primary = true,
                    height = 34.dp,
                )
            }
        }
    }
}

@Composable
private fun actionLabel(action: AgentCardAction): String = stringResource(
    when (action) {
        AgentCardAction.Install -> R.string.agent_action_install
        AgentCardAction.RetryInstall -> R.string.agent_action_retry
        AgentCardAction.ViewProgress -> R.string.agent_action_progress
        AgentCardAction.Launch -> R.string.agent_action_launch
        AgentCardAction.InstallEnvFirst -> R.string.agent_action_install_env
        AgentCardAction.Unavailable -> R.string.agent_action_unavailable
    }
)
