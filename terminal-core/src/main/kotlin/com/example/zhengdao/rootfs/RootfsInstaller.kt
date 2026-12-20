// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开标准与官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.rootfs

import android.content.Context
import android.util.Log
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import com.example.zhengdao.rust.CoreNative
import java.io.File
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean

/**
 * RootFS 解包安装器（设计文档 §6/§8）。
 *
 * 2026-12 起**全部落盘内核已 Rust 化**（`rust/core` 的 extract + install 模块）：
 * - 解包（tar/gzip/zstd + sha256 对账 + 防穿越 + 软/硬链）→ `CoreNative.extract`
 * - 写完成标记 `.zhengdao-rootfs-ok` → `CoreNative.writeMarker`
 * - 原子替换 `rootfs.tmp → rootfs`（旧树让位/回滚）→ `CoreNative.swap`
 * - 根外 sha 副本 `.zhengdao-last-archive-sha256` → `CoreNative.writeLastArchiveSha`
 * - 启动残局清理（tmp / rootfs.old 复原）→ `CoreNative.cleanupPartial`
 * - 读补丁首成员（增量元数据）→ `CoreNative.readFirstTarMember`
 *
 * 旧 Java tar 解包兜底已**彻底删除**（连同 commons-compress / commons-lang3 依赖）：
 * Rust 不可用或流水线失败一律明确失败并留下 [FALLBACK_REFUSED] 证据。
 * 本对象只剩进程级锁、空间预检、安装追踪与用户文案。
 */
object RootfsInstaller {

    private const val TAG = "RootfsInstaller"

    /** 临时解包目录名。增量更新（[RootfsDelta]）复用同一个目录名，故对包内可见。 */
    const val TMP_NAME = "rootfs.tmp"

    /** 旧环境让位目录名（#11 / E-078）：替换时先把 `rootfs` 改名到这里，新树就位成功后再删。 */
    const val OLD_NAME = "rootfs.old"

    /** 全量安装后的 distro 标记（老行为原样保留：标记内容里的发行版串一直是它）。 */
    private const val DEFAULT_DISTRO = "debian-13.8"

    private const val REQUIRED_FREE_BYTES = 2_500_000_000L // 落盘约 1.5–2GB + 余量

    /** Rust 核心完整性失败的文案标记（`ExtractError::ShaMismatch`）。 */
    private const val SHA_MISMATCH_MARK = "SHA256 不匹配"

    /** Rust 核心「这份归档一条都没解出来」的文案标记（`ExtractError::EmptyArchive`）。 */
    private const val EMPTY_ARCHIVE_MARK = "归档不含任何条目"

    /**
     * T1（2026-10-28）：**拒绝静默回退**的日志标记。
     * logcat 与 RunLog 各留一行带这个标记的证据（release 包里 RunLog 不镜像进 logcat）。
     */
    const val FALLBACK_REFUSED = "FALLBACK_REFUSED"

    class InstallFailed(message: String) : IOException(message)

    /**
     * 「解包前该不该再自己整包哈希一遍」——纯函数，JVM 单测钉住（T1 P1）。
     *
     * Rust 可用 ⇒ 不该：`CoreNative.extract` 的第一步就是对整包做流式 sha256 并与
     * `expectedSha256` 对账；信任锚落在恰好被解压的那些字节上。
     * Rust 不可用 ⇒ 该：那条路上没有第二道完整性关（不过安装主路会直接失败）。
     */
    fun needsPreExtractVerify(rustAvailable: Boolean): Boolean = !rustAvailable

    /**
     * 「拒绝回退」时给用户看的那句话（纯函数，JVM 单测钉住措辞）。
     */
    fun fallbackRefusedMessage(why: String, hint: String = "重进 App 可再试"): String =
        "环境解包失败（$why）：已拒绝回退慢速 Java 解包路径，本次安装未生效（$hint）"

    // ── 进程级安装锁（#11 / E-078）───────────────────────────────────────────

    private val lock = AtomicBoolean(false)

    private val _installing = mutableStateOf(false)

    /** Compose 可读的进行中状态（设置页 / 终端页据此禁用按钮）。 */
    val installing: State<Boolean> get() = _installing

    /** 非 Compose 调用方（后台线程、`ui/InstallFlow`）用。 */
    fun isInstalling(): Boolean = lock.get()

    /**
     * 进程级互斥：重入直接抛 [InstallFailed]（拒绝，不排队）。
     * T13 阶段 2 起真正的互斥状态在 Rust RuntimeState（与 `runtime.prepare_launch` 共用），
     * Kotlin 的 [lock] / [_installing] 只做 UI 状态镜像。
     */
    fun <T> withInstallLock(what: String, block: () -> T): T {
        val began = CoreNative.op("runtime.install_begin")
            ?: throw InstallFailed("Rust 安装锁不可用，本次「$what」未执行（fail-closed）")
        if (began != "1") {
            throw InstallFailed("已有安装/更新任务在跑，本次「$what」未执行（等它结束后再试）")
        }
        lock.set(true)
        _installing.value = true
        try {
            return block()
        } finally {
            _installing.value = false
            lock.set(false)
            CoreNative.op("runtime.install_end")
        }
    }

    /** 存储预检（Rust `statvfs`，阈值与文案唯一真源在 `runtime_install.rs`）。 */
    fun ensureFreeSpace(context: Context, archiveBytes: Long) {
        val res = CoreNative.opResult(
            "runtime.rootfs_ensure_free_space",
            context.filesDir.absolutePath,
            archiveBytes.coerceAtLeast(0L).toString(),
        )
        if (!res.ok) throw InstallFailed(res.error ?: "存储空间预检失败（Rust 核心无返回）")
    }

    /** 增量更新的存储预检（加固-4）；树大小量不出来传 0 退回常量口径。 */
    fun ensureFreeSpaceForDelta(context: Context, patchBytes: Long, treeBytes: Long) {
        val extra = (treeBytes - REQUIRED_FREE_BYTES).coerceAtLeast(0L)
        ensureFreeSpace(context, patchBytes + extra)
    }

    /**
     * 启动时清理上次中断的残局（只动 tmp 与替换备份，不碰现有 rootfs 与 home）。
     * Rust 负责删 tmp / 删或复原 `rootfs.old`；Kotlin 负责锁、后台垃圾目录清扫与日志。
     */
    fun cleanupPartial(context: Context) {
        if (!lock.compareAndSet(false, true)) {
            Log.w(TAG, "安装进行中，跳过残局清理（下次启动再试）")
            return
        }
        try {
            _installing.value = true
            if (!isRustAvailableSafe()) {
                Log.w(TAG, "Rust 核心不可用，跳过残局清理（下次启动再试）")
                return
            }
            val res = com.example.zhengdao.rust.CoreNative.cleanupPartial(context.filesDir)
            if (res.restoredPrevious) {
                Log.w(TAG, "上次替换中断，已从 $OLD_NAME 复原环境：${File(context.filesDir, "rootfs").path}")
            }
            val swept = OldTreeCleaner.sweep(context.filesDir)
            if (swept > 0) Log.w(TAG, "已清理 $swept 个旧树垃圾目录")
        } catch (t: Throwable) {
            Log.w(TAG, "清理残局失败（忽略）", t)
        } finally {
            _installing.value = false
            lock.set(false)
        }
    }

    private fun isRustAvailableSafe(): Boolean =
        runCatching { com.example.zhengdao.rust.CoreNative.isRustAvailable() }.getOrDefault(false)

    /**
     * 决定全量安装后要不要把索引的 env 写进标记 —— **信任锚**。
     * 只有"实际校验通过的 sha256" == "索引里的 sha256" 时才认索引的 env。
     */
    fun envForMarker(indexEnv: String?, indexSha256: String?, actualSha256: String?): String? {
        if (indexEnv.isNullOrBlank() || indexSha256.isNullOrBlank() || actualSha256.isNullOrBlank()) return null
        return if (indexSha256.trim().equals(actualSha256.trim(), ignoreCase = true)) indexEnv.trim().lowercase() else null
    }

    /**
     * 「重装同一份包」时该不该把已有的 env 写回：标记里的 archive-sha256 与本次包的 sha 相等才写回。
     */
    fun envForReinstall(rootfsDir: File, archiveSha256: String?): String? {
        val sha = archiveSha256?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        val recorded = RootfsMarker.installedArchiveSha256(rootfsDir) ?: return null
        if (!recorded.equals(sha, ignoreCase = true)) return null
        return RootfsMarker.installedEnv(rootfsDir)
    }

    /** 用 Rust 回报的实际 sha256 延迟解析 env；缺席/异常一律 null（照装但不写 env）。 */
    fun envForActualSha(
        resolveEnv: ((actualSha256: String) -> String?)?,
        actualSha256: String?,
    ): String? {
        if (resolveEnv == null) return null
        val sha = actualSha256?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        return runCatching { resolveEnv(sha) }.getOrNull()
    }

    /**
     * 解压归档并安装（参数顺序同旧实现：env 在 onEntry 之前，尾随 lambda 绑定 onEntry）。
     *
     * T13 阶段 3a 起真正的安装锁在 Rust `runtime.rootfs_install_local` 内获取（与
     * `runtime.prepare_launch` 共用进程级 Gate）；Kotlin 的 [lock]/[_installing] 只做 UI 镜像。
     */
    fun install(
        context: Context,
        archive: File,
        env: String? = null,
        archiveSha256: String? = null,
        trace: InstallTrace = InstallTrace(),
        resolveEnv: ((actualSha256: String) -> String?)? = null,
        onEntry: (String) -> Unit,
    ) {
        if (!lock.compareAndSet(false, true)) {
            throw InstallFailed("已有安装/更新任务在跑，本次「安装环境」未执行（等它结束后再试）")
        }
        _installing.value = true
        try {
            val files = context.filesDir
            installInto(
                rootfsDir = File(files, "rootfs"),
                tmpDir = File(files, TMP_NAME),
                archive = archive,
                env = env,
                archiveSha256 = archiveSha256,
                // 空间预检已由 Rust 状态机在 PREPARE 阶段做；此回调只保留给单测注入前置失败。
                ensureSpace = {},
                trace = trace,
                resolveEnv = resolveEnv,
                onEntry = onEntry,
            )
        } finally {
            _installing.value = false
            lock.set(false)
        }
    }

    /**
     * [install] 的内核（与 Context 解耦，只吃目录 `File` ⇒ JVM 单测能直接注入失败）。
     *
     * T13 阶段 3a：整条落盘状态机在 Rust `runtime.rootfs_install_local` 内完成
     * （安装锁 → 残局清理 → statvfs 空间预检 → 建临时树 → 解包+流式 SHA → 写标记 →
     * 原子换树 → 根外 sha 副本）；Kotlin 只把返回的结构化阶段读数映射到 [InstallTrace]，
     * 并按既有文案记日志。旧树后台清理（[OldTreeCleaner]）仍由 Kotlin 调度。
     */
    fun installInto(
        rootfsDir: File,
        tmpDir: File,
        archive: File,
        env: String?,
        archiveSha256: String?,
        ensureSpace: () -> Unit = {},
        trace: InstallTrace = InstallTrace(),
        resolveEnv: ((actualSha256: String) -> String?)? = null,
        onEntry: (String) -> Unit,
    ) {
        trace.archiveBytes = archive.length()
        if (!CoreNative.isRustAvailable()) {
            val msg = refuseFallback(
                why = "解包组件未加载：libzd_jni.so 不可用",
                hint = "重装 App 后再试",
            )
            trace.log(false, InstallTrace.Stage.EXTRACT, msg)
            runCatching { tmpDir.deleteRecursively() }
            throw InstallFailed(msg)
        }
        try {
            ensureSpace()
        } catch (t: Throwable) {
            val failedAt = InstallTrace.Stage.PREPARE
            trace.record(failedAt, 0L)
            trace.log(false, failedAt, t.message ?: t.javaClass.simpleName)
            runCatching { tmpDir.deleteRecursively() }
            throw t
        }

        val payload = listOf(
            RootfsRuntimeCodec.hex(rootfsDir.absolutePath),
            RootfsRuntimeCodec.hex(tmpDir.absolutePath),
            RootfsRuntimeCodec.hex(archive.absolutePath),
            RootfsRuntimeCodec.optHex(archiveSha256),
            RootfsRuntimeCodec.optHex(env),
            // 旧 API 的 resolveEnv 唯一生产调用方是「重装沿用旧标记 env」；
            // 其语义已等价收进 Rust（reinstall_env=1），无需在持锁时回调 JVM。
            if (resolveEnv != null) "1" else "0",
        ).joinToString("\n")
        // 进度脉冲：Rust 状态机解包阶段经 JNI 进度桥回调 ZdJni.onProgress → InstallPulse。
        // 与旧 extractArchive 的 start/stop 口径一致（进度只在解包期间产生）。
        InstallPulse.start()
        val res = try {
            CoreNative.opResult("runtime.rootfs_install_local", payload)
        } finally {
            InstallPulse.stop()
        }
        if (!res.ok) {
            val msg = res.error ?: "Rust 安装状态机无返回（fail-closed）"
            trace.log(false, null, msg)
            runCatching { tmpDir.deleteRecursively() }
            throw InstallFailed(msg)
        }
        val fields = parseInstallFields(res.value)

        // ── 把 Rust 阶段读数映射到 InstallTrace（计时/日志只在 Kotlin） ──
        val attempted = (fields["attempted"] ?: "").split(',').filter { it.isNotBlank() }
        val extractOk = fields["extractOk"] == "1"
        for (name in attempted) {
            when (name) {
                "prepare" -> trace.record(InstallTrace.Stage.PREPARE, fields.longOf("prepareMs"))
                "extract" -> trace.record(
                    InstallTrace.Stage.EXTRACT,
                    fields.longOf("extractMs"),
                    if (extractOk) "Rust，含整包对账" else "",
                )
                "marker" -> trace.record(InstallTrace.Stage.MARKER, fields.longOf("markerMs"))
                "swap" -> trace.record(InstallTrace.Stage.SWAP, fields.longOf("swapMs"))
            }
        }
        if (extractOk) {
            trace.entries = fields.longOf("entries")
            trace.bytesWritten = fields.longOf("bytes")
            trace.actualSha256 = fields["sha256"] ?: ""
            trace.hashPasses += 1
            trace.extractionPath = "Rust"
            Log.i(
                TAG,
                "Rust 解压完成: ${trace.entries} 条目 ${trace.bytesWritten / 1048576}MB " +
                    "sha=${trace.actualSha256.take(12)}",
            )
        }

        if (fields["status"] != "ok") {
            val kind = fields["failureKind"] ?: ""
            val failedAt = stageOf(fields["failedStage"])
            val msg = when (kind) {
                "extract_refused" -> refuseFallback(why = fields.hexOf("why"))
                else -> fields.hexOf("message")
            }
            if (kind != "busy") trace.log(false, failedAt, msg)
            runCatching { tmpDir.deleteRecursively() }
            throw InstallFailed(msg)
        }

        if (fields["restoredPrevious"] == "1") {
            Log.w(TAG, "发现上次替换留下的旧环境，已复原：${rootfsDir.path}")
        }
        if (fields["oldDeleteFailed"] == "1") {
            Log.w(TAG, "旧环境目录删不掉（不影响使用，下次启动会再试）：${rootfsDir.parentFile?.resolve(OLD_NAME)?.path}")
        }
        val oldTree = fields.optHexOf("oldTree")?.let { File(it) }
        if (oldTree != null) {
            // 旧树改名成垃圾名后交后台：安装先返回，"修复完成"不再等 1–2GB 删完
            val t0 = System.nanoTime()
            try {
                val trash = OldTreeCleaner.park(oldTree)
                val ms = ((System.nanoTime() - t0) / 1_000_000L).coerceAtLeast(0L)
                trace.record(InstallTrace.Stage.CLEAN_OLD, ms, "已交后台")
                OldTreeCleaner.submitDelete(trash)
            } catch (t: Throwable) {
                val ms = ((System.nanoTime() - t0) / 1_000_000L).coerceAtLeast(0L)
                trace.record(InstallTrace.Stage.CLEAN_OLD, ms, "派发失败，留给下次启动")
                Log.w(TAG, "旧树后台清理派发失败（不影响安装，下次启动再试）", t)
            }
        }
        trace.log(true)
        when (fields["lastWrite"]) {
            "ok" -> {}
            "skipped" -> Log.w(TAG, "根外副本未写入（不影响安装，只是下次重装少一条兜底校验值）")
            "error" -> Log.w(
                TAG,
                "根外副本写入失败（不影响安装，只是下次重装少一条兜底校验值）：${fields.hexOf("lastError")}",
            )
        }
        Log.i(TAG, "RootFS 安装完成（Rust 路径）：${rootfsDir.path}")
    }

    /**
     * 解包归档——**Rust 唯一路径**：[install] 与 [RootfsDelta] 共用这一条。
     * 补丁包也走这里（带 [skipNames]）。
     *
     * @throws InstallFailed 四种情况：Rust 不可用 / 流水线失败 / 0 条目 / sha 不匹配（均不回退）
     */
    internal fun extractArchive(
        archive: File,
        destDir: File,
        skipNames: Set<String> = emptySet(),
        expectedSha256: String? = null,
        trace: InstallTrace? = null,
        onEntry: (String) -> Unit = {},
    ) {
        InstallPulse.start()
        try {
            if (!com.example.zhengdao.rust.CoreNative.isRustAvailable()) {
                throw InstallFailed(
                    refuseFallback(
                        why = "解包组件未加载：libzd_jni.so 不可用",
                        hint = "重装 App 后再试",
                    ),
                )
            }
            val rust = runCatching {
                val report = com.example.zhengdao.rust.CoreNative.extract(
                    archive.canonicalPath,
                    destDir.canonicalPath,
                    expectedSha256,
                    skipNames.toList(),
                )
                if (report.first <= 0L) {
                    throw InstallFailed("压缩包不含任何条目或格式不受支持（Rust 核心）")
                }
                trace?.let {
                    it.entries = report.first
                    it.bytesWritten = report.second
                    it.actualSha256 = report.third
                    it.hashPasses += 1
                }
                Log.i(TAG, "Rust 解压完成: ${report.first} 条目 ${report.second / 1048576}MB sha=${report.third.take(12)}")
            }
            if (rust.isSuccess) return
            val err = rust.exceptionOrNull()
            if (err is InstallFailed) throw err
            if (err is IllegalStateException && err.message?.contains(EMPTY_ARCHIVE_MARK) == true) {
                throw InstallFailed("压缩包不含任何条目或格式不受支持（Rust 核心）：${err.message}")
            }
            if (err is IllegalStateException && err.message?.contains(SHA_MISMATCH_MARK) == true) {
                throw InstallFailed("安装包完整性校验失败（Rust 核心）：${err.message}")
            }
            throw InstallFailed(
                refuseFallback(
                    why = "Rust 解包流水线失败：${err?.message ?: err?.javaClass?.simpleName ?: "未知原因"}",
                    cause = err,
                ),
            )
        } finally {
            InstallPulse.stop()
        }
    }

    /** 记一条「拒绝回退」的证据（logcat + RunLog），并返回给用户看的那句话。 */
    private fun refuseFallback(
        why: String,
        hint: String = "重进 App 可再试",
        cause: Throwable? = null,
    ): String {
        val text = fallbackRefusedMessage(why, hint)
        Log.e(TAG, "$FALLBACK_REFUSED：$why ⇒ $text", cause)
        runCatching { com.example.zhengdao.core.RunLog.log("$FALLBACK_REFUSED：$why ⇒ $text") }
        return text
    }

    /** 自带锁的原子替换入口（[install] 与 [RootfsDelta] 内部已持锁，走 [swapLocked]）。 */
    fun swapIntoPlace(tmpDir: File, rootfsDir: File) =
        withInstallLock("替换环境") { swapLocked(tmpDir, rootfsDir) }

    /**
     * 替换实现（**调用方必须已持有安装锁**；落盘全在 Rust `install::swap_dirs`）：
     * 旧树让位 → 新树就位（失败回滚）→ 删旧树或交给调用方。
     *
     * @param deferOldTreeCleanup true = 新树就位后不删旧树，作为返回值交给调用方后台删；
     *   false = Rust 内同步删完。
     */
    internal fun swapLocked(
        tmpDir: File,
        rootfsDir: File,
        deferOldTreeCleanup: Boolean = false,
    ): File? {
        val res = try {
            com.example.zhengdao.rust.CoreNative.swap(tmpDir, rootfsDir, deferOldTreeCleanup)
        } catch (e: IllegalStateException) {
            throw InstallFailed(e.message ?: "环境替换失败")
        }
        if (res.restoredPrevious) {
            Log.w(TAG, "发现上次替换留下的旧环境，已复原：${rootfsDir.path}")
        }
        if (res.oldDeleteFailed) {
            Log.w(TAG, "旧环境目录删不掉（不影响使用，下次启动会再试）：${rootfsDir.parentFile?.resolve(OLD_NAME)?.path}")
        }
        return res.oldTree
    }

    // ── 阶段 3a：Rust `runtime.rootfs_install_local` 行载荷解析（薄编解码，不含策略） ──

    private fun parseInstallFields(raw: String): Map<String, String> =
        raw.lineSequence()
            .mapNotNull { line ->
                val i = line.indexOf('=')
                if (i <= 0) null else line.substring(0, i) to line.substring(i + 1)
            }
            .toMap()

    private fun Map<String, String>.longOf(key: String): Long = this[key]?.trim()?.toLongOrNull() ?: 0L

    private fun Map<String, String>.hexOf(key: String): String =
        RootfsRuntimeCodec.unhex(this[key] ?: "")

    private fun Map<String, String>.optHexOf(key: String): String? {
        val raw = this[key] ?: return null
        return if (raw == "-") null else RootfsRuntimeCodec.unhex(raw)
    }

    private fun stageOf(name: String?): InstallTrace.Stage? = when (name) {
        "prepare" -> InstallTrace.Stage.PREPARE
        "extract" -> InstallTrace.Stage.EXTRACT
        "marker" -> InstallTrace.Stage.MARKER
        "swap" -> InstallTrace.Stage.SWAP
        else -> null
    }
}