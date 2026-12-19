// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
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
import com.example.zhengdao.ui.AgentInstaller
import com.example.zhengdao.ui.AgentRepository
import com.example.zhengdao.ui.AppState
import kotlinx.coroutines.delay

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
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onBack) {
                Text(stringResource(R.string.agent_cards_back))
            }
            Text(
                text = stringResource(R.string.agent_cards_title),
                style = MaterialTheme.typography.headlineSmall,
                color = MaterialTheme.colorScheme.onBackground,
            )
        }
        AgentCardsContent()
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

    val anyInstalling = states.values.any { it == AgentRepository.State.Installing }
    LaunchedEffect(anyInstalling) {
        while (anyInstalling) {
            delay(1000)
            tick++
        }
    }

    var preparingId by remember { mutableStateOf<String?>(null) }

    fun launchTerminal(agentId: String?, autocmd: String?) {
        val intent = Intent(context, ComposeTerminalActivity::class.java).apply {
            if (agentId != null) putExtra("agent_id", agentId)
            if (autocmd != null) putExtra("autocmd", autocmd)
        }
        context.startActivity(intent)
    }

    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (!envInstalled) {
            Text(
                text = stringResource(R.string.agent_cards_env_hint),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        agents.forEach { agent ->
            val state = states[agent.id] ?: AgentRepository.State.NotInstalled
            AgentCardItem(
                agent = agent,
                state = state,
                envInstalled = envInstalled,
                preparing = preparingId == agent.id,
                onAction = { action ->
                    when (action) {
                        AgentCardAction.Install, AgentCardAction.RetryInstall -> {
                            preparingId = agent.id
                            AgentInstaller.prepareInstall(context, agent) { cmd ->
                                preparingId = null
                                launchTerminal(agent.id, cmd)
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

        Text(
            text = stringResource(R.string.agent_cards_footer),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 4.dp),
        )
    }
}

@Composable
private fun AgentCardItem(
    agent: AppState.AgentInfo,
    state: AgentRepository.State,
    envInstalled: Boolean,
    preparing: Boolean,
    onAction: (AgentCardAction) -> Unit,
) {
    val context = LocalContext.current
    val action = AgentCardRules.action(
        state = state,
        envInstalled = envInstalled,
        hasInstallCmd = !agent.installCmd.isNullOrBlank(),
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
        shape = RoundedCornerShape(14.dp),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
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
                horizontalArrangement = Arrangement.End,
            ) {
                Button(
                    onClick = { onAction(action) },
                    enabled = action != AgentCardAction.Unavailable && !preparing,
                ) {
                    Text(
                        text = if (preparing) {
                            stringResource(R.string.agent_action_preparing)
                        } else {
                            actionLabel(action)
                        },
                    )
                }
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
