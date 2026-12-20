// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

/**
 * 「检查环境更新」的纯决策逻辑（无 Android / 无网络 / 无文件 IO，可在 JVM 单测里直接跑）。
 *
 * 规则：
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
 */
object EnvUpdatePolicy {

    private val ENV_RE = Regex("^[0-9a-f]{16}$")
    private val SHA_RE = Regex("^[0-9a-f]{64}$")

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

    /**
     * @param installedEnv [RootfsMarker.installedEnv] 的结果（非法/缺失为 null）
     * @param marker 当前环境标记；环境未安装时为 null
     */
    fun decide(
        result: RootfsIndexFetcher.FetchResult,
        installedEnv: String?,
        marker: RootfsMarker.Data?,
    ): Decision {
        val idx = when (result) {
            is RootfsIndexFetcher.FetchResult.Ok -> result.index
            RootfsIndexFetcher.FetchResult.Unreachable -> return Decision.Unavailable(
                message = "取不到环境索引：请检查网络/代理后再试（当前环境未改动）",
                log = "检查环境更新：索引不可达（网络/源不可达），保持现有环境",
            )
            is RootfsIndexFetcher.FetchResult.Unsigned -> return Decision.Unavailable(
                message = "环境索引没有签名，已拒绝判断更新（当前环境未改动）",
                log = "检查环境更新：索引缺少合法签名（${result.source}），保持现有环境",
            )
            is RootfsIndexFetcher.FetchResult.BadSignature -> return Decision.Unavailable(
                message = "环境索引验签失败，已拒绝判断更新（当前环境未改动）",
                log = "检查环境更新：索引验签失败（${result.source}），保持现有环境",
            )
            is RootfsIndexFetcher.FetchResult.Malformed -> return Decision.Unavailable(
                message = "环境索引内容损坏，无法判断更新（当前环境未改动）",
                log = "检查环境更新：索引解析失败（${result.source}），保持现有环境",
            )
        }

        val latest = idx.env?.trim()?.lowercase().orEmpty()
        if (!ENV_RE.matches(latest)) {
            return Decision.Unavailable(
                message = "环境索引缺少合法的版本指纹，无法判断更新（当前环境未改动）",
                log = "检查环境更新：索引 env=${idx.env ?: "-"} 非法，保持现有环境",
            )
        }
        val distro = idx.distro.trim().ifBlank { marker?.distro?.trim().orEmpty() }.ifBlank { "debian" }
        val installed = installedEnv?.trim()?.lowercase()?.takeIf { ENV_RE.matches(it) }

        if (installed == latest) return Decision.UpToDate(distro, latest)

        val markerSha = marker?.archiveSha256?.trim()?.lowercase()?.takeIf { SHA_RE.matches(it) }
        val indexSha = idx.sha256.trim().lowercase().takeIf { SHA_RE.matches(it) }
        if (installed == null && marker != null && markerSha != null && indexSha != null && markerSha == indexSha) {
            // 旧标记没有 env 行，但安装包 sha256 与签名索引里的全量包完全一致 ⇒ 内容就是最新。
            return Decision.UpToDate(distro, latest, backfillEnv = latest)
        }

        val patch = idx.patch
        val patchSha = patch?.sha256?.trim()?.lowercase()
        val canUseDelta = installed != null && patch != null &&
            patch.from.trim().equals(installed, ignoreCase = true) &&
            patch.url.trim().isNotEmpty() &&
            patchSha != null && SHA_RE.matches(patchSha)
        return Decision.UpdateAvailable(
            distro = distro,
            latestEnv = latest,
            installedEnv = installed,
            canUseDelta = canUseDelta,
            legacyMarker = installed == null,
            fullSize = idx.size.coerceAtLeast(0L),
            patchSize = patch?.size?.coerceAtLeast(0L) ?: 0L,
        )
    }

    /** 更新确认弹窗正文（把"为什么下载/会下多大/是否重装"说清楚）。 */
    fun dialogMessage(d: Decision.UpdateAvailable): String {
        val size = formatSize(d.fullSize)
        val patchSize = formatSize(d.patchSize)
        return buildString {
            append("发现新环境：").append(d.distro)
            append("（").append(d.latestEnv).append("）\n")
            when {
                d.legacyMarker -> {
                    append("当前环境缺少版本指纹，无法确认是否已是最新；")
                    append("继续将下载完整环境包（约 ").append(size).append("）并重新安装，")
                    append("现有环境会被替换。\n")
                }
                d.canUseDelta -> {
                    append("当前环境：").append(d.installedEnv).append("\n")
                    append("将优先下载增量补丁（约 ").append(patchSize).append("）；")
                    append("补丁不可用时回退完整环境包（约 ").append(size).append("）。\n")
                }
                else -> {
                    append("当前环境：").append(d.installedEnv ?: "未记录").append("\n")
                    append("需要下载完整环境包（约 ").append(size).append("）并重新安装。\n")
                }
            }
            append("更新会重启终端，确定现在更新吗？")
        }
    }

    private fun formatSize(bytes: Long): String {
        if (bytes <= 0L) return "大小未知"
        val mb = bytes / (1024L * 1024L)
        return if (mb > 0L) "${mb} MB" else "${bytes / 1024L} KB"
    }
}