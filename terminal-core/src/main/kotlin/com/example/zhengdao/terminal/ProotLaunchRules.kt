// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
// T13 阶段 2：原 Kotlin 纯逻辑回退实现已删除；本对象只保留对 Rust `proot.*` op 的
// 1 行转发与回执解码，所有字面量/规则唯一真源在 `rust/core/src/prootrules.rs` 与
// `rust/core/src/ops.rs`。Rust 不可用一律 fail-closed（抛异常）。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import java.io.File

object ProotLaunchRules {

    private fun op(name: String, a: String? = null, b: String? = null, c: String? = null, d: String? = null): String =
        CoreNative.op(name, a, b, c, d)
            ?: throw IllegalStateException("Rust $name 不可用（fail-closed）")

    fun envEntries(tzName: String): List<String> =
        op("proot.env", tzName).split('\n')

    fun baseArgs(prootBinPath: String, rootfsPath: String, homePath: String): List<String> =
        op("proot.base_args", prootBinPath, rootfsPath, homePath).split('\n')

    fun sharedStorageBindArgs(): List<String> =
        op("proot.shared_storage_bind_args").split('\n')

    fun guestSymlinkTargetFor(hostAbsolutePath: String): String =
        op("proot.guest_symlink_target", hostAbsolutePath)

    fun workspaceBindArg(wsHostPath: String): List<String> =
        op("proot.workspace_bind_arg", wsHostPath).split('\n')

    fun storeRootBindArg(storeRootPath: String, guestRoot: String): List<String> =
        op("proot.store_root_bind_arg", storeRootPath, guestRoot).split('\n')

    fun parseMemLimitMb(raw: String?): Int =
        op("proot.parse_mem_limit_mb", raw).toIntOrNull()
            ?: throw IllegalStateException("Rust proot.parse_mem_limit_mb 回执非法")

    fun memLimitPrefix(memLimitMb: Int): String =
        op("proot.mem_limit_prefix", memLimitMb.toString())

    fun guestCommandArgs(memPrefix: String): List<String> =
        op("proot.guest_command_args", "bash", memPrefix, "0").split('\n')

    fun sharedStorageAllowed(granted: Boolean, wsShared: Boolean): Boolean =
        op(
            "proot.shared_storage_allowed",
            if (granted) "1" else "0",
            if (wsShared) "1" else "0",
        ) == "1"

    fun rootfsReady(
        prootIsFile: Boolean,
        prootExecutable: Boolean,
        markerIsFile: Boolean,
    ): Boolean = op(
        "proot.rootfs_ready",
        if (prootIsFile) "1" else "0",
        if (prootExecutable) "1" else "0",
        if (markerIsFile) "1" else "0",
    ) == "1"

    fun fallbackPlan(filesDir: File, cacheDir: File): ProotLauncher.LaunchPlan {
        val decoded = RuntimeLaunchCodec.decode(
            op("proot.fallback_plan", filesDir.absolutePath, cacheDir.absolutePath)
        )
        return ProotLauncher.LaunchPlan(
            cmd = decoded.cmd,
            args = decoded.args.toTypedArray(),
            env = decoded.env.toTypedArray(),
            isFallback = decoded.isFallback,
        )
    }

    fun tzNameFor(zoneinfoPresent: Boolean): String =
        op("proot.tz_name", if (zoneinfoPresent) "1" else "0")
}