// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开资料：Oracle JNI 规范、sha2/jni/zstd/tar crate 官方文档。
package com.example.zhengdao.rust

import android.util.Log
import com.example.zhengdao.zdjni.ZdJni

/**
 * Rust Core 的 Kotlin 门面（依赖方向：Kotlin 门面 → 统一桥 `com.example.zhengdao.zdjni.ZdJni`）。
 *
 * 2026-12 起全部原生 JNI 出口统一收口为单一 `libzd_jni.so`（crate `rust/zdjni`）——
 * `rust/core` / `rust/vt` / `rust/pty` / `rust/probe` 均为纯 `rlib` 静态编入，
 * Kotlin 侧只有 `ZdJni` 一个 `System.loadLibrary("zd_jni")`；本类只做参数整理与 JSON 解析。
 *
 * Rust 侧：`rust/zdjni/src/core_api.rs`（JNI 出口）+ `rust/core`（sha256/extract/install/kb 等纯逻辑）。
 *
 * 回退纪律（规范 #2）：本类只做桥接与可用性判定，任何失败都由调用方回退平台实现——
 * - sha256：native 不可用或返回 null → `java.security.MessageDigest`
 * - ed25519：native 不可用 → Kotlin 版验签（见 `AgentManifest`）
 * - extract / install：native 不可用或流水线失败 → 抛 IllegalStateException，由
 *   `RootfsInstaller` 明确判失败（2026-12 起已彻底删除 Java tar 兜底）
 */
object CoreNative {

    private const val TAG = "CoreNative"

    /**
     * 第⑭刀 #6（审计：静默吞错）：.so 加载失败是否落 RunLog，**可开关**，默认开。
     * 加载只发生一次（类初始化时），故开关联动的是「失败那一刻」是否留痕。
     * ⚠️ 本类不在 oc/ 目录内，改动依据＝第⑭刀派工单 #6 的显式指令；
     * external fun 的名字与签名一律未动（红线 2）。
     */
    @Volatile
    internal var logLoadFailure: Boolean = true

    /** 一次类初始化探测；加载失败即永久标记（不反复尝试拖慢调用）。失败原因落 RunLog（不吞）。 */
    private val rustAvailable: Boolean = runCatching {
        check(ZdJni.available) { ZdJni.loadFailure ?: "libzd_jni.so 加载失败" }
    }.onFailure { t ->
        if (logLoadFailure) {
            // runCatching 包住整条记录：JVM 单测环境里 RunLog 的 logcat 兜底路径可能未 mock，
            // 不能让「记日志」把类初始化本身炸掉；回退语义（isSuccess）不受影响。
            runCatching {
                NativeLog.log(
                    "CoreNative: libzd_jni.so 加载失败，回退平台实现 — " +
                        "${t.javaClass.simpleName}: ${t.message}"
                )
            }
        }
    }.isSuccess

    /** Rust 链路是否可用（供测试与体检展示）。 */
    fun isRustAvailable(): Boolean = rustAvailable

    // ────────────────────────── sha256 模块 ──────────────────────────

    fun sha256Hex(data: ByteArray): String {
        if (!rustAvailable) return platformSha256(data)
        return nativeSha256Hex(data) ?: platformSha256(data)
    }

    private fun nativeSha256Hex(data: ByteArray): String? = ZdJni.nativeSha256Hex(data)

    /**
     * 对**文件**做流式 SHA-256（hex 小写）——安装路径校验 192 MB 归档用的就是它。
     * Rust 不可用或读盘失败 ⇒ **返回 null**，调用方回退平台流式实现（规范 #2 回退纪律）。
     * 注意这里不用 `sha256Hex(readBytes())`：那会把整包读进内存（192 MB）。
     */
    fun sha256File(file: java.io.File): String? {
        if (!rustAvailable) return null
        return runCatching { nativeSha256File(file.absolutePath) }.getOrNull()
    }

    private fun nativeSha256File(path: String): String? = ZdJni.nativeSha256File(path)

    private fun platformSha256(data: ByteArray): String =
        java.security.MessageDigest.getInstance("SHA-256").digest(data)
            .joinToString("") { "%02x".format(it) }

    // ────────────────────────── ed25519 模块 ──────────────────────────

    /**
     * Ed25519 验签（信任根：Agent 清单 / 环境包索引）。
     *
     * 返回 `null` = 这条路走不通（Rust 不可用或例外），调用方**必须**回退平台实现
     * （`AgentManifest` 里的 Kotlin 版 Ed25519），并可选做对拍——见 E-051。
     */
    fun verifyEd25519(pubKey: ByteArray, sig: ByteArray, msg: ByteArray): Boolean? {
        if (!rustAvailable) return null
        return runCatching { nativeVerifyEd25519(pubKey, sig, msg) }.getOrNull()
    }

    private fun nativeVerifyEd25519(
        pubKey: ByteArray,
        sig: ByteArray,
        msg: ByteArray,
    ): Boolean = ZdJni.nativeVerifyEd25519(pubKey, sig, msg)

    // ────────────────────────── dirsize 模块 ──────────────────────────

    /**
     * 递归统计目录下**普通文件**的字节数（跳过符号链接子树、无权限条目静默跳过）。
     *
     * 语义与 [com.example.zhengdao.ui.SystemInfoProvider.dirSizeMb] 的 Java 实现逐条对齐
     * （见 `docs/archive/证道-Rust化余地审计-2026-10-09.md` 候选 A）——那是本方法的**对拍基准**。
     *
     * 返回 `null` = 这条路走不通（Rust 不可用 / JNI 字符串转换失败），
     * 调用方**必须**回退 Java 的 `walkFileTree`（规范 #2 回退纪律）。
     * ⚠️ 刻意不用 `0L` 当错误码：`0` 是"目录真的空"的合法结果，用它当错误码
     * 会把"读不了"静默误判成"占用为零"。
     */
    fun dirSizeBytes(dir: java.io.File): Long? {
        if (!rustAvailable) return null
        val n = runCatching { nativeDirSizeBytes(dir.absolutePath) }.getOrNull() ?: return null
        return if (n < 0L) null else n
    }

    private fun nativeDirSizeBytes(path: String): Long = ZdJni.nativeDirSizeBytes(path)

    // ────────────────────────── extract 模块 ──────────────────────────

    /**
     * 进度回调（native 限频触发，约每 200 条目一次）。
     *
     * 第六十五批：不再只打 logcat——转发给 [com.example.zhengdao.rootfs.InstallPulse]，
     * 由它节流成 UI 的「已解 N 条 · 已用 T 秒」（派工单必做 #2）。转发侧自带 try/catch，
     * 进度出错不会把解包本身炸掉；本方法签名与名字**一个字都不能改**（R8 keep 与 JNI 按名查找）。
     */
    @JvmStatic
    fun onProgress(entries: String, name: String) {
        // 2026-10-27 解耦：不直接认识 rootfs（那是终端模块），只把进度交给挂上来的 sink
        NativeProgress.emit(entries, name)
        Log.i(TAG, "解压进度: $entries $name")
    }

    /**
     * 解压归档到目标目录（数据常驻 native，边界只跨一次）。
     *
     * @param skipNames 不落盘的成员名（tar 里的相对路径，`./` 前缀不带）——
     *   补丁包顶部的元数据 `.zhengdao-patch-info` 用它跳过；空清单走原入口。
     * @return 三元组（条目数 / 字节数 / 归档 SHA256）
     * @throws IllegalStateException native 不可用或流水线失败（含 SHA 不匹配）
     */
    fun extract(
        archivePath: String,
        targetDir: String,
        expectedSha256: String?,
        skipNames: List<String> = emptyList(),
    ): Triple<Long, Long, String> {
        check(rustAvailable) { "Rust 解压链路不可用（libzd_jni.so 加载失败）" }
        val json = if (skipNames.isEmpty()) {
            nativeExtract(archivePath, targetDir, expectedSha256)
        } else {
            // 跳过清单以 \n 连接跨边界（见 zdjni/src/core_api.rs 的取舍说明）
            nativeExtractSkip(archivePath, targetDir, expectedSha256, skipNames.joinToString("\n"))
        } ?: throw IllegalStateException("Rust 解压流水线无返回（JNI 层异常）")
        return parseExtractReport(json)
    }

    /** 解析 JNI 的 JSON 协议：成功 `{"ok":true,entries,bytes,sha256,skipped}`；失败 `{"ok":false,error}`。 */
    private fun parseExtractReport(json: String): Triple<Long, Long, String> {
        if (Regex("\"ok\":(true|false)").find(json)?.groupValues?.get(1) != "true") {
            val err = Regex("\"error\":\"([^\"]*)\"").find(json)?.groupValues?.get(1) ?: "未知"
            throw IllegalStateException("Rust 解压失败: $err")
        }
        val entries = Regex("\"entries\":(\\d+)").find(json)?.groupValues?.get(1)?.toLongOrNull() ?: 0L
        val bytes = Regex("\"bytes\":(\\d+)").find(json)?.groupValues?.get(1)?.toLongOrNull() ?: 0L
        val sha = Regex("\"sha256\":\"([0-9a-f]+)\"").find(json)?.groupValues?.get(1) ?: ""
        return Triple(entries, bytes, sha)
    }

    private fun nativeExtract(
        archivePath: String,
        targetDir: String,
        expectedSha256: String?,
    ): String? = ZdJni.nativeExtract(archivePath, targetDir, expectedSha256)

    /** 与 [nativeExtract] 同流水线，额外按 `\n` 连接的 [skipNamesJoined] 跳过成员（E-050）。 */
    private fun nativeExtractSkip(
        archivePath: String,
        targetDir: String,
        expectedSha256: String?,
        skipNamesJoined: String?,
    ): String? = ZdJni.nativeExtractSkip(archivePath, targetDir, expectedSha256, skipNamesJoined)

    // ────────────────────────── install 模块（2026-12 Rust 化） ──────────────────────────

    data class SwapResult(
        val oldTree: java.io.File?,
        val restoredPrevious: Boolean,
        val oldDeleteFailed: Boolean,
    )

    data class CleanupResult(
        val tmpExisted: Boolean,
        val restoredPrevious: Boolean,
        val removedBackup: Boolean,
    )

    /**
     * 写 `.zhengdao-rootfs-ok` 完成标记（Rust；行序与 [com.example.zhengdao.rootfs.RootfsMarker.render] 一致）。
     * 失败抛 IllegalStateException（message 为 Rust 原样文案）。
     */
    fun writeMarker(
        tmpDir: java.io.File,
        distro: String?,
        env: String?,
        installedAt: String?,
        archiveSha256: String?,
    ) {
        check(rustAvailable) { "Rust 环境安装链路不可用（libzd_jni.so 加载失败）" }
        val json = nativeWriteMarker(
            tmpDir.absolutePath,
            distro,
            env,
            installedAt,
            archiveSha256,
        ) ?: throw IllegalStateException("Rust 写标记无返回（JNI 层异常）")
        requireOk(json)
    }

    /**
     * 写根外副本 `<filesDir>/.zhengdao-last-archive-sha256`（Rust）。
     * 形态不对或为 null 返回 false；**写盘失败抛异常**（不再静默吞成 false）。
     */
    fun writeLastArchiveSha(filesDir: java.io.File, sha256: String?): Boolean {
        if (!rustAvailable) return false
        return nativeWriteLastArchiveSha(filesDir.absolutePath, sha256)
    }

    /** 原子换树（Rust）。失败抛 IllegalStateException（message 为 Rust 原样文案）。 */
    fun swap(tmpDir: java.io.File, rootfsDir: java.io.File, deferOld: Boolean): SwapResult {
        check(rustAvailable) { "Rust 环境安装链路不可用（libzd_jni.so 加载失败）" }
        val json = nativeSwap(tmpDir.absolutePath, rootfsDir.absolutePath, deferOld)
            ?: throw IllegalStateException("Rust 环境替换无返回（JNI 层异常）")
        requireOk(json)
        return SwapResult(
            oldTree = jsonStringOrNull(json, "oldTree")?.let { java.io.File(it) },
            restoredPrevious = jsonBool(json, "restoredPrevious"),
            oldDeleteFailed = jsonBool(json, "oldDeleteFailed"),
        )
    }

    /** 启动残局清理（tmp + rootfs.old；Rust）。 */
    fun cleanupPartial(filesDir: java.io.File): CleanupResult {
        check(rustAvailable) { "Rust 环境安装链路不可用（libzd_jni.so 加载失败）" }
        val json = nativeCleanupPartial(filesDir.absolutePath)
            ?: throw IllegalStateException("Rust 残局清理无返回（JNI 层异常）")
        requireOk(json)
        return CleanupResult(
            tmpExisted = jsonBool(json, "tmpExisted"),
            restoredPrevious = jsonBool(json, "restoredPrevious"),
            removedBackup = jsonBool(json, "removedBackup"),
        )
    }

    /** 读归档第一个成员（普通文件且名字匹配）的文本；失败/缺失返回 null（替代 openTar）。 */
    fun readFirstTarMember(archive: java.io.File, memberName: String, maxBytes: Int = 1 shl 20): String? {
        if (!rustAvailable) return null
        return runCatching { nativeReadFirstMember(archive.absolutePath, memberName, maxBytes) }.getOrNull()
    }

    private fun requireOk(json: String) {
        if (Regex("\"ok\":(true|false)").find(json)?.groupValues?.get(1) != "true") {
            throw IllegalStateException(jsonStringOrNull(json, "error") ?: "Rust 返回失败")
        }
    }

    /** [opResult] 的结构化结果：成功带 value，失败带 Rust 原文 error 或 JNI 不可用说明。 */
    data class OpResult(
        val ok: Boolean,
        val value: String,
        val error: String?,
    )

    /**
     * 与 [op] 同走 `nativeOp`，但保留失败原因（不再折叠成 null）。
     * 安装/更新等高层状态机需要把 Rust 的用户文案原样上抛，故新增此入口；不新增 JNI 符号。
     */
    fun opResult(
        name: String,
        a: String? = null,
        b: String? = null,
        c: String? = null,
        d: String? = null,
    ): OpResult {
        if (!rustAvailable) return OpResult(false, "", "Rust 核心不可用（libzd_jni.so 加载失败）")
        val json = runCatching { nativeOp(name, a, b, c, d) }.getOrNull()
            ?: return OpResult(false, "", "Rust 调用无返回（JNI 层异常）")
        val ok = Regex("\"ok\":(true|false)").find(json)?.groupValues?.get(1) == "true"
        if (!ok) {
            return OpResult(false, "", jsonStringOrNull(json, "error") ?: "Rust 返回失败")
        }
        return OpResult(true, jsonStringOrNull(json, "value") ?: "", null)
    }

    /**
     * 通用纯逻辑 / 文件系统操作入口（2026-12 第 2 轮 Rust 化）。
     *
     * 返回 `null` 表示 Rust 不可用或操作失败（调用方按规范 #2 回退 Kotlin 实现）；
     * 成功返回 Rust 的字符串结果（可能为空串）。
     */
    fun op(
        name: String,
        a: String? = null,
        b: String? = null,
        c: String? = null,
        d: String? = null,
    ): String? {
        if (!rustAvailable) return null
        val json = runCatching { nativeOp(name, a, b, c, d) }.getOrNull() ?: return null
        if (Regex("\"ok\":(true|false)").find(json)?.groupValues?.get(1) != "true") return null
        return jsonStringOrNull(json, "value") ?: ""
    }

    private fun nativeOp(
        op: String,
        a: String?,
        b: String?,
        c: String?,
        d: String?,
    ): String? = ZdJni.nativeOp(op, a, b, c, d)

    private fun jsonBool(json: String, key: String): Boolean =
        Regex("\"$key\":(true|false)").find(json)?.groupValues?.get(1) == "true"

    /** 取 JSON 字符串字段并反转义（`\\"`、`\\\\`、`\\n` 等）；null / 缺失返回 null。 */
    private fun jsonStringOrNull(json: String, key: String): String? {
        val m = Regex("\"$key\":\"((?:[^\"\\\\]|\\\\.)*)\"").find(json) ?: return null
        val raw = m.groupValues[1]
        val out = StringBuilder(raw.length)
        var i = 0
        while (i < raw.length) {
            val c = raw[i]
            if (c == '\\' && i + 1 < raw.length) {
                when (val n = raw[i + 1]) {
                    'n' -> out.append('\n')
                    'r' -> out.append('\r')
                    't' -> out.append('\t')
                    '"' -> out.append('"')
                    '\\' -> out.append('\\')
                    'u' -> {
                        val hex = raw.substring(i + 2, minOf(i + 6, raw.length))
                        val code = hex.toIntOrNull(16)
                        if (code != null) {
                            out.append(code.toChar())
                            i += 4
                        } else {
                            out.append(n)
                        }
                    }
                    else -> out.append(n)
                }
                i += 2
            } else {
                out.append(c)
                i += 1
            }
        }
        return out.toString()
    }

    // ────────────────────────── 第一方 HTTP 客户端（P5 第 24 项） ──────────────────────────

    data class HttpDownloadResult(
        val ok: Boolean,
        val sha256: String?,
        val kind: String?,
        val error: String?,
    )

    /** 安装 Android 平台证书验证器；必须在任何 HTTPS 请求前调用一次（重复调用幂等）。 */
    fun httpInit(context: Any) {
        if (!rustAvailable) return
        runCatching { nativeHttpInit(context) }
            .onFailure { t ->
                runCatching {
                    NativeLog.log(
                        "CoreNative: Android 平台证书验证器初始化异常 — " +
                            "${t.javaClass.simpleName}: ${t.message}",
                    )
                }
            }
            .onSuccess { ok ->
                if (!ok) {
                    runCatching {
                        NativeLog.log("CoreNative: Android 平台证书验证器初始化失败（HTTPS 将不可用）")
                    }
                }
            }
    }

    /**
     * 跟随当前系统网络的动态代理哨兵（与 Rust `zdhttp::netstate::DYNAMIC_PROXY` 一致）。
     * Rust 每次连接尝试都会读取 `NetworkMonitor` 推来的最新快照：Wi-Fi 代理开关、切到蜂窝
     * 清空代理、VPN 开关都无需调用方快照，也不会复用旧网络上的连接。
     */
    const val DYNAMIC_PROXY: String = "@system"

    /** 小文件 GET（≤4MiB 流式上限）；Rust 不可用 / 非 2xx / 超限 / 网络失败返回 null（fail-closed）。 */
    fun httpFetch(url: String, maxBytes: Int, proxy: String?, timeoutMs: Int): ByteArray? {
        if (!rustAvailable) return null
        return runCatching { nativeHttpFetch(url, maxBytes, proxy, timeoutMs) }.getOrNull()
    }

    /** 大文件多源下载（重试/慢速换源/续传/分片/SHA 校验全在 Rust）；返回分类结果。 */
    fun httpDownload(
        urls: List<String>,
        dest: String,
        expectedSha: String?,
        proxy: String? = DYNAMIC_PROXY,
        token: String? = null,
    ): HttpDownloadResult {
        if (!rustAvailable) {
            return HttpDownloadResult(false, null, "unavailable", "Rust HTTP 客户端不可用（libzd_jni.so 加载失败）")
        }
        if (urls.isEmpty()) {
            return HttpDownloadResult(false, null, "failed", "没有可用的下载地址")
        }
        val options = buildString {
            if (!proxy.isNullOrBlank()) append("proxy=").append(proxy).append('\n')
            if (!token.isNullOrBlank()) append("token=").append(token).append('\n')
        }
        val json = runCatching {
            nativeHttpDownload(urls.joinToString("\n"), dest, expectedSha, options)
        }.getOrNull() ?: return HttpDownloadResult(false, null, "jni", "Rust HTTP 调用无返回")
        val ok = Regex("\"ok\":(true|false)").find(json)?.groupValues?.get(1) == "true"
        return HttpDownloadResult(
            ok = ok,
            sha256 = jsonStringOrNull(json, "sha256"),
            kind = jsonStringOrNull(json, "kind"),
            error = jsonStringOrNull(json, "error"),
        )
    }

    fun httpReleaseIdle() {
        if (!rustAvailable) return
        runCatching { nativeHttpReleaseIdle() }
    }

    fun httpCancel(token: String) {
        if (!rustAvailable || token.isBlank()) return
        runCatching { nativeHttpCancel(token) }
    }

    /**
     * 系统 HTTP 代理（Wi-Fi/移动网络代理）；VPN 由系统 TUN 透明接管，无需显式代理。
     * 仅用于 NetworkMonitor 启动时的初始快照/诊断展示；请求本身用 [DYNAMIC_PROXY] 跟随网络变化。
     */
    fun systemProxy(): String? = runCatching {
        var result: String? = null
        val proxies = java.net.ProxySelector.getDefault()
            ?.select(java.net.URI("https://github.com/"))
            ?: emptyList()
        for (p in proxies) {
            if (p.type() != java.net.Proxy.Type.HTTP) continue
            val addr = p.address() as? java.net.InetSocketAddress ?: continue
            val host = addr.hostString
            if (host.isNullOrBlank()) continue
            val bracketed = if (host.contains(':')) "[$host]" else host
            result = "$bracketed:${if (addr.port > 0) addr.port else 80}"
            break
        }
        result
    }.getOrNull()

    private fun nativeHttpInit(context: Any): Boolean = ZdJni.nativeHttpInit(context)

    private fun nativeHttpFetch(
        url: String,
        maxBytes: Int,
        proxy: String?,
        timeoutMs: Int,
    ): ByteArray? = ZdJni.nativeHttpFetch(url, maxBytes, proxy, timeoutMs)

    private fun nativeHttpDownload(
        urlsJoined: String,
        dest: String,
        expectedSha: String?,
        options: String?,
    ): String? = ZdJni.nativeHttpDownload(urlsJoined, dest, expectedSha, options)

    private fun nativeHttpReleaseIdle() = ZdJni.nativeHttpReleaseIdle()

    private fun nativeHttpCancel(token: String) = ZdJni.nativeHttpCancel(token)

    private fun nativeWriteMarker(
        tmpDir: String,
        distro: String?,
        env: String?,
        installedAt: String?,
        archiveSha256: String?,
    ): String? = ZdJni.nativeWriteMarker(tmpDir, distro, env, installedAt, archiveSha256)

    private fun nativeWriteLastArchiveSha(filesDir: String, sha256: String?): Boolean =
        ZdJni.nativeWriteLastArchiveSha(filesDir, sha256)

    private fun nativeSwap(tmpDir: String, rootfsDir: String, deferOld: Boolean): String? =
        ZdJni.nativeSwap(tmpDir, rootfsDir, deferOld)

    private fun nativeCleanupPartial(filesDir: String): String? = ZdJni.nativeCleanupPartial(filesDir)

    private fun nativeReadFirstMember(archivePath: String, memberName: String, maxBytes: Int): String? =
        ZdJni.nativeReadFirstMember(archivePath, memberName, maxBytes)
}
