// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

import android.content.Context
import com.example.zhengdao.rust.CoreNative
import java.io.File
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter

/**
 * rootfs 环境标记文件（`<rootfs>/.zhengdao-rootfs-ok`）的读写与解析。
 *
 * T13 阶段 1：解析/渲染/文件读写/env 与 sha 提取全部唯一真源在 Rust
 * （`marker.parse` / `marker.render` / `marker.read_file` / `marker.write_file` /
 * `marker.installed_*` / `marker.*last_sha` / `marker.remembered_sha`）；
 * Kotlin 只保留路径常量、时间格式与 `Data` 语义模型。Rust 不可用时：
 * - 读路径返回 null / 空 Data（视为"没有可用标记"，fail-closed 不误判已装）；
 * - 渲染/写入抛 [IllegalStateException]（绝不落一份假标记）。
 */
object RootfsMarker {

    const val NAME = ".zhengdao-rootfs-ok"
    const val LAST_ARCHIVE_NAME = ".zhengdao-last-archive-sha256"

    /**
     * @param distro 安装时索引里的发行名（如 `debian-13.8`）；旧标记可能没有
     * @param env 安装时索引里的 16 位版本指纹；旧标记可能没有
     * @param installedAt 写入时间（ISO-8601 带时区偏移）；旧标记可能没有
     * @param archiveSha256 安装包的 sha256（小写 64 位）；只有合法值才保留，防手改出假值
     */
    data class Data(
        val distro: String?,
        val env: String?,
        val installedAt: String?,
        val archiveSha256: String?,
    )

    fun fileIn(rootfsDir: File): File = File(rootfsDir, NAME)

    private fun linesToData(out: String): Data {
        val p = out.split('\n', limit = 4)
        fun opt(s: String?): String? = s?.takeIf { it.isNotEmpty() }
        return Data(
            distro = opt(p.getOrNull(0)),
            env = opt(p.getOrNull(1)),
            installedAt = opt(p.getOrNull(2)),
            archiveSha256 = opt(p.getOrNull(3)),
        )
    }

    /**
     * 解析标记文本。未知字段/注释行忽略；`archive-sha256` 不是合法 64 位十六进制一律当没有
     * （"宁可当旧标记补写，也不拿脏值去比对"）。
     */
    fun parse(text: String): Data {
        val out = CoreNative.op("marker.parse", text) ?: return Data(null, null, null, null)
        return linesToData(out)
    }

    /**
     * 渲染成标记文本（行序固定、空字段省略、总是带 `installed-by=zhengdao`）。
     * Rust 不可用时直接抛错：绝不生成空壳/伪造标记。
     */
    fun render(
        distro: String?,
        env: String?,
        installedAt: String?,
        archiveSha256: String?,
    ): String = CoreNative.op("marker.render", distro, env, installedAt, archiveSha256)
        ?: throw IllegalStateException("Rust marker.render 不可用（libzd_jni.so 加载失败）")

    /** 读取环境标记；文件不存在或 Rust 不可用返回 null。 */
    fun read(rootfsDir: File): Data? {
        val out = CoreNative.op("marker.read_file", rootfsDir.absolutePath) ?: return null
        if (out.isEmpty()) return null
        return linesToData(out)
    }

    /** 写环境标记（目录缺失时自动创建；写失败抛错，不落半截/伪造标记）。 */
    fun write(
        rootfsDir: File,
        distro: String?,
        env: String?,
        installedAt: String? = null,
        archiveSha256: String? = null,
    ) {
        val at = installedAt ?: nowIso()
        val packed = listOf(
            RootfsRuntimeCodec.optHex(distro),
            RootfsRuntimeCodec.optHex(env),
            RootfsRuntimeCodec.optHex(at),
            RootfsRuntimeCodec.optHex(archiveSha256),
        ).joinToString("\n")
        CoreNative.op("marker.write_file", rootfsDir.absolutePath, packed)
            ?: throw IllegalStateException("Rust marker.write_file 不可用（libzd_jni.so 加载失败）")
    }

    fun nowIso(): String = OffsetDateTime.now().format(DateTimeFormatter.ISO_OFFSET_DATE_TIME)

    /** 当前环境的版本指纹（env）；没有/非法返回 null。 */
    fun installedEnv(context: Context): String? = installedEnv(File(context.filesDir, "rootfs"))

    fun installedEnv(rootfsDir: File): String? =
        CoreNative.op("marker.installed_env", rootfsDir.absolutePath)?.takeIf { it.isNotEmpty() }

    /** 当前环境安装包的 sha256；没有/非法返回 null。 */
    fun installedArchiveSha256(rootfsDir: File): String? =
        CoreNative.op("marker.installed_sha", rootfsDir.absolutePath)?.takeIf { it.isNotEmpty() }

    fun lastArchiveFile(filesDir: File): File = File(filesDir, LAST_ARCHIVE_NAME)

    /**
     * 把"上次装成的安装包 sha256"写到 rootfs **外面**的副本。
     *
     * 为什么需要根外副本：`rememberedArchiveSha` 用来在用户清掉/装坏环境后仍能核对本地包，
     * 而标记文件住在 rootfs 里会跟环境一起被删掉。
     *
     * 只接受合法 64 位十六进制（大小写不敏感，落盘小写）；其它输入不写、返回 false。
     * 写失败不抛，最多返回 false（这只是兜底缓存，不能影响安装主流程）。
     */
    fun writeLastArchiveSha(filesDir: File, sha256: String?): Boolean {
        if (!CoreNative.isRustAvailable()) return false
        return runCatching { CoreNative.writeLastArchiveSha(filesDir, sha256) }.getOrDefault(false)
    }

    /** 读取根外副本；不存在/非法/Rust 不可用返回 null。 */
    fun readLastArchiveSha(filesDir: File): String? =
        CoreNative.op("marker.read_last_sha", filesDir.absolutePath)?.takeIf { it.isNotEmpty() }

    /**
     * "上次装成的安装包 sha256"：先信环境标记里那份；环境没了就信根外副本。
     * 这是本地文件安装的**最后一道**可信校验值来源（见 [IndexTrust]）。
     */
    fun rememberedArchiveSha(filesDir: File): String? =
        CoreNative.op("marker.remembered_sha", filesDir.absolutePath)?.takeIf { it.isNotEmpty() }
}