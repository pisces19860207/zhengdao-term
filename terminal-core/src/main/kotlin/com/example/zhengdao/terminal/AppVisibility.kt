// 独立开发声明：本文件为本项目原创。
// 依据的公开接口：Android 官方文档（Application.ActivityLifecycleCallbacks）。
package com.example.zhengdao.terminal

import android.app.Activity
import android.app.Application
import android.os.Bundle

/**
 * 进程级前台可见性（不新增依赖，用 `ActivityLifecycleCallbacks` 维护 started Activity 计数）。
 *
 * 命令完成通知只在 App 不在前台时发；用户回到终端（`ComposeTerminalActivity.onResume`）时撤销。
 */
object AppVisibility {

    @Volatile
    private var startedActivities = 0

    @Volatile
    private var registered = false

    val isForeground: Boolean
        get() = startedActivities > 0

    fun register(app: Application) {
        if (registered) return
        registered = true
        app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) = bump(1)
            override fun onActivityStopped(activity: Activity) = bump(-1)
            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit
            override fun onActivityResumed(activity: Activity) = Unit
            override fun onActivityPaused(activity: Activity) = Unit
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit
            override fun onActivityDestroyed(activity: Activity) = Unit
        })
    }

    private fun bump(delta: Int) {
        synchronized(this) {
            startedActivities = (startedActivities + delta).coerceAtLeast(0)
        }
    }

    /** 仅单测使用：重置为「无前台 Activity」。 */
    internal fun resetForTest(foreground: Boolean) {
        synchronized(this) { startedActivities = if (foreground) 1 else 0 }
    }
}