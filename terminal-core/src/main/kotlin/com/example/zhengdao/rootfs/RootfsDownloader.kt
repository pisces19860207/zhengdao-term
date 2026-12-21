// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
//
// 依据的公开标准：HTTP/1.1 Range 请求与 206 Partial Content（RFC 9110）、
// FIPS 180-4 SHA-256。
package com.example.zhengdao.rootfs

import android.util.Log
import com.example.zhengdao.rust.CoreNative
import java.io.File
import java.io.IOException
import java.util.concurrent.atomic.AtomicReference

/**
 * RootFS 下载器的 Kotlin 薄壳（P5 第 24 项起全部网络/续传/分片/校验策略在 Rust `core::http`）。
 *
 * 保留原有公开签名（调用点零改动）：
 * - [download]：多源重试/退避/慢速换源/`.part` 续传/≥16MiB 四片并行/416 清理/SHA256 校验；
 * - [fetchBytes]/[fetchText]：小文件 GET（4MiB 流式上限）；
 * - [sha256Of]/[verifySha256]：走 Rust 核心（不再有平台回退）；
 * - [withMirrorFallback]/[withObjectStorage]：纯策略走 Rust `rootfs.*` op。
 *
 * Rust 不可用一律明确失败（fail-closed），不保留 Kotlin/OkHttp 备用 HTTP 实现。
 * 全部为阻塞式 IO，调用方自备工作线程。
 */
object RootfsDownloader {

    private const val TAG = "RootfsDownloader"
    private const val MAX_SMALL_FILE_BYTES = 4 * 1024 * 1024
    private const val SMALL_FILE_TIMEOUT_MS = 60_000

    /** 第 [retryIndex] 次重试前的退避毫秒数（Rust `http.backoff_delay_ms`）。 */
    fun backoffDelayMs(retryIndex: Int): Long =
        CoreNative.op("http.backoff_delay_ms", retryIndex.toString())?.toLongOrNull()
            ?: throw IllegalStateException("Rust http.backoff_delay_ms 不可用")

    class DownloadFailed(message: String) : IOException(message)

    /** 下载内容与校验值不符（多为发布资产在下载途中被更新）——残件作废、重取校验值、从头再来。 */
    class ShaMismatch(message: String) : IOException(message)

    /** 传输过慢/卡死（不是错误，是"该换源了"）；实际换源由 Rust 下载循环处理。 */
    internal class SlowTransfer(message: String) : IOException(message)

    /** 慢速看护（纯策略在 Rust `http.speed_abort`，参数与阈值保持一致）。 */
    object SpeedGuard {
        const val MIN_BYTES_PER_SEC = 192L * 1024
        const val GRACE_MS = 15_000L

        fun shouldAbort(
            elapsedMs: Long,
            transferredBytes: Long,
            hasFallback: Boolean,
            minBps: Long = MIN_BYTES_PER_SEC,
            graceMs: Long = GRACE_MS,
        ): Boolean {
            val rust = CoreNative.op(
                "http.speed_abort",
                elapsedMs.toString(),
                transferredBytes.toString(),
                if (hasFallback) "1" else "0",
                "$minBps,$graceMs",
            ) ?: throw IllegalStateException("Rust http.speed_abort 不可用")
            return rust == "1"
        }
    }

    /** 退后台/内存看护：清空 Rust HTTP 客户端的空闲 keep-alive 连接。 */
    fun releaseIdleResources() {
        try {
            CoreNative.httpReleaseIdle()
        } catch (t: Throwable) {
            Log.d(TAG, "Rust HTTP 空闲连接释放失败（best-effort，忽略）", t)
        }
    }

    /** 给 github.com 直链补镜像候选（主源首位；策略唯一真源在 Rust + [GithubMirror]）。 */
    fun withMirrorFallback(url: String): List<String> = GithubMirror.candidates(url)

    /** 对象存储镜像变换（仅试验/单测用途，默认源列表不接入；策略在 Rust）。 */
    fun withObjectStorage(url: String, objectStoreBase: String): List<String> {
        val transformed = CoreNative.op("rootfs.object_storage_url", url, objectStoreBase)
            ?: throw IllegalStateException("Rust rootfs.object_storage_url 不可用")
        return if (transformed.isEmpty()) listOf(url) else listOf(transformed, url)
    }

    /**
     * 依次尝试所有 URL，把文件下载到 dest（Rust 内先写 `.part`/分片，完成后改名并校验）。
     *
     * @param shaUrls 校验值边车的候选源（空 = 下载器不校验，由调用方校验）。
     * @return 本次校验通过的 SHA256（未提供校验值时为 null）。
     */
    fun download(
        urls: List<String>,
        dest: File,
        shaUrls: List<String> = emptyList(),
        onProgress: (doneBytes: Long, totalBytes: Long) -> Unit,
    ): String? {
        if (urls.isEmpty()) throw DownloadFailed("没有可用的下载地址")
        val token = "zd-dl-${System.nanoTime()}"
        val payload = listOf(
            RootfsRuntimeCodec.hex(dest.absolutePath),
            RootfsRuntimeCodec.hex(urls.joinToString("\n")),
            RootfsRuntimeCodec.optHex(shaUrls.takeIf { it.isNotEmpty() }?.joinToString("\n")),
            RootfsRuntimeCodec.optHex(CoreNative.DYNAMIC_PROXY),
            RootfsRuntimeCodec.hex(token),
        ).joinToString("\n")
        // T13 阶段 3d：多源/镜像/续传/分片/退避/慢速换源/取消/SHA 校验全部在 Rust
        // `runtime.rootfs_ensure_archive`；Kotlin 仅按 200ms 间隔轮询 Rust 进度快照做 UI 回调。
        val res = runWithRustProgress(dest, onProgress) {
            CoreNative.opResult("runtime.rootfs_ensure_archive", payload)
        }
        if (!res.ok) {
            throw DownloadFailed(res.error ?: "Rust 下载状态机无返回（fail-closed）")
        }
        val fields = parseFields(res.value)
        fields.optHexOf("logs")?.lineSequence()?.forEach { line ->
            if (line.isNotBlank()) Log.w(TAG, line)
        }
        if (fields["status"] != "ok") {
            val kind = fields["failureKind"] ?: ""
            val msg = fields.hexOf("message")
            when (kind) {
                "sha_mismatch" -> throw ShaMismatch(msg.ifEmpty { "SHA256 校验失败" })
                "cancelled" -> throw DownloadFailed("下载已取消")
                "slow_transfer" -> throw SlowTransfer(msg.ifEmpty { "传输过慢，全部候选源已尝试" })
                else -> throw DownloadFailed(msg.ifEmpty { "全部下载通道失败[$kind]" })
            }
        }
        if (fields["verified"] != "1") return null
        return fields.optHexOf("sha256")
    }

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

    /** 小文件原始字节（验签必须走这条；Rust 不可用/失败返 null）。 */
    fun fetchBytes(url: String): ByteArray? {
        val bytes = CoreNative.httpFetch(
            url,
            MAX_SMALL_FILE_BYTES,
            CoreNative.DYNAMIC_PROXY,
            SMALL_FILE_TIMEOUT_MS,
        )
        if (bytes == null) Log.w(TAG, "抓取字节失败：$url")
        return bytes?.takeIf { it.isNotEmpty() }
    }

    /** 小文本文件；验签类调用必须传 trimEnds=false（签名覆盖全部字节）。 */
    fun fetchText(url: String, trimEnds: Boolean = true): String? =
        fetchBytes(url)?.toString(Charsets.UTF_8)?.let { text ->
            if (trimEnds) text.trim() else text
        }?.takeIf { it.isNotEmpty() }

    /** 在 Rust 阻塞下载期间轮询 Rust 进度快照回调 UI，结束后做一次收尾回调。 */
    private fun runWithRustProgress(
        dest: File,
        onProgress: (doneBytes: Long, totalBytes: Long) -> Unit,
        block: () -> CoreNative.OpResult,
    ): CoreNative.OpResult {
        val resultRef = AtomicReference<CoreNative.OpResult?>()
        val worker = Thread({
            val r = runCatching { block() }.getOrElse { e ->
                CoreNative.OpResult(false, "", e.message ?: e.javaClass.simpleName)
            }
            resultRef.set(r)
        }, "zd-rootfs-ensure-archive").apply { isDaemon = true; start() }

        var lastDone = -1L
        var lastTotal = -1L
        while (worker.isAlive) {
            val (done, total) = readProgress(dest)
            if (done != lastDone || total != lastTotal) {
                onProgress(done, total)
                lastDone = done
                lastTotal = total
            }
            worker.join(200)
        }
        worker.join()
        val (done, total) = readProgress(dest)
        onProgress(done, total)
        return resultRef.get()
            ?: CoreNative.OpResult(false, "", "下载线程无结果")
    }

    /**
     * 读分片总长标记（`.part.total`）；**允许文件在检查与读取之间被 Rust 删掉**。
     *
     * Rust 下载成功后先删标记、再把 `.part` 改名成正式归档；进度轮询线程如果刚好在
     * 两步之间 `isFile == true` 后 `readText()`，旧实现会抛 FileNotFoundException
     * 把已经成功的下载误报成安装失败（真机 2026-12-20 镜像下载 100% 后复现）。
     * 标记只是进度展示，任何读取失败都退化成“未知总长”(-1)，不影响下载结果。
     *
     * T13 阶段 3d 起生产进度读取改由 Rust `runtime.rootfs_archive_progress` 统一计算；
     * 此函数保留为兼容旧单测的纯读辅助（不参与生产下载编排）。
     */
    internal fun readMarkerTotal(file: File, readText: (File) -> String = { it.readText() }): Long {
        if (!file.isFile) return -1L
        return runCatching { readText(file).trim().toLongOrNull() ?: -1L }.getOrDefault(-1L)
    }

    /** Rust 侧计算下载进度，Kotlin 只解析 `done\ntotal` 展示，不在本地扫分片。 */
    private fun readProgress(dest: File): Pair<Long, Long> {
        val raw = CoreNative.op("runtime.rootfs_archive_progress", dest.absolutePath)
            ?: return 0L to -1L
        val lines = raw.split('\n')
        val done = lines.getOrNull(0)?.trim()?.toLongOrNull() ?: 0L
        val total = lines.getOrNull(1)?.trim()?.toLongOrNull() ?: -1L
        return done to total
    }

    /** 流式计算文件 SHA-256（Rust；不可用/失败直接抛异常，无平台回退）。 */
    fun sha256Of(file: File): String {
        val rust = CoreNative.sha256File(file)
            ?: throw IllegalStateException("Rust SHA256 不可用（libzd_jni.so 加载失败或读盘失败）")
        Log.i(TAG, "sha256Of 走 Rust 核心：${file.name}")
        return rust
    }

    /** 流式计算文件 SHA-256 并与期望值比对（不区分大小写）。 */
    fun verifySha256(file: File, expected: String) {
        val actual = sha256Of(file)
        if (!actual.equals(expected, ignoreCase = true)) {
            throw ShaMismatch("SHA256 校验失败：actual=$actual expected=$expected")
        }
    }
}