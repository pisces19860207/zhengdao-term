// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

import android.view.KeyEvent
import com.example.zhengdao.rust.CoreNative

/**
 * 硬件键盘特殊键 → 终端转义序列（xterm 口径）。
 *
 * 只负责"非文本"键（方向键、Home/End、PGUP/PGDN、Tab、Esc、Backspace、功能键）；
 * 可打印字符交给输入法/文本字段路径处理，Ctrl/Alt 组合由输入规则统一换算。
 * 方向键与 Home/End 区分普通/应用光标模式（DECCKM）；F1–F4 无修饰键固定 SS3、带修饰键走 CSI 1;mod。
 */
object TerminalKeyMap {

    /** 是否为需要走转义序列的特殊键。 */
    @JvmStatic
    fun isSpecialKey(keyCode: Int): Boolean = when (keyCode) {
        KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN,
        KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
        KeyEvent.KEYCODE_MOVE_HOME, KeyEvent.KEYCODE_MOVE_END,
        KeyEvent.KEYCODE_INSERT, KeyEvent.KEYCODE_FORWARD_DEL,
        KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN,
        KeyEvent.KEYCODE_TAB, KeyEvent.KEYCODE_ESCAPE,
        KeyEvent.KEYCODE_DEL, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER,
        KeyEvent.KEYCODE_F1, KeyEvent.KEYCODE_F2, KeyEvent.KEYCODE_F3, KeyEvent.KEYCODE_F4,
        KeyEvent.KEYCODE_F5, KeyEvent.KEYCODE_F6, KeyEvent.KEYCODE_F7, KeyEvent.KEYCODE_F8,
        KeyEvent.KEYCODE_F9, KeyEvent.KEYCODE_F10, KeyEvent.KEYCODE_F11, KeyEvent.KEYCODE_F12,
        -> true
        else -> false
    }

    /**
     * 快捷键条特殊键：把快捷键条的粘滞修饰位并入 xterm 修饰参数，再复用 [sequenceFor]。
     * 方向键与 Home/End 同样遵守 DECCKM，避免应用光标模式下和硬件键盘发不同序列。
     */
    @JvmStatic
    fun keyBarSequenceFor(
        keyCode: Int,
        ctrl: Boolean = false,
        shift: Boolean = false,
        alt: Boolean = false,
        cursorAppMode: Boolean = false,
        keypadAppMode: Boolean = false,
    ): String? {
        var metaState = 0
        if (shift) metaState = metaState or KeyEvent.META_SHIFT_ON
        if (alt) metaState = metaState or KeyEvent.META_ALT_ON
        if (ctrl) metaState = metaState or KeyEvent.META_CTRL_ON
        return sequenceFor(keyCode, metaState, cursorAppMode, keypadAppMode)
    }

    /**
     * 生成特殊键的转义序列；非特殊键返回 null。
     *
     * @param cursorAppMode DECCKM（应用光标键模式）
     * @param keypadAppMode DECKPAM（应用小键盘模式）
     */
    @JvmStatic
    fun sequenceFor(
        keyCode: Int,
        metaState: Int = 0,
        cursorAppMode: Boolean = false,
        keypadAppMode: Boolean = false,
    ): String? {
        CoreNative.op(
            "term.key_sequence",
            keyCode.toString(),
            metaState.toString(),
            if (cursorAppMode) "1" else "0",
            if (keypadAppMode) "1" else "0",
        )?.let { out -> return out.ifEmpty { null } }
        val shift = (metaState and KeyEvent.META_SHIFT_ON) != 0
        val ctrl = (metaState and KeyEvent.META_CTRL_ON) != 0
        val alt = (metaState and KeyEvent.META_ALT_ON) != 0
        val modifier = 1 + (if (shift) 1 else 0) + (if (alt) 2 else 0) + (if (ctrl) 4 else 0)
        fun cursor(final: Char): String = when {
            modifier == 1 && cursorAppMode -> "\u001bO$final"
            modifier == 1 -> "\u001b[$final"
            else -> "\u001b[1;${modifier}$final"
        }
        fun tilde(number: Int): String =
            if (modifier == 1) "\u001b[${number}~" else "\u001b[${number};${modifier}~"
        // xterm 口径：F1–F4 无修饰键时固定 SS3（ESC O P/Q/R/S），带修饰键走 CSI 1;mod；
        // 与旧 KeyHandler 以及 xterm/terminfo 的 kf1=\EOP 一致，不随 DECKPAM 改变。
        fun fKey(ss3Final: Char): String =
            if (modifier == 1) "\u001bO$ss3Final" else "\u001b[1;${modifier}$ss3Final"

        return when (keyCode) {
            KeyEvent.KEYCODE_DPAD_UP -> cursor('A')
            KeyEvent.KEYCODE_DPAD_DOWN -> cursor('B')
            KeyEvent.KEYCODE_DPAD_RIGHT -> cursor('C')
            KeyEvent.KEYCODE_DPAD_LEFT -> cursor('D')
            KeyEvent.KEYCODE_MOVE_HOME -> cursor('H')
            KeyEvent.KEYCODE_MOVE_END -> cursor('F')
            KeyEvent.KEYCODE_INSERT -> tilde(2)
            KeyEvent.KEYCODE_FORWARD_DEL -> tilde(3)
            KeyEvent.KEYCODE_PAGE_UP -> tilde(5)
            KeyEvent.KEYCODE_PAGE_DOWN -> tilde(6)
            KeyEvent.KEYCODE_DEL -> {
                val prefix = if (alt) "\u001b" else ""
                prefix + if (ctrl) "\b" else "\u007f"
            }
            KeyEvent.KEYCODE_ENTER -> if (alt) "\u001b\r" else "\r"
            KeyEvent.KEYCODE_NUMPAD_ENTER -> when {
                !keypadAppMode -> "\r"
                modifier == 1 -> "\u001bOM"
                else -> "\u001bO;${modifier}M"
            }
            KeyEvent.KEYCODE_ESCAPE -> "\u001b"
            KeyEvent.KEYCODE_TAB -> if (shift) "\u001b[Z" else "\t"
            KeyEvent.KEYCODE_F1 -> fKey('P')
            KeyEvent.KEYCODE_F2 -> fKey('Q')
            KeyEvent.KEYCODE_F3 -> fKey('R')
            KeyEvent.KEYCODE_F4 -> fKey('S')
            KeyEvent.KEYCODE_F5 -> tilde(15)
            KeyEvent.KEYCODE_F6 -> tilde(17)
            KeyEvent.KEYCODE_F7 -> tilde(18)
            KeyEvent.KEYCODE_F8 -> tilde(19)
            KeyEvent.KEYCODE_F9 -> tilde(20)
            KeyEvent.KEYCODE_F10 -> tilde(21)
            KeyEvent.KEYCODE_F11 -> tilde(23)
            KeyEvent.KEYCODE_F12 -> tilde(24)
            else -> null
        }
    }
}