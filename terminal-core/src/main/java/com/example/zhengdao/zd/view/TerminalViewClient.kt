// 本文件原为 Termux terminal-view（Apache-2.0，v0.119.0-beta.3）衍生文件，已改写为 Kotlin；
// 修改点见 PROVENANCE.md §3。
package com.example.zhengdao.zd.view

import android.view.KeyEvent
import android.view.MotionEvent
import com.example.zhengdao.zd.terminal.TerminalSession

/** TerminalView 与其客户端之间的通信接口。 */
interface TerminalViewClient {

    fun onScale(scale: Float): Float

    fun onSingleTapUp(e: MotionEvent)

    /** OSC 8 链接被点按：返回 true 表示已处理（不再把该次 tap 当普通点击转发）。 */
    fun onLinkOpen(uri: String): Boolean = false

    fun shouldBackButtonBeMappedToEscape(): Boolean

    fun shouldEnforceCharBasedInput(): Boolean

    fun shouldUseCtrlSpaceWorkaround(): Boolean

    fun isTerminalViewSelected(): Boolean

    fun copyModeChanged(copyMode: Boolean)

    fun onKeyDown(keyCode: Int, e: KeyEvent?, session: TerminalSession?): Boolean

    fun onKeyUp(keyCode: Int, e: KeyEvent?): Boolean

    fun onLongPress(event: MotionEvent?): Boolean

    fun readControlKey(): Boolean

    fun readAltKey(): Boolean

    fun readShiftKey(): Boolean

    fun readFnKey(): Boolean

    fun onCodePoint(codePoint: Int, ctrlDown: Boolean, session: TerminalSession?): Boolean

    fun onEmulatorSet()

    fun logError(tag: String, message: String)

    fun logWarn(tag: String, message: String)

    fun logInfo(tag: String, message: String)

    fun logDebug(tag: String, message: String)

    fun logVerbose(tag: String, message: String)

    fun logStackTraceWithMessage(tag: String, message: String, e: Exception)

    fun logStackTrace(tag: String, e: Exception)
}
