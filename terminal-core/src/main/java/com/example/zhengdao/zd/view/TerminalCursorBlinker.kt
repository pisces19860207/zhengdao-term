// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.view

import android.os.Handler
import android.os.Looper
import com.example.zhengdao.zd.terminal.TerminalEmulator
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max

/**
 * 光标闪烁：定时器 + 重绘（证道第一方代码，从 TerminalView 原样搬出）。
 * 闪烁时只重绘光标那一格（invalidateCursorCell），停止时置空 Runnable 断开引用链。
 */
internal class TerminalCursorBlinker(private val mView: TerminalView) {

    private var mHandler: Handler? = null
    private var mRunnable: BlinkerRunnable? = null
    private var mRate = 0

    fun setEmulator(emulator: TerminalEmulator) {
        mRunnable?.setEmulator(emulator)
    }

    @Synchronized
    fun setRate(blinkRate: Int): Boolean {
        val result: Boolean
        if (blinkRate != 0 && (blinkRate < TerminalView.TERMINAL_CURSOR_BLINK_RATE_MIN ||
                blinkRate > TerminalView.TERMINAL_CURSOR_BLINK_RATE_MAX)
        ) {
            mView.mClient?.logError(
                LOG_TAG,
                "The cursor blink rate must be in between ${TerminalView.TERMINAL_CURSOR_BLINK_RATE_MIN}-" +
                    "${TerminalView.TERMINAL_CURSOR_BLINK_RATE_MAX}: $blinkRate",
            )
            mRate = 0
            result = false
        } else {
            mView.mClient?.logVerbose(LOG_TAG, "Setting cursor blinker rate to $blinkRate")
            mRate = blinkRate
            result = true
        }
        if (mRate == 0) {
            mView.mClient?.logVerbose(LOG_TAG, "Cursor blinker disabled")
            stop()
        }
        return result
    }

    @Synchronized
    fun setState(start: Boolean, startOnlyIfCursorEnabled: Boolean) {
        stop()
        val emulator = mView.mEmulator ?: return
        emulator.setCursorBlinkingEnabled(false)
        if (start) {
            if (mRate < TerminalView.TERMINAL_CURSOR_BLINK_RATE_MIN ||
                mRate > TerminalView.TERMINAL_CURSOR_BLINK_RATE_MAX
            ) {
                return
            } else if (startOnlyIfCursorEnabled && !emulator.isCursorEnabled) {
                if (TerminalView.isKeyLoggingEnabled()) {
                    mView.mClient?.logVerbose(
                        LOG_TAG,
                        "Ignoring call to start cursor blinker since cursor is not enabled",
                    )
                }
                return
            }
            if (TerminalView.isKeyLoggingEnabled()) {
                mView.mClient?.logVerbose(LOG_TAG, "Starting cursor blinker with the blink rate $mRate")
            }
            if (mHandler == null) mHandler = Handler(Looper.getMainLooper())
            val runnable = BlinkerRunnable(emulator, mRate)
            mRunnable = runnable
            emulator.setCursorBlinkingEnabled(true)
            runnable.run()
        }
    }

    @Synchronized
    fun stop() {
        val handler = mHandler
        val runnable = mRunnable
        if (handler != null && runnable != null) {
            if (TerminalView.isKeyLoggingEnabled()) {
                mView.mClient?.logVerbose(LOG_TAG, "Stopping cursor blinker")
            }
            handler.removeCallbacks(runnable)
            mRunnable = null
        }
    }

    private fun invalidateCursorCell() {
        val emulator = mView.mEmulator
        val renderer = mView.mRenderer
        if (emulator == null || renderer == null) {
            mView.invalidate()
            return
        }
        if (!emulator.isCursorEnabled) return
        if (mView.mTopRow != 0) {
            mView.invalidate()
            return
        }
        val screenRow = emulator.cursorRow - mView.mTopRow
        val cursorCol = emulator.cursorCol
        if (screenRow < 0 || screenRow >= emulator.mRows ||
            cursorCol < 0 || cursorCol >= emulator.mColumns
        ) {
            mView.invalidate()
            return
        }
        val lineSpacing = renderer.mFontLineSpacing
        val fontWidth = renderer.mFontWidth
        val baseline = renderer.mFontLineSpacingAndAscent + (screenRow + 1) * lineSpacing.toFloat()
        val left = dirtyLeftForCursor(cursorCol, fontWidth)
        val right = ceil((cursorCol + 2) * fontWidth).toInt() + 1
        val top = floor(baseline - lineSpacing).toInt() - 2
        val bottom = ceil(baseline).toInt() + 2
        mView.invalidate(left, top, right, bottom)
    }

    private inner class BlinkerRunnable(
        private var mEmulator: TerminalEmulator,
        private val mBlinkRate: Int,
    ) : Runnable {
        var mCursorVisible = false

        fun setEmulator(emulator: TerminalEmulator) {
            mEmulator = emulator
        }

        override fun run() {
            try {
                mCursorVisible = !mCursorVisible
                mEmulator.setCursorBlinkState(mCursorVisible)
                invalidateCursorCell()
            } finally {
                mHandler?.postDelayed(this, mBlinkRate.toLong())
            }
        }
    }

    companion object {
        private const val LOG_TAG = "TerminalView"

        /** 光标脏区左边界（供 JVM 单测钉住；与渲染器宽字符分支对齐）。 */
        @JvmStatic
        fun dirtyLeftForCursor(cursorCol: Int, fontWidth: Float): Int {
            val startColumn = max(cursorCol - 1, 0)
            return floor(startColumn * fontWidth).toInt() - 1
        }
    }
}
