// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.view

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.text.TextUtils
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.widget.Scroller
import com.example.zhengdao.zd.terminal.TerminalEmulator
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * 手势与滚动职责：持有 GestureAndScaleRecognizer 与 Scroller，把手势/滚轮换算成终端滚轮事件或回滚滚动。
 * 证道第一方代码（从 TerminalView 搬出）；保留滚轮每回调封顶 MAX_WHEEL_ROWS = 10 等补丁。
 */
internal class TerminalGestureController(private val mView: TerminalView) :
    GestureAndScaleRecognizer.Listener {

    val mGestureRecognizer: GestureAndScaleRecognizer
    val mScroller: Scroller

    var mScrollRemainder = 0f
    var mScaleFactor = 1f

    private var mMouseScrollStartX = -1
    private var mMouseScrollStartY = -1
    private var mMouseStartDownTime = -1L
    private var mScrolledWithFinger = false

    /**
     * 证道 P1-d 🟡-6：**每次 onScroll 回调**最多向 guest 转发多少行滚轮事件。
     * 只限制发出去的事件条数，mScrollRemainder 仍按真实行数结算，不累积滚动漂移。
     */
    private val MAX_WHEEL_ROWS = 10

    init {
        val context = mView.context
        mGestureRecognizer = GestureAndScaleRecognizer(context, this)
        mScroller = Scroller(context)
    }

    override fun onUp(event: MotionEvent): Boolean {
        mScrollRemainder = 0f
        val emulator = mView.mEmulator
        if (emulator != null && emulator.isMouseTrackingActive &&
            !event.isFromSource(InputDevice.SOURCE_MOUSE) &&
            !mView.isSelectingText() && !mScrolledWithFinger
        ) {
            sendMouseEventCode(event, TerminalEmulator.MOUSE_LEFT_BUTTON, true)
            sendMouseEventCode(event, TerminalEmulator.MOUSE_LEFT_BUTTON, false)
            return true
        }
        mScrolledWithFinger = false
        return false
    }

    override fun onSingleTapUp(event: MotionEvent): Boolean {
        val emulator = mView.mEmulator ?: return true
        if (mView.isSelectingText()) {
            mView.stopTextSelectionMode()
            return true
        }
        val colRow = mView.getColumnAndRow(event, false)
        if (colRow != null) {
            val uri = emulator.screen.getLinkAt(colRow[1], colRow[0])
            if (uri != null && mView.mClient?.onLinkOpen(uri) == true) {
                return true
            }
        }
        mView.requestFocus()
        mView.mClient?.onSingleTapUp(event)
        return true
    }

    override fun onScroll(e: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
        if (mView.mEmulator == null) return true
        if (mView.isSelectingText()) {
            mScrollRemainder = 0f
            return true
        }
        var dy = distanceY
        val emulator = mView.mEmulator!!
        if (emulator.isMouseTrackingActive && !e.isFromSource(InputDevice.SOURCE_MOUSE)) {
            dy += mScrollRemainder
            val lineSpacing = mView.mRenderer?.mFontLineSpacing ?: 1
            val wheelRows = (dy / lineSpacing).toInt()
            mScrollRemainder = dy - wheelRows * lineSpacing
            if (wheelRows != 0) {
                val clampedRows = max(-MAX_WHEEL_ROWS, min(MAX_WHEEL_ROWS, wheelRows))
                val button = if (clampedRows > 0) {
                    TerminalEmulator.MOUSE_WHEELDOWN_BUTTON
                } else {
                    TerminalEmulator.MOUSE_WHEELUP_BUTTON
                }
                for (i in 0 until abs(clampedRows)) {
                    sendMouseEventCode(e, button, true)
                    sendMouseEventCode(e, button, false)
                }
            }
            mScrolledWithFinger = true
            return true
        }
        if (e.isFromSource(InputDevice.SOURCE_MOUSE)) {
            sendMouseEventCode(e, TerminalEmulator.MOUSE_LEFT_BUTTON_MOVED, true)
        } else {
            mScrolledWithFinger = true
            dy += mScrollRemainder
            val lineSpacing = mView.mRenderer?.mFontLineSpacing ?: 1
            val deltaRows = (dy / lineSpacing).toInt()
            mScrollRemainder = dy - deltaRows * lineSpacing
            doScroll(e, deltaRows)
        }
        return true
    }

    override fun onScale(focusX: Float, focusY: Float, scale: Float): Boolean {
        if (mView.mEmulator == null || mView.isSelectingText()) return true
        mScaleFactor *= scale
        mScaleFactor = mView.mClient?.onScale(mScaleFactor) ?: mScaleFactor
        return true
    }

    override fun onFling(e2: MotionEvent, velocityX: Float, velocityY: Float): Boolean {
        if (mView.mEmulator == null) return true
        if (mView.isSelectingText()) {
            mScroller.forceFinished(true)
            mScrollRemainder = 0f
            return true
        }
        if (!mScroller.isFinished) return true

        val mouseTrackingAtStartOfFling = mView.mEmulator!!.isMouseTrackingActive
        val scale = 0.25f
        if (mouseTrackingAtStartOfFling) {
            mScroller.fling(
                0, 0, 0, -(velocityY * scale).toInt(), 0, 0,
                -mView.mEmulator!!.mRows / 2, mView.mEmulator!!.mRows / 2,
            )
        } else {
            mScroller.fling(
                0, mView.mTopRow, 0, -(velocityY * scale).toInt(), 0, 0,
                -mView.mEmulator!!.screen.activeTranscriptRows, 0,
            )
        }

        mView.post(object : Runnable {
            private var mLastY = 0
            override fun run() {
                if (mView.mEmulator == null) {
                    mScroller.abortAnimation()
                    return
                }
                if (mouseTrackingAtStartOfFling != mView.mEmulator!!.isMouseTrackingActive) {
                    mScroller.abortAnimation()
                    return
                }
                if (mScroller.isFinished) return
                val more = mScroller.computeScrollOffset()
                val newY = mScroller.currY
                val diff = if (mouseTrackingAtStartOfFling) (newY - mLastY) else (newY - mView.mTopRow)
                doScroll(e2, diff)
                mLastY = newY
                if (more) mView.post(this)
            }
        })
        return true
    }

    override fun onDown(x: Float, y: Float): Boolean = false

    override fun onDoubleTap(e: MotionEvent): Boolean = false

    override fun onLongPress(e: MotionEvent) {
        if (mGestureRecognizer.isInProgress()) return
        if (mView.mClient?.onLongPress(e) == true) return
        if (!mView.isSelectingText()) {
            mView.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            mView.startTextSelectionMode(e)
        }
    }

    fun sendMouseEventCode(e: MotionEvent, button: Int, pressed: Boolean) {
        val columnAndRow = mView.getColumnAndRow(e, false) ?: return
        var x = columnAndRow[0] + 1
        var y = columnAndRow[1] + 1
        if (pressed && (button == TerminalEmulator.MOUSE_WHEELDOWN_BUTTON ||
                button == TerminalEmulator.MOUSE_WHEELUP_BUTTON)
        ) {
            if (mMouseStartDownTime == e.downTime) {
                x = mMouseScrollStartX
                y = mMouseScrollStartY
            } else {
                mMouseStartDownTime = e.downTime
                mMouseScrollStartX = x
                mMouseScrollStartY = y
            }
        }
        mView.mEmulator?.sendMouseEvent(button, x, y, pressed)
    }

    fun doScroll(event: MotionEvent, rowsDown: Int) {
        val up = rowsDown < 0
        val amount = abs(rowsDown)
        for (i in 0 until amount) {
            val emulator = mView.mEmulator ?: return
            if (emulator.isMouseTrackingActive) {
                sendMouseEventCode(
                    event,
                    if (up) TerminalEmulator.MOUSE_WHEELUP_BUTTON else TerminalEmulator.MOUSE_WHEELDOWN_BUTTON,
                    true,
                )
            } else if (emulator.isAlternateBufferActive) {
                mView.handleKeyCode(if (up) KeyEvent.KEYCODE_DPAD_UP else KeyEvent.KEYCODE_DPAD_DOWN, 0)
            } else {
                mView.setTopRow(
                    min(
                        0,
                        max(
                            -emulator.screen.activeTranscriptRows,
                            mView.mTopRow + if (up) -1 else 1,
                        ),
                    ),
                )
                if (!mView.awakenScrollBarsSuper()) mView.invalidate()
            }
        }
    }

    fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if (mView.mEmulator != null && event.isFromSource(InputDevice.SOURCE_MOUSE) &&
            event.action == MotionEvent.ACTION_SCROLL
        ) {
            val up = event.getAxisValue(MotionEvent.AXIS_VSCROLL) > 0.0f
            doScroll(event, if (up) -3 else 3)
            return true
        }
        return false
    }

    fun onTouchEvent(event: MotionEvent): Boolean {
        val emulator = mView.mEmulator ?: return true
        val action = event.action
        if (mView.isSelectingText()) {
            mView.updateFloatingToolbarVisibility(event)
            mGestureRecognizer.onTouchEvent(event)
            return true
        } else if (event.isFromSource(InputDevice.SOURCE_MOUSE)) {
            if (event.isButtonPressed(MotionEvent.BUTTON_SECONDARY)) {
                if (action == MotionEvent.ACTION_DOWN) mView.showContextMenu()
                return true
            } else if (event.isButtonPressed(MotionEvent.BUTTON_TERTIARY)) {
                val clipboardManager = mView.context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                val clipData: ClipData? = clipboardManager.primaryClip
                if (clipData != null && clipData.itemCount > 0) {
                    val clipItem = clipData.getItemAt(0)
                    val text = clipItem?.coerceToText(mView.context)
                    if (!TextUtils.isEmpty(text)) mView.mEmulator?.paste(text.toString())
                }
            } else if (emulator.isMouseTrackingActive) {
                when (event.action) {
                    MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP ->
                        sendMouseEventCode(event, TerminalEmulator.MOUSE_LEFT_BUTTON, event.action == MotionEvent.ACTION_DOWN)
                    MotionEvent.ACTION_MOVE ->
                        sendMouseEventCode(event, TerminalEmulator.MOUSE_LEFT_BUTTON_MOVED, true)
                }
            }
        }
        mGestureRecognizer.onTouchEvent(event)
        return true
    }
}
