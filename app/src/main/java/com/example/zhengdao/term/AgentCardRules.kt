// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import com.example.zhengdao.ui.AgentRepository

/**
 * Agent 安装卡的主按钮语义（纯函数，JVM 可测）。
 *
 * 恢复的「Agent 安装卡」2026-12-16：卡片本体此前随终端单会话模型被清理，
 * 只剩 `AppState.agents` / `AgentRepository` / `AgentInstaller` 的底层数据与命令组装，
 * 没有任何界面调用 `AgentInstaller.prepareInstall`（0.1.8 release 包因此把整类当死代码
 * 用 R8 剪掉了，点 Hermes 卡片实际注入的仍是 `AppState` 里裸 `curl|bash` 那条）。
 *
 * 判定顺序：
 * 1. `Installed` 排最前：已装好就该给「启动」，与是否刚装完环境无关；
 * 2. `Installing` 次之：安装中给「看进度」，不能误显示成未安装的「安装」；
 * 3. 环境没装 ⇒ 先引导装环境（装 Agent 依赖 rootfs）；
 * 4. 失败 ⇒ 有安装命令就「重试安装」；
 * 5. 其余 ⇒ 有安装命令就「安装」，否则暂不可用。
 */
internal enum class AgentCardAction {
    Install,
    RetryInstall,
    ViewProgress,
    Launch,
    InstallEnvFirst,
    Unavailable,
}

internal object AgentCardRules {
    fun action(
        state: AgentRepository.State,
        envInstalled: Boolean,
        hasInstallCmd: Boolean,
    ): AgentCardAction = when {
        state == AgentRepository.State.Installed -> AgentCardAction.Launch
        state == AgentRepository.State.Installing -> AgentCardAction.ViewProgress
        !envInstalled -> AgentCardAction.InstallEnvFirst
        state == AgentRepository.State.Failed ->
            if (hasInstallCmd) AgentCardAction.RetryInstall else AgentCardAction.Unavailable
        else -> if (hasInstallCmd) AgentCardAction.Install else AgentCardAction.Unavailable
    }
}
