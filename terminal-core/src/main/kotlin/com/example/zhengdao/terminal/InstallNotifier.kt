// 独立开发声明：本文件为本项目原创。
// 依据的公开接口：Android 官方文档（Notification.Builder / NotificationChannel / PendingIntent）。
package com.example.zhengdao.terminal

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import com.example.zhengdao.termcore.R
import com.example.zhengdao.core.notify.AppNotifications

/**
 * 安装进度常驻通知（2026-10-08）。
 *
 * 为什么需要它：终端页的横幅只有**这一页在前台**时才看得见。用户当时的实际动线是
 * 「点安装 → 离开终端去设置页 → 在环境检测里反复点下载」——因为他在设置页看不到任何
 * 安装正在进行的迹象。安装是几分钟到几十分钟的事，进度必须能跨页面看见。
 *
 * 渠道用的是 `AppNotifications.INSTALL`（"环境与安装"，IMPORTANCE_LOW 静默）：
 * 这个渠道 2026-10-06 就注册好了，但**此前没有任何代码用过**——正好拿来干这件事，不新增渠道。
 *
 * 交互：点通知进终端页（与保活通知同一个 `open_terminal` extra）；安装结束即撤下
 * （成功/失败都改发一条可划掉的短通知，让"最后一眼"留在通知栏）。
 *
 * 权限：targetSdk 36（Android 16）仍受 Android 13 引入的 POST_NOTIFICATIONS 运行时权限约束；
 * 由工作台「任务 → 权限申请」显式申请，新装默认未授予，未授权时安装通知不会进入通知栏。
 */
object InstallNotifier {

    /** 与保活通知（NOTIF_ID=1）区分开，互不覆盖。 */
    private const val NOTIF_ID = 20261008

    /**
     * 点击通知的 PendingIntent 请求码（P2-12，第六十批）。
     *
     * 三处点通知都去 `MainActivity` + `SINGLE_TOP`，Intent 只有 extras 不同，而
     * `PendingIntent` 的等价性**不看 extras**（只看请求码 + filterEquals）⇒ 请求码一样
     * 就等于同一个 PendingIntent，`FLAG_UPDATE_CURRENT` 会让三条通知互相改掉对方的 extras
     * （典型症状：缓存通知清掉安装通知的 `open_terminal`，点了不进终端）。
     * 本处 [REQ_INSTALL]＝4102，与 `CacheNotifier.REQ_CACHE`＝4101、
     * `SessionService.REQ_KEEPALIVE`＝4103 各不相同；门禁按源码钉这三个值。
     */
    internal const val REQ_INSTALL = 4102

    private fun contentIntent(ctx: Context): PendingIntent = PendingIntent.getActivity(
        ctx, REQ_INSTALL,
        Intent().setClassName(ctx, TerminalShellTarget.LAUNCH_ACTIVITY)
            .putExtra("open_terminal", true)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun builder(ctx: Context): Notification.Builder =
        Notification.Builder(ctx, AppNotifications.INSTALL)
            .setSmallIcon(R.drawable.ic_terminal)
            .setContentIntent(contentIntent(ctx))

    /** 进度中：常驻、不可划掉（`setOngoing(true)`）。 */
    fun update(ctx: Context, text: String, percent: Int = -1) {
        runCatching {
            val b = builder(ctx)
                .setContentTitle("证道 · 正在准备运行环境")
                .setContentText(text)
                .setOngoing(true)
            if (percent in 0..100) {
                b.setProgress(100, percent, false)
                b.setSubText("$percent%")
            } else {
                b.setProgress(0, 0, true) // 不确定进度：转圈
            }
            AppNotifications.ensureAll(ctx)
            ctx.getSystemService(NotificationManager::class.java)?.notify(NOTIF_ID, b.build())
        }
    }

    /** 结束：撤下常驻那条，换成可划掉的结论。 */
    fun finish(ctx: Context, text: String, failed: Boolean = false) {
        runCatching {
            AppNotifications.ensureAll(ctx)
            val nm = ctx.getSystemService(NotificationManager::class.java) ?: return
            nm.cancel(NOTIF_ID)
            val b = builder(ctx)
                .setContentTitle(if (failed) "证道 · 环境安装失败" else "证道 · 环境已就绪")
                .setContentText(text)
                .setAutoCancel(true)
                .setOngoing(false)
            nm.notify(NOTIF_ID, b.build())
        }
    }

    /** 撤下（用户已经在界面上看到结论、或安装被取消）。 */
    fun cancel(ctx: Context) {
        runCatching {
            ctx.getSystemService(NotificationManager::class.java)?.cancel(NOTIF_ID)
        }
    }
}
