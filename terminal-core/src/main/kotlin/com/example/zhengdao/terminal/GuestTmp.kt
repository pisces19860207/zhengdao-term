// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * guest `/tmp` 管理的 Kotlin 薄入口（P0 第 7 项）。
 *
 * 真正的校验 / 权限 1777 / 软链拒绝 / 陈旧清理 / 容量与条目上限全在
 * `rust/core/src/tmpmanager.rs`，经 `tmp.ensure` / `tmp.clean` / `tmp.env` 导出。
 * 这里只负责拼参数与解析 9 列制表符统计；Rust 不可用时（JVM 单测）保留旧的
 * `mkdirs()` 行为，不改变既有单测夹具。
 */
object GuestTmp {

    data class Stats(
        val created: Boolean,
        val chmodded: Boolean,
        val scanned: Long,
        val deleted: Long,
        val freedBytes: Long,
        val remainingBytes: Long,
        val remainingEntries: Long,
        val truncated: Boolean,
        val skipped: Long,
    )

    /** 解析 `created\tchmodded\tscanned\tdeleted\tfreed_bytes\tremaining_bytes\tremaining_entries\ttruncated\tskipped`。 */
    fun parseStats(raw: String?): Stats? {
        val cols = raw?.split('\t') ?: return null
        if (cols.size != 9) return null
        val nums = cols.map { it.toLongOrNull() ?: return null }
        return Stats(
            created = nums[0] != 0L,
            chmodded = nums[1] != 0L,
            scanned = nums[2],
            deleted = nums[3],
            freedBytes = nums[4],
            remainingBytes = nums[5],
            remainingEntries = nums[6],
            truncated = nums[7] != 0L,
            skipped = nums[8],
        )
    }

    /**
     * 确保 `rootfs/tmp` 为真实目录、权限 `1777`，并按默认策略做一次有界清理。
     * 返回 null 表示 Rust 可用但校验/清理失败（调用方应放弃继续写 guest `/tmp`）。
     */
    fun ensure(rootfsDir: File, nowSec: Long? = null): Stats? {
        if (!CoreNative.isRustAvailable()) {
            val ok = rootfsDir.resolve("tmp").mkdirs() || rootfsDir.resolve("tmp").isDirectory
            return if (ok) Stats(false, false, 0, 0, 0, 0, 0, false, 0) else null
        }
        val raw = CoreNative.op("tmp.ensure", rootfsDir.absolutePath, nowSec?.toString())
        return parseStats(raw)
    }

    /** 只清理已有 `tmp` 目录（不创建、不改权限）；Rust 不可用或失败返回 null。 */
    fun clean(tmpDir: File, nowSec: Long? = null, maxAgeSecs: Long? = null, maxBytes: Long? = null): Stats? {
        if (!CoreNative.isRustAvailable()) return null
        val raw = CoreNative.op(
            "tmp.clean",
            tmpDir.absolutePath,
            nowSec?.toString(),
            maxAgeSecs?.toString(),
            maxBytes?.toString(),
        )
        return parseStats(raw)
    }

    /** guest 侧 `/tmp` 环境变量条目（`TMPDIR=/tmp`）；Rust 不可用时给同一字面量。 */
    fun envEntry(): String = CoreNative.op("tmp.env")?.takeIf { it.isNotBlank() } ?: "TMPDIR=/tmp"
}