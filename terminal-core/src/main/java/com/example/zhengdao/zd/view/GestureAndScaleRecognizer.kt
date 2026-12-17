// 本文件原为 Termux terminal-view（Apache-2.0）衍生文件，已改写为 Kotlin。
package com.example.zhengdao.zd.view

import android.content.Context
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector

/** GestureDetector 与 ScaleGestureDetector 的组合识别器。 */
internal class GestureAndScaleRecognizer(context: Context, private val mListener: Listener) {

    interface Listener {
        fun onSingleTapUp(e: MotionEvent): Boolean
        fun onDoubleTap(e: MotionEvent): Boolean
        fun onScroll(e2: MotionEvent, dx: Float, dy: Float): Boolean
        fun onFling(e: MotionEvent, velocityX: Float, velocityY: Float): Boolean
        fun onScale(focusX: Float, focusY: Float, scale: Float): Boolean
        fun onDown(x: Float, y: Float): Boolean
        fun onUp(e: MotionEvent): Boolean
        fun onLongPress(e: MotionEvent)
    }

    private val mGestureDetector: GestureDetector
    private val mScaleDetector: ScaleGestureDetector
    var isAfterLongPress = false

    init {
        mGestureDetector = GestureDetector(
            context,
            object : GestureDetector.SimpleOnGestureListener() {
                override fun onScroll(e1: MotionEvent?, e2: MotionEvent, dx: Float, dy: Float): Boolean =
                    mListener.onScroll(e2, dx, dy)

                override fun onFling(e1: MotionEvent?, e2: MotionEvent, velocityX: Float, velocityY: Float): Boolean =
                    mListener.onFling(e2, velocityX, velocityY)

                override fun onDown(e: MotionEvent): Boolean = mListener.onDown(e.x, e.y)

                override fun onLongPress(e: MotionEvent) {
                    mListener.onLongPress(e)
                    isAfterLongPress = true
                }
            },
            null,
            true, // ignoreMultitouch
        )

        mGestureDetector.setOnDoubleTapListener(object : GestureDetector.OnDoubleTapListener {
            override fun onSingleTapConfirmed(e: MotionEvent): Boolean = mListener.onSingleTapUp(e)

            override fun onDoubleTap(e: MotionEvent): Boolean = mListener.onDoubleTap(e)

            override fun onDoubleTapEvent(e: MotionEvent): Boolean = true
        })

        mScaleDetector = ScaleGestureDetector(
            context,
            object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
                override fun onScaleBegin(detector: ScaleGestureDetector): Boolean = true

                override fun onScale(detector: ScaleGestureDetector): Boolean =
                    mListener.onScale(detector.focusX, detector.focusY, detector.scaleFactor)
            },
        )
        mScaleDetector.isQuickScaleEnabled = false
    }

    fun onTouchEvent(event: MotionEvent) {
        mGestureDetector.onTouchEvent(event)
        mScaleDetector.onTouchEvent(event)
        when (event.action) {
            MotionEvent.ACTION_DOWN -> isAfterLongPress = false
            MotionEvent.ACTION_UP -> if (!isAfterLongPress) {
                // 长按后抬手不移动光标（vim 鼠标事件场景）。
                mListener.onUp(event)
            }
        }
    }

    fun isInProgress(): Boolean = mScaleDetector.isInProgress
}
