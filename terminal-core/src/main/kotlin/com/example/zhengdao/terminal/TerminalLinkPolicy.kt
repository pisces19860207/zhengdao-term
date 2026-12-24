// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。

package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative

/**
 * 终端链接打开策略（scheme allowlist ＋ 安全确认）—— §4.6 安全层。
 *
 * 立场：终端输出**不可信**——任何程序都能打印伪装链接，这与"用户在地址栏主动输入"
 * 有本质区别。故：
 * - http/https → **host 不在信任簿 ⇒ CONFIRM**（弹框显示完整目标 URL，防"显示 A 跳 B"
 *   钓鱼）；host 在信任簿 ⇒ 直接交系统浏览器打开；
 * - mailto:/tel:/sms:/geo: 等有明确接收者的 → 交系统处理（打开前仍需用户确认）；
 * - intent:// / file:// / content:// / android-app:// / 未知 scheme → **默认拒绝**。
 *
 * ## 唯一解析实现
 * scheme/host/classify 的纯规则只在 Rust `rust/core/src/ops.rs`（`scheme_of` /
 * `host_of` / `classify_link`）维护一份；本 object 只是 JNI 薄封装，不再维护第二套
 * Kotlin 解析器。原生库不可用或返回未知值时 fail-closed（classify→REJECT，
 * scheme/host→null），调用方不得据此放行。
 *
 * 信任簿（trusted）由调用方持有（Activity 会话内记忆），本 object 不存状态；
 * 上限见 [MAX_TRUSTED]。
 */
object TerminalLinkPolicy {

    enum class Verdict {
        /** 信任簿内的 http/https，直接交系统浏览器打开。 */
        OPEN_IN_APP,
        /** 交系统处理（mailto/tel/sms/geo）。 */
        OPEN_SYSTEM,
        /** 弹框显示完整 URL，用户确认后再开（信任簿外的域名）。 */
        CONFIRM,
        /** 拒绝（危险/未知 scheme 或畸形链接）。 */
        REJECT,
    }

    /** 信任簿域名数上限（会话内记忆；调用方负责裁切，本 object 只给口径）。 */
    const val MAX_TRUSTED = 64

    /**
     * 分类 verdict；判据在 Rust `ops::classify_link`。
     *
     * @param url 点击的链接原文
     * @param trusted 已信任域名簿（host，大小写不敏感）
     */
    fun classify(url: String, trusted: Set<String> = emptySet()): Verdict {
        val name = CoreNative.op("link.classify", url, trusted.joinToString("\n"))
            ?: return Verdict.REJECT
        return Verdict.entries.firstOrNull { it.name == name } ?: Verdict.REJECT
    }

    /** 要不要弹二次确认（与 [classify] 同源：`needsConfirm == (classify == CONFIRM)`）。 */
    fun needsConfirm(url: String, trusted: Set<String> = emptySet()): Boolean =
        classify(url, trusted) == Verdict.CONFIRM

    /** scheme 解析薄封装；纯规则在 Rust `ops::scheme_of`。 */
    fun schemeOf(url: String): String? =
        CoreNative.op("link.scheme", url)?.takeIf { it.isNotEmpty() }

    /** host 解析薄封装；纯规则在 Rust `ops::host_of`。 */
    fun hostOf(url: String): String? =
        CoreNative.op("link.host", url)?.takeIf { it.isNotEmpty() }
}