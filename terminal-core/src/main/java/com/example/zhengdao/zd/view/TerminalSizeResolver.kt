// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.view

import android.graphics.Typeface

/**
 * 尺寸与布局职责：把 View 的像素尺寸（以及字号/字体族变更）换算成终端的行列数，并驱动会话与 emulator 跟随。
 * 证道第一方代码，随终端视图层同在 zd.view 包。
 */
internal class TerminalSizeResolver(private val mView: TerminalView) {

    /** 行高倍率（1.0 = 字体原生行高）。由本类持有，重建渲染器时始终带上。 */
    private var mLineHeightMultiplier = 1.0f

    fun setLineHeightMultiplier(multiplier: Float) {
        val normalized = if (multiplier > 0f) multiplier else 1.0f
        if (normalized == mLineHeightMultiplier) return
        mLineHeightMultiplier = normalized
        val view = mView
        val renderer = view.mRenderer ?: return
        view.mRenderer = TerminalRenderer(renderer.mTextSize, renderer.mTypeface, mLineHeightMultiplier)
        updateSize()
        view.invalidate()
    }

    fun onSizeChanged() {
        updateSize()
    }

    fun updateSize() {
        val view = mView
        val viewWidth = view.width
        val viewHeight = view.height
        val session = view.mTermSession ?: return
        val renderer = view.mRenderer ?: return
        if (viewWidth == 0 || viewHeight == 0) return

        val newColumns = maxOf(4, (viewWidth / renderer.mFontWidth).toInt())
        val newRows = maxOf(
            4,
            (viewHeight - renderer.mFontLineSpacingAndAscent) / renderer.mFontLineSpacing,
        )

        if (view.mEmulator == null ||
            newColumns != view.mEmulator!!.mColumns ||
            newRows != view.mEmulator!!.mRows
        ) {
            session.updateSize(newColumns, newRows, renderer.getFontWidth().toInt(), renderer.getFontLineSpacing())
            view.mEmulator = session.emulator
            view.mClient?.onEmulatorSet()

            view.refreshEmulatorDependents()

            var topRow = 0
            val emulator = view.mEmulator
            if (emulator != null) {
                val rowsInHistory = emulator.screen.activeTranscriptRows
                val cachedTopRow = emulator.getTopRow()
                if (cachedTopRow >= -rowsInHistory) topRow = cachedTopRow
            }
            view.setTopRow(topRow)
            view.scrollTo(0, 0)
            view.invalidate()
        }
    }

    fun setTextSize(textSize: Int) {
        val view = mView
        view.mRenderer = TerminalRenderer(
            textSize,
            view.mRenderer?.mTypeface ?: Typeface.MONOSPACE,
            mLineHeightMultiplier,
        )
        updateSize()
    }

    fun setTypeface(newTypeface: Typeface) {
        val view = mView
        val renderer = view.mRenderer ?: return
        view.mRenderer = TerminalRenderer(renderer.mTextSize, newTypeface, mLineHeightMultiplier)
        updateSize()
        view.invalidate()
    }
}
