// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import android.content.Context
import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * P2 软件页的薄桥：解析/过滤/分类/apt 命令规划都在 Rust `rust/core/src/software.rs`；
 * Kotlin 这里只把 `software.list` 的 TSV 行展开成 UI 模型，并把 `software.plan` 返回的
 * argv 逐行交给 [GuestExec] 执行。
 */
object SoftwareNative {

    data class Pkg(
        val name: String,
        val version: String,
        val sizeKb: Long,
        val section: String,
        val priority: String,
        val essential: Boolean,
        val base: Boolean,
        val userInstalled: Boolean,
        val description: String,
    )

    fun list(rootfs: File, includeSystem: Boolean, query: String): List<Pkg>? {
        val raw = CoreNative.op(
            "software.list",
            rootfs.absolutePath,
            if (includeSystem) "1" else "0",
            query,
            null,
        ) ?: return null
        return raw.lineSequence().mapNotNull(::parseRow).toList()
    }

    /** 返回完整 guest argv；null 表示 Rust 拒绝（基线包禁止卸载/包名非法/未安装等）。 */
    fun plan(rootfs: File, action: String, arg: String = ""): List<String>? {
        val raw = CoreNative.op("software.plan", rootfs.absolutePath, action, arg, null) ?: return null
        val argv = raw.split('\n').filter { it.isNotEmpty() }
        return argv.takeIf { it.isNotEmpty() }
    }

    /**
     * 查询 dpkg status 中已安装包的版本；未安装返回 null。
     * Rust 不可用时也返回 null（fail-closed，调用方回退文件探测）。
     */
    fun installedVersion(rootfs: File, pkg: String): String? =
        CoreNative.op("software.installed_version", rootfs.absolutePath, pkg, null, null)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }

    /**
     * 为登记的第三方官方 apt Agent 准备签名密钥与软件源（当前仅 claude-code）。
     * 下载/OpenPGP 指纹校验/受控落盘全在 Rust；失败原样上抛，不静默降级。
     * 返回是否实际写入或修复了源文件。
     */
    fun ensureAptRepo(rootfs: File, pkg: String): Boolean {
        val res = CoreNative.opResult(
            "software.ensure_apt_repo",
            rootfs.absolutePath,
            pkg,
            CoreNative.DYNAMIC_PROXY,
            null,
        )
        if (!res.ok) throw IllegalStateException(res.error ?: "准备 apt 官方软件源失败")
        return res.value == "1"
    }

    /** 卸载后移除本应用写入的官方 apt 源与 keyring（不碰其它 apt 源）。 */
    fun removeAptRepo(rootfs: File, pkg: String) {
        val res = CoreNative.opResult(
            "software.remove_apt_repo",
            rootfs.absolutePath,
            pkg,
            null,
            null,
        )
        if (!res.ok) throw IllegalStateException(res.error ?: "移除 apt 官方软件源失败")
    }

    /** apt 超时/被中断后自动尝试 `dpkg --configure -a`，避免留下半配置包。 */
    suspend fun recoverDpkgAfterTimeout(
        context: Context,
        rootfs: File,
        timeoutMs: Long = 300_000L,
        onOutput: (String) -> Unit = {},
    ): Boolean {
        val argv = plan(rootfs, "repair") ?: return false
        return GuestExec.run(context, argv, timeoutMs, onOutput).ok
    }

    private fun parseRow(line: String): Pkg? {
        val c = line.split('\t')
        if (c.size < 9 || c[0].isBlank()) return null
        return Pkg(
            name = c[0],
            version = c[1],
            sizeKb = c[2].toLongOrNull() ?: 0L,
            section = c[3],
            priority = c[4],
            essential = c[5] == "1",
            base = c[6] == "1",
            userInstalled = c[7] == "1",
            description = c.subList(8, c.size).joinToString("\t"),
        )
    }
}