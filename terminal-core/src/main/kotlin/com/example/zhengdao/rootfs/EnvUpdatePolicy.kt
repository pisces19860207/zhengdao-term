// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * 「检查环境更新」的纯决策逻辑（T13 阶段 1/3b：唯一真源在 Rust `runtime_policy.rs` / `runtime_rootfs.rs`）。
 *
 * 规则（Rust 实现，Kotlin 只做载荷编解码与密封类还原）：
 * 1. 索引抓取失败（不可达 / 无签名 / 验签失败 / 损坏）一律判 [Decision.Unavailable]，
 *    **绝不**当成"有更新"去 kill 会话或触发下载；调用方只需提示并回到现有终端。
 * 2. 索引缺少合法 16 位 env 指纹时同样判 [Decision.Unavailable]，不猜版本。
 * 3. 已装 env 与索引 env 相同（忽略大小写）⇒ [Decision.UpToDate]。
 * 4. 旧标记缺 env、但标记里的 `archive-sha256` 与索引全量包 sha256 相同 ⇒
 *    可证明装的就是最新全量包，返回 [Decision.UpToDate] 并给出 [Decision.UpToDate.backfillEnv]，
 *    由调用方补写 env 行（不重装、不下载）。
 * 5. 其余情况判 [Decision.UpdateAvailable]：只有本地 env 命中索引 `patch.from` 才标
 *    [Decision.UpdateAvailable.canUseDelta]；缺 env 的旧标记标 `legacyMarker = true`，
 *    调用方必须先向用户说明并确认，不能直接静默重装。
 *
 * Rust 不可用一律 fail-closed 为 [Decision.Unavailable]，不在 Kotlin 侧另写回退判断。
 */
object EnvUpdatePolicy {

    sealed interface Decision {
        /** 已是最新；[backfillEnv] 非空表示旧标记可安全补写 env 行。 */
        data class UpToDate(
            val distro: String,
            val env: String,
            val backfillEnv: String? = null,
        ) : Decision

        /** 有可安装的新环境；是否增量/全量、体积都只由索引与本地 env 决定。 */
        data class UpdateAvailable(
            val distro: String,
            val latestEnv: String,
            val installedEnv: String?,
            val canUseDelta: Boolean,
            val legacyMarker: Boolean,
            val fullSize: Long,
            val patchSize: Long,
        ) : Decision

        /** 无法判断（索引错误/网络失败）；调用方不得据此触发安装。 */
        data class Unavailable(val message: String, val log: String) : Decision
    }

    /** 一次「检查更新」Rust 计划的薄壳还原结果（抓取结果 + 决策 + 读取到的标记）。 */
    data class UpdatePlan(
        val fetch: RootfsIndexFetcher.FetchResult,
        val decision: Decision,
        val marker: RootfsMarker.Data?,
    )

    /**
     * T13 阶段 3b：一次调用 Rust `runtime.rootfs_check_update` 完成
     * 本地标记读取 + 多源索引抓取/Ed25519 验签 + 更新决策，Kotlin 不做任何策略判断。
     */
    fun checkUpdate(
        rootfsDir: File,
        indexUrl: String = RootfsIndexFetcher.URL,
    ): UpdatePlan {
        val proxy = CoreNative.DYNAMIC_PROXY
        val raw = CoreNative.op(
            "runtime.rootfs_check_update",
            rootfsDir.absolutePath,
            indexUrl,
            proxy,
        ) ?: return UpdatePlan(
            fetch = RootfsIndexFetcher.FetchResult.Unreachable,
            decision = Decision.Unavailable(
                message = "Rust 运行时不可用，无法检查更新（当前环境未改动）",
                log = "检查环境更新：Rust runtime 不可用，保持现有环境",
            ),
            marker = null,
        )
        val parsed = RootfsRuntimeCodec.decodeCheckResponse(raw)
            ?: return UpdatePlan(
                fetch = RootfsIndexFetcher.FetchResult.Malformed("runtime.rootfs_check_update"),
                decision = Decision.Unavailable(
                    message = "Rust 运行时返回了无法识别的更新计划（当前环境未改动）",
                    log = "检查环境更新：Rust runtime 计划输出损坏，保持现有环境",
                ),
                marker = null,
            )
        RootfsIndexFetcher.emitEvents(parsed.events)
        return UpdatePlan(parsed.fetch, parsed.decision, parsed.marker)
    }

    /**
     * @param installedEnv [RootfsMarker.installedEnv] 的结果（非法/缺失为 null）
     * @param marker 当前环境标记；环境未安装时为 null
     */
    fun decide(
        result: RootfsIndexFetcher.FetchResult,
        installedEnv: String?,
        marker: RootfsMarker.Data?,
    ): Decision {
        val lines = RootfsRuntimeCodec.fetchLines(result)
        lines += RootfsRuntimeCodec.optHex(installedEnv)
        if (marker == null) {
            lines += "0"
        } else {
            lines += "1"
            lines += RootfsRuntimeCodec.optHex(marker.distro)
            lines += RootfsRuntimeCodec.optHex(marker.env)
            lines += RootfsRuntimeCodec.optHex(marker.installedAt)
            lines += RootfsRuntimeCodec.optHex(marker.archiveSha256)
        }
        val raw = CoreNative.op("runtime.env_update_decide", lines.joinToString("\n"))
            ?: return Decision.Unavailable(
                message = "Rust 运行时不可用，无法判断更新（当前环境未改动）",
                log = "检查环境更新：Rust runtime 不可用，保持现有环境",
            )
        return RootfsRuntimeCodec.decodeDecision(RootfsRuntimeCodec.LineCursor(raw))
            ?: Decision.Unavailable(
                message = "Rust 运行时返回了无法识别的更新决策（当前环境未改动）",
                log = "检查环境更新：Rust runtime 决策输出损坏，保持现有环境",
            )
    }

    /** 更新确认弹窗正文（把"为什么下载/会下多大/是否重装"说清楚；唯一真源在 Rust）。 */
    fun dialogMessage(d: Decision.UpdateAvailable): String {
        val payload = listOf(
            RootfsRuntimeCodec.hex(d.distro),
            RootfsRuntimeCodec.hex(d.latestEnv),
            RootfsRuntimeCodec.optHex(d.installedEnv),
            if (d.canUseDelta) "1" else "0",
            if (d.legacyMarker) "1" else "0",
            d.fullSize.toString(),
            d.patchSize.toString(),
        ).joinToString("\n")
        return CoreNative.op("runtime.env_update_message", payload)
            ?: "Rust 运行时不可用，无法生成更新说明（当前环境未改动）"
    }
}