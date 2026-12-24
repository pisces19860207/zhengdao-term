// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import com.example.zhengdao.SrcRoots
import com.example.zhengdao.terminal.Skins
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * 工作台 / 随包许可证 / 终端外链确认卡的统一界面门禁（2026-12-24）。
 *
 * 工作台不再把权限、保活、端口和文件混在「任务」里；各页签只做一件事，
 * 顶栏与分段页签同许可页共用 ZdTopBar / ZdSegmentedTabs，颜色全部走主题令牌。
 */
class WorkbenchUiConsistencyGateTest {

    private fun read(rel: String): String = SrcRoots.find(rel).readText()

    @Test
    fun `工作台按职责拆成五个页签并复用许可页的分段页签版式`() {
        val workbench = read("src/main/kotlin/com/example/zhengdao/term/WorkbenchScreen.kt")
        val top = workbench.substringBefore("private fun PermissionsTab")
        assertTrue(
            "工作台页签必须按 权限/会话/环境/文件/文档 拆分",
            Regex("\"权限\" to").containsMatchIn(top) &&
                Regex("\"会话\" to").containsMatchIn(top) &&
                Regex("\"环境\" to").containsMatchIn(top) &&
                Regex("\"文件\" to").containsMatchIn(top) &&
                Regex("\"文档\" to").containsMatchIn(top),
        )
        assertFalse("工作台不能再保留职责混杂的「任务」页签", Regex("\"任务\" to").containsMatchIn(top))
        assertFalse("工作台不能再保留「文件/服务」混排页签", top.contains("文件/服务"))
        assertTrue("工作台顶栏必须带副标题说明当前页职责", top.contains("subtitle = tabs[tab].second"))
        assertTrue("工作台页签必须复用许可页的 ZdSegmentedTabs", top.contains("ZdSegmentedTabs("))
        assertTrue("工作台权限与保活必须拆成独立页签", workbench.contains("private fun PermissionsTab()") &&
            workbench.contains("private fun SessionTab()"))
        assertFalse("工作台不得再使用裸 Button / OutlinedButton / TextButton",
            Regex("\\b(Outlined)?Button\\(").containsMatchIn(workbench) || workbench.contains("TextButton("))
        assertFalse("工作台不再保留未挂载的旧 Agent 页签", workbench.contains("AgentToolsTab"))

        val env = workbench.substring(workbench.indexOf("private fun EnvironmentTab"), workbench.indexOf("private fun FilesTab"))
        assertTrue("本机监听端口应归入环境页签", env.contains("本机监听端口（127.0.0.1）"))
        val files = workbench.substring(workbench.indexOf("private fun FilesTab"), workbench.indexOf("private fun InfoLine"))
        assertFalse("文件页签不再混放本机监听端口", files.contains("本机监听端口"))

        val settingsScreen = read("src/main/kotlin/com/example/zhengdao/term/TermSettingsScreen.kt")
        val licenseStart = settingsScreen.indexOf("private fun LicenseScreen")
        val licenseEnd = settingsScreen.indexOf("\n@Composable\nprivate fun Hint", licenseStart)
        assertTrue("找不到随包许可证页面", licenseStart >= 0 && licenseEnd > licenseStart)
        val license = settingsScreen.substring(licenseStart, licenseEnd)
        assertTrue("随包许可证继续使用同一分段页签组件", license.contains("ZdSegmentedTabs("))
        assertTrue("随包许可证正文继续收在 ZdCard 内", license.contains("ZdCard("))
        assertFalse("新界面不得再写死纯色", Regex("Color\\(0x").containsMatchIn(top) || Regex("Color\\.(White|Black)").containsMatchIn(top))

        val docTab = read("src/main/kotlin/com/example/zhengdao/term/DocTab.kt")
        assertFalse("文档页空状态不再重复工具栏的新建/打开按钮", docTab.contains("新建文档") || docTab.contains("浏览文件"))
        assertFalse("界面文案不得保留旧页签「文件/服务」", docTab.contains("文件/服务"))
    }

    @Test
    fun `终端外链确认卡复用主题对话框令牌与紧凑按钮`() {
        val opener = read("src/main/kotlin/com/example/zhengdao/ExternalLinkOpener.kt")
        val start = opener.indexOf("fun ExternalLinkConfirmDialog(")
        assertTrue("找不到外链确认卡", start >= 0)
        val block = opener.substring(start)
        assertTrue("确认卡必须按当前皮肤解析对话框令牌", block.contains("SkinStore.effective(context, isSystemInDarkTheme()).shell"))
        assertTrue(
            "确认卡必须使用主题对话框底色/正文/代码块/描边",
            block.contains("Color(shell.dialogContainer)") &&
                block.contains("Color(shell.onDialog)") &&
                block.contains("Color(shell.dialogCancel)") &&
                block.contains("Color(shell.dialogOutline)"),
        )
        assertTrue(
            "确认卡主按钮必须复用主色与紧凑按钮",
            block.contains("ZdCompactButton(") &&
                block.contains("Color(shell.primary)") &&
                block.contains("Color(shell.onPrimary)"),
        )
        assertTrue(
            "确认卡取消按钮必须包裹并配主题取消色",
            block.contains("Color(shell.onDialogCancel)") &&
                block.contains("borderColor = Color(shell.dialogOutline)"),
        )
        assertFalse("确认卡不得再用裸 TextButton", block.contains("TextButton("))
        assertFalse("确认卡不得使用默认 Button 样式", block.contains("Button(onClick"))
    }

    @Test
    fun `六套预设主题都提供对话框令牌供新卡片跟随`() {
        val skins = Skins.builtIns
        assertEquals("必须保留六套内置预设主题", 6, skins.size)
        skins.forEach { skin ->
            val sh = skin.shell
            assertTrue("${skin.id} 缺少对话框底色/正文/取消按钮令牌", listOf(
                sh.dialogContainer, sh.onDialog, sh.dialogCancel, sh.onDialogCancel, sh.dialogOutline,
            ).all { it != 0 })
            assertTrue("${skin.id} 缺少主按钮颜色令牌", sh.primary != 0 && sh.onPrimary != 0)
        }
    }
}