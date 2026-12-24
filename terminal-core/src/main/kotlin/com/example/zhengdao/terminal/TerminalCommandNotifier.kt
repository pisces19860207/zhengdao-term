// 独立开发声明：本文件为本项目原创。
// 依据的公开接口：Android 官方文档（Notification.Builder / NotificationChannel / PendingIntent）。
package com.example.zhengdao.terminal

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import com.example.zhengdao.core.notify.AppNotifications
import com.example.zhengdao.termcore.R
import com.example.zhengdao.zd.terminal.SemanticCommandTracker
import java.util.Locale

/**
 * 后台命令完成通知（OSC 133 命令结束触发）。
 *
 * - 只在 App 不在前台时发；用户回到终端页即撤销（[cancel]）。
 * - 首版门槛：后台运行 ≥ 3 秒，或退出码非 0；前台命令不打扰（时间线里能看）。
 * - 渠道复用既有的 [AppNotifications.AGENT]（2026-10-06 定稿四渠道，不新开第五个）。
 * - 正文只写 pane / 用时 / 退出码，**不写命令文本**，避免锁屏泄露敏感命令。
 * - 点击回到 `ComposeTerminalActivity`（终端页）。
 */
object TerminalCommandNotifier {

    /** 与保活通知 `SessionService.NOTIF_ID = 42`、缓存 `20261010`、安装 `20261008` 区分开。 */
    internal const val NOTIF_ID = 20261224

    /**
     * 点击通知的 PendingIntent 请求码。
     *
     * 不与 `CacheNotifier.REQ_CACHE=4101`、`InstallNotifier.REQ_INSTALL=4102`、
     * `SessionService.REQ_KEEPALIVE=4103`、历史 `BaopuCompletionNotifier.REQ_SESSION=4106` 相撞。
     * 改这里要同步 [CacheNotifier] 注释里的登记表。
     */
    internal const val REQ_COMMAND_DONE = 4107

    internal const val MIN_BACKGROUND_DURATION_MS = 3_000L

    /** 终端页组件名（`:terminal-core` 编译期看不见 `:app` 的 Activity 类，沿用组件名口径）。 */
    private const val TERMINAL_ACTIVITY = "com.example.zhengdao.ComposeTerminalActivity"

    /** 是否应发通知（纯函数，便于单测）：后台 +（失败 或 运行够久）。 */
    internal fun shouldNotify(inForeground: Boolean, durationMs: Long, exitCode: Int?): Boolean {
        if (inForeground) return false
        val failed = exitCode != null && exitCode != 0
        return failed || durationMs >= MIN_BACKGROUND_DURATION_MS
    }

    fun formatDuration(durationMs: Long): String {
        val ms = durationMs.coerceAtLeast(0L)
        if (ms < 1000L) return "${ms}ms"
        if (ms < 60_000L) return String.format(Locale.US, "%.1fs", ms / 1000.0)
        val totalSec = ms / 1000L
        val minutes = totalSec / 60L
        val seconds = totalSec % 60L
        return "${minutes}m${seconds}s"
    }

    fun onCommandFinished(ctx: Context, event: SemanticCommandTracker.Event.CommandFinished) {
        if (!shouldNotify(AppVisibility.isForeground, event.durationMs, event.exitCode)) return
        val paneLabel = if (event.paneId == 2) "分屏" else "主屏"
        val failed = event.exitCode != null && event.exitCode != 0
        val title = if (failed) "证道 · 终端命令失败" else "证道 · 终端命令完成"
        val text = buildString {
            append(paneLabel)
            append(" · 用时 ")
            append(formatDuration(event.durationMs))
            if (event.exitCode != null) {
                append(" · 退出码 ")
                append(event.exitCode)
            }
        }
        runCatching {
            AppNotifications.ensureAll(ctx)
            val n = Notification.Builder(ctx, AppNotifications.AGENT)
                .setSmallIcon(R.drawable.ic_terminal)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(contentIntent(ctx))
                .setAutoCancel(true)
                .setCategory(Notification.CATEGORY_STATUS)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setWhen(System.currentTimeMillis())
                .setShowWhen(true)
                .build()
            ctx.getSystemService(NotificationManager::class.java)?.notify(NOTIF_ID, n)
        }
    }

    internal fun cancel(ctx: Context) {
        runCatching { ctx.getSystemService(NotificationManager::class.java)?.cancel(NOTIF_ID) }
    }

    private fun contentIntent(ctx: Context): PendingIntent = PendingIntent.getActivity(
        ctx,
        REQ_COMMAND_DONE,
        Intent()
            .setClassName(ctx, TERMINAL_ACTIVITY)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
}