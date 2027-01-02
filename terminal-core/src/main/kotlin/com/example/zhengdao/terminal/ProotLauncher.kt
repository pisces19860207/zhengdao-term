// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
//
// 会话启动计划只保留虚席路径（`SessionManager.buildVseatLaunchPlan` / Rust `zd_vpath_launch`）；
// 本对象仅保留公共历史符号（rootfs 地址、LaunchPlan 载体、共享缓存清单与存储授权查询）。
// APK 不再包含 proot 引擎；`buildLaunchPlan` / `runtime.prepare_launch` 已切离主仓生产路径。
package com.example.zhengdao.terminal

import android.content.Context
import com.example.zhengdao.rust.CoreNative

object ProotLauncher {

    /**
     * 默认 RootFS 下载地址（**本仓** `zhengdao-term` 的 Release `rootfs-13.8-2026.12.19`，
     * 与 [com.example.zhengdao.rootfs.RootfsIndexFetcher.URL] 同口径）。
     */
    const val DEFAULT_ROOTFS_URL =
        "https://github.com/pisces19860207/zhengdao-term/releases/download/rootfs-13.8-2026.12.19/debian-13.8-base-arm64.tar.zst"

    /**
     * 一次启动的完整计划。
     * @param cmd  宿主侧可直接 execve 的程序路径（虚席路径为历史占位，由 SessionHostNative 接管）
     * @param args 命令行参数（虚席路径为空；保留字段给分屏/日志兼容）
     * @param env  传给子进程的环境变量（虚席路径为空；保留字段给分屏/日志兼容）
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