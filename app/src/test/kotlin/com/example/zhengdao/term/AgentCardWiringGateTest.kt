// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import com.example.zhengdao.SrcRoots
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Agent 安装卡的**接线门禁**（2026-12-16）。
 *
 * 背景：0.1.8 里 `AgentInstaller.prepareInstall` 在全仓没有一个调用点，release 构建的 R8
 * 把整个 `AgentInstaller` 当死代码剪掉了；用户点 Hermes 卡片实际注入的是 `AppState`
 * 里的裸 `curl | bash`，所以按阶段安装 + 每阶段重包 uv 的修复从未生效。
 * 这些断言把「卡片 → AgentInstaller → TerminalActivity」这条线钉死。
 */
class AgentCardWiringGateTest {

    private fun read(rel: String): String = SrcRoots.find(rel).readText()

    private fun readRes(relFromApp: String): String {
        val candidates = listOf(File(relFromApp), File("app/$relFromApp"), File("..", relFromApp))
        return candidates.firstOrNull { it.isFile }
            ?.readText()
            ?: error("找不到资源文件 $relFromApp（试过：${candidates.joinToString { it.path }}）")
    }

    @Test
    fun `入口页经工作台进入终端管家的 Agent 安装卡`() {
        val main = read("src/main/kotlin/com/example/zhengdao/term/MainActivity.kt")
        val workbench = read("src/main/kotlin/com/example/zhengdao/term/WorkbenchScreen.kt")
        val manager = read("src/main/kotlin/com/example/zhengdao/term/TerminalManagerPanel.kt")
        assertTrue("入口页必须渲染 WorkbenchScreen", main.contains("WorkbenchScreen("))
        // 工作台已收敛为 权限/会话/环境/文件/文档 五个职责页；Agent 安装卡收口在终端顶栏「管家」的 Agent 页。
        assertFalse("工作台不应再承载 Agent 页或嵌入 AgentCardsContent",
            workbench.contains("AgentToolsTab") || workbench.contains("AgentCardsContent("))
        assertTrue("终端管家的 Agent 页必须承载 AgentCardsContent", manager.contains("AgentCardsContent()"))
        assertTrue("AgentCardsScreen 必须提供可嵌入内容", read("src/main/kotlin/com/example/zhengdao/term/AgentCardsScreen.kt").contains("fun AgentCardsContent("))
        assertTrue("Agent 安装卡不能做成第二个 Activity", !main.contains("AgentCardsActivity"))
    }

    @Test
    fun `卡片安装走 AgentInstaller_不是裸命令`() {
        val screen = read("src/main/kotlin/com/example/zhengdao/term/AgentCardsScreen.kt")
        assertTrue("安装必须调用 AgentInstaller.prepareInstall", screen.contains("AgentInstaller.prepareInstall("))
        assertTrue("状态必须来自 AgentRepository.stateOf", screen.contains("AgentRepository.stateOf("))
        assertTrue("数据必须来自 AppState.agents", screen.contains("AppState.agents("))
        assertTrue("失败原因必须可见", screen.contains("AgentRepository.failureReason("))
        assertTrue("启动/安装必须带 autocmd 进终端", screen.contains("putExtra(\"autocmd\""))
        assertTrue("必须带 agent_id 进终端", screen.contains("putExtra(\"agent_id\""))
        assertFalse("卡片的安装命令不得是代码里写死的裸 curl", screen.contains("curl -fsSL"))
    }

    @Test
    fun `AgentInstaller_prepareInstall_在界面里有真实调用点`() {
        // 扫 app 主源码：除 AgentInstaller 自己外，至少有一处调用 prepareInstall。
        val roots = listOf(File("src/main/kotlin"), File("app/src/main/kotlin")).filter { it.isDirectory }
        assertTrue("找不到 app 主源码根", roots.isNotEmpty())
        val callers = roots.flatMap { root ->
            root.walkTopDown().filter { it.isFile && it.extension == "kt" }.toList()
        }.filter { it.name != "AgentInstaller.kt" }
            .filter { it.readText().contains("AgentInstaller.prepareInstall(") }
            .map { it.name }
        assertTrue(
            "没有任何界面调用 AgentInstaller.prepareInstall：release 包 R8 会把整类剪掉，" +
                "安装卡又会退回裸命令（0.1.8 的真实事故）",
            callers.isNotEmpty(),
        )
    }

    @Test
    fun `Agent 安装命令不使用 npm_都走官方最新安装方式`() {
        val appState = read("src/main/kotlin/com/example/zhengdao/ui/AppState.kt")
        assertFalse("Agent 安装命令不许再用 npm（npm 包是旧版本）：见 AppState.kt", appState.contains("npm i -g"))
        assertTrue(
            "Codex 必须走官方 standalone 安装器",
            appState.contains("https://chatgpt.com/codex/install.sh"),
        )
        val installer = read("src/main/kotlin/com/example/zhengdao/ui/AgentInstaller.kt")
        assertTrue(
            "Codex 安装脚本应纳入本地化通道（SCRIPT_URLS）",
            installer.contains("\"codex\" to \"https://chatgpt.com/codex/install.sh\""),
        )
    }

    @Test
    fun `Claude Code 走官方 apt 包而不是 curl 脚本`() {
        val appState = read("src/main/kotlin/com/example/zhengdao/ui/AppState.kt")
        assertTrue("出厂 Claude Code 必须走 apt 渠道", appState.contains("aptPackage = \"claude-code\""))
        assertFalse("出厂 Claude Code 不应再内置 claude.ai 安装脚本", appState.contains("https://claude.ai/install.sh"))
        val manifest = listOf(File("rootfs/agents.json"), File("../rootfs/agents.json"))
            .firstOrNull { it.isFile }?.readText() ?: error("找不到 rootfs/agents.json")
        assertTrue("签名清单 Claude Code 必须走 apt 渠道", manifest.contains("\"channel\": \"apt\""))
        assertTrue("签名清单 Claude Code 必须声明 aptPackage", manifest.contains("\"aptPackage\": \"claude-code\""))
        assertFalse("签名清单不应再含 claude.ai 安装脚本", manifest.contains("https://claude.ai/install.sh"))
        val screen = read("src/main/kotlin/com/example/zhengdao/term/AgentCardsScreen.kt")
        assertTrue("apt 安装前必须准备官方签名源", screen.contains("SoftwareNative.ensureAptRepo("))
        assertTrue("apt 卸载后必须移除本应用写入的官方源", screen.contains("SoftwareNative.removeAptRepo("))
        assertTrue("apt 安装/更新前必须刷新软件源", screen.contains("SoftwareNative.plan(rootfs, \"update_lists\")"))
        val sw = read("src/main/kotlin/com/example/zhengdao/terminal/SoftwareNative.kt")
        assertTrue("SoftwareNative 必须桥接 Rust 官方源操作", sw.contains("software.ensure_apt_repo"))
    }

    @Test
    fun `安装失败提示指向终端首页的安装卡`() {
        val installer = read("src/main/kotlin/com/example/zhengdao/ui/AgentInstaller.kt")
        assertTrue(
            "安装失败提示应指引回终端首页点「安装」重试（怡然已不存在）",
            installer.contains("修好后回终端首页点「安装」重试"),
        )
        assertFalse("安装失败提示里不许再出现「回怡然点」", installer.contains("回怡然点"))
    }

    @Test
    fun `Agent 安装卡中英文案键成对存在`() {
        val zh = readRes("src/main/res/values/strings.xml")
        val en = readRes("src/main/res/values-en/strings.xml")
        fun keys(s: String) = Regex("<string name=\"([a-z0-9_]+)\"")
            .findAll(s).map { it.groupValues[1] }.filter { it.startsWith("agent_") || it == "entry_action_agents" }.toSet()
        val zhKeys = keys(zh)
        val enKeys = keys(en)
        assertTrue("中文 Agent 文案缺失", zhKeys.size >= 10)
        assertEquals("values 与 values-en 的 Agent 文案键必须一致", zhKeys, enKeys)
        val screen = read("src/main/kotlin/com/example/zhengdao/term/AgentCardsScreen.kt")
        val referenced = Regex("R\\.string\\.([a-z0-9_]+)").findAll(screen).map { it.groupValues[1] }.toSet()
        val orphans = (zhKeys - "entry_action_agents").filter { it !in referenced }
        assertTrue("这些 Agent 文案定义了但卡片界面没引用：$orphans", orphans.isEmpty())
    }
}
