// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

/** 隐藏输入法字段一次提交应产生的终端动作。 */
sealed interface ImeInputAction {
    data class WriteText(val text: String) : ImeInputAction
    data class DeleteBack(val count: Int) : ImeInputAction

    /** 先退格 [deleteBack] 次再写入 [text]：用于英文联想整词替换（如 teh → the）。 */
    data class ReplaceSuffix(val deleteBack: Int, val text: String) : ImeInputAction
    data object None : ImeInputAction
}

/** `onCommitted` 的结果：要执行的终端动作、下一次写入隐藏字段的哨兵与完整字段文本。 */
internal data class ImeCommitResult(
    val action: ImeInputAction,
    val nextSentinel: String,
    val fieldText: String,
)

/**
 * 隐藏输入法字段的增量追踪器。
 *
 * 2026-12-18 真机修复（英文键盘不能联想）：此前每次提交后都把隐藏字段清回仅含哨兵的空白，
 * 输入法看不到前文/当前词，英文候选与自动纠错全部失效（中文处于 composition 期间字段保留
 * `newValue`，所以中文正常）。现在字段**保留最近提交的文本**（前面带零宽哨兵前缀），并做
 * 前后缀 diff：
 * - 纯追加 → `WriteText(新增部分)`（连续快速输入不会重复旧字符）；
 * - 纯退格 → `DeleteBack(删除数量)`；
 * - 整词替换（输入法点候选/自动纠错，如 `teh` → `the`）→ `ReplaceSuffix(删旧后缀, 写新后缀)`；
 * - 字段内容未变（重复回调）→ `None`；
 * - 内容含换行或显式重置（回车、快捷键条、硬件键）→ 发送后清空缓冲并轮换哨兵，开启新上下文。
 *
 * 哨兵用 1–3 个零宽空格轮换，避免受控值写回相同字符串时 Compose 误判状态未变。
 */
internal class TerminalImeInputTracker(
    private val sentinelChar: Char = '\u200B',
    private val maxBuffer: Int = 256,
) {

    private var imeMarkerCount: Int = 1
    private var committedPrefix: String = ""

    /** 当前写入隐藏字段的哨兵（供初始值与组合输入补前缀使用）。 */
    val currentSentinel: String
        get() = sentinelChar.toString().repeat(imeMarkerCount)

    /** 显式清空字段上下文（回车/快捷键/硬件键/paste 后调用），返回新的哨兵。 */
    fun reset(): String {
        imeMarkerCount = if (imeMarkerCount >= 3) 1 else imeMarkerCount + 1
        committedPrefix = ""
        return currentSentinel
    }

    /** 组合输入期间同步字段里实际带的哨兵序号（不视为一次提交）。 */
    fun noteComposing(raw: String) {
        val count = leadingMarkerCount(raw)
        if (count > 0) imeMarkerCount = count
    }

    fun leadingMarkerCount(raw: String): Int {
        var count = 0
        while (count < raw.length && raw[count] == sentinelChar) count++
        return count
    }

    /** 处理一次组合结束（composition == null）时的字段文本。 */
    fun onCommitted(raw: String): ImeCommitResult {
        val markerCount = leadingMarkerCount(raw)
        val content = raw.substring(markerCount)

        val action: ImeInputAction = if (raw.isEmpty()) {
            // 输入法把哨兵也删掉了：等价于在字段空缓冲时又按了一次退格。
            val removed = committedPrefix.codePointCount(0, committedPrefix.length)
            committedPrefix = ""
            ImeInputAction.DeleteBack(if (removed > 0) removed else 1)
        } else {
            val common = commonPrefixLength(committedPrefix, content)
            val removedText = committedPrefix.substring(common)
            // 终端退格按 Unicode 码点计数：非 BMP 字符（如 emoji）在 Kotlin UTF-16 里占两格，
            // 直接传 String.length 会多退一格把前一个字符也删掉。
            val removed = removedText.codePointCount(0, removedText.length)
            val appended = content.substring(common)
            committedPrefix = content
            when {
                removed == 0 && appended.isEmpty() -> ImeInputAction.None
                removed == 0 -> ImeInputAction.WriteText(appended)
                appended.isEmpty() -> ImeInputAction.DeleteBack(removed)
                else -> ImeInputAction.ReplaceSuffix(removed, appended)
            }
        }

        if (content.any { it == '\n' || it == '\r' }) {
            // 换行后终端进入新行：清空隐藏字段上下文，避免旧命令污染新行联想/退格。
            val fresh = reset()
            return ImeCommitResult(action, fresh, fresh)
        }

        if (committedPrefix.length > maxBuffer) {
            var cut = committedPrefix.length - maxBuffer
            if (cut > 0 && committedPrefix[cut].isLowSurrogate()) cut--
            committedPrefix = committedPrefix.substring(cut)
        }
        val fieldText = currentSentinel + committedPrefix
        return ImeCommitResult(action, currentSentinel, fieldText)
    }

    private fun commonPrefixLength(a: String, b: String): Int {
        val limit = minOf(a.length, b.length)
        var i = 0
        while (i < limit && a[i] == b[i]) i++
        // 不把代理对从中间切开
        if (i > 0 && i < b.length && b[i].isLowSurrogate()) i--
        return i
    }
}