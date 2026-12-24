// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/**
 * OSC 133（FinalTerm shell integration）命令生命周期状态机。
 *
 * 输入是 [com.example.zhengdao.zd.terminal.TerminalSession] 转发的语义标记：
 * - `A` / `B`：提示符开始 / 结束，表示 shell 已回到可输入状态；
 * - `C`：命令行已提交，命令开始执行；
 * - `D`：命令结束，可能带退出码（缺失时由 JNI 传 -1）。
 *
 * 纯 Kotlin、无 Android 依赖，时钟可注入，便于 JVM 单测。按 pane 分别记账，主屏与分屏
 * 可以同时各跑一条命令。OSC 133 可由任意来宾程序伪造，这里只产出时间线/通知事件，
 * 不参与危险命令判定等安全边界。
 */
class SemanticCommandTracker(
    private val nowMs: () -> Long = System::currentTimeMillis,
) {

    sealed interface Event {
        data class CommandStarted(
            val paneId: Int,
            val command: String,
            val startedAtMs: Long,
        ) : Event

        data class CommandFinished(
            val paneId: Int,
            val command: String,
            val startedAtMs: Long,
            val endedAtMs: Long,
            val durationMs: Long,
            val exitCode: Int?,
        ) : Event
    }

    private data class RunningCommand(
        val paneId: Int,
        val command: String,
        val startedAtMs: Long,
    )

    private val promptActive = mutableMapOf<Int, Boolean>()
    private val running = mutableMapOf<Int, RunningCommand>()

    /**
     * 处理一个语义标记。
     *
     * 规则：
     * - 首个只有 `D` 的提示符（会话启动时的 PROMPT_COMMAND）没有对应的 C，忽略；
     * - `D` 没有正在运行的命令（或 pane 不匹配）忽略；
     * - 空白命令（用户直接回车）不记时间线；
     * - 同一条命令运行中再收到 `C` / `A` / `B` 不打断它，避免命令输出里的伪造标记把状态搅乱。
     *
     * @param mark ASCII 字符 `'A'..'D'`
     * @param paneId 宿主 pane ID（1 主屏，2 分屏）
     * @param command 仅在 C 时使用：从屏幕提示符后提取的命令文本
     * @param exitCode 仅在 D 时使用；-1 表示 shell 未给出退出码
     */
    fun onMark(mark: Int, paneId: Int, command: String?, exitCode: Int): Event? {
        return when (mark) {
            MARK_PROMPT_START, MARK_PROMPT_END -> {
                if (!running.containsKey(paneId)) promptActive[paneId] = true
                null
            }
            MARK_COMMAND_START -> {
                if (running.containsKey(paneId)) return null
                if (promptActive[paneId] != true) return null
                promptActive[paneId] = false
                val trimmed = command?.trim().orEmpty()
                if (trimmed.isEmpty()) return null
                val started = nowMs()
                running[paneId] = RunningCommand(paneId, trimmed, started)
                Event.CommandStarted(paneId, trimmed, started)
            }
            MARK_COMMAND_END -> {
                val active = running.remove(paneId) ?: return null
                val ended = nowMs()
                Event.CommandFinished(
                    paneId = active.paneId,
                    command = active.command,
                    startedAtMs = active.startedAtMs,
                    endedAtMs = ended,
                    durationMs = (ended - active.startedAtMs).coerceAtLeast(0L),
                    exitCode = exitCode.takeIf { it >= 0 },
                )
            }
            else -> null
        }
    }

    /** 会话结束/重启：丢弃全部状态。 */
    fun reset() {
        promptActive.clear()
        running.clear()
    }

    /** 某个 pane 已退出（例如分屏里敲了 exit）：只清该 pane，其余 pane 不受影响。 */
    fun forgetPane(paneId: Int) {
        promptActive.remove(paneId)
        running.remove(paneId)
    }

    companion object {
        const val MARK_PROMPT_START = 'A'.code
        const val MARK_PROMPT_END = 'B'.code
        const val MARK_COMMAND_START = 'C'.code
        const val MARK_COMMAND_END = 'D'.code
    }
}