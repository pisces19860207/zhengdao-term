// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.view

import android.os.SystemClock
import android.text.Editable
import android.text.InputType
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import com.example.zhengdao.zd.terminal.KeyHandler
import com.example.zhengdao.zd.terminal.TerminalEmulator

/**
 * 输入法与硬件键职责：软键盘 InputConnection（组合/提交/删除文本）与 onKeyPreIme/onKeyDown/onKeyUp
 * 及 code point 转换。证道第一方代码（从 TerminalView 搬出）。
 */
internal class TerminalImeBridge(private val mView: TerminalView) {

    fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        if (mView.mClient?.isTerminalViewSelected() == true) {
            if (mView.mClient?.shouldEnforceCharBasedInput() == true) {
                // 证道定制：普通文本类型（避免国产 ROM 强制安全键盘）
                outAttrs.inputType = InputType.TYPE_CLASS_TEXT or
                    InputType.TYPE_TEXT_VARIATION_NORMAL or
                    InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or
                    InputType.TYPE_TEXT_FLAG_MULTI_LINE
            } else {
                outAttrs.inputType = InputType.TYPE_NULL
            }
        } else {
            outAttrs.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_NORMAL
        }

        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING

        return object : BaseInputConnection(mView, true) {
            override fun finishComposingText(): Boolean {
                if (TerminalView.isKeyLoggingEnabled()) {
                    mView.mClient?.logInfo(LOG_TAG, "IME: finishComposingText()")
                }
                super.finishComposingText()
                val content = editable
                mView.mImeProbeObserver?.onImeEvent("finishComposingText", content.toString())
                if (content != null) {
                    sendTextToTerminal(content)
                    content.clear()
                }
                return true
            }

            override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
                mView.mImeProbeObserver?.onImeEvent("setComposingText", text?.toString() ?: "null")
                return super.setComposingText(text, newCursorPosition)
            }

            override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                if (TerminalView.isKeyLoggingEnabled()) {
                    mView.mClient?.logInfo(LOG_TAG, "IME: commitText(\"$text\", $newCursorPosition)")
                }
                super.commitText(text, newCursorPosition)
                mView.mImeProbeObserver?.onImeEvent("commitText", text?.toString() ?: "null")
                if (mView.mEmulator == null) return true
                val content = editable
                if (content != null) {
                    sendTextToTerminal(content)
                    content.clear()
                }
                return true
            }

            override fun deleteSurroundingText(leftLength: Int, rightLength: Int): Boolean {
                if (TerminalView.isKeyLoggingEnabled()) {
                    mView.mClient?.logInfo(LOG_TAG, "IME: deleteSurroundingText($leftLength, $rightLength)")
                }
                mView.mImeProbeObserver?.onImeEvent("deleteSurroundingText", "$leftLength,$rightLength")
                val deleteKey = KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL)
                for (i in 0 until leftLength) sendKeyEvent(deleteKey)
                return super.deleteSurroundingText(leftLength, rightLength)
            }

            fun sendTextToTerminal(text: CharSequence) {
                mView.stopTextSelectionMode()
                val textLengthInChars = text.length
                var i = 0
                while (i < textLengthInChars) {
                    val firstChar = text[i]
                    var codePoint: Int
                    if (Character.isHighSurrogate(firstChar)) {
                        i++
                        codePoint = if (i < textLengthInChars) {
                            Character.toCodePoint(firstChar, text[i])
                        } else {
                            TerminalEmulator.UNICODE_REPLACEMENT_CHAR
                        }
                    } else {
                        codePoint = firstChar.code
                    }
                    if (mView.mClient?.readShiftKey() == true) {
                        codePoint = Character.toUpperCase(codePoint)
                    }
                    var ctrlHeld = false
                    if (codePoint <= 31 && codePoint != 27) {
                        if (codePoint == '\n'.code) {
                            codePoint = '\r'.code
                        }
                        ctrlHeld = true
                        codePoint = when (codePoint) {
                            31 -> '_'.code
                            30 -> '^'.code
                            29 -> ']'.code
                            28 -> '\\'.code
                            else -> codePoint + 96
                        }
                    }
                    inputCodePoint(TerminalView.KEY_EVENT_SOURCE_SOFT_KEYBOARD, codePoint, ctrlHeld, false)
                    i++
                }
            }
        }
    }

    fun onKeyPreIme(keyCode: Int, event: KeyEvent): Boolean {
        if (TerminalView.isKeyLoggingEnabled()) {
            mView.mClient?.logInfo(LOG_TAG, "onKeyPreIme(keyCode=$keyCode, event=$event)")
        }
        val client = mView.mClient
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            mView.cancelRequestAutoFill()
            if (mView.isSelectingText()) {
                mView.stopTextSelectionMode()
                return true
            } else if (client?.shouldBackButtonBeMappedToEscape() == true) {
                when (event.action) {
                    KeyEvent.ACTION_DOWN -> return onKeyDown(keyCode, event)
                    KeyEvent.ACTION_UP -> return onKeyUp(keyCode, event)
                }
            }
        } else if (client?.shouldUseCtrlSpaceWorkaround() == true &&
            keyCode == KeyEvent.KEYCODE_SPACE && event.isCtrlPressed
        ) {
            return onKeyDown(keyCode, event)
        }
        return mView.onKeyPreImeSuper(keyCode, event)
    }

    fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (TerminalView.isKeyLoggingEnabled()) {
            mView.mClient?.logInfo(
                LOG_TAG,
                "onKeyDown(keyCode=$keyCode, isSystem()=${event.isSystem}, event=$event)",
            )
        }
        val emulator = mView.mEmulator ?: return true
        if (mView.isSelectingText()) {
            mView.stopTextSelectionMode()
        }
        val client = mView.mClient
        if (client?.onKeyDown(keyCode, event, mView.mTermSession) == true) {
            mView.invalidate()
            return true
        } else if (event.isSystem && (client?.shouldBackButtonBeMappedToEscape() != true ||
                keyCode != KeyEvent.KEYCODE_BACK)
        ) {
            return mView.onKeyDownSuper(keyCode, event)
        } else if (event.action == KeyEvent.ACTION_MULTIPLE && keyCode == KeyEvent.KEYCODE_UNKNOWN) {
            mView.mTermSession?.write(event.characters)
            return true
        } else if (keyCode == KeyEvent.KEYCODE_LANGUAGE_SWITCH) {
            return mView.onKeyDownSuper(keyCode, event)
        }

        val metaState = event.metaState
        val controlDown = event.isCtrlPressed || client?.readControlKey() == true
        val leftAltDown = (metaState and KeyEvent.META_ALT_LEFT_ON) != 0 || client?.readAltKey() == true
        val shiftDown = event.isShiftPressed || client?.readShiftKey() == true
        val rightAltDownFromEvent = (metaState and KeyEvent.META_ALT_RIGHT_ON) != 0

        var keyMod = 0
        if (controlDown) keyMod = keyMod or KeyHandler.KEYMOD_CTRL
        if (event.isAltPressed || leftAltDown) keyMod = keyMod or KeyHandler.KEYMOD_ALT
        if (shiftDown) keyMod = keyMod or KeyHandler.KEYMOD_SHIFT
        if (event.isNumLockOn) keyMod = keyMod or KeyHandler.KEYMOD_NUM_LOCK
        if (!event.isFunctionPressed && handleKeyCode(keyCode, keyMod)) {
            if (TerminalView.isKeyLoggingEnabled()) {
                mView.mClient?.logInfo(LOG_TAG, "handleKeyCode() took key event")
            }
            return true
        }

        var bitsToClear = KeyEvent.META_CTRL_MASK
        if (rightAltDownFromEvent) {
            // Let right Alt/Alt Gr be used to compose characters.
        } else {
            bitsToClear = bitsToClear or KeyEvent.META_ALT_ON or KeyEvent.META_ALT_LEFT_ON
        }
        var effectiveMetaState = event.metaState and bitsToClear.inv()
        if (shiftDown) effectiveMetaState = effectiveMetaState or KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON
        if (client?.readFnKey() == true) effectiveMetaState = effectiveMetaState or KeyEvent.META_FUNCTION_ON

        var result = event.getUnicodeChar(effectiveMetaState)
        if (TerminalView.isKeyLoggingEnabled()) {
            mView.mClient?.logInfo(LOG_TAG, "KeyEvent#getUnicodeChar($effectiveMetaState) returned: $result")
        }
        if (result == 0) return false

        val oldCombiningAccent = mView.mCombiningAccent
        if ((result and KeyCharacterMap.COMBINING_ACCENT) != 0) {
            if (mView.mCombiningAccent != 0) {
                inputCodePoint(event.deviceId, mView.mCombiningAccent, controlDown, leftAltDown)
            }
            mView.mCombiningAccent = result and KeyCharacterMap.COMBINING_ACCENT_MASK
        } else {
            if (mView.mCombiningAccent != 0) {
                val combinedChar = KeyCharacterMap.getDeadChar(mView.mCombiningAccent, result)
                if (combinedChar > 0) result = combinedChar
                mView.mCombiningAccent = 0
            }
            inputCodePoint(event.deviceId, result, controlDown, leftAltDown)
        }
        if (mView.mCombiningAccent != oldCombiningAccent) mView.invalidate()
        return true
    }

    fun inputCodePoint(
        eventSource: Int,
        codePointIn: Int,
        controlDownFromEvent: Boolean,
        leftAltDownFromEvent: Boolean,
    ) {
        var codePoint = codePointIn
        if (TerminalView.isKeyLoggingEnabled()) {
            mView.mClient?.logInfo(
                LOG_TAG,
                "inputCodePoint(eventSource=$eventSource, codePoint=$codePoint, " +
                    "controlDownFromEvent=$controlDownFromEvent, leftAltDownFromEvent=$leftAltDownFromEvent)",
            )
        }
        if (mView.mTermSession == null) return
        mView.mEmulator?.setCursorBlinkState(true)

        val controlDown = controlDownFromEvent || mView.mClient?.readControlKey() == true
        val altDown = leftAltDownFromEvent || mView.mClient?.readAltKey() == true

        if (mView.mClient?.onCodePoint(codePoint, controlDown, mView.mTermSession) == true) return

        if (controlDown) {
            if (codePoint in 'a'.code..'z'.code) {
                codePoint = codePoint - 'a'.code + 1
            } else if (codePoint in 'A'.code..'Z'.code) {
                codePoint = codePoint - 'A'.code + 1
            } else if (codePoint == ' '.code || codePoint == '2'.code) {
                codePoint = 0
            } else if (codePoint == '['.code || codePoint == '3'.code) {
                codePoint = 27
            } else if (codePoint == '\\'.code || codePoint == '4'.code) {
                codePoint = 28
            } else if (codePoint == ']'.code || codePoint == '5'.code) {
                codePoint = 29
            } else if (codePoint == '^'.code || codePoint == '6'.code) {
                codePoint = 30
            } else if (codePoint == '_'.code || codePoint == '7'.code || codePoint == '/'.code) {
                codePoint = 31
            } else if (codePoint == '8'.code) {
                codePoint = 127
            }
        }

        if (codePoint > -1) {
            if (eventSource > TerminalView.KEY_EVENT_SOURCE_SOFT_KEYBOARD) {
                codePoint = when (codePoint) {
                    0x02DC -> 0x007E
                    0x02CB -> 0x0060
                    0x02C6 -> 0x005E
                    else -> codePoint
                }
            }
            mView.mTermSession?.writeCodePoint(altDown, codePoint)
        }
    }

    fun handleKeyCode(keyCode: Int, keyMod: Int): Boolean {
        mView.mEmulator?.setCursorBlinkState(true)
        if (handleKeyCodeAction(keyCode, keyMod)) return true
        val term = mView.mTermSession?.emulator ?: return false
        val code = KeyHandler.getCode(
            keyCode, keyMod,
            term.isCursorKeysApplicationMode,
            term.isKeypadApplicationMode,
        ) ?: return false
        mView.mTermSession?.write(code)
        return true
    }

    fun handleKeyCodeAction(keyCode: Int, keyMod: Int): Boolean {
        val shiftDown = (keyMod and KeyHandler.KEYMOD_SHIFT) != 0
        when (keyCode) {
            KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN -> if (shiftDown) {
                val time = SystemClock.uptimeMillis()
                val motionEvent = MotionEvent.obtain(time, time, MotionEvent.ACTION_DOWN, 0f, 0f, 0)
                val emulator = mView.mEmulator ?: return false
                mView.doScroll(
                    motionEvent,
                    if (keyCode == KeyEvent.KEYCODE_PAGE_UP) -emulator.mRows else emulator.mRows,
                )
                motionEvent.recycle()
                return true
            }
        }
        return false
    }

    fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
        if (TerminalView.isKeyLoggingEnabled()) {
            mView.mClient?.logInfo(LOG_TAG, "onKeyUp(keyCode=$keyCode, event=$event)")
        }
        if (mView.mEmulator == null && keyCode != KeyEvent.KEYCODE_BACK) return true
        if (mView.mClient?.onKeyUp(keyCode, event) == true) {
            mView.invalidate()
            return true
        } else if (event.isSystem) {
            return mView.onKeyUpSuper(keyCode, event)
        }
        return true
    }

    companion object {
        private const val LOG_TAG = "TerminalView"
    }
}
