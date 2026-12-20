// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * 升级清理：老设备 rootfs 里残留的旧会话管理器二进制与宿主 home 里我们写过的托管配置段。
 *
 * T13 阶段 2 起清理实现唯一真源在 Rust `runtime.legacy_cleanup`（`runtime_launch.rs`），
 * Kotlin 只转调 op；本文件不再包含旧管理器名字字面量或托管行清单。
 */
internal object LegacySessionCleanup {

    /**
     * 清理 [rootfsDir] 下 `/usr/bin/<旧名>` 与 [homeDir] 下 `.<旧名>.conf` 托管段。
     * @return 被删除/改写的条目数（0 = 无残留）。
     */
    fun cleanup(rootfsDir: File, homeDir: File): Int {
        val raw = CoreNative.op(
            "runtime.legacy_cleanup",
            rootfsDir.absolutePath,
            homeDir.absolutePath,
        ) ?: throw IllegalStateException("Rust runtime.legacy_cleanup 不可用（fail-closed）")
        return raw.toIntOrNull()
            ?: throw IllegalStateException("Rust runtime.legacy_cleanup 回执非法: $raw")
    }
}