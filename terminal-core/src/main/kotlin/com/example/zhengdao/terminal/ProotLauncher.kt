// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
//
// T13 阶段 2：`ProotLauncher` 只保留 Android 侧取值与事件回放；启动准备的所有
// 策略/文件副作用/回退计划/互斥锁已收口到 `rust/core/src/runtime_launch.rs`。
package com.example.zhengdao.terminal

import android.content.Context
import com.example.zhengdao.core.AppPrefs
import com.example.zhengdao.core.IssueCenter
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.core.kb.KnowledgeBase
import com.example.zhengdao.rootfs.RootfsInstaller
import com.example.zhengdao.rust.CoreNative
import java.io.File

object ProotLauncher {

    /**
     * 默认 RootFS 下载地址（**本仓** `zhengdao-term` 的 Release `rootfs-13.8-2026.12.19`，
     * 与 [com.example.zhengdao.rootfs.RootfsIndexFetcher.URL] 同口径）。
     */
    const val DEFAULT_ROOTFS_URL =
        "https://github.com/pisces19860207/zhengdao-term/releases/download/rootfs-13.8-2026.12.19/debian-13.8-base-arm64.tar.zst"

    /**
     * 一次启动的完整计划。
     * @param cmd  宿主侧可直接 execve 的程序路径（proot 模式下 = proot 二进制；回退模式 = /system/bin/sh）
     * @param args 命令行参数（proot 模式下末尾附带 guest 内要执行的命令 /bin/bash -l）
     * @param env  传给子进程的环境变量（proot 会透传给 guest，guest 内进程全部可见）
     */
    data class LaunchPlan(
        val cmd: String,
        val args: Array<String>,
        val env: Array<String>,
        val isFallback: Boolean = false,
    )

    /** 手机存储可直通判定（委托 :core 的唯一判据）。 */
    fun storageGranted(context: Context): Boolean =
        com.example.zhengdao.core.EnvironmentScope.hasAllFilesAccess(context)

    /**
     * 组装启动计划。
     *
     * 会话准备与安装的互斥锁在 Rust RuntimeState 内；Kotlin 只收集 Android 侧路径/开关、
     * 把 Rust 回执事件回放到 RunLog / IssueCenter，并处理资料库刷新这一处 Android 编排。
     */
    fun buildLaunchPlan(context: Context): LaunchPlan {
        val files = context.filesDir
        val rootfsDir = File(files, "rootfs")
        val homeDir = File(files, "home")
        val payload = RuntimeLaunchCodec.encodePayload(
            filesDir = files.absolutePath,
            cacheDir = context.cacheDir.absolutePath,
            nativeDir = ProotBinaries.nativeLibDir(context).absolutePath,
            rootfsDir = rootfsDir.absolutePath,
            homeDir = homeDir.absolutePath,
            prootBin = ProotBinaries.prootSo(context).absolutePath,
            wsHost = Workspace.hostDir(context).absolutePath,
            storeRoot = ZhengdaoDirs.root(context).absolutePath,
            guestRoot = ZhengdaoDirs.GUEST_ROOT,
            wsShared = Workspace.isShared(context),
            storageGranted = storageGranted(context),
            memLimitRaw = AppPrefs.prefs(context).getString("guest_mem_limit_mb", "0"),
            pinned = ProotBinaries.PINNED,
        )
        val raw = CoreNative.op("runtime.prepare_launch", payload)
            ?: throw IllegalStateException("Rust runtime.prepare_launch 不可用（fail-closed）")
        val decoded = RuntimeLaunchCodec.decode(raw)
        for (event in decoded.events) {
            when (event) {
                is RuntimeLaunchCodec.Event.Log -> RunLog.log(event.text)
                is RuntimeLaunchCodec.Event.Resolve -> IssueCenter.resolve(event.id)
                is RuntimeLaunchCodec.Event.Report -> IssueCenter.report(
                    id = event.id,
                    title = event.title,
                    detail = event.detail,
                    actionLabel = event.actionLabel,
                    actionId = event.actionId,
                )
                RuntimeLaunchCodec.Event.KbRefresh -> runCatching { KnowledgeBase.refresh(context) }
                    .onFailure { RunLog.log("资料库刷新失败：${it.message}") }
            }
        }
        val fatal = decoded.fatal
        if (fatal != null) {
            if (decoded.fatalKind == "install_busy") throw RootfsInstaller.InstallFailed(fatal)
            throw IllegalStateException(fatal)
        }
        return LaunchPlan(
            cmd = decoded.cmd,
            args = decoded.args.toTypedArray(),
            env = decoded.env.toTypedArray(),
            isFallback = decoded.isFallback,
        )
    }

    /** 要挂到公共区的包缓存清单（真源在 Rust `runtime.shared_cache_bindings`）。 */
    fun sharedCacheBindings(): List<Pair<String, String>> {
        val raw = CoreNative.op("runtime.shared_cache_bindings")
            ?: throw IllegalStateException("Rust runtime.shared_cache_bindings 不可用（fail-closed）")
        if (raw.isEmpty()) return emptyList()
        return raw.split('\n').map { line ->
            val p = line.split('\t')
            check(p.size == 2) { "非法共享缓存回执: $line" }
            RuntimeLaunchCodec.unhex(p[0]) to RuntimeLaunchCodec.unhex(p[1])
        }
    }
}