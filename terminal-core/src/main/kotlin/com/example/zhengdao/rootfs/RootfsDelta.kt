// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
//
// 依据的公开标准：tar 归档格式（POSIX 1003.1-1988 ustar）；读取首成员走 Rust
// CoreNative.readFirstTarMember（commons-compress 已移除）。
package com.example.zhengdao.rootfs

import android.content.Context
import android.util.Log
import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * 环境包**增量**更新（协议 §6）。
 *
 * 生产入口是 [tryUpdateFromIndex]：`ComposeTerminalActivity.startInstall` 拿到验签索引后，
 * 若已装 env 命中 `patch.from` 就优先下载补丁并调用 [apply]；任一步失败记录原因后
 * 返回 false，由调用方无缝回退全量下载安装。补丁文件走 [RootfsCache.deltaFor] /
 * [RootfsCache.cleanupDelta] 管理。
 *
 * T13 阶段 3c 起真正的增量状态机唯一真源在 Rust `runtime.rootfs_apply_delta`
 * （`rust/core/src/runtime_delta.rs`）：安装锁、基线校验、读取/核对补丁元数据、整树克隆、
 * 解包（跳过元数据 + 流式 SHA 对账）、删除清单、写新标记、原子换树、失败清理 tmp 全部在
 * Rust；Kotlin 只做缓存/下载调度、异常类型映射、日志与旧树后台清理派发。
 *
 * 端侧算法（顺序即安全性）：
 * 1. **前置校验**：本地标记 `env` 必须等于补丁基线，否则 [BaseMismatch]（**动任何文件之前**）；
 * 2. `rootfs` 整树克隆到 `rootfs.tmp`（同内容文件优先硬链接，省时省空间）；
 * 3. 解补丁到 tmp，跳过元数据成员 [PATCH_INFO_NAME]；
 * 4. 按 `deletes` 递归删；
 * 5. 写新标记（`env = info.new`）；
 * 6. 原子替换：旧 `rootfs` 让位，`tmp` 就位，失败退整树复制并回滚。
 *
 * **刻意不做**全树逐文件校验（协议 §6）：保留用户 `apt upgrade` 造成的漂移。
 * 但删除清单与前置 env 校验必做——否则新旧混装会产出"看似成功实则半旧"的环境。
 *
 * 任何一步失败都抛异常，由调用方**回退全量**；tmp 会先清理，绝不留下半装状态。
 */
object RootfsDelta {

    private const val TAG = "RootfsDelta"

    /** 本地基线与补丁不匹配（调用方见到它就回退全量）。 */
    class BaseMismatch(message: String) : Exception(message)

    /**
     * 补丁元数据（协议 §3，补丁包的第一个成员）。
     * @param deletes 需要递归删除的相对路径（无 `./` 前缀，目录直接给目录名）
     */
    data class PatchInfo(val base: String, val new: String, val deletes: List<String>)

    /** 补丁元数据成员名（带 `./` 前缀的写法同样被识别）。 */
    const val PATCH_INFO_NAME = ".zhengdao-patch-info"

    private const val HEADER = "zhengdao-patch v1"

    /**
     * 解析补丁元数据（**纯函数**）。以下情况返回 null（调用方回退全量，绝不半信半疑地装）：
     * - 首行不是 `zhengdao-patch v1`；
     * - 缺 `base=` / `new=` / `deletes=` 任一行；
     * - `deletes=` 不是非负整数；
     * - 实际删除行数**少于**声明数（补丁下载被截断的典型征兆）。
     */
    fun parsePatchInfo(text: String): PatchInfo? {
        val out = CoreNative.op("patchinfo.parse", text) ?: return null
        if (out.isEmpty()) return null
        val lines = out.split('\n')
        if (lines.size < 2) return null
        return PatchInfo(
            base = lines[0].lowercase(),
            new = lines[1].lowercase(),
            deletes = lines.drop(2).filter { it.isNotEmpty() },
        )
    }

    /**
     * 删除清单规整（**纯函数**，唯一真源 Rust `patchinfo.parse_deletes`）：
     * 去空白行、去 `#` 注释、去 `./` 前缀与尾部 `/`、按序去重。
     * 不在这里做越界判定——那是 [deletePath] 的职责（它拿得到 rootDir）。
     */
    fun parseDeletes(lines: List<String>): List<String> {
        val out = CoreNative.op("patchinfo.parse_deletes", lines.joinToString("\n"))
            ?: throw IllegalStateException("Rust patchinfo.parse_deletes 不可用")
        return if (out.isEmpty()) emptyList() else out.split('\n')
    }

    /**
     * 从补丁包里读第一个成员当元数据。读不到/不是本协议的成员/文件不是 tar 家族 ⇒ null。
     * 只读第一个成员就返回（补丁很大，不能整包过一遍）。
     */
    fun readPatchInfo(patchFile: File): PatchInfo? = try {
        val text = CoreNative.readFirstTarMember(patchFile, PATCH_INFO_NAME) ?: return null
        parsePatchInfo(text)
    } catch (t: Throwable) {
        Log.w(TAG, "读取补丁元数据失败: ${patchFile.name}", t)
        null
    }

    /** 本地已装 env 与补丁基线是否匹配（不匹配 ⇒ 只能全量）。 */
    fun canApply(context: Context, patch: PatchRef): Boolean =
        canApplyTo(RootfsMarker.installedEnv(context), patch)

    /** [canApply] 的纯函数内核（唯一真源 Rust `rootfsdelta.can_apply`；Rust 不可用返回 false）。 */
    fun canApplyTo(installedEnv: String?, patch: PatchRef): Boolean =
        CoreNative.op("rootfsdelta.can_apply", installedEnv, patch.from) == "1"

    /**
     * 生产编排：从验签索引尝试增量更新。
     *
     * 返回 true = 增量已成功落位（新树就绪、旧树已交后台清理、补丁缓存已清）；
     * 返回 false = 不适合增量或任何一步失败（已有日志、临时目录已清），调用方应走全量安装。
     * 绝不抛出失败给调用方——增量是加速路径，全量才是兜底。
     */
    fun tryUpdateFromIndex(
        context: Context,
        index: RootfsIndex,
        onStatus: (text: String, percent: Int) -> Unit = { _, _ -> },
        onEntry: (String) -> Unit = {},
    ): Boolean {
        val patch = index.patch ?: return false
        if (!canApply(context, patch)) {
            Log.i(TAG, "已装环境不匹配补丁基线（installed=${RootfsMarker.installedEnv(context) ?: "-"}, from=${patch.from}），走全量")
            return false
        }
        val patchFile = RootfsCache.deltaFor(context, patch.url)
        return try {
            val alreadyCached = patchFile.isFile &&
                runCatching { RootfsDownloader.verifySha256(patchFile, patch.sha256) }.isSuccess
            if (!alreadyCached) {
                val mb = if (patch.size > 0) patch.size / (1024 * 1024) else 0
                onStatus(if (mb > 0) "下载增量补丁（约 ${mb} MB）…" else "下载增量补丁…", -1)
                var lastPercent = -1L
                RootfsDownloader.download(
                    urls = RootfsDownloader.withMirrorFallback(patch.url),
                    dest = patchFile,
                    shaUrls = emptyList(),
                ) { done, total ->
                    if (total > 0) {
                        val percent = (done * 100 / total).coerceIn(0, 100)
                        if (percent != lastPercent) {
                            lastPercent = percent
                            onStatus(
                                "下载增量补丁 $percent%（${done / (1024 * 1024)}/${total / (1024 * 1024)} MB）",
                                percent.toInt(),
                            )
                        }
                    }
                }
            } else {
                onStatus("检测到已下载的完整增量补丁，跳过下载", -1)
            }
            RootfsDownloader.verifySha256(patchFile, patch.sha256)
            val info = readPatchInfo(patchFile)
                ?: throw IllegalStateException("补丁元数据缺失或损坏")
            if (!info.base.equals(patch.from, ignoreCase = true)) {
                throw BaseMismatch("补丁元数据基线 ${info.base} 与索引 from=${patch.from} 不一致")
            }
            val indexEnv = index.env?.trim()?.lowercase()
            if (!indexEnv.isNullOrEmpty() && !info.new.equals(indexEnv, ignoreCase = true)) {
                throw IllegalStateException("补丁目标版本 ${info.new} 与索引 env=$indexEnv 不一致")
            }
            onStatus("开始应用增量补丁（${info.base} → ${info.new}）…", -1)
            apply(
                context,
                patchFile,
                info,
                onEntry,
                expectedSha256 = patch.sha256,
                newDistro = index.distro,
                expectedNewEnv = index.env,
            )
            RootfsCache.cleanupDelta(context, patchFile)
            Log.i(TAG, "增量更新成功：${info.base} → ${info.new}")
            true
        } catch (t: Throwable) {
            Log.w(TAG, "增量更新失败，将回退全量：${t.message}", t)
            runCatching { com.example.zhengdao.core.RunLog.log("增量更新失败，回退全量：${t.message}") }
            runCatching { RootfsCache.cleanupDelta(context, patchFile) }
            false
        }
    }

    /**
     * 公开入口：按真实目录（`<filesDir>/rootfs`、`<filesDir>/rootfs.tmp`）应用补丁。
     * 失败抛异常 ⇒ 调用方回退全量。
     *
     * 安装锁由 Rust `runtime.rootfs_apply_delta` 内部获取；这里只用
     * [RootfsInstaller.withUiInstallMirror] 镜像 UI 状态，避免重复占用同一把 Gate。
     *
     * @param expectedSha256 索引给出的补丁包 sha256（非 null 时由 Rust 对账；对不上硬失败）
     * @param expectedNewEnv 索引给出的目标 env（非 null 时 Rust 同时核对补丁元数据 `new=`）
     */
    fun apply(
        context: Context,
        patchFile: File,
        info: PatchInfo,
        onEntry: (String) -> Unit = {},
        expectedSha256: String? = null,
        newDistro: String? = null,
        expectedNewEnv: String? = null,
    ) = RootfsInstaller.withUiInstallMirror("增量更新") {
        val rootfsDir = File(context.filesDir, "rootfs")
        val tmpDir = File(context.filesDir, RootfsInstaller.TMP_NAME)
        applyTo(
            rootfsDir,
            tmpDir,
            patchFile,
            info,
            onEntry,
            expectedSha256,
            newDistro,
            expectedNewEnv,
        )
    }

    /**
     * 可单测/可仪器测试的内核：全部参数都是 [File]，不碰 Android Context。
     *
     * T13 阶段 3c 起本函数只组装行载荷并调用 Rust `runtime.rootfs_apply_delta`：
     * 基线预检、补丁元数据核对、清 tmp/克隆、解包（跳过元数据 + 流式 SHA 对账）、
     * 删除清单、写标记、原子换树与失败清理全部在 Rust 状态机内完成，且 Rust 自己
     * 获取进程级安装锁（与全量安装 / prepare_launch 共用 Gate）。
     *
     * @param tmpDir 待替换的临时树目录（基线/元数据校验失败时保持原样；进入执行阶段后由 Rust 清理）
     * @param expectedSha256 补丁包应有的 sha256（交给 Rust 对账；null = 只算不校验）
     * @param expectedNewEnv 索引目标 env（交给 Rust 再次核对；null 时按 [PatchInfo.new] 核对）
     */
    internal fun applyTo(
        rootfsDir: File,
        tmpDir: File,
        patchFile: File,
        info: PatchInfo,
        onEntry: (String) -> Unit = {},
        expectedSha256: String? = null,
        newDistro: String? = null,
        expectedNewEnv: String? = null,
    ) {
        if (!CoreNative.isRustAvailable()) {
            throw RootfsInstaller.InstallFailed(
                "Rust 运行时不可用（libzd_jni.so 加载失败），本次增量更新未执行（fail-closed）"
            )
        }
        val payload = listOf(
            RootfsRuntimeCodec.hex(rootfsDir.absolutePath),
            RootfsRuntimeCodec.hex(tmpDir.absolutePath),
            RootfsRuntimeCodec.hex(patchFile.absolutePath),
            RootfsRuntimeCodec.optHex(expectedSha256),
            RootfsRuntimeCodec.optHex(newDistro?.trim()?.takeIf { it.isNotEmpty() }),
            RootfsRuntimeCodec.optHex(info.base),
            RootfsRuntimeCodec.optHex(
                expectedNewEnv?.trim()?.takeIf { it.isNotEmpty() } ?: info.new
            ),
            RootfsRuntimeCodec.optHex(RootfsMarker.nowIso()),
        ).joinToString("\n")
        InstallPulse.start()
        val res = try {
            CoreNative.opResult("runtime.rootfs_apply_delta", payload)
        } finally {
            InstallPulse.stop()
        }
        if (!res.ok) {
            throw RootfsInstaller.InstallFailed(
                res.error ?: "Rust 增量状态机无返回（fail-closed）"
            )
        }
        val fields = parseFields(res.value)
        if (fields["status"] != "ok") {
            val kind = fields["failureKind"] ?: ""
            val msg = fields.hexOf("message")
            when (kind) {
                "base_mismatch" -> throw BaseMismatch(msg)
                "delete" -> throw IllegalArgumentException(msg)
                "extract_refused" -> throw RootfsInstaller.InstallFailed(
                    RootfsInstaller.refuseFallback(fields.hexOf("why"))
                )
                "busy", "prepare", "extract_empty", "extract_sha", "swap" ->
                    throw RootfsInstaller.InstallFailed(msg)
                "patchinfo", "patch_target", "clone", "marker" ->
                    throw IllegalStateException(msg)
                else -> throw RootfsInstaller.InstallFailed(
                    msg.ifEmpty { "增量更新失败（failureKind=$kind）" }
                )
            }
        }
        // 旧树后台清理（第六十五批 #3）：更新先返回，1–2GB 删除交后台；失败留给下次启动清扫。
        fields.optHexOf("oldTree")?.let { path ->
            runCatching {
                OldTreeCleaner.submitDelete(OldTreeCleaner.park(File(path)))
            }.onFailure { Log.w(TAG, "旧树后台清理派发失败（不影响更新）：${it.message}") }
        }
        if (fields["restoredPrevious"] == "1") {
            Log.w(TAG, "发现上次替换留下的旧环境，已复原：${rootfsDir.path}")
        }
        if (fields["oldDeleteFailed"] == "1") {
            Log.w(
                TAG,
                "旧环境目录删不掉（不影响使用，下次启动会再试）：" +
                    "${rootfsDir.parentFile?.resolve(RootfsInstaller.OLD_NAME)?.path}"
            )
        }
        val from = fields.hexOf("base").ifEmpty { info.base }
        val to = fields.hexOf("newEnv").ifEmpty { info.new }
        Log.i(TAG, "增量更新完成：$from → $to")
    }

    // ── 阶段 3c：Rust `runtime.rootfs_apply_delta` 行载荷解析（薄编解码，不含策略） ──

    private fun parseFields(raw: String): Map<String, String> =
        raw.lineSequence()
            .mapNotNull { line ->
                val i = line.indexOf('=')
                if (i <= 0) null else line.substring(0, i) to line.substring(i + 1)
            }
            .toMap()

    private fun Map<String, String>.hexOf(key: String): String =
        RootfsRuntimeCodec.unhex(this[key] ?: "")

    private fun Map<String, String>.optHexOf(key: String): String? {
        val raw = this[key] ?: return null
        return if (raw == "-") null else RootfsRuntimeCodec.unhex(raw)
    }

    /**
     * 目录树整体复制：
     * - 软链重建软链（不跟随）；
     * - 普通文件优先 `Files.createLink` 硬链接（同 inode 省一次 GB 级拷贝），失败退流复制；
     * - 目录权限在内容写完后再设（否则只读目录会挡住写入）；
     * - FIFO/设备节点跳过（与解包逻辑一致：proot 方案下不需要真实创建）。
     *
     * 注意：硬链接与旧树共享 inode，因此**后续任何写入都必须先 delete 目标**（见
     * `RootfsInstaller.extractEntry`），否则会改到正在被 proot 使用的旧环境。
     */
    internal fun cloneTree(src: File, dst: File) {
        CoreNative.op("fs.clone_tree", src.absolutePath, dst.absolutePath)
            ?: throw IllegalStateException("Rust fs.clone_tree 不可用（libzd_jni.so 加载失败）")
    }

    /**
     * 递归删除 `rootDir` 下的相对路径。
     *
     * 安全性：**只接受落在 rootDir 内的普通相对路径**（`../x`、`/abs`、`a/../../b`、
     * 含空段或 `.` 段、Windows 盘符一律拒绝）——校验与删除唯一真源在 Rust `fs.delete_relative`；
     * Rust 不可用或校验/删除失败一律抛 [IllegalArgumentException]，绝不做 Kotlin 侧容错删除。
     */
    fun deletePath(rootDir: File, rel: String) {
        CoreNative.op("fs.delete_relative", rootDir.absolutePath, rel)
            ?: throw IllegalArgumentException("删除路径非法或删除失败: $rel")
    }
}
