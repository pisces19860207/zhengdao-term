package com.example.zhengdao.zd.terminal

/** 会话与其客户端之间的回调接口（原 Termux TerminalSessionClient）。 */
interface TerminalSessionClient {

    fun onTextChanged(changedSession: TerminalSession)

    fun onTitleChanged(changedSession: TerminalSession)

    fun onSessionFinished(finishedSession: TerminalSession)

    fun onCopyTextToClipboard(session: TerminalSession, text: String)

    fun onPasteTextFromClipboard(session: TerminalSession?)

    fun onBell(session: TerminalSession)

    fun onColorsChanged(session: TerminalSession)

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
