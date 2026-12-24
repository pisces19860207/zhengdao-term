// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.SrcRoots
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * 外部链接安全门禁（2026-12-24）：终端 OSC 8 与 ACP 链接必须统一走
 * [TerminalLinkPolicy] + 完整 URL 确认 + 系统浏览器出口，禁止再出现
 * 直接 ACTION_VIEW 用户/终端可控 URI 的快捷路径。
 */
class ExternalLinkWiringGateTest {

    private fun read(rel: String): String = SrcRoots.find(rel).readText()

    @Test
    fun `终端 OSC8 点击必须经过 link policy 与确认弹窗`() {
        val activity = read("src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt")
        assertTrue(
            "openLink 必须先调用 TerminalLinkPolicy.classify（带会话信任簿）",
            activity.contains("TerminalLinkPolicy.classify(uri, trustedLinkHosts)"),
        )
        assertTrue(
            "确认后必须走 ExternalLinkOpener.openWeb，而不是裸 ACTION_VIEW",
            activity.contains("ExternalLinkOpener.openWeb(this, uri)"),
        )
        assertTrue(
            "陌生域名必须弹 ExternalLinkConfirmDialog 展示完整 URL",
            activity.contains("ExternalLinkConfirmDialog(") &&
                activity.contains("pendingLinkConfirm"),
        )
        assertFalse(
            "禁止再直接 ACTION_VIEW 终端 OSC 8 的任意 URI",
            activity.contains("Intent(Intent.ACTION_VIEW, uri.toUri())"),
        )
    }

    @Test
    fun `ACP 登录链接与资源链接必须复用同一策略`() {
        val activity = read("src/main/kotlin/com/example/zhengdao/AcpSessionActivity.kt")
        assertTrue(
            "ACP openUrl 必须先调用 TerminalLinkPolicy.classify",
            activity.contains("TerminalLinkPolicy.classify(url, trustedLinkHosts)"),
        )
        assertTrue(
            "ACP 打开网页必须走 ExternalLinkOpener.openWeb",
            activity.contains("ExternalLinkOpener.openWeb(context, url)"),
        )
        assertTrue(
            "ACP 陌生链接必须弹 ExternalLinkConfirmDialog",
            activity.contains("ExternalLinkConfirmDialog("),
        )
        assertFalse(
            "禁止 openUrl 直接 ACTION_VIEW 任意 URL",
            activity.contains("Intent(Intent.ACTION_VIEW, Uri.parse(url))"),
        )
        assertFalse(
            "ResourceLink 禁止绕过策略直接 ACTION_VIEW item.uri",
            activity.contains("Intent(Intent.ACTION_VIEW, Uri.parse(item.uri))"),
        )
        assertTrue(
            "ResourceLink 非 file:// 链接必须交 onOpenUrl 统一处理",
            activity.contains("else -> onOpenUrl(item.uri)"),
        )
    }

    @Test
    fun `统一出口不引第三方浏览器库且只开白名单 scheme`() {
        val opener = read("src/main/kotlin/com/example/zhengdao/ExternalLinkOpener.kt")
        assertTrue("web 链接必须加 BROWSABLE category", opener.contains("Intent.CATEGORY_BROWSABLE"))
        assertTrue("host 必须与策略 host 做一致性校验", opener.contains("actualHost != expectedHost"))
        assertTrue("系统 scheme 必须先过策略", opener.contains("TerminalLinkPolicy.Verdict.OPEN_SYSTEM"))
        assertFalse("项目规矩：不引第三方浏览器库", opener.contains("androidx.browser"))
    }

    @Test
    fun `链接策略只维护 Rust 一套解析`() {
        val policy = read("src/main/kotlin/com/example/zhengdao/terminal/TerminalLinkPolicy.kt")
        assertTrue("classify 必须走 Rust link.classify", policy.contains("CoreNative.op(\"link.classify\""))
        assertTrue("scheme 必须走 Rust link.scheme", policy.contains("CoreNative.op(\"link.scheme\""))
        assertTrue("host 必须走 Rust link.host", policy.contains("CoreNative.op(\"link.host\""))
        assertFalse("Kotlin 不得再保留第二套 host 解析", policy.contains("hasUnsafeUrlChars"))
        assertFalse("Kotlin 不得再保留第二套域名校验", policy.contains("isValidHostname"))
        assertFalse("Kotlin 不得再手写 authority 截断", policy.contains("indexOf(\"://\")"))
    }
}