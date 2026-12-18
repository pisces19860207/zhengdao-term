// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

import com.example.zhengdao.rust.CoreNative

/**
 * 输入码点换算规则（纯函数）：把输入法提交的文本、软键盘字符与 Ctrl/Alt 修饰
 * 统一折算成写入 pty 的 Unicode 码点。
 *
 * 口径：
 * - 输入法提交的文本里若含控制字符（如换行），按终端惯例折成 Ctrl 组合（CR 以 `\r` 送出）；
 * - Shift 对字母做 ASCII 大写；
 * - Ctrl 组合：a–z/A–Z → 1..26；空格/`2`→0；`[`/`3`→ESC；`\`/`4`→0x1c；`]`/`5`→0x1d；
 *   `^`/`6`→0x1e；`_`/`7`/`/`→0x1f；`8`→DEL(0x7f)；
 * - Alt 不改变码点，由调用方经 `TerminalSession.writeCodePoint(prependEscape, cp)` 前置 ESC。
 */
object TerminalInputRules {

    const val UNICODE_REPLACEMENT_CHAR = 0xFFFD

    /** 输入法提交文本里单个码点的初步折算结果。 */
    data class SoftTransform(val codePoint: Int, val controlHeld: Boolean)

    /** 最终写入终端的码点（`prependEscape` 为 true 时由会话层前置 ESC）。 */
    data class ResolvedKey(val codePoint: Int, val prependEscape: Boolean)

    /**
     * 输入法提交文本中单个码点的软键盘规则（Shift 大写 + 内嵌控制字符 → Ctrl 组合）。
     */
    @JvmStatic
    fun transformCommittedCodePoint(codePointIn: Int, shiftDown: Boolean): SoftTransform {
        CoreNative.op(
            "term.input_transform_committed",
            codePointIn.toString(),
            if (shiftDown) "1" else "0",
        )?.let { out ->
            val parts = out.split('\t')
            val cp = parts.getOrNull(0)?.toIntOrNull()
            val control = parts.getOrNull(1)?.toIntOrNull()
            if (cp != null && control != null) return SoftTransform(cp, control == 1)
        }
        var codePoint = codePointIn
        if (shiftDown) codePoint = Character.toUpperCase(codePoint)
        var controlHeld = false
        if (codePoint <= 31 && codePoint != 27) {
            if (codePoint == '\n'.code) codePoint = '\r'.code
            controlHeld = true
            codePoint = when (codePoint) {
                31 -> '_'.code
                30 -> '^'.code
                29 -> ']'.code
                28 -> '\\'.code
                else -> codePoint + 96
            }
        }
        return SoftTransform(codePoint, controlHeld)
    }

    /** Ctrl 组合码点映射（不开启时原样返回）。 */
    @JvmStatic
    fun applyControl(codePointIn: Int, controlDown: Boolean): Int {
        CoreNative.op(
            "term.input_apply_control",
            codePointIn.toString(),
            if (controlDown) "1" else "0",
        )?.toIntOrNull()?.let { return it }
        var codePoint = codePointIn
        if (!controlDown) return codePoint
        when {
            codePoint in 'a'.code..'z'.code -> codePoint = codePoint - 'a'.code + 1
            codePoint in 'A'.code..'Z'.code -> codePoint = codePoint - 'A'.code + 1
            codePoint == ' '.code || codePoint == '2'.code -> codePoint = 0
            codePoint == '['.code || codePoint == '3'.code -> codePoint = 27
            codePoint == '\\'.code || codePoint == '4'.code -> codePoint = 28
            codePoint == ']'.code || codePoint == '5'.code -> codePoint = 29
            codePoint == '^'.code || codePoint == '6'.code -> codePoint = 30
            codePoint == '_'.code || codePoint == '7'.code || codePoint == '/'.code -> codePoint = 31
            codePoint == '8'.code -> codePoint = 127
        }
        return codePoint
    }

    /** 把「事件修饰 + 粘滞修饰」合成最终码点与 Alt 前置 ESC 标志。 */
    @JvmStatic
    fun resolve(codePointIn: Int, controlDown: Boolean, altDown: Boolean): ResolvedKey {
        CoreNative.op(
            "term.input_resolve",
            codePointIn.toString(),
            if (controlDown) "1" else "0",
            if (altDown) "1" else "0",
        )?.let { out ->
            val parts = out.split('\t')
            val cp = parts.getOrNull(0)?.toIntOrNull()
            val alt = parts.getOrNull(1)?.toIntOrNull()
            if (cp != null && alt != null) return ResolvedKey(cp, alt == 1)
        }
        return ResolvedKey(applyControl(codePointIn, controlDown), altDown)
    }

    /** 把一段提交文本拆成 Unicode 码点（孤立代理项替换为 U+FFFD）。 */
    @JvmStatic
    fun codePointsOf(text: CharSequence): List<Int> {
        val result = ArrayList<Int>(text.length)
        var i = 0
        while (i < text.length) {
            val c = text[i]
            if (Character.isHighSurrogate(c)) {
                if (i + 1 < text.length && Character.isLowSurrogate(text[i + 1])) {
                    result.add(Character.toCodePoint(c, text[i + 1]))
                    i += 2
                } else {
                    result.add(UNICODE_REPLACEMENT_CHAR)
                    i++
                }
            } else if (Character.isLowSurrogate(c)) {
                result.add(UNICODE_REPLACEMENT_CHAR)
                i++
            } else {
                result.add(c.code)
                i++
            }
        }
        return result
    }
}