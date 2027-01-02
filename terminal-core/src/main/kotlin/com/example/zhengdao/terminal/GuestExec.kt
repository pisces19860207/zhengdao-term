// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import android.content.Context
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.zdjni.GuestExecNative
import kotlinx.coroutines.suspendCancellableCoroutine
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlin.coroutines.resume

/**
 * 管理面板 / AppImage 解包的一次性 guest 命令通道（Rust `guestexec` + 虚径启动器）：
 * - 直接 execve `libzd_sv_launch.so` + guest argv 数组，不经过持久会话、不拼 shell；
 * - 命令白名单在 Rust 侧强制；apt-get 全局互斥；超时/取消由 Rust 回收整个进程组；
 * - 输出分块流式回调，支持协程取消（取消即向 Rust 发取消信号）。
 */
object GuestExec {

    data class Result(
        val code: Int,
        val timedOut: Boolean,
        val cancelled: Boolean,
        val error: String? = null,
    ) {
        val ok: Boolean get() = error == null && code == 0 && !timedOut && !cancelled
    }

    fun isSupported(context: Context): Boolean =
        CoreNative.isRustAvailable() &&
            VseatBinaries.launcherSo(context).isFile &&
            File(context.filesDir, "rootfs").isDirectory

    /**
     * 运行一条 guest 白名单命令，挂起到退出/超时/取消。
     * [onOutput] 会从 Rust 回调线程调用，调用方自行切主线程或做缓冲。
     */
    suspend fun run(
        context: Context,
        argv: List<String>,
        timeoutMs: Long = 30_000L,
        onOutput: (String) -> Unit = {},
    ): Result {
        if (!CoreNative.isRustAvailable()) {
            return Result(-1, false, false, "Rust 核心不可用")
        }
        val launcher = VseatBinaries.launcherSo(context)
        val rootfs = File(context.filesDir, "rootfs")
        val home = File(context.filesDir, "home")
        if (!launcher.isFile || !rootfs.isDirectory || !home.isDirectory) {
            return Result(-1, false, false, "运行环境未装好")
        }
        val workspace = runCatching { Workspace.hostDir(context) }.getOrNull()
            ?: return Result(-1, false, false, "工作区目录不可用")
        val storeRoot = runCatching { ZhengdaoDirs.root(context) }.getOrNull()
            ?: return Result(-1, false, false, "应用存储目录不可用")
        val sharedStorage = runCatching {
            ProotLaunchRules.sharedStorageAllowed(
                ProotLauncher.storageGranted(context),
                Workspace.isShared(context),
            )
        }.getOrDefault(false)
        return suspendCancellableCoroutine { cont ->
            val completed = AtomicBoolean(false)
            val nativeHandle = AtomicLong(0L)
            val listener = object : GuestExecNative.Listener {
                override fun onOutput(token: Long, text: String) {
                    runCatching { onOutput(text) }
                }

                override fun onExit(token: Long, code: Int, timedOut: Boolean, cancelled: Boolean) {
                    if (completed.compareAndSet(false, true) && cont.isActive) {
                        cont.resume(Result(code, timedOut, cancelled))
                    }
                }
            }
            val handle = GuestExecNative.start(
                launcher.absolutePath,
                rootfs.absolutePath,
                home.absolutePath,
                workspace.absolutePath,
                storeRoot.absolutePath,
                sharedStorage,
                argv.toTypedArray(),
                timeoutMs,
                listener,
            )
            if (handle <= 0L) {
                if (completed.compareAndSet(false, true) && cont.isActive) {
                    cont.resume(Result(-1, false, false, "启动命令失败"))
                }
                return@suspendCancellableCoroutine
            }
            nativeHandle.set(handle)
            if (cont.isCancelled && !completed.get()) {
                GuestExecNative.cancel(handle)
            }
            cont.invokeOnCancellation {
                if (!completed.get()) GuestExecNative.cancel(nativeHandle.get())
            }
        }
    }
}