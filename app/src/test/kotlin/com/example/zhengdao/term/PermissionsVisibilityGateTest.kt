// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import com.example.zhengdao.SrcRoots
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * 工作台「权限 → 权限申请」与终端常驻通知的门禁（2026-12-24，T28）。
 *
 * 背景：targetSdk 36 下新装 App 的通知权限默认关闭；只在 Manifest 声明
 * POST_NOTIFICATIONS 不够，界面必须显式读取当前状态并提供运行期申请入口。
 * 同时终端作为长期后台运行的 App，会话通知必须常驻并带「停止会话」，
 * 不能在未授权时假装已授权。
 */
class PermissionsVisibilityGateTest {

    private fun read(rel: String): String = SrcRoots.find(rel).readText()

    @Test
    fun `权限申请按通知_所有文件_电池优化排序并逐项提供入口`() {
        val workbench = read("src/main/kotlin/com/example/zhengdao/term/WorkbenchScreen.kt")

        val notif = workbench.indexOf("title = \"通知权限\"")
        val files = workbench.indexOf("title = \"所有文件访问\"")
        val battery = workbench.indexOf("title = \"电池优化白名单\"")
        assertTrue("权限申请卡缺少通知权限项", notif >= 0)
        assertTrue("权限申请卡缺少所有文件访问项", files >= 0)
        assertTrue("权限申请卡缺少电池优化项", battery >= 0)
        assertTrue("权限项顺序必须是 通知 → 所有文件访问 → 电池优化白名单", notif < files && files < battery)

        assertTrue(
            "通知权限必须按系统实际授权状态初始化为未授权，不能假设新装已有",
            workbench.contains(
                "ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS)",
            ) && workbench.contains("PackageManager.PERMISSION_GRANTED"),
        )
        assertTrue(
            "通知权限必须提供运行期申请入口",
            workbench.contains("ActivityResultContracts.RequestPermission()") &&
                workbench.contains("notifLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)"),
        )
        assertTrue(
            "拒绝后必须能跳到系统通知设置",
            workbench.contains("Settings.ACTION_APP_NOTIFICATION_SETTINGS") &&
                workbench.contains("Settings.EXTRA_APP_PACKAGE"),
        )
        assertTrue(
            "所有文件访问必须读取真实状态并提供系统设置入口",
            workbench.contains("EnvironmentScope.hasAllFilesAccess(context)") &&
                workbench.contains("Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION"),
        )
        assertTrue(
            "电池优化白名单必须读取真实状态并提供申请入口",
            workbench.contains("isIgnoringBatteryOptimizations(context.packageName)") &&
                workbench.contains("Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS"),
        )
        assertFalse(
            "新装不能把通知权限写成默认已允许",
            workbench.contains("var notifGranted by remember { mutableStateOf(true) }"),
        )
    }

    @Test
    fun `终端会话保活通知常驻_可点击回终端并可从通知栏停止会话`() {
        val service = read("src/main/kotlin/com/example/zhengdao/terminal/SessionService.kt")

        assertTrue("终端会话通知必须是 ongoing 常驻", service.contains(".setOngoing(true)"))
        assertTrue("终端会话通知必须支持「停止会话」动作", service.contains("addAction(0, \"停止会话\", stopIntent)"))
        assertTrue("「停止会话」必须真的结束会话并停服务", service.contains("ACTION_STOP_SESSION ->") &&
            service.contains("SessionManager.kill(this)") && service.contains("stopSelf()"))
        assertTrue("点通知必须回到终端页", service.contains(".putExtra(\"open_terminal\", true)"))
        assertTrue("授权后必须能立即补贴最终端通知", service.contains("ACTION_REFRESH_NOTIFICATION") &&
            service.contains("fun refresh(context: Context)"))
        assertTrue(
            "前台服务通知应立即显示并只提醒一次，避免 30 秒刷新反复打扰",
            service.contains("Notification.FOREGROUND_SERVICE_IMMEDIATE") &&
                service.contains(".setOnlyAlertOnce(true)"),
        )
    }
}