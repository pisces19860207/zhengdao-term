// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.view

import android.view.ActionMode
import android.view.MotionEvent
import android.view.ViewConfiguration
import com.example.zhengdao.zd.view.textselection.TextSelectionCursorController

/**
 * 选区与剪贴板职责：持有并驱动 TextSelectionCursorController（选区手柄与 ActionMode）与浮动工具条。
 * 从 TerminalView 按职责搬出（证道第一方代码，零行为变化）。
 */
internal class TerminalSelectionController(private val mView: TerminalView) {

    private var mCursorController: TextSelectionCursorController? = null

    private fun getCursorController(): TextSelectionCursorController {
        var controller = mCursorController
        if (controller == null) {
            controller = TextSelectionCursorController(mView)
            mCursorController = controller
            val observer = mView.viewTreeObserver
            observer.addOnTouchModeChangeListener(controller)
        }
        return controller
    }

    private fun showTextSelectionCursors(event: MotionEvent) {
        getCursorController().show(event)
    }

    private fun hideTextSelectionCursors(): Boolean = getCursorController().hide()

    fun renderTextSelection() {
        mCursorController?.render()
    }

    /** 把当前选区写进 4 元素数组（无选区时保持调用方给的默认值）。 */
    fun getSelectors(sel: IntArray) {
        mCursorController?.getSelectors(sel)
    }

    fun isSelectingText(): Boolean = mCursorController?.isActive() ?: false

    fun getSelectedText(): String? {
        val controller = mCursorController
        return if (isSelectingText() && controller != null) controller.getSelectedText() else null
    }

    fun getStoredSelectedText(): String? = mCursorController?.getStoredSelectedText()

    fun unsetStoredSelectedText() {
        mCursorController?.unsetStoredSelectedText()
    }

    private fun getTextSelectionActionMode(): ActionMode? = mCursorController?.getActionMode()

    fun startTextSelectionMode(event: MotionEvent) {
        if (!mView.requestFocus()) return
        showTextSelectionCursors(event)
        mView.mClient?.copyModeChanged(isSelectingText())
        mView.invalidate()
    }

    fun stopTextSelectionMode() {
        if (hideTextSelectionCursors()) {
            mView.mClient?.copyModeChanged(isSelectingText())
            mView.invalidate()
        }
    }

    fun decrementYTextSelectionCursors(decrement: Int) {
        mCursorController?.decrementYTextSelectionCursors(decrement)
    }

    fun onViewAttached() {
        mCursorController?.let { mView.viewTreeObserver.addOnTouchModeChangeListener(it) }
    }

    fun onViewDetached() {
        val controller = mCursorController ?: return
        stopTextSelectionMode()
        mView.viewTreeObserver.removeOnTouchModeChangeListener(controller)
        controller.onDetached()
    }

    private val mShowFloatingToolbar = Runnable {
        getTextSelectionActionMode()?.hide(0)
    }

    private fun showFloatingToolbar() {
        if (getTextSelectionActionMode() != null) {
            val delay = ViewConfiguration.getDoubleTapTimeout()
            mView.postDelayed(mShowFloatingToolbar, delay.toLong())
        }
    }

    fun hideFloatingToolbar() {
        if (getTextSelectionActionMode() != null) {
            mView.removeCallbacks(mShowFloatingToolbar)
            getTextSelectionActionMode()?.hide(-1)
        }
    }

    fun updateFloatingToolbarVisibility(event: MotionEvent) {
        if (getTextSelectionActionMode() != null) {
            when (event.actionMasked) {
                MotionEvent.ACTION_MOVE -> hideFloatingToolbar()
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> showFloatingToolbar()
            }
        }
    }
}
