// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/** 会话与其客户端之间的回调接口（由 Rust 仿真核心经 JNI 同步派发）。 */
interface TerminalSessionClient {

    fun onTextChanged(changedSession: TerminalSession)

    fun onTitleChanged(changedSession: TerminalSession)

    fun onSessionFinished(finishedSession: TerminalSession)

    fun onCopyTextToClipboard(session: TerminalSession, text: String)

    fun onPasteTextFromClipboard(session: TerminalSession?)

    fun onBell(session: TerminalSession)

    fun onColorsChanged(session: TerminalSession)

    /** OSC 133 语义标记（ASCII `'A'..'D'`）；默认空实现，兼容没有 shell 集成的会话。 */
    fun onSemanticMark(session: TerminalSession, mark: Int, exitCode: Int) {}

    fun onTerminalCursorStateChange(state: Boolean)

    fun setTerminalShellPid(session: TerminalSession, pid: Int)

    fun getTerminalCursorStyle(): Int?

    fun logError(tag: String, message: String)

    fun logWarn(tag: String, message: String)

    fun logInfo(tag: String, message: String)

    fun logDebug(tag: String, message: String)

    fun logVerbose(tag: String, message: String)

    fun logStackTraceWithMessage(tag: String, message: String, e: Exception)

    fun logStackTrace(tag: String, e: Exception)
}
