// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
//
// 依据的公开标准：ISO 8601 / RFC 3339 日期时间格式（java.time，JDK 标准库）。
package com.example.zhengdao.rootfs

import android.content.Context
import com.example.zhengdao.rust.CoreNative
import java.io.File
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter

/**
 * 环境标记文件（增量下发协议 §5：`<filesDir>/rootfs/.zhengdao-rootfs-ok`）。
 *
 * - **读取方只判"存在与否"**（[com.example.zhengdao.terminal.ProotLauncher]、AppState、EnvHealth），
 *   因此新增行不会破坏任何老逻辑；本对象是**写**这一侧的唯一来源。
 * - `env=`（16 位十六进制内容指纹，协议 §1）是增量更新的基线标识：
 *   旧安装没有这一行 ⇒ [installedEnv] 返回 null ⇒ **第一次更新走全量**，之后才有增量。
 * - `installed-by=zhengdao` 必须保留：现有代码一直写它，外部脚本/排查记录也认这一行。
 * - [parse] / [render] / [read] / [write] / [installedEnv] 全部是**纯函数或只碰 File**，
 *   可以在 JVM 单测里直接跑（不依赖 Android 框架）。
 */
object RootfsMarker {

    /** 标记文件名（与 [RootfsInstaller] 里的常量同一个名字，字符串只此一处）。 */
    const val NAME = ".zhengdao-rootfs-ok"

    /**
     * 「本机上次装成的那个包的 sha256」的**根外副本**文件名（`<filesDir>/` 下，不在 rootfs 里）。
     *
     * ## 为什么需要它（2026-12-08，真机「打开 App 就反复装环境、进不了 Debian」）
     *
     * [installedArchiveSha256] 读的是 `rootfs/` **里面**的 `archive-sha256=` 行。于是它有一个
     * 结构性死角：
     * - `rootfs/` 还在 ⇒ 标记还在 ⇒ `promptInstallOnce` 判定"已装"，**根本不会走到安装**；
     * - `rootfs/` 没了（唯一需要重装的场景）⇒ 标记跟着没了 ⇒ `remembered` **必为 null**。
     *
     * 也就是说：作为"重装时兜底的校验值"，标记里的那份**永远取不到**。而自动重装这条路上
     * 一旦拿不到任何校验值，`IndexTrust.gateForLocal` 就 `Deny` ⇒ 标记写不出来 ⇒ 下次启动
     * 再来一遍 ⇒ 表现为「每次打开 App 都重新装一遍，永远进不去 Debian」。
     *
     * 这个文件把同一条记忆存到 rootfs **外面**，让兜底在"环境没了"时仍然可用。
     * 它只是"上次装成的包的 sha256"这一个值，不参与任何信任判断（信任锚仍是
     * 「实际校验通过的 sha256 == 索引 sha256」，见 [RootfsInstaller.envForMarker]）。
     */
    const val LAST_ARCHIVE_NAME = ".zhengdao-last-archive-sha256"

    /**
     * 标记内容（字段都可缺省——旧安装只有 distro 一行）。
     *
     * [archiveSha256] 是 2026-10-08 新增的第 4 个字段：**当初装出这份环境时，那个全量包的 sha256**。
     *
     * 为什么需要它：「修复环境」「回退版本」都是拿**本地缓存里那个包**重解压一次（不联网），
     * 而这两条路此前都不传 env（`install(ctx, archive) { }`）⇒ **一次修复就把增量基线抹掉了**：
     * 真机实测 21:26 检查是「已是最新版本（13.7，环境 51e1cc0c32f099aa）」，21:27:54 跑「修复环境」，
     * 21:56 再检查就变成「本地已安装 13.7，但缺少环境指纹记录」——用户看到的是"环境越修越不确定"。
     *
     * 有了这一行就能证明"我正要装的这个包 == 当初装出当前 env 的那个包"，env 于是可以**原样写回**；
     * 比不出来（换了版本、用户自选的包、老标记没有这一行）就照装但不写 env——
     * 与 [RootfsInstaller.envForMarker] 同一口径：**宁可少写一次，也不能写错基线**。
     */
    data class Data(
        val distro: String?,
        val env: String?,
        val installedAt: String?,
        val archiveSha256: String? = null,
    )

    /** env id 的形态：16 位十六进制（协议 §1）。取值不合形态 = 视同"没有版本记录"。 */
    private val ENV_RE = Regex("^[0-9a-fA-F]{16}$")

    /** 全量包 sha256 的形态：64 位十六进制。不合形态 = 视同"没记过"，不做"同源"推断。 */
    private val SHA_RE = Regex("^[0-9a-fA-F]{64}$")

    fun fileIn(rootfsDir: File): File = File(rootfsDir, NAME)

    /**
     * 解析标记正文。**任何输入都不抛异常**（不认识的行走开即可，空文本得到三个 null）：
     * 这个函数在更新检查路径上被调用，脏文件不能把设置页打崩。
     */
    fun parse(text: String): Data {
        CoreNative.op("marker.parse", text)?.let { out ->
            val p = out.split('\n', limit = 4)
            val distro = p.getOrNull(0)?.ifEmpty { null }
            val env = p.getOrNull(1)?.ifEmpty { null }
            val at = p.getOrNull(2)?.ifEmpty { null }
            val sha = p.getOrNull(3)?.ifEmpty { null }?.lowercase()?.takeIf { SHA_RE.matches(it) }
            return Data(distro, env, at, sha)
        }
        var distro: String? = null
        var env: String? = null
        var at: String? = null
        var sha: String? = null
        text.split('\n').forEach { raw ->
            val line = raw.trim()
            if (line.isEmpty() || line.startsWith("#")) return@forEach
            val i = line.indexOf('=')
            if (i <= 0) return@forEach
            val key = line.substring(0, i).trim()
            val value = line.substring(i + 1).trim().ifEmpty { null }
            when (key) {
                "distro" -> distro = value
                "env" -> env = value
                "installed-at" -> at = value
                "archive-sha256" -> sha = value
                // installed-by 等其余行：本对象不关心，保留给别人读
                else -> {}
            }
        }
        // sha 与 env 一样**校验形态**：脏值只能当"没记过"（否则会凭一个假 sha 做"同源"推断）
        return Data(distro, env, at, sha?.trim()?.lowercase()?.takeIf { SHA_RE.matches(it) })
    }

    /**
     * 渲染标记正文（LF 结尾）。distro / env / archive-sha256 为空就不写该行，
     * `installed-by=zhengdao` 永远写（老读取方与排查脚本都认它）。
     *
     * @param archiveSha256 排在参数表**最后**（而不是紧跟 env）：老调用点的位置参数
     *   `(rootfsDir, distro, env, installedAt)` 含义一个都不许变；行文顺序仍在 `env=` 之后，
     *   因为它和 env 描述的是同一件事（"这份内容是谁装的"）。
     */
    fun render(
        distro: String?,
        env: String?,
        installedAt: String?,
        archiveSha256: String? = null,
    ): String {
        CoreNative.op("marker.render", distro, env, installedAt, archiveSha256)?.let { return it }
        return buildString {
        if (!distro.isNullOrBlank()) append("distro=").append(distro.trim()).append('\n')
        if (!env.isNullOrBlank()) append("env=").append(env.trim()).append('\n')
        if (!archiveSha256.isNullOrBlank()) append("archive-sha256=").append(archiveSha256.trim()).append('\n')
        append("installed-by=zhengdao\n")
        if (!installedAt.isNullOrBlank()) append("installed-at=").append(installedAt.trim()).append('\n')
        }
    }

    /** 读标记；文件不存在/读不动返回 null。 */
    fun read(rootfsDir: File): Data? = try {
        val f = fileIn(rootfsDir)
        if (f.isFile) parse(f.readText()) else null
    } catch (_: Throwable) {
        null
    }

    /**
     * 写标记。`installedAt` 传 null = **不写** `installed-at` 行（不是"写当前时间"）——
     * 想记时间就显式传 [nowIso]，这样纯函数在测试里可复现。
     *
     * @param archiveSha256 本次装进环境的那个全量包的 sha256（[Data.archiveSha256] 的唯一来源）；
     *   增量安装、用户自选文件等"说不清是哪个包"的路径一律传 null ⇒ 不写该行 ⇒
     *   将来重装时不做"同源"推断（照装不写 env，下次老实全量）。
     */
    fun write(
        rootfsDir: File,
        distro: String?,
        env: String?,
        installedAt: String? = null,
        archiveSha256: String? = null,
    ) {
        val f = fileIn(rootfsDir)
        f.parentFile?.mkdirs()
        f.writeText(render(distro, env, installedAt, archiveSha256))
    }

    /** 当前时间（ISO8601 带本地偏移）——`installed-at` 的唯一来源。 */
    fun nowIso(): String = OffsetDateTime.now().format(DateTimeFormatter.ISO_OFFSET_DATE_TIME)

    /** 已装环境的 env id（读 `<filesDir>/rootfs`）。 */
    fun installedEnv(context: Context): String? = installedEnv(File(context.filesDir, "rootfs"))

    /**
     * 已装环境的 env id；以下情况一律返回 null（调用方据此回退全量）：
     * 标记缺失、旧格式（无 `env=` 行）、取值不是 16 位十六进制。
     * 大小写统一成小写，便于与索引/补丁里的值直接比较。
     */
    fun installedEnv(rootfsDir: File): String? =
        read(rootfsDir)?.env?.trim()?.lowercase()?.takeIf { ENV_RE.matches(it) }

    /**
     * 已装环境「当初那个全量包的 sha256」；两种情况返回 null，调用方据此**不做**"同源"推断：
     * 标记缺失/读不动，或标记是 2026-10-08 之前的旧格式（那时还没有 `archive-sha256=` 行）。
     * 大小写统一成小写，便于与 [com.example.zhengdao.rootfs.RootfsDownloader.sha256Of] 的返回值直接比。
     */
    fun installedArchiveSha256(rootfsDir: File): String? =
        read(rootfsDir)?.archiveSha256?.trim()?.lowercase()?.takeIf { SHA_RE.matches(it) }

    // ── 根外副本：上次装成的包的 sha256（见 [LAST_ARCHIVE_NAME] 的注释） ──

    /** 根外副本的落点：`<filesDir>/.zhengdao-last-archive-sha256`。 */
    fun lastArchiveFile(filesDir: File): File = File(filesDir, LAST_ARCHIVE_NAME)

    /**
     * 写根外副本。**失败不抛**——它是兜底记忆，写不进去只意味着"下次重装少一条校验值"，
     * 绝不能把一次已经成功的安装判成失败。
     *
     * @param sha256 本次装进环境的那个包的 sha256；形态不对就什么都不写（宁可没有，不可记错）。
     */
    fun writeLastArchiveSha(filesDir: File, sha256: String?): Boolean {
        val v = sha256?.trim()?.lowercase()?.takeIf { SHA_RE.matches(it) } ?: return false
        return runCatching { lastArchiveFile(filesDir).writeText("$v\n") }.isSuccess
    }

    /**
     * 读根外副本；文件缺失/读不动/形态不对一律 null（调用方据此退回"没有校验值"）。
     * 与 [installedArchiveSha256] 同一口径：**宁可少一条，不可拿一个假 sha 做同源推断**。
     */
    fun readLastArchiveSha(filesDir: File): String? = runCatching {
        val f = lastArchiveFile(filesDir)
        if (!f.isFile) return null
        f.readText().trim().lowercase().takeIf { SHA_RE.matches(it) }
    }.getOrNull()

    /**
     * 「上次装成的包」的 sha256，**两个落点都查**：
     * 先标记（rootfs 内，随环境一起在），再根外副本（环境被清掉后仍在）。
     *
     * 自动重装路径请用这个，别直接用 [installedArchiveSha256]——后者在"环境没了"时必为 null。
     */
    fun rememberedArchiveSha(filesDir: File): String? =
        installedArchiveSha256(File(filesDir, "rootfs")) ?: readLastArchiveSha(filesDir)
}
