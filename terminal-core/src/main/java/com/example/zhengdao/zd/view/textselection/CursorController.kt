// 本文件原为 Termux terminal-view（Apache-2.0）衍生文件，已改写为 Kotlin。
package com.example.zhengdao.zd.view.textselection

import android.view.MotionEvent
import android.view.ViewTreeObserver
import com.example.zhengdao.zd.view.TerminalView

/** 选区光标控制器：管理文本中的选区手柄。 */
interface CursorController : ViewTreeObserver.OnTouchModeChangeListener {

    fun show(event: MotionEvent)

    fun hide(): Boolean

    fun render()

    fun updatePosition(handle: TextSelectionHandleView, x: Int, y: Int)

    fun onTouchEvent(event: MotionEvent): Boolean

    fun onDetached()

    fun isActive(): Boolean
}
