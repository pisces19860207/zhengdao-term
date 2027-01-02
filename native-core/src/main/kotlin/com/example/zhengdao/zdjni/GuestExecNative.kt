// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zdjni

import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

/**
 * GuestExec 的低层句柄分发：Rust 回调 `ZdJni.onExecOutput/onExecExit` → 这里按回调令牌找监听器。
 *
 * 监听器在调用 native 之前就以令牌注册，避免短命命令在 native 返回 handle 之前就回调而丢事件；
 * 句柄在 Rust 退出回调后自动回收，调用方只需记住 handle 用于取消。
 */
object GuestExecNative {

    interface Listener {
        fun onOutput(token: Long, text: String)
        fun onExit(token: Long, code: Int, timedOut: Boolean, cancelled: Boolean)
    }

    private val listeners = ConcurrentHashMap<Long, Listener>()
    private val tokenSeq = AtomicLong(0)

    /** @return native 句柄（>0 成功；0 失败）。 */
    fun start(
        launcherBin: String,
        rootfs: String,
        home: String,
        workspaceHost: String,
        storeRoot: String,
        sharedStorage: Boolean,
        argv: Array<String>,
        timeoutMs: Long,
        listener: Listener,
    ): Long {
        if (!ZdJni.available) return 0L
        val token = tokenSeq.incrementAndGet()
        listeners[token] = listener
        val handle = runCatching {
            ZdJni.guestExecStart(
                launcherBin,
                rootfs,
                home,
                workspaceHost,
                storeRoot,
                sharedStorage,
                argv,
                timeoutMs,
                token,
            )
        }.getOrNull() ?: 0L
        if (handle <= 0L) listeners.remove(token)
        return handle
    }

    fun cancel(handle: Long): Boolean =
        handle > 0L && runCatching { ZdJni.guestExecCancel(handle) }.getOrDefault(false)

    fun onOutput(token: Long, text: String) {
        listeners[token]?.onOutput(token, text)
    }

    fun onExit(token: Long, code: Int, timedOut: Boolean, cancelled: Boolean) {
        listeners.remove(token)?.onExit(token, code, timedOut, cancelled)
    }
}
