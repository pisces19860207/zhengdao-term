// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

/** 隐藏输入法字段一次提交应产生的终端动作。 */
sealed interface ImeInputAction {
    data class WriteText(val text: String) : ImeInputAction
    data class DeleteBack(val count: Int) : ImeInputAction
    data object None : ImeInputAction
}

/** `onCommitted` 的结果：要执行的终端动作，以及下一次写入隐藏字段的哨兵。 */
internal data class ImeCommitResult(
    val action: ImeInputAction,
    val nextSentinel: String,
)

/**
 * 隐藏输入法字段的增量追踪器。
 *
 * `BasicTextField` 的受控值要等下一帧重组才会把内部缓冲清回哨兵；连续快速输入
 * （例如输入法连发、`adb input text`）时，下一次回调可能带回“旧内容 + 新字符”，
 * 若把整段缓冲当成本次提交就会重复旧字符。
 *
 * 同时，受控值如果每次写回相同的单字符哨兵，Compose 视为状态未变、不会触发重置；
 * 而且连续两次相同字符在“字段刚重置”与“字段尚未重置”之间无法只靠文本区分。
 * 因此这里给哨兵轮换 1–3 个零宽空格（ZWSP）组成的序号前缀，每次提交都换一个既不同于
 * 当前字段内容、又不同于上次写入值的序号：回调里看到的是最新序号，就说明字段确实已
 * 按我们的值重置，整段内容都是新输入；看到旧序号，则按已提交前缀做增量比对。
 */
internal class TerminalImeInputTracker(private val sentinelChar: Char = '\u200B') {

    private var imeMarkerCount: Int = 1
    private var requestedResetMarkerCount: Int = 1
    private var committedPrefix: String = ""

    /** 当前写入隐藏字段的哨兵（供初始值与组合输入补前缀使用）。 */
    val currentSentinel: String
        get() = sentinelChar.toString().repeat(imeMarkerCount)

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
        val fieldReset = markerCount > 0 && markerCount == requestedResetMarkerCount

        val action: ImeInputAction = when {
            fieldReset -> {
                committedPrefix = content
                if (content.isEmpty()) ImeInputAction.None else ImeInputAction.WriteText(content)
            }
            raw.isEmpty() -> {
                // 字段原本只有哨兵，退格把哨兵删掉了
                committedPrefix = ""
                ImeInputAction.DeleteBack(1)
            }
            content == committedPrefix -> ImeInputAction.None
            content.startsWith(committedPrefix) -> {
                val appended = content.substring(committedPrefix.length)
                committedPrefix = content
                ImeInputAction.WriteText(appended)
            }
            committedPrefix.startsWith(content) -> {
                val removed = committedPrefix.length - content.length
                committedPrefix = content
                ImeInputAction.DeleteBack(removed)
            }
            else -> {
                // 字段已按旧值重置，或输入法整段替换了缓冲
                committedPrefix = content
                if (content.isEmpty()) ImeInputAction.DeleteBack(1) else ImeInputAction.WriteText(content)
            }
        }

        // 下一个哨兵序号要同时避开：当前字段里的旧序号、刚才写入字段的序号
        var next = 1
        while (next == markerCount || next == imeMarkerCount) next++
        imeMarkerCount = next
        requestedResetMarkerCount = next
        return ImeCommitResult(action, currentSentinel)
    }
}