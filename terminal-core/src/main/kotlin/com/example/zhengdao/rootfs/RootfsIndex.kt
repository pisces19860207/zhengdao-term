// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
//
// 依据的公开标准：JSON（RFC 8259）——读取器只实现对象/数组/字符串/数字/字面量五类值。
package com.example.zhengdao.rootfs

import android.util.Log
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.rust.CoreNative
import java.util.Base64
import com.example.zhengdao.terminal.crypto.Ed25519Verify

/**
 * 索引里的增量补丁引用（协议 §4 的 `patch` 对象）。
 * @param from 本补丁适用的基线 env id（必须等于本地已装 env，否则只能全量）
 * @param size 补丁包字节数（UI 用来估增量下载体积）
 */
data class PatchRef(val from: String, val url: String, val sha256: String, val size: Long)

/**
 * 环境索引（协议 §4，滚动 Release `latest` 里的 `rootfs-index.json`）。
 *
 * @param schema 索引格式版本（缺失记 0；当前为 2）
 * @param distro 如 `debian-13.8`
 * @param version 人读版本号，如 `13.8`（**检查更新按 [env] 比对，不再拿它比**）
 * @param env 内容指纹（16 位十六进制）；缺失为 null
 * @param url 全量包地址
 * @param sha256 全量包 SHA256（老格式可能为空串 ⇒ 调用方按"无校验值"处理）
 * @param size 全量包字节数（缺失/非法记 0 ⇒ UI 显示"大小未知"）
 * @param manifestUrl 清单地址（可选）
 * @param patch 增量补丁（可为 null/缺省 ⇒ 只能全量）
 */
data class RootfsIndex(
    val schema: Int,
    val distro: String,
    val version: String,
    val env: String?,
    val url: String,
    val sha256: String,
    val size: Long,
    val manifestUrl: String?,
    val patch: PatchRef?,
)

/**
 * 索引解析（**纯函数**，可在 JVM 单测里直接跑）。
 *
 * 为什么不用 `org.json`：它在本项目的非 Robolectric 单测里会抛 `not mocked`，
 * 而"索引怎么解析"恰恰是最该被单测锁死的逻辑（字段缺失、老格式、半截下载）。
 *
 * 容错策略（**永不抛异常给 UI**，拿不准就返回 null 让调用方走全量/降级）：
 * - 整段必须是**一个括号配平的 JSON 对象**（尾部除空白外不能有别的字符）——
 *   半截下载的索引不可用，直接判 null；
 * - `url` 为空/缺失 ⇒ null（没有可安装目标的索引没有意义）；
 * - 其余字段缺失/类型不对 ⇒ 取默认值（schema=0、distro=""/version=""、sha256=""、size=0、env=null）；
 * - `patch` 必须 `from`/`url`/`sha256` 三者齐全才构造，否则 null（没有校验值的补丁绝不装）。
 */
object RootfsIndexParser {

    fun parse(json: String): RootfsIndex? {
        val out = CoreNative.op("rootfs_index.parse", json) ?: return null
        if (out.isEmpty()) return null
        val p = out.split('\n', limit = 13)
        if (p.size < 13) return null
        fun unhex(s: String): String = RootfsRuntimeCodec.unhex(s)
        fun optHex(s: String): String? = if (s == "-") null else unhex(s)
        val patch = if (p[8] == "1") {
            PatchRef(
                from = unhex(p[9]).lowercase(),
                url = unhex(p[10]),
                sha256 = unhex(p[11]),
                size = p[12].toLongOrNull() ?: 0L,
            )
        } else {
            null
        }
        return RootfsIndex(
            schema = p[0].toIntOrNull() ?: 0,
            distro = unhex(p[1]),
            version = unhex(p[2]),
            env = optHex(p[3])?.lowercase(),
            url = unhex(p[4]),
            sha256 = unhex(p[5]),
            size = p[6].toLongOrNull() ?: 0L,
            manifestUrl = optHex(p[7]),
            patch = patch,
        )
    }
}

/**
 * 索引抓取。先试 GitHub 原始地址，再试 gh-proxy 镜像（[RootfsDownloader.withMirrorFallback]）；
 * 全部失败或解析不出来就返回 null，**由调用方决定降级**（设置页保留老的 manifest/Releases 提示路径）。
 */
object RootfsIndexFetcher {

    /**
     * 滚动 Release `latest` 里的固定资产名（协议 §4）。
     *
     * ⚠️ 地址里的 `zhengdao`（证道主仓）**不是漏改的旧路径**：索引与 Debian 环境包是主仓
     * 2026-10-23 那次发布挂到 `latest` 上的，**至今仍在**（本批 2026-10-28 实测：`latest` = `v2.2.1`，
     * 资产 8 件，含 `rootfs-index.json` 469 B 与 `debian-13.7-base-arm64.tar.zst` 200 MB）
     * ⇒ 这条 URL 现在**确实取得到文件**，不是死链。
     *
     * 但**发布端已断**，断在本批当天：主仓 `d698ea03`（10-28 08:31）把「本次要不要重建 RootFS」
     * 改成恒 `false`；`c331db18`（10-28 09:34）删掉 `build.yml` 里 8 个 RootFS 步骤（qemu 构建 →
     * Ed25519 签名 → `gh release upload latest`）。构建脚本 `rootfs/build-rootfs.sh` 现在**只在本仓**，
     * 而本仓唯一的 `.github/workflows/ci.yml` 没有一步跑它 ⇒ 两仓的 CI 都不会再产出、也不会再发布索引。
     * 说人话：`latest` 上是**存量资产**——新装能装上，但环境包与索引从此不会有更新，
     * 直到有人把发布链重建起来。
     *
     * 发布链重建状态（2026-12-18）：本仓 `.github/workflows/rootfs.yml` 已用与 13.7 同一套
     * 裁剪规则构建并发布 `rootfs-13.8-2026.12.19`，产出全量包、清单、13.7→13.8 增量补丁、
     * 索引与 Ed25519 签名；索引已用本机生产私钥签发并通过 `sign-rootfs-index.py --verify` 校验。
     * 这里指向该签名的 13.8 索引；`ProotLauncher.DEFAULT_ROOTFS_URL` 同步指向 13.8 全量包。
     */
    const val URL =
        "https://github.com/pisces19860207/zhengdao-term/releases/download/rootfs-13.8-2026.12.19/rootfs-index.json"

    /**
     * 索引签名公钥（32 字节 raw 的 base64），固化在 APK 里。
     *
     * 为什么单独一把、而不是复用 `agents.json` 那把：发布主密钥只在本机签名器里、
     * **绝不进 CI**；而索引是**构建产物**，必须由 CI 在构建时签 ⇒ 给它一把
     * **只用于签索引**的密钥：公钥进 APK，私钥只以 GitHub Secret 形式存在。
     * 代价是**换密钥要发一次新 App**（公钥在里面）——这是这条链的固有成本，写在这里免得将来踩。
     *
     * 生成与签发：`python tools/sign-rootfs-index.py --genkey`；签发默认作用于 `rootfs-out/rootfs-index.json`。
     */
    const val INDEX_SIGNING_PUBKEY_B64 = "o504TEF3eRPtLicRzp7qBF5AJyTam4voaO89tGYgxxk="

    /** 签名边车地址：索引同目录下的同名 `.sig`（与 `agents.json.sig` 同一约定）。 */
    fun signatureUrl(indexUrl: String): String = "$indexUrl.sig"

    /**
     * 验签（纯函数，JVM 可测）。
     *
     * ⚠️ 必须对**原始字节**验：签名覆盖文件全部字节，先 trim 再验恒败
     * （2026-10-04 在 manifest 上实测踩过，恰好差末尾一个换行）。
     *
     * 计算走 `ui/Ed25519Verify`（Rust 核心优先 + 平台对拍，见 ERRATA E-051）——
     * 与 agents 清单**同一条入口**：此前索引这条直连平台实现，等于同一信任链上
     * 有两种验证强度，而 Rust 侧的真实签名输入只覆盖了清单。
     *
     * @param publicKeyBase64 仅测试会传入别的公钥（错钥方向要能覆盖）；生产走默认值。
     */
    fun verifySignature(
        indexBytes: ByteArray,
        signatureBase64: String,
        publicKeyBase64: String = INDEX_SIGNING_PUBKEY_B64,
    ): Boolean = try {
        val sig = Base64.getDecoder().decode(signatureBase64.trim())
        val pub = Base64.getDecoder().decode(publicKeyBase64)
        check(pub.size == 32) { "索引公钥配置非法（长度 ${pub.size} ≠ 32）" }
        Ed25519Verify.verify(pub, sig, indexBytes, "索引")
    } catch (t: Throwable) {
        Log.w("RootfsIndexFetcher", "索引验签异常（视为失败）: ${t.message}")
        false
    }

    /**
     * 抓取索引：**先验签、后解析**（顺序不可颠倒）。
     *
     * 为什么索引需要签名：索引里的 sha256 与被校验的包在**同一个 Release** 里，
     * 所以"能改包的人也能顺手改哈希"——sha256 只能防传输损坏，防不住发布端被篡改。
     * 只有"发布方私钥签名 + App 内置公钥验签"才能让这种情况变成**装不上**而不是照单全收。
     * 这与 `agents.json` 的处理一致（那边是"验签不过 = 整份拒绝"）。
     *
     * 三种失败**必须由调用方看得见区分**（[FetchResult]），不能都表现成"没查到更新"：
     * ① 一个源都拿不到 → [FetchResult.Unreachable]（网络/源不可达）；
     * ② 拿到但**没有合法签名** → [FetchResult.Unsigned]（未验证的 sha256 不能当校验值）；
     * ③ 有签名但**验不过** → [FetchResult.BadSignature]（安全事件，必须留痕）。
     *
     * 多源策略（这是 267 的核心之一）：**每个源各自取索引 + 各自的 `.sig` 各自验**，
     * 任一源通过即通过。理由：签名是密码学结论，不分通道；而镜像（ghfast.top / gh-proxy）
     * 常把 404/限流变成 200 + HTML 错误页，把那种响应当"签名不符"会误报"发布端被篡改"。
     * 因此格式不合法的 `.sig` 一律算**该源没给签名**，不算篡改。
     *
     * @param fetchBytes 取字节的注入口（仅测试会换掉；生产走 [RootfsDownloader.fetchBytes]）。
     */
    fun fetch(
        indexUrl: String = URL,
        fetchBytes: (String) -> ByteArray? = RootfsDownloader::fetchBytes,
    ): FetchResult {
        var badSigSource: String? = null
        var unsignedSource: String? = null
        var malformedSource: String? = null
        for (u in RootfsDownloader.withMirrorFallback(indexUrl)) {
            val bytes = runCatching { fetchBytes(u) }.getOrNull() ?: continue
            val sig = runCatching { fetchBytes(signatureUrl(u)) }.getOrNull()
                ?.toString(Charsets.UTF_8)
                ?.let { normalizeSignature(it) }
            if (sig == null) {
                if (unsignedSource == null) unsignedSource = u
                continue
            }
            if (!verifySignature(bytes, sig)) {
                if (badSigSource == null) badSigSource = u
                Log.w("RootfsIndexFetcher", "该源的索引验签不通过：$u")
                continue
            }
            val parsed = runCatching {
                RootfsIndexParser.parse(String(bytes, Charsets.UTF_8))
            }.getOrNull()
            if (parsed == null) {
                if (malformedSource == null) malformedSource = u
                continue
            }
            Log.i("RootfsIndexFetcher", "索引验签通过：$u")
            return FetchResult.Ok(parsed, u)
        }
        badSigSource?.let {
            // 到了这里说明所有源都没通过，且至少有一个源给出了"格式合法但验不过"的签名。
            RunLog.log(
                "环境索引验签失败：内容与发布方签名不符（发布源可能被篡改，或签名密钥已更换）。" +
                    "已拒绝使用该索引，联网安装已停止",
            )
            return FetchResult.BadSignature(it)
        }
        malformedSource?.let { return FetchResult.Malformed(it) }
        unsignedSource?.let { return FetchResult.Unsigned(it) }
        Log.w("RootfsIndexFetcher", "索引抓取失败（已试全部源，一个字节都没拿到）")
        return FetchResult.Unreachable
    }

    /**
     * 签名格式预检：base64 解出**恰好 64 字节**（Ed25519 签名长度）才算"这个源给了签名"。
     *
     * 为什么要有这一步（而不是直接 `verifySignature` 拿到 false 就判篡改）：
     * 镜像把 `404 Not Found` 变成 `200` + 一页 HTML 是常态（实测 ghfast.top 会返回图文错误页）。
     * 那种字节 base64 解不出来，判成"篡改"就是冤枉发布方；但也不能放行 ——
     * 它照样落进 [FetchResult.Unsigned]，而 [IndexTrust] 对 Unsigned 同样是拒绝安装。
     *
     * @return 去掉空白后的签名串；格式不合法返回 null。
     */
    fun normalizeSignature(raw: String): String? {
        val s = CoreNative.op("runtime.index_normalize_signature", raw) ?: return null
        return s.takeIf { it.isNotEmpty() }
    }


    /**
     * 索引抓取的四种结果。
     *
     * 为什么要密封类型而不是 `RootfsIndex?`：以前一律返回 null，调用方无法区分
     * "没网"与"验签不过"，最终两者都退化成"拿明文 `$url.sha256` 校验"——
     * 而那份 sha256 与包同源，能改包的人也能改它，等于**验签白做**（267 前的真实状态）。
     */
    sealed interface FetchResult {
        /** 验签通过 + 解析成功。 */
        data class Ok(val index: RootfsIndex, val source: String) : FetchResult

        /** 一个源都没拿到索引字节（网络不通 / 资产不存在 / 全被拦）。 */
        data object Unreachable : FetchResult

        /** 拿到了索引，但没有任何源给出格式合法的签名（缺 `.sig` / 空 / 不是 64 字节 base64）。 */
        data class Unsigned(val source: String) : FetchResult

        /** 拿到了索引和格式合法的签名，但验不过：**可能被篡改，也可能密钥已轮换**。 */
        data class BadSignature(val source: String) : FetchResult

        /** 验签通过但解析不出来（半截索引 / 脏数据）。 */
        data class Malformed(val source: String) : FetchResult
    }
}
