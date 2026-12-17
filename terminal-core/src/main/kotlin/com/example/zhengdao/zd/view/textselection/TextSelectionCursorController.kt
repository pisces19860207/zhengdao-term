// 本文件原为 Termux terminal-view（Apache-2.0，v0.119.0-beta.3）衍生文件，已改写为 Kotlin；
// 修改点见 PROVENANCE.md §3。
package com.example.zhengdao.zd.view.textselection

import android.content.ClipboardManager
import android.content.Context
import android.graphics.Rect
import android.text.TextUtils
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import com.example.zhengdao.termcore.R
import com.example.zhengdao.zd.terminal.TerminalBuffer
import com.example.zhengdao.zd.view.TerminalView
import kotlin.math.max
import kotlin.math.roundToInt

class TextSelectionCursorController(private val terminalView: TerminalView) : CursorController {

    private val mStartHandle: TextSelectionHandleView
    private val mEndHandle: TextSelectionHandleView
    private var mStoredSelectedText: String? = null
    private var mIsSelectingText = false
    private var mShowStartTime = System.currentTimeMillis()
    private val mHandleHeight: Int
    private var mSelX1 = -1
    private var mSelX2 = -1
    private var mSelY1 = -1
    private var mSelY2 = -1
    private var mActionMode: ActionMode? = null

    val ACTION_COPY = 1
    val ACTION_PASTE = 2
    val ACTION_MORE = 3

    init {
        mStartHandle = TextSelectionHandleView(terminalView, this, TextSelectionHandleView.LEFT)
        mEndHandle = TextSelectionHandleView(terminalView, this, TextSelectionHandleView.RIGHT)
        mHandleHeight = max(mStartHandle.getHandleHeight(), mEndHandle.getHandleHeight())
    }

    override fun show(event: MotionEvent) {
        setInitialTextSelectionPosition(event)
        mStartHandle.positionAtCursor(mSelX1, mSelY1, true)
        mEndHandle.positionAtCursor(mSelX2 + 1, mSelY2, true)
        setActionModeCallBacks()
        mShowStartTime = System.currentTimeMillis()
        mIsSelectingText = true
    }

    override fun hide(): Boolean {
        if (!isActive()) return false
        if (System.currentTimeMillis() - mShowStartTime < 300) return false
        mStartHandle.hide()
        mEndHandle.hide()
        mActionMode?.finish()
        mSelX1 = -1
        mSelY1 = -1
        mSelX2 = -1
        mSelY2 = -1
        mIsSelectingText = false
        return true
    }

    override fun render() {
        if (!isActive()) return
        mStartHandle.positionAtCursor(mSelX1, mSelY1, false)
        mEndHandle.positionAtCursor(mSelX2 + 1, mSelY2, false)
        mActionMode?.invalidate()
    }

    fun setInitialTextSelectionPosition(event: MotionEvent) {
        val columnAndRow = terminalView.getColumnAndRow(event, true) ?: return
        mSelX1 = columnAndRow[0]
        mSelX2 = columnAndRow[0]
        mSelY1 = columnAndRow[1]
        mSelY2 = columnAndRow[1]
        val emulator = terminalView.mEmulator ?: return
        val screen: TerminalBuffer = emulator.screen
        if (screen.getSelectedText(mSelX1, mSelY1, mSelX1, mSelY1) != " ") {
            while (mSelX1 > 0 &&
                screen.getSelectedText(mSelX1 - 1, mSelY1, mSelX1 - 1, mSelY1) != ""
            ) {
                mSelX1--
            }
            while (mSelX2 < emulator.mColumns - 1 &&
                screen.getSelectedText(mSelX2 + 1, mSelY1, mSelX2 + 1, mSelY1) != ""
            ) {
                mSelX2++
            }
        }
    }

    fun setActionModeCallBacks() {
        val callback = object : ActionMode.Callback {
            override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
                val show = MenuItem.SHOW_AS_ACTION_IF_ROOM or MenuItem.SHOW_AS_ACTION_WITH_TEXT
                val clipboard = terminalView.context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                menu.add(Menu.NONE, ACTION_COPY, Menu.NONE, R.string.copy_text).setShowAsAction(show)
                menu.add(Menu.NONE, ACTION_PASTE, Menu.NONE, R.string.paste_text)
                    .setEnabled(clipboard != null && clipboard.hasPrimaryClip())
                    .setShowAsAction(show)
                menu.add(Menu.NONE, ACTION_MORE, Menu.NONE, R.string.text_selection_more)
                return true
            }

            override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean = false

            override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
                if (!isActive()) return true
                when (item.itemId) {
                    ACTION_COPY -> {
                        val selectedText = getSelectedText()
                        terminalView.mTermSession?.onCopyTextToClipboard(selectedText)
                        terminalView.stopTextSelectionMode()
                    }
                    ACTION_PASTE -> {
                        terminalView.stopTextSelectionMode()
                        terminalView.mTermSession?.onPasteTextFromClipboard()
                    }
                    ACTION_MORE -> {
                        mStoredSelectedText = getSelectedText()
                        terminalView.stopTextSelectionMode()
                        terminalView.showContextMenu()
                    }
                }
                return true
            }

            override fun onDestroyActionMode(mode: ActionMode) {}
        }

        mActionMode = terminalView.startActionMode(object : ActionMode.Callback2() {
            override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean =
                callback.onCreateActionMode(mode, menu)

            override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean = false

            override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean =
                callback.onActionItemClicked(mode, item)

            override fun onDestroyActionMode(mode: ActionMode) {}

            override fun onGetContentRect(mode: ActionMode, view: View, outRect: Rect) {
                val renderer = terminalView.mRenderer
                val fontWidth = renderer?.getFontWidth() ?: 1f
                val lineSpacing = renderer?.getFontLineSpacing() ?: 1
                var x1 = (mSelX1 * fontWidth).roundToInt()
                var x2 = (mSelX2 * fontWidth).roundToInt()
                val y1 = (mSelY1 - 1 - terminalView.getTopRow()) * lineSpacing
                val y2 = (mSelY2 + 1 - terminalView.getTopRow()) * lineSpacing
                if (x1 > x2) {
                    val tmp = x1
                    x1 = x2
                    x2 = tmp
                }
                val terminalBottom = terminalView.bottom
                var top = y1 + mHandleHeight
                var bottom = y2 + mHandleHeight
                if (top > terminalBottom) top = terminalBottom
                if (bottom > terminalBottom) bottom = terminalBottom
                outRect.set(x1, top, x2, bottom)
            }
        }, ActionMode.TYPE_FLOATING)
    }

    override fun updatePosition(handle: TextSelectionHandleView, x: Int, y: Int) {
        val emulator = terminalView.mEmulator ?: return
        val screen = emulator.screen
        val scrollRows = screen.activeRows - emulator.mRows
        if (handle === mStartHandle) {
            mSelX1 = terminalView.getCursorX(x.toFloat())
            mSelY1 = terminalView.getCursorY(y.toFloat())
            if (mSelX1 < 0) mSelX1 = 0
            if (mSelY1 < -scrollRows) {
                mSelY1 = -scrollRows
            } else if (mSelY1 > emulator.mRows - 1) {
                mSelY1 = emulator.mRows - 1
            }
            if (mSelY1 > mSelY2) mSelY1 = mSelY2
            if (mSelY1 == mSelY2 && mSelX1 > mSelX2) mSelX1 = mSelX2
            if (!emulator.isAlternateBufferActive) {
                var topRow = terminalView.getTopRow()
                if (mSelY1 <= topRow) {
                    topRow--
                    if (topRow < -scrollRows) topRow = -scrollRows
                } else if (mSelY1 >= topRow + emulator.mRows) {
                    topRow++
                    if (topRow > 0) topRow = 0
                }
                terminalView.setTopRow(topRow)
            }
            mSelX1 = getValidCurX(screen, mSelY1, mSelX1)
        } else {
            mSelX2 = terminalView.getCursorX(x.toFloat())
            mSelY2 = terminalView.getCursorY(y.toFloat())
            if (mSelX2 < 0) mSelX2 = 0
            if (mSelY2 < -scrollRows) {
                mSelY2 = -scrollRows
            } else if (mSelY2 > emulator.mRows - 1) {
                mSelY2 = emulator.mRows - 1
            }
            if (mSelY1 > mSelY2) mSelY2 = mSelY1
            if (mSelY1 == mSelY2 && mSelX1 > mSelX2) mSelX2 = mSelX1
            if (!emulator.isAlternateBufferActive) {
                var topRow = terminalView.getTopRow()
                if (mSelY2 <= topRow) {
                    topRow--
                    if (topRow < -scrollRows) topRow = -scrollRows
                } else if (mSelY2 >= topRow + emulator.mRows) {
                    topRow++
                    if (topRow > 0) topRow = 0
                }
                terminalView.setTopRow(topRow)
            }
            mSelX2 = getValidCurX(screen, mSelY2, mSelX2)
        }
        terminalView.invalidate()
    }

    private fun getValidCurX(screen: TerminalBuffer, cy: Int, cx: Int): Int {
        val line = screen.getSelectedText(0, cy, cx, cy)
        return if (!TextUtils.isEmpty(line)) DisplayColumnIndex.validCursorColumn(line, cx) else cx
    }

    fun decrementYTextSelectionCursors(decrement: Int) {
        mSelY1 -= decrement
        mSelY2 -= decrement
    }

    override fun onTouchEvent(event: MotionEvent): Boolean = false

    override fun onTouchModeChanged(isInTouchMode: Boolean) {
        if (!isInTouchMode) terminalView.stopTextSelectionMode()
    }

    override fun onDetached() {}

    override fun isActive(): Boolean = mIsSelectingText

    fun getSelectors(sel: IntArray?) {
        if (sel == null || sel.size != 4) return
        sel[0] = mSelY1
        sel[1] = mSelY2
        sel[2] = mSelX1
        sel[3] = mSelX2
    }

    fun getSelectedText(): String =
        terminalView.mEmulator?.getSelectedText(mSelX1, mSelY1, mSelX2, mSelY2) ?: ""

    fun getStoredSelectedText(): String? = mStoredSelectedText

    fun unsetStoredSelectedText() {
        mStoredSelectedText = null
    }

    fun getActionMode(): ActionMode? = mActionMode

    fun isSelectionStartDragged(): Boolean = mStartHandle.isDragging()

    fun isSelectionEndDragged(): Boolean = mEndHandle.isDragging()
}
