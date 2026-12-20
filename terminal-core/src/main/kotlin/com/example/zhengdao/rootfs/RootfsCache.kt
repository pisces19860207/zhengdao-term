// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.rootfs

import android.content.Context
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.terminal.ProotLauncher
import java.io.File

/**
 * 安装包缓存（用户第三批；2026-10-08 与 OpenCode 包并到同一个父目录）。
 *
 * T13 阶段 1：缓存命名/版本提取/本地候选/预期校验值/归档列表/清理/裁剪/旧目录迁移
 * 全部收口到 Rust `rootfscache.*` op（唯一真源 `rust/core/src/rootfscache.rs`）。
 * Kotlin 只保留 Android 存储路径选择（公共目录优先、私有目录兜底）与 `Context` 外壳；
 * Rust 不可用一律 fail-closed（不猜版本、不猜校验值、不删任何文件）。
 */
object RootfsCache {

    const val MANIFEST_URL =
        "https://raw.githubusercontent.com/pisces19860207/zhengdao-term/main/rootfs/manifest.json"

    const val INDEX_URL = RootfsIndexFetcher.URL

    /** 共享存储根：与 OpenCode 包（`Download/证道/opencode/`）同一个父目录，也是默认工作区。 */
    const val SHARED_DIR_PATH = "/storage/emulated/0/Download/证道"

    private const val CACHE_SUBDIR = "rootfs"
    private const val LEGACY_DIR_PATH = "/storage/emulated/0/Download/zhengdao/cache"

    /** 搬家只做一次（`publicDir` 会被反复调用）。 */
    @Volatile
    private var legacyMigrated = false

    /** 压缩包文件名里提取版本号：debian-13.7-base-arm64.tar.zst → 13.7（Rust 唯一真源）。 */
    fun versionOf(archiveName: String): String? =
        CoreNative.op("rootfscache.version_of", archiveName)?.takeIf { it.isNotEmpty() }

    /** 当前已装 rootfs 的版本（读 etc/zhengdao-rootfs.info 的 distro=debian-X.Y）。 */
    fun currentVersion(ctx: Context): String? {
        val f = File(ctx.filesDir, "rootfs/etc/zhengdao-rootfs.info")
        return CoreNative.op("rootfscache.current_version", f.absolutePath)
            ?.takeIf { it.isNotEmpty() }
    }

    /** 共享存储根目录（`Download/证道`）。 */
    fun sharedDir(): File = File(SHARED_DIR_PATH)

    /**
     * 把旧缓存目录（`Download/zhengdao/cache`）里的 `debian-*` 文件搬到 [dst]。
     * 同盘 rename 是瞬时的；目标已存在则跳过（不覆盖）；中途失败清理半截目标；搬空后删旧目录。
     * @return 实际搬动的文件数
     */
    fun migrateLegacy(dst: File): Int {
        val out = CoreNative.op("rootfscache.migrate_legacy", LEGACY_DIR_PATH, dst.absolutePath)
        if (out == null) {
            RunLog.log("旧缓存目录并入失败（忽略）：Rust rootfscache.migrate_legacy 不可用")
            return 0
        }
        return out.toIntOrNull() ?: 0
    }

    /** 公共缓存目录；不可用时返回 null（调用方退回应用私有缓存）。 */
    fun publicDir(ctx: Context): File? = try {
        if (ProotLauncher.storageGranted(ctx)) {
            val root = sharedDir()
            val d = File(root, CACHE_SUBDIR)
            if ((root.isDirectory || root.mkdirs()) && (d.isDirectory || d.mkdirs())) {
                if (!legacyMigrated) {
                    legacyMigrated = true
                    val n = migrateLegacy(d)
                    if (n > 0) RunLog.log("安装包缓存已并入 Download/证道/rootfs（搬了 $n 个文件，含断点残片）")
                }
                d
            } else null
        } else null
    } catch (_: Throwable) {
        null
    }

    /** 实际使用的缓存目录（公共优先，私有兜底——两者逻辑完全同构）。 */
    fun dir(ctx: Context): File =
        publicDir(ctx) ?: File(ctx.cacheDir, "rootfs-cache").apply { mkdirs() }

    /** 按下载 URL 得到缓存目标文件（文件名取自 URL 末段）。 */
    fun archiveFor(ctx: Context, url: String): File =
        File(dir(ctx), url.substringAfterLast('/'))

    /**
     * 缓存里**可能**就是索引那个包的本地文件（只做廉价定位，不做 sha 校验）。
     * 真正安装前仍须逐字节校验；见 [pickLocalCandidate]。
     */
    fun localCandidateFor(ctx: Context, url: String, size: Long): File? =
        pickLocalCandidate(archiveFor(ctx, url), listArchives(ctx), size)

    /** 纯函数内核（Rust `rootfscache.pick_candidate`）：先认按 URL 猜到的文件，再按字节数找。 */
    fun pickLocalCandidate(preferred: File, cached: List<File>, size: Long): File? {
        val chosen = CoreNative.op(
            "rootfscache.pick_candidate",
            preferred.absolutePath,
            cached.joinToString("\n") { it.absolutePath },
            size.toString(),
        ) ?: return null
        return chosen.takeIf { it.isNotEmpty() }?.let { File(it) }
    }

    data class ShaChoice(
        val sha: String?,
        val source: String,
        val staleSidecar: Boolean = false,
        val alternates: List<Pair<String, String>> = emptyList(),
    )

    /**
     * **该拿哪个 sha256 去校验这个本地包**（纯函数；唯一真源 Rust `rootfscache.pick_expected_sha`）。
     *
     * 候选链固定优先级：签名索引（本地包与索引同名同大小）→ 本地 `.sha256` 边车 →
     * 线上 `.sha256`（生产传 null，已废弃）→ remembered（上次装成的包）；去重忽略大小写。
     * Rust 不可用返回 `ShaChoice(null, "无")`（fail-closed，调用方按没有校验值拒绝安装）。
     */
    fun pickExpectedSha(
        localName: String,
        localSize: Long,
        indexUrl: String?,
        indexSize: Long,
        indexSha: String?,
        sidecar: String?,
        onlineSha: String?,
        rememberedSha: String? = null,
    ): ShaChoice {
        val out = CoreNative.op(
            "rootfscache.pick_expected_sha",
            listOf(
                localName,
                localSize.toString(),
                indexUrl ?: "",
                indexSize.toString(),
                indexSha ?: "",
                sidecar ?: "",
                onlineSha ?: "",
                rememberedSha ?: "",
            ).joinToString("\n"),
        ) ?: return ShaChoice(null, "无")
        val lines = out.split('\n')
        if (lines.firstOrNull() == "NONE") return ShaChoice(null, "无")
        val primary = lines.getOrNull(0).orEmpty()
        val source = lines.getOrNull(1).orEmpty()
        if (primary.isEmpty()) return ShaChoice(null, "无")
        val stale = lines.getOrNull(2) == "1"
        val altCount = lines.getOrNull(3)?.toIntOrNull() ?: 0
        val alternates = lines.drop(4).take(altCount).mapNotNull { row ->
            val tab = row.indexOf('\t')
            if (tab <= 0) null else row.substring(0, tab) to row.substring(tab + 1)
        }
        return ShaChoice(primary, source, stale, alternates)
    }

    /** 增量补丁的缓存目标（固定命名由 Rust `rootfscache.delta_name` 决定）。 */
    fun deltaFor(ctx: Context, url: String): File {
        val name = CoreNative.op("rootfscache.delta_name", url)
            ?: throw IllegalStateException("Rust rootfscache.delta_name 不可用")
        return File(dir(ctx), name)
    }

    /**
     * 丢弃一个增量补丁（增量成功、或失败回退全量之后调用）。
     * 只认缓存目录内、`rootfs-patch-` 前缀的文件；连带清掉 `.part` 残片。
     * 越界/名字不对一律不动（共享目录里宁可少删）。
     */
    fun cleanupDelta(ctx: Context, f: File) {
        try {
            val out = CoreNative.op(
                "rootfscache.cleanup_delta",
                dir(ctx).absolutePath,
                f.absolutePath,
            )
            when (out) {
                "1" -> Unit
                "0" -> RunLog.log("拒绝清理非补丁缓存文件：${f.path}")
                else -> RunLog.log("清理补丁缓存失败（忽略）：${f.name}（Rust rootfscache.cleanup_delta 不可用）")
            }
        } catch (t: Throwable) {
            RunLog.log("清理补丁缓存失败（忽略）：${f.name}（${t.message}）")
        }
    }

    /** 列出缓存中的安装包（`debian-*.tar.zst` / `.tar.gz`，按修改时间新→旧）。 */
    fun listArchives(ctx: Context): List<File> {
        val out = CoreNative.op("rootfscache.list_archives", dir(ctx).absolutePath) ?: return emptyList()
        if (out.isEmpty()) return emptyList()
        return out.split('\n').map { File(it) }
    }

    /**
     * 本地已有的安装包：先找 [preferredName]（共享目录根、缓存目录），再找缓存里的任意归档；
     * 必须真归档名且字节数 ≥ [minBytes]。
     */
    fun findLocalArchive(
        ctx: Context,
        minBytes: Long = 100_000_000L,
        preferredName: String? = null,
    ): File? {
        val out = CoreNative.op(
            "rootfscache.find_local_archive",
            sharedDir().absolutePath,
            dir(ctx).absolutePath,
            preferredName ?: "",
            minBytes.toString(),
        ) ?: return null
        return out.takeIf { it.isNotEmpty() }?.let { File(it) }
    }

    /**
     * 只删「非当前版本」的安装包与残片；当前版本识别不了时只清 `.part` 残片。
     * @return 删除的文件数
     */
    fun cleanupNonCurrent(ctx: Context): Int {
        val current = currentVersion(ctx) ?: ""
        val out = CoreNative.op(
            "rootfscache.cleanup_non_current",
            dir(ctx).absolutePath,
            current,
        )
        if (out == null) {
            RunLog.log("旧安装包清理失败（忽略）：Rust rootfscache.cleanup_non_current 不可用")
            return 0
        }
        return out.toIntOrNull() ?: 0
    }

    /** 可回退的目标：版本 ≠ 当前版本的安装包（新→旧）。 */
    fun rollbackCandidates(ctx: Context): List<File> {
        val current = currentVersion(ctx) ?: return emptyList()
        val out = CoreNative.op(
            "rootfscache.rollback_candidates",
            dir(ctx).absolutePath,
            current,
        ) ?: return emptyList()
        if (out.isEmpty()) return emptyList()
        return out.split('\n').map { File(it) }
    }

    /** 安装成功后调用：保留最新 keep 个安装包（用户指定 2 个），超出删最旧。 */
    fun pruneKeep(ctx: Context, keep: Int = 2) {
        val out = CoreNative.op(
            "rootfscache.prune_keep",
            dir(ctx).absolutePath,
            keep.toString(),
        )
        if (out == null) {
            RunLog.log("安装包保留数裁剪失败（忽略）：Rust rootfscache.prune_keep 不可用")
        }
    }
}