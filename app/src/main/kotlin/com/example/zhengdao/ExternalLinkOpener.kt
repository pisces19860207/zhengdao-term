// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.isSystemInDarkTheme
import com.example.zhengdao.term.R
import com.example.zhengdao.term.SkinStore
import com.example.zhengdao.term.ZdCompactButton
import com.example.zhengdao.terminal.TerminalLinkPolicy
import java.util.Locale

/**
 * 终端 / ACP 共用的外部链接出口。
 *
 * 规矩：
 * - 本对象不引任何第三方浏览器库；只用系统 ACTION_VIEW / ACTION_DIAL。
 * - 所有调用必须先过 [TerminalLinkPolicy]（scheme 白名单 + 严格 host 解析），
 *   这里再对交给 Android 解析器的 web 链接做一次 host 一致性校验，避免“策略看 A、
 *   系统浏览器开 B”的解析差异。
 * - 不授予任何 URI 权限、不附加 Intent extra、不显式指定组件。
 */
object ExternalLinkOpener {

    private val WEB_SCHEMES = setOf("http", "https")
    private val SYSTEM_SCHEMES = setOf("mailto", "tel", "sms", "geo")

    /** 打开信任簿内/用户已确认的 http(s) 链接。调用前必须已通过策略或用户确认。 */
    fun openWeb(context: Context, url: String): Boolean {
        val scheme = TerminalLinkPolicy.schemeOf(url) ?: return false
        if (scheme !in WEB_SCHEMES) return false
        val expectedHost = TerminalLinkPolicy.hostOf(url)?.lowercase(Locale.ROOT) ?: return false
        val parsed = runCatching { Uri.parse(url).normalizeScheme() }.getOrNull() ?: return false
        val actualHost = parsed.host
            ?.lowercase(Locale.ROOT)
            ?.removeSurrounding("[", "]")
        // URI host 与策略 host 不一致时 fail-closed，不把歧义 URL 交给浏览器。
        if (actualHost == null || actualHost != expectedHost) return false
        if (parsed.scheme !in WEB_SCHEMES) return false
        val intent = Intent(Intent.ACTION_VIEW, parsed).apply {
            addCategory(Intent.CATEGORY_BROWSABLE)
            if (context !is Activity) addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        return runCatching { context.startActivity(intent) }.isSuccess
    }

    /** 打开策略允许的系统 scheme（mailto/tel/sms/geo）；调用前必须已经用户确认。 */
    fun openSystem(context: Context, url: String): Boolean {
        val scheme = TerminalLinkPolicy.schemeOf(url) ?: return false
        if (scheme !in SYSTEM_SCHEMES) return false
        if (TerminalLinkPolicy.classify(url) != TerminalLinkPolicy.Verdict.OPEN_SYSTEM) return false
        val parsed = runCatching { Uri.parse(url).normalizeScheme() }.getOrNull() ?: return false
        val intent = if (scheme == "tel") {
            Intent(Intent.ACTION_DIAL, parsed)
        } else {
            Intent(Intent.ACTION_VIEW, parsed)
        }.apply {
            if (context !is Activity) addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        return runCatching { context.startActivity(intent) }.isSuccess
    }

    /** 会话内信任簿：按 LRU 记 host，超过上限淘汰最久未用项。 */
    fun rememberHost(trusted: MutableSet<String>, url: String) {
        val host = TerminalLinkPolicy.hostOf(url)?.lowercase(Locale.ROOT) ?: return
        trusted.remove(host)
        trusted.add(host)
        while (trusted.size > TerminalLinkPolicy.MAX_TRUSTED) {
            val oldest = trusted.iterator().next()
            trusted.remove(oldest)
        }
    }
}

/**
 * 展示完整目标 URL 后才允许打开。
 *
 * [url] 必须是原始目标（不是显示文字），让用户能核对 scheme、host、端口与路径；
 * 取消是默认安全出口。
 */
@Composable
fun ExternalLinkConfirmDialog(
    url: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val shell = SkinStore.effective(context, isSystemInDarkTheme()).shell
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = MaterialTheme.shapes.large,
        containerColor = Color(shell.dialogContainer),
        tonalElevation = 0.dp,
        titleContentColor = Color(shell.onDialog),
        textContentColor = Color(shell.onDialog),
        title = {
            Text(
                text = stringResource(R.string.term_link_confirm_title),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.Bold,
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = "终端或 Agent 给出的链接可以伪装文字和目标地址，请核对完整 URL：",
                    style = MaterialTheme.typography.bodySmall,
                    color = Color(shell.onDialogMuted),
                )
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = Color(shell.dialogCancel),
                    border = BorderStroke(1.dp, Color(shell.dialogOutline)),
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = 220.dp),
                ) {
                    SelectionContainer {
                        Text(
                            text = url,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            lineHeight = 17.sp,
                            color = Color(shell.onDialog),
                            modifier = Modifier
                                .verticalScroll(rememberScrollState())
                                .padding(horizontal = 10.dp, vertical = 8.dp),
                        )
                    }
                }
                Text(
                    text = "只会用浏览器打开 http/https；mailto、tel、sms、geo 交系统应用；其他 scheme 一律拒绝。",
                    style = MaterialTheme.typography.bodySmall,
                    color = Color(shell.onDialogMuted),
                )
            }
        },
        confirmButton = {
            ZdCompactButton(
                text = stringResource(R.string.term_link_confirm_open),
                primary = true,
                containerColor = Color(shell.primary),
                contentColor = Color(shell.onPrimary),
                onClick = onConfirm,
            )
        },
        dismissButton = {
            ZdCompactButton(
                text = stringResource(R.string.common_cancel),
                containerColor = Color(shell.dialogCancel),
                contentColor = Color(shell.onDialogCancel),
                borderColor = Color(shell.dialogOutline),
                onClick = onDismiss,
            )
        },
    )
}