// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.rootfs

import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.rootfs.RootfsIndexFetcher.FetchResult

/**
 * 安装准入结论（纯数据，UI 层只负责把 [Deny] 的文案摆到用户面前）。
 *
 * 为什么要单独一个类型：267 之前"索引取不到"与"索引验不过"都折叠成 `null`，
 * 调用方于是统一退到远端明文 `$url.sha256` 兜底 —— 而那份 sha256 与被校验的包同源，
 * **能改包的人也能顺手改它**，签名等于白签。本类型存在的唯一目的：
 * 让"没通过验签"变成一条**没有任何替代路径**的拒绝。
 */
sealed interface InstallGate {

    /**
     * @param sha256 本次允许使用的校验值（小写十六进制，64 位）
     * @param index 验签通过的索引（决定能否把 env 写进环境标记；本地包路径可能为 null）
     * @param source 校验值来源的人话名（"签名索引" / "本地 .sha256" / "上次装过的包"）
     * @param note 需要额外告知用户的情况（如"索引不可信，只能用本地校验值"），无则 null
     * @param fromSignedIndex 校验值是否来自**验签通过的索引**（是才允许回写本地过期边车）
     */
    data class Allow(
        val sha256: String,
        val index: RootfsIndex?,
        val source: String,
        val note: String? = null,
        val fromSignedIndex: Boolean = false,
        /**
         * 备选校验值（`(sha256, 来源)`，按优先级）。主选校验失败时调用方应逐个再试，
         * 全部失败才判安装失败（2026-12-08：修"过期边车把安装永久卡死"）。
         * 与主选同属本地/签名来源，不引入远端可注入的值。
         */
        val alternates: List<Pair<String, String>> = emptyList(),
    ) : InstallGate

    /** @param title 一句话结论（用户第一眼看到的） @param hint 怎么办 */
    data class Deny(val title: String, val hint: String) : InstallGate
}

/**
 * 索引 → 安装准入的唯一真源在 Rust `runtime.index_gate_download` / `runtime.index_gate_local`。
 *
 * 三条不可动摇的规矩（由 Rust 实现，Kotlin 只解码字段）：
 * 1. 联网安装**只认验签通过**的索引；验签失败 / 没签名 / 索引损坏 / 索引取不到**一律拒绝**，
 *    不再回退到远端明文 `.sha256`（那条路等于没校验，是 267 前的真实后门）。
 * 2. 本地文件安装允许"用户自己负责"：验签索引 / 本地 `.sha256` / 本机上次装成的 sha 三者
 *    任一可用即放行 —— 但这三者都**不是远端可注入的**，所以不构成后门。
 * 3. 四种失败必须给出**不同**的文案。把"验签失败"说成"网络错误"会把用户引去换网络，
 *    而真实情况是发布端被篡改 / 密钥轮换（负例明确禁止）。
 *
 * Rust 不可用一律 fail-closed 为 [InstallGate.Deny]，不在 Kotlin 侧另写策略回退。
 */
object IndexTrust {

    private fun rustUnavailable(): InstallGate = InstallGate.Deny(
        "Rust 运行时不可用",
        "无法判断安装准入，已停止安装（fail-closed）。请重启 App 或重新安装后再试。",
    )

    /**
     * 联网下载运行环境的准入。
     *
     * @param result [RootfsIndexFetcher.fetch] 的结论
     */
    fun gateForDownload(result: FetchResult): InstallGate {
        val payload = RootfsRuntimeCodec.fetchLines(result).joinToString("\n")
        val raw = CoreNative.op("runtime.index_gate_download", payload) ?: return rustUnavailable()
        val idx = (result as? FetchResult.Ok)?.index
        return decodeGate(raw, idx)
    }

    /**
     * 本地文件安装的准入：三个**本地侧**来源里任一个有值就放行。
     *
     * @param localName 待装包的文件名（用于判断索引里的 url 是不是同一个包）
     * @param localSize 待装包的字节数（≤0 表示未知，此时不做大小对齐判断）
     */
    fun gateForLocal(
        result: FetchResult,
        localName: String,
        localSize: Long,
        sidecar: String?,
        remembered: String?,
    ): InstallGate {
        val lines = RootfsRuntimeCodec.fetchLines(result)
        lines += RootfsRuntimeCodec.hex(localName)
        lines += localSize.toString()
        lines += RootfsRuntimeCodec.optHex(sidecar)
        lines += RootfsRuntimeCodec.optHex(remembered)
        val raw = CoreNative.op("runtime.index_gate_local", lines.joinToString("\n"))
            ?: return rustUnavailable()
        val idx = (result as? FetchResult.Ok)?.index
        return decodeGate(raw, idx)
    }

    private fun decodeGate(raw: String, index: RootfsIndex?): InstallGate {
        val lines = raw.split('\n')
        return when (lines.getOrNull(0)) {
            "DENY" -> InstallGate.Deny(
                title = RootfsRuntimeCodec.unhex(lines.getOrNull(1).orEmpty()),
                hint = RootfsRuntimeCodec.unhex(lines.getOrNull(2).orEmpty()),
            )
            "ALLOW" -> {
                val count = lines.getOrNull(5)?.toIntOrNull() ?: 0
                val alternates = ArrayList<Pair<String, String>>(count)
                var pos = 6
                repeat(count) {
                    val sha = lines.getOrNull(pos)
                    val src = lines.getOrNull(pos + 1)
                    if (sha != null && src != null) {
                        alternates += RootfsRuntimeCodec.unhex(sha) to RootfsRuntimeCodec.unhex(src)
                    }
                    pos += 2
                }
                InstallGate.Allow(
                    sha256 = RootfsRuntimeCodec.unhex(lines.getOrNull(1).orEmpty()),
                    index = index,
                    source = RootfsRuntimeCodec.unhex(lines.getOrNull(2).orEmpty()),
                    note = RootfsRuntimeCodec.unhexOpt(lines.getOrNull(3) ?: "-"),
                    fromSignedIndex = lines.getOrNull(4) == "1",
                    alternates = alternates,
                )
            }
            else -> InstallGate.Deny(
                "Rust 运行时返回了无法识别的安装准入结论",
                "已停止安装（fail-closed）。请重启 App 或重新安装后再试。",
            )
        }
    }
}