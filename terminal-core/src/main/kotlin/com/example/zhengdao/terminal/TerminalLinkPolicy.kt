// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。

package com.example.zhengdao.terminal

import java.util.Locale

/**
 * 终端链接打开策略（scheme allowlist ＋ 安全确认）—— §4.6 安全层。
 *
 * 设计依据：《证道-浏览器Tab技术选型与架构草案-2026-10-13》v1.1 §4.6 安全层；
 * 源头为 10-12 审计报告要求："外部 URI 必须做 scheme allowlist 与安全确认，
 * 避免终端内容任意跳转"（② 文档原文）。
 *
 * 立场：终端输出**不可信**——任何程序都能打印伪装链接，这与"用户在地址栏主动输入"
 * 有本质区别。故：
 * - http/https → **host 不在信任簿 ⇒ CONFIRM**（弹框显示完整目标 URL，防"显示 A 跳 B"
 *   钓鱼）；host 在信任簿 ⇒ 直接在 App 内打开（第四刀 2026-10-27 起，本仓没有内置浏览器，
 *   实际实现是把 URL 交给系统浏览器，见 TerminalActivity.openInBrowser）；
 * - mailto:/tel: 等有明确接收者的 → 交系统处理；
 * - intent:// / file:// / content:// / 自定义 scheme → **默认拒绝**（终端内容任意跳转的最大面）。
 *
 * 边界（§4.6）：终端链接点击是**用户行为**——不经 §4.5 桥、不触发脱敏；
 * 脱敏红线只盖"流向 agent 的数据"，不盖用户自己看。
 *
 * ## 第二十一批（2026-10-18）：「假安全」修成真闸门
 * 旧版 `needsConfirm` 恒 `false`、`classify` 从不产出 `CONFIRM`——界面上写着
 * "首次域名二次确认"，代码里这条判据是空的（接线审计 P1）。本版：
 * 1. `needsConfirm(url, trusted)` 与 `classify(url, trusted)` **同源**——判据只有一个
 *    私有函数 [verdictFor]，两个入口都走它（派工单 J1：不许一个说确认、一个说直接开）；
 * 2. 信任簿（trusted）由调用方持有（TerminalActivity 会话内记忆），本 object
 *    **不存状态**——纯函数、JVM 直测、无 Android API（scheme/host 都是手写解析，
 *    不碰 `android.net.Uri`，否则单测里全是 stub）；
 * 3. 信任簿上限 [MAX_TRUSTED]：会话内记忆，防把内存点爆。
 */
object TerminalLinkPolicy {

    enum class Verdict {
        /** 在 App 内打开（信任簿内的 http/https）。第四刀起本仓无内置浏览器，实现＝交系统浏览器。 */
        OPEN_IN_APP,
        /** 交系统处理（mailto/tel 等）。 */
        OPEN_SYSTEM,
        /** 弹框显示完整 URL，用户确认后再开（信任簿外的域名）。 */
        CONFIRM,
        /** 拒绝（危险 scheme）。 */
        REJECT,
    }

    /** 放行的 scheme（http/https 走 App 内；mailto/tel 走系统）。 */
    private val SYSTEM_HANDLED = setOf("mailto", "tel", "sms", "geo")

    /** 一律拒绝的 scheme（终端内容不可信，§4.6）。 */
    private val DENIED = setOf("intent", "file", "content", "android-app")

    /** 信任簿域名数上限（会话内记忆；调用方负责裁切，本 object 只给口径）。 */
    const val MAX_TRUSTED = 64

    /** 链接原文长度上限（OSC 8 自身有更小上限；这里防止异常超长输入拖慢解析）。 */
    private const val MAX_URL_LENGTH = 8192

    /**
     * 分类 verdict（**纯函数**；判据本体，[needsConfirm] 也调它）。
     *
     * @param url 点击的链接原文
     * @param trusted 已信任域名簿（host，建议小写；比较时统一小写，大小写不敏感）
     */
    fun classify(url: String, trusted: Set<String> = emptySet()): Verdict {
        // 安全判定只走本文件的严格解析：不委托 JNI 的第二套 host 口径，避免两边对
        // 反斜杠 / 控制字符 / 畸形 authority 得出不同 host（解析差异 = 钓鱼入口）。
        return verdictFor(url, trusted)
    }

    /**
     * 要不要弹二次确认（**纯函数**，JVM 直测）。
     *
     * 与 [classify] 同源：`needsConfirm == (classify == CONFIRM)`——旧版这里恒
     * `false` 的"假安全"就是这么烂掉的（J1 的靶子）。
     */
    fun needsConfirm(url: String, trusted: Set<String> = emptySet()): Boolean =
        classify(url, trusted) == Verdict.CONFIRM

    /** 唯一判据（两个入口都调它——别在这里之外再写第二套口径）。 */
    private fun verdictFor(url: String, trusted: Set<String>): Verdict {
        val scheme = schemeOf(url) ?: return Verdict.REJECT // 无 scheme 的不是有效链接
        return when (scheme) {
            "http", "https" -> {
                val host = hostOf(url)?.lowercase(Locale.ROOT) ?: return Verdict.REJECT // http 无 host ⇒ 不可信
                if (trusted.any { it.lowercase(Locale.ROOT) == host }) Verdict.OPEN_IN_APP else Verdict.CONFIRM
            }
            in SYSTEM_HANDLED -> Verdict.OPEN_SYSTEM
            in DENIED -> Verdict.REJECT
            else -> Verdict.REJECT // 未知自定义 scheme 默认拒（白名单外）
        }
    }

    /** 明确禁止出现在链接里的字符：控制字符、空白、反斜杠、双向控制/零宽字符。 */
    private fun hasUnsafeUrlChars(url: String): Boolean {
        if (url.isEmpty() || url.length > MAX_URL_LENGTH) return true
        for (ch in url) {
            if (ch.isISOControl() || ch.isWhitespace() || ch == '\\') return true
            if (ch in '\u202A'..'\u202E' || ch in '\u2066'..'\u2069') return true
            if (ch == '\u200E' || ch == '\u200F' || ch == '\uFEFF') return true
        }
        return false
    }

    /**
     * scheme 纯解析（RFC 3986：ASCII 字母开头，后接 ASCII 字母/数字/`+`/`-`/`.`）。
     *
     * 不碰 `android.net.Uri`：那个是 Android stub，JVM 单测里 `scheme` 拿不到值。
     */
    fun schemeOf(url: String): String? {
        if (hasUnsafeUrlChars(url)) return null
        val i = url.indexOf(':')
        if (i <= 0) return null
        val s = url.substring(0, i)
        if (!isAsciiLetter(s.first())) return null
        if (!s.all { isAsciiLetterOrDigit(it) || it == '+' || it == '-' || it == '.' }) return null
        return s.lowercase(Locale.ROOT)
    }

    /**
     * host 纯解析（**不含端口、不含 userinfo**；信任簿按 host 记，端口不影响信任）。
     *
     * 覆盖：`host` / `host:port` / `user@host:port` / `[::1]:8080`；没有 `://`
     * authorities 的形态返回 null（调用方按 REJECT 处理）。
     *
     * 严格拒绝：控制字符/空白/反斜杠/双向控制字符、非 ASCII host、空标签、
     * 前后点、连续点、非法端口、畸形 IPv6 字面量。宁可拒绝让用户复制地址，
     * 也不接受宿主与系统浏览器解析不一致的 URL。
     */
    fun hostOf(url: String): String? {
        if (hasUnsafeUrlChars(url)) return null
        val marker = "://"
        val start = url.indexOf(marker)
        if (start < 0) return null
        // `://` 前必须是合法 scheme，且不能把后面的 `://` 当 authority 起点。
        schemeOf(url) ?: return null
        if (url.indexOf(':') != start) return null
        var authority = url.substring(start + marker.length)
        val end = authority.indexOfFirst { it in "/?#" }
        if (end >= 0) authority = authority.substring(0, end)
        if (authority.isEmpty()) return null
        // userinfo：取最后一段 @ 之后（@ 允许出现在 userinfo 里，取最后一个）
        val at = authority.lastIndexOf('@')
        if (at >= 0) authority = authority.substring(at + 1)
        if (authority.isEmpty()) return null
        // IPv6 字面量：[::1]:8080 ⇒ ::1
        if (authority.startsWith("[")) {
            val close = authority.indexOf(']')
            if (close <= 1) return null
            val host = authority.substring(1, close)
            if (!isValidIpv6Host(host)) return null
            val rest = authority.substring(close + 1)
            if (rest.isNotEmpty() && !isValidPort(rest)) return null
            return host
        }
        // 裸 host[:port]：只接受一个冒号（未加括号的 IPv6 一律拒绝）
        val colon = authority.indexOf(':')
        if (colon >= 0) {
            if (authority.indexOf(':', colon + 1) >= 0) return null
            if (!isValidPort(authority.substring(colon))) return null
            authority = authority.substring(0, colon)
        }
        if (!isValidHostname(authority)) return null
        return authority
    }

    private fun isAsciiLetter(ch: Char): Boolean = ch in 'a'..'z' || ch in 'A'..'Z'

    private fun isAsciiLetterOrDigit(ch: Char): Boolean = isAsciiLetter(ch) || ch in '0'..'9'

    private fun isValidPort(part: String): Boolean {
        if (!part.startsWith(':') || part.length !in 2..6) return false
        val digits = part.substring(1)
        if (digits.any { it !in '0'..'9' }) return false
        val port = digits.toIntOrNull() ?: return false
        return port in 1..65535
    }

    private fun isValidHostname(host: String): Boolean {
        if (host.isEmpty() || host.length > 253) return false
        if (host.startsWith('.') || host.endsWith('.') || host.contains("..")) return false
        val labels = host.split('.')
        if (labels.any { it.isEmpty() || it.length > 63 }) return false
        if (labels.any { label ->
                !label.all { isAsciiLetterOrDigit(it) || it == '-' } ||
                    label.startsWith('-') || label.endsWith('-')
            }
        ) return false
        return true
    }

    private fun isValidIpv6Host(host: String): Boolean {
        if (host.isEmpty() || host.length > 45 || !host.contains(':')) return false
        return host.all {
            it in '0'..'9' || it.lowercaseChar() in 'a'..'f' || it == ':' || it == '.'
        }
    }
}
