// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import com.example.zhengdao.ui.AgentRepository.State
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Agent 安装卡主按钮判定的判据（2026-12-16 恢复卡片）。
 *
 * 修复的回归点：卡片必须走「未装环境先装环境 / 安装 / 重试 / 看进度 / 启动」五种语义，
 * 不能把「安装中」或「失败」误显示成可再次点的「安装」；没有安装命令的条目不可点。
 */
class AgentCardRulesTest {

    private fun action(state: State, env: Boolean, hasCmd: Boolean = true) =
        AgentCardRules.action(state, env, hasCmd)

    @Test
    fun `未装环境且未安装_先去装环境`() {
        assertEquals(AgentCardAction.InstallEnvFirst, action(State.NotInstalled, env = false))
        assertEquals(AgentCardAction.InstallEnvFirst, action(State.Failed, env = false))
    }

    @Test
    fun `已装或安装中优先于环境判定`() {
        assertEquals(AgentCardAction.Launch, action(State.Installed, env = true))
        assertEquals(AgentCardAction.Launch, action(State.Installed, env = false))
        assertEquals(AgentCardAction.ViewProgress, action(State.Installing, env = true))
        assertEquals(AgentCardAction.ViewProgress, action(State.Installing, env = false))
    }

    @Test
    fun `环境就绪后_未安装给安装_失败给重试`() {
        assertEquals(AgentCardAction.Install, action(State.NotInstalled, env = true))
        assertEquals(AgentCardAction.RetryInstall, action(State.Failed, env = true))
    }

    @Test
    fun `没有安装命令时不可点`() {
        assertEquals(AgentCardAction.Unavailable, action(State.NotInstalled, env = true, hasCmd = false))
        assertEquals(AgentCardAction.Unavailable, action(State.Failed, env = true, hasCmd = false))
        // 已安装仍可启动（不依赖安装命令）
        assertEquals(AgentCardAction.Launch, action(State.Installed, env = true, hasCmd = false))
    }
}
