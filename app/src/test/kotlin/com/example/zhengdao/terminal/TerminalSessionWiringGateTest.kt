// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。

package com.example.zhengdao.terminal

import com.example.zhengdao.SrcRoots

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * 终端会话结束通道接线的**文本门禁**（台账 §B-补-49 🟢4 / 🟢6，2026-10-14）。
 *
 * 为什么是文本断言：涉及 `TerminalActivity`（要 Context/View）与 `SessionManager`（要
 * pty 会话）的 Android 链路，JVM 里造不出这套依赖；真机「会话结束看到 Toast / 光标是
 * 细竖线」两条读数由蓝总管采。这里只断言**接线与取值还在源码里**，防被悄悄删回去。
 */
class TerminalSessionWiringGateTest {

    /** Gradle 单测的工作目录是模块目录 `app/`（同 TerminalGestureGateTest 的约定）。 */
    private fun read(rel: String): String =
        SrcRoots.find(rel).readText()

    @Test
    fun `onSessionDied 必须有赋值点（死钩子不得复活）`() {
        val activity = read("src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt")
        assertTrue(
            "TerminalActivity 必须给 SessionManager.onSessionDied 赋值——否则会话结束通道" +
                "（重置行缓冲 + 结束提示）永远不触发（§B-补-49 🟢4/🟢6 的死钩子）",
            activity.contains("SessionManager.onSessionDied = ")
        )
    }

    @Test
    fun `引擎侧光标样式必须是 BAR`() {
        val sessionManager = read("src/main/kotlin/com/example/zhengdao/terminal/SessionManager.kt")
        assertTrue(
            "SessionManager 匿名 client 的 getTerminalCursorStyle 必须传 2（BAR）——" +
                "用户明确要求光标细一点；传 0 是方块，且 Activity 的 override 从未注册（§B-补-49 🟢4）",
            sessionManager.contains("getTerminalCursorStyle(): Int = 2")
        )
    }

    @Test
    fun `行缓冲必须跟着改行键失效`() {
        // §B-补-49 🟢5（2026-10-14）：^C 与 ↑/↓/ESC 按下后必须清行缓冲，
        // 否则回车时用旧内容检索资料库（附上的线索与当下这句话无关）。
        val activity = read("src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt")
        assertTrue(
            "改行键与 ^C 之后必须调 KnowledgeBaseHints.clearLine()",
            activity.contains("state.sendInterrupt()") &&
                activity.contains("state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_ESCAPE)")
        )
        val state = read("src/main/kotlin/com/example/zhengdao/zd/compose/TerminalViewState.kt")
        assertTrue(
            "改行键集合必须存在（↑/↓ 历史召回、ESC 取消编辑、^C 都会清行缓冲）",
            state.contains("KnowledgeBaseHints.clearLine()") &&
                state.contains("LINE_CHANGING_SEQUENCES")
        )
    }

    @Test
    fun `快捷键条特殊键必须走统一映射入口`() {
        val activity = read("src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt")
        val keyCodes = listOf(
            "KEYCODE_ESCAPE", "KEYCODE_TAB", "KEYCODE_DPAD_UP", "KEYCODE_DPAD_DOWN",
            "KEYCODE_DPAD_LEFT", "KEYCODE_DPAD_RIGHT", "KEYCODE_PAGE_UP", "KEYCODE_PAGE_DOWN",
            "KEYCODE_MOVE_HOME", "KEYCODE_MOVE_END", "KEYCODE_FORWARD_DEL",
        )
        for (keyCode in keyCodes) {
            assertTrue(
                "快捷键条 $keyCode 必须走 sendKeyBarSpecialKey（否则不会跟随 DECCKM 与粘滞修饰）",
                activity.contains("state.sendKeyBarSpecialKey(KeyEvent.$keyCode)")
            )
        }
        for (literal in listOf(
            "\"\\u001b[A\"", "\"\\u001b[B\"", "\"\\u001b[C\"", "\"\\u001b[D\"",
            "\"\\u001b[H\"", "\"\\u001b[F\"", "\"\\u001b[5~\"", "\"\\u001b[6~\"", "\"\\u001b[3~\"",
        )) {
            assertTrue(
                "快捷键条不得再硬编码普通模式序列 $literal",
                !activity.contains("state.sendKeyBarInput($literal)")
            )
        }
    }

    @Test
    fun `注入启动命令必须先判就绪且失败保留`() {
        // §B-补-49 🟢3(b)（2026-10-14）：原实现先清 pendingAutocmd 再写 ⇒ 失败即永久丢失。
        val activity = read("src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt")
        assertTrue(
            "injectPendingAutocmd 必须在会话未就绪/写入失败时保留命令待重试（日志含「保留待重试」）",
            activity.contains("保留待重试")
        )
    }

    @Test
    fun `线索写回优先当前会话`() {
        // §B-补-49 🟢3(c)（2026-10-14）：传参是按键时捕获的旧对象，1.5 秒后可能已退出。
        val state = read("src/main/kotlin/com/example/zhengdao/zd/compose/TerminalViewState.kt")
        assertTrue(
            "writeToSession 必须优先 SessionManager.session（当前会话），旧对象仅作兜底",
            state.contains("val s = SessionManager.session ?: session")
        )
    }

    @Test
    fun `危险命令对话框必须使用主题对话框色和包裹按钮`() {
        val activity = read("src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt")
        val start = activity.indexOf("if (pendingDanger != null && !managerOpen)")
        val end = activity.indexOf("if (showHistory)", start)
        assertTrue("找不到危险命令对话框代码块", start >= 0 && end > start)
        val block = activity.substring(start, end)
        assertTrue(
            "危险命令对话框必须使用主题对话框底色/文字色",
            block.contains("containerColor = Color(shell.dialogContainer)") &&
                block.contains("titleContentColor = Color(shell.onDialog)") &&
                block.contains("textContentColor = Color(shell.onDialog)"),
        )
        assertTrue(
            "仍然执行按钮必须使用主题危险主按钮色",
            block.contains("text = \"仍然执行\"") &&
                block.contains("primary = true") &&
                block.contains("danger = true") &&
                block.contains("containerColor = Color(shell.dialogAction)") &&
                block.contains("contentColor = Color(shell.onDialogAction)"),
        )
        assertTrue(
            "取消按钮必须包裹并配主题取消色",
            block.contains("text = \"取消\"") &&
                block.contains("containerColor = Color(shell.dialogCancel)") &&
                block.contains("contentColor = Color(shell.onDialogCancel)") &&
                block.contains("borderColor = Color(shell.dialogOutline)"),
        )
        assertFalse("危险命令对话框不得再使用裸 TextButton", block.contains("TextButton("))
    }

    @Test
    fun `高危确认必须读取终端屏幕当前命令行`() {
        val state = read("src/main/kotlin/com/example/zhengdao/zd/compose/TerminalViewState.kt")
        assertTrue(
            "guardEnter 必须从终端屏幕提取命令行（E1：方向键/TAB 补全不改 inputLine）",
            state.contains("TerminalCommandLine.extract(rows, em.cursorRow, prompt)") &&
                state.contains("capturePromptIfNeeded()") &&
                !state.contains("val line = inputLine.toString().trim()")
        )
    }

    @Test
    fun `SAF 本地包必须走信任门与 SHA256 校验`() {
        val activity = read("src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt")
        assertTrue(
            "installFromSafUri 必须走 installGatedLocalArchive（E2：无校验值不得直接安装）",
            activity.contains("installGatedLocalArchive(") &&
                activity.contains("localName = archive.name") &&
                activity.contains("promoteTo = archive") &&
                activity.contains("sidecar = null") &&
                activity.contains("com.example.zhengdao.rootfs.IndexTrust.gateForLocal(") &&
                activity.contains("RootfsDownloader.verifySha256(archive, sha)") &&
                activity.contains("RootfsInstaller.install(appContext, installArchive, envToWrite, expectedSha)")
        )
        assertTrue(
            "SAF 安装路径不得再出现无期望 SHA 的 RootfsInstaller.install(appContext, archive) 直装",
            !activity.contains("RootfsInstaller.install(appContext, archive) { }")
        )
    }
}
