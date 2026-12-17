// 本文件原为 Termux terminal-view（Apache-2.0，v0.119.0-beta.3）衍生文件，已改写为 Kotlin；
// 保留证道全部补丁（输入法类型、光标按格重绘、选词守卫、高亮倍率、链接点按等）。修改点见 PROVENANCE.md §3。
package com.example.zhengdao.zd.view

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.graphics.Canvas
import android.graphics.Typeface
import android.util.AttributeSet
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.Menu
import android.view.MotionEvent
import android.view.View
import android.view.autofill.AutofillManager
import android.view.autofill.AutofillValue
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import com.example.zhengdao.zd.terminal.TerminalEmulator
import com.example.zhengdao.zd.terminal.TerminalSession
import com.example.zhengdao.zd.view.textselection.TextSelectionCursorController

/** 显示并交互 TerminalSession 的 View。 */
class TerminalView(context: Context, attributes: AttributeSet?) : View(context, attributes) {

    /** 当前会话与仿真器。 */
    var mTermSession: TerminalSession? = null

    var mEmulator: TerminalEmulator? = null

    var mRenderer: TerminalRenderer? = null

    var mClient: TerminalViewClient? = null

    /** 证道定制（输入回归页）：IME 事件观察者。 */
    interface ImeProbeObserver {
        fun onImeEvent(kind: String, text: String)
    }

    var mImeProbeObserver: ImeProbeObserver? = null

    private val mSelectionController = TerminalSelectionController(this)
    private val mCursorBlinker = TerminalCursorBlinker(this)
    private val mSizeResolver = TerminalSizeResolver(this)
    private var mCursorInvisibleIgnoreOnce = false

    /** 顶部显示行：范围 -activeTranscriptRows .. 0。 */
    internal var mTopRow = 0
    internal var mDefaultSelectors = intArrayOf(-1, -1, -1, -1)

    private val mGestureController = TerminalGestureController(this)

    /** 非零时表示最后一次收到的组合字符码点。 */
    internal var mCombiningAccent = 0

    private val mA11yDelegate = TerminalA11yDelegate(this)
    private val mImeBridge = TerminalImeBridge(this)

    fun setTerminalViewClient(client: TerminalViewClient?) {
        this.mClient = client
    }

    fun setIsTerminalViewKeyLoggingEnabled(value: Boolean) {
        sKeyLoggingEnabled = value
    }

    /** 把 TerminalSession 绑定到本视图。 */
    fun attachSession(session: TerminalSession): Boolean {
        if (session === mTermSession) return false
        setTopRow(0, false)
        mTermSession = session
        mEmulator = null
        mCombiningAccent = 0
        updateSize()
        isVerticalScrollBarEnabled = true
        return true
    }

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? =
        mImeBridge.onCreateInputConnection(outAttrs)

    override fun computeVerticalScrollRange(): Int =
        if (mEmulator == null) 1 else mEmulator!!.screen.activeRows

    override fun computeVerticalScrollExtent(): Int =
        if (mEmulator == null) 1 else mEmulator!!.mRows

    override fun computeVerticalScrollOffset(): Int =
        if (mEmulator == null) 1 else mEmulator!!.screen.activeRows + mTopRow - mEmulator!!.mRows

    fun onScreenUpdated() {
        onScreenUpdated(false)
    }

    fun onScreenUpdated(skipScrollingIn: Boolean) {
        val emulator = mEmulator ?: return
        var skipScrolling = skipScrollingIn
        val rowsInHistory = emulator.screen.activeTranscriptRows
        if (mTopRow < -rowsInHistory) setTopRow(-rowsInHistory)

        if (isSelectingText() || emulator.isAutoScrollDisabled) {
            val rowShift = emulator.getScrollCounter()
            if (-mTopRow + rowShift > rowsInHistory) {
                if (isSelectingText()) stopTextSelectionMode()
                if (emulator.isAutoScrollDisabled) {
                    setTopRow(-rowsInHistory)
                    skipScrolling = true
                }
            } else {
                skipScrolling = true
                setTopRow(mTopRow - rowShift)
                decrementYTextSelectionCursors(rowShift)
            }
        }

        if (!skipScrolling && mTopRow != 0) {
            if (mTopRow < -3) awakenScrollBars()
            setTopRow(0)
        }

        emulator.clearScrollCounter()
        invalidate()
        if (mA11yDelegate.isAccessibilityEnabled()) contentDescription = getText()
    }

    fun onContextMenuClosed(menu: Menu?) {
        unsetStoredSelectedText()
    }

    fun setTextSize(textSize: Int) {
        mSizeResolver.setTextSize(textSize)
    }

    fun setTypeface(newTypeface: Typeface) {
        mSizeResolver.setTypeface(newTypeface)
    }

    /** 行高倍率（1.0 = 字体原生行高）。 */
    fun setLineHeightMultiplier(multiplier: Float) {
        mSizeResolver.setLineHeightMultiplier(multiplier)
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun isOpaque(): Boolean = true

    /** 事件位置对应的零基列/行。 */
    fun getColumnAndRow(event: MotionEvent, relativeToScroll: Boolean): IntArray? {
        val renderer = mRenderer ?: return null
        val column = (event.x / renderer.mFontWidth).toInt()
        val row = rowForY(
            event.y,
            renderer.mFontLineSpacingAndAscent,
            renderer.mFontLineSpacing,
            if (relativeToScroll) mTopRow else 0,
        )
        return intArrayOf(column, row)
    }

    internal fun doScroll(event: MotionEvent, rowsDown: Int) {
        mGestureController.doScroll(event, rowsDown)
    }

    internal fun awakenScrollBarsSuper(): Boolean = awakenScrollBars()

    override fun onGenericMotionEvent(event: MotionEvent): Boolean =
        mGestureController.onGenericMotionEvent(event)

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean =
        mGestureController.onTouchEvent(event)

    override fun onKeyPreIme(keyCode: Int, event: KeyEvent): Boolean =
        mImeBridge.onKeyPreIme(keyCode, event)

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        mImeBridge.onKeyDown(keyCode, event)

    fun inputCodePoint(
        eventSource: Int,
        codePoint: Int,
        controlDownFromEvent: Boolean,
        leftAltDownFromEvent: Boolean,
    ) {
        mImeBridge.inputCodePoint(eventSource, codePoint, controlDownFromEvent, leftAltDownFromEvent)
    }

    fun handleKeyCode(keyCode: Int, keyMod: Int): Boolean =
        mImeBridge.handleKeyCode(keyCode, keyMod)

    fun handleKeyCodeAction(keyCode: Int, keyMod: Int): Boolean =
        mImeBridge.handleKeyCodeAction(keyCode, keyMod)

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean =
        mImeBridge.onKeyUp(keyCode, event)

    internal fun onKeyPreImeSuper(keyCode: Int, event: KeyEvent): Boolean =
        super.onKeyPreIme(keyCode, event)

    internal fun onKeyDownSuper(keyCode: Int, event: KeyEvent): Boolean =
        super.onKeyDown(keyCode, event)

    internal fun onKeyUpSuper(keyCode: Int, event: KeyEvent): Boolean =
        super.onKeyUp(keyCode, event)

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        mSizeResolver.onSizeChanged()
    }

    fun updateSize() {
        mSizeResolver.updateSize()
    }

    internal fun refreshEmulatorDependents() {
        mEmulator?.let { mCursorBlinker.setEmulator(it) }
    }

    override fun onDraw(canvas: Canvas) {
        val emulator = mEmulator
        if (emulator == null) {
            canvas.drawColor(0XFF000000.toInt())
        } else {
            val sel = mDefaultSelectors
            mSelectionController.getSelectors(sel)
            mRenderer?.render(emulator, canvas, mTopRow, sel[0], sel[1], sel[2], sel[3])
            mSelectionController.renderTextSelection()
        }
    }

    fun getCurrentSession(): TerminalSession? = mTermSession

    private fun getText(): CharSequence {
        val emulator = mEmulator ?: return ""
        return emulator.screen.getSelectedText(0, mTopRow, emulator.mColumns, mTopRow + emulator.mRows)
    }

    fun getCursorX(x: Float): Int = (x / (mRenderer?.mFontWidth ?: 1f)).toInt()

    fun getCursorY(y: Float): Int {
        val renderer = mRenderer ?: return rowForY(y, 0, 1, mTopRow)
        return rowForY(y, renderer.mFontLineSpacingAndAscent, renderer.mFontLineSpacing, mTopRow)
    }

    fun getPointX(cxIn: Int): Int {
        val emulator = mEmulator ?: return 0
        var cx = cxIn
        if (cx > emulator.mColumns) cx = emulator.mColumns
        return Math.round(cx * (mRenderer?.mFontWidth ?: 1f))
    }

    fun getPointY(cy: Int): Int = (cy - mTopRow) * (mRenderer?.mFontLineSpacing ?: 1)

    fun getTopRow(): Int = mTopRow

    fun setTopRow(topRow: Int) {
        setTopRow(topRow, true)
    }

    fun setTopRow(topRow: Int, updateEmulator: Boolean) {
        mTopRow = topRow
        if (updateEmulator) mEmulator?.setTopRow(mTopRow)
    }

    override fun autofill(value: AutofillValue?) {
        if (value != null) mA11yDelegate.autofill(value)
    }

    override fun getAutofillType(): Int = mA11yDelegate.getAutofillType()

    override fun getAutofillHints(): Array<String>? = mA11yDelegate.getAutofillHints()

    override fun getAutofillValue(): AutofillValue = mA11yDelegate.getAutofillValue()

    override fun getImportantForAutofill(): Int = mA11yDelegate.getImportantForAutofill()

    fun getAutoFillManagerService(): AutofillManager? = mA11yDelegate.getAutoFillManagerService()

    fun isAutoFillEnabled(): Boolean = mA11yDelegate.isAutoFillEnabled()

    @Synchronized
    fun requestAutoFillUsername() {
        mA11yDelegate.requestAutoFillUsername()
    }

    @Synchronized
    fun requestAutoFillPassword() {
        mA11yDelegate.requestAutoFillPassword()
    }

    @Synchronized
    fun requestAutoFill(autoFillHints: Array<String>?) {
        mA11yDelegate.requestAutoFill(autoFillHints)
    }

    @Synchronized
    fun cancelRequestAutoFill() {
        mA11yDelegate.cancelRequestAutoFill()
    }

    @Synchronized
    fun setTerminalCursorBlinkerRate(blinkRate: Int): Boolean = mCursorBlinker.setRate(blinkRate)

    @Synchronized
    fun setTerminalCursorBlinkerState(start: Boolean, startOnlyIfCursorEnabled: Boolean) {
        mCursorBlinker.setState(start, startOnlyIfCursorEnabled)
    }

    private fun stopTerminalCursorBlinker() {
        mCursorBlinker.stop()
    }

    fun isSelectingText(): Boolean = mSelectionController.isSelectingText()

    fun getSelectedText(): String? = mSelectionController.getSelectedText()

    val storedSelectedText: String?
        get() = mSelectionController.getStoredSelectedText()

    fun unsetStoredSelectedText() {
        mSelectionController.unsetStoredSelectedText()
    }

    fun startTextSelectionMode(event: MotionEvent) {
        mSelectionController.startTextSelectionMode(event)
    }

    fun stopTextSelectionMode() {
        mSelectionController.stopTextSelectionMode()
    }

    private fun decrementYTextSelectionCursors(decrement: Int) {
        mSelectionController.decrementYTextSelectionCursors(decrement)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        mSelectionController.onViewAttached()
        if (mEmulator != null) setTerminalCursorBlinkerState(true, false)
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        stopTerminalCursorBlinker()
        mSelectionController.onViewDetached()
    }

    internal fun hideFloatingToolbar() {
        mSelectionController.hideFloatingToolbar()
    }

    fun updateFloatingToolbarVisibility(event: MotionEvent) {
        mSelectionController.updateFloatingToolbarVisibility(event)
    }

    companion object {
        private var sKeyLoggingEnabled = false

        internal fun isKeyLoggingEnabled(): Boolean = sKeyLoggingEnabled

        const val TERMINAL_CURSOR_BLINK_RATE_MIN = 100
        const val TERMINAL_CURSOR_BLINK_RATE_MAX = 2000

        const val KEY_EVENT_SOURCE_SOFT_KEYBOARD = 0

        @JvmField
        val KEY_EVENT_SOURCE_VIRTUAL_KEYBOARD = KeyCharacterMap.VIRTUAL_KEYBOARD

        /** 纵向像素 → 行（纯函数，供 JVM 单测钉住）。 */
        @JvmStatic
        fun rowForY(y: Float, lineSpacingAndAscent: Int, lineSpacing: Int, topRow: Int): Int =
            ((y - lineSpacingAndAscent) / lineSpacing).toInt() + topRow
    }
}
