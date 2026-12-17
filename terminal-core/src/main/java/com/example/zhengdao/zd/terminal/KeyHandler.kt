// 本文件由 Termux terminal-emulator 的 KeyHandler.java（Apache-2.0，v0.119.0-beta.3）改写为 Kotlin；
// 按键映射与转义序列口径与上游一致。
package com.example.zhengdao.zd.terminal

/** 硬件键盘/termcap 应答映射（原 Termux KeyHandler）。 */
object KeyHandler {

    const val KEYMOD_ALT = -0x80000000
    const val KEYMOD_CTRL = 0x40000000
    const val KEYMOD_SHIFT = 0x20000000
    const val KEYMOD_NUM_LOCK = 0x10000000

    // Android KeyEvent.KEYCODE_* 数值
    private const val KEYCODE_BACK = 4
    private const val KEYCODE_DPAD_UP = 19
    private const val KEYCODE_DPAD_DOWN = 20
    private const val KEYCODE_DPAD_LEFT = 21
    private const val KEYCODE_DPAD_RIGHT = 22
    private const val KEYCODE_DPAD_CENTER = 23
    private const val KEYCODE_TAB = 61
    private const val KEYCODE_SPACE = 62
    private const val KEYCODE_ENTER = 66
    private const val KEYCODE_DEL = 67
    private const val KEYCODE_PAGE_UP = 92
    private const val KEYCODE_PAGE_DOWN = 93
    private const val KEYCODE_ESCAPE = 111
    private const val KEYCODE_FORWARD_DEL = 112
    private const val KEYCODE_SYSRQ = 120
    private const val KEYCODE_BREAK = 121
    private const val KEYCODE_MOVE_HOME = 122
    private const val KEYCODE_MOVE_END = 123
    private const val KEYCODE_INSERT = 124
    private const val KEYCODE_F1 = 131
    private const val KEYCODE_F2 = 132
    private const val KEYCODE_F3 = 133
    private const val KEYCODE_F4 = 134
    private const val KEYCODE_F5 = 135
    private const val KEYCODE_F6 = 136
    private const val KEYCODE_F7 = 137
    private const val KEYCODE_F8 = 138
    private const val KEYCODE_F9 = 139
    private const val KEYCODE_F10 = 140
    private const val KEYCODE_F11 = 141
    private const val KEYCODE_F12 = 142
    private const val KEYCODE_NUM_LOCK = 143
    private const val KEYCODE_NUMPAD_0 = 144
    private const val KEYCODE_NUMPAD_1 = 145
    private const val KEYCODE_NUMPAD_2 = 146
    private const val KEYCODE_NUMPAD_3 = 147
    private const val KEYCODE_NUMPAD_4 = 148
    private const val KEYCODE_NUMPAD_5 = 149
    private const val KEYCODE_NUMPAD_6 = 150
    private const val KEYCODE_NUMPAD_7 = 151
    private const val KEYCODE_NUMPAD_8 = 152
    private const val KEYCODE_NUMPAD_9 = 153
    private const val KEYCODE_NUMPAD_DIVIDE = 154
    private const val KEYCODE_NUMPAD_MULTIPLY = 155
    private const val KEYCODE_NUMPAD_SUBTRACT = 156
    private const val KEYCODE_NUMPAD_ADD = 157
    private const val KEYCODE_NUMPAD_DOT = 158
    private const val KEYCODE_NUMPAD_COMMA = 159
    private const val KEYCODE_NUMPAD_ENTER = 160
    private const val KEYCODE_NUMPAD_EQUALS = 161

    private val TERMCAP_TO_KEYCODE: Map<String, Int> = mapOf(
        "%i" to (KEYMOD_SHIFT or KEYCODE_DPAD_RIGHT),
        "#2" to (KEYMOD_SHIFT or KEYCODE_MOVE_HOME),
        "#4" to (KEYMOD_SHIFT or KEYCODE_DPAD_LEFT),
        "*7" to (KEYMOD_SHIFT or KEYCODE_MOVE_END),
        "k1" to KEYCODE_F1,
        "k2" to KEYCODE_F2,
        "k3" to KEYCODE_F3,
        "k4" to KEYCODE_F4,
        "k5" to KEYCODE_F5,
        "k6" to KEYCODE_F6,
        "k7" to KEYCODE_F7,
        "k8" to KEYCODE_F8,
        "k9" to KEYCODE_F9,
        "k;" to KEYCODE_F10,
        "F1" to KEYCODE_F11,
        "F2" to KEYCODE_F12,
        "F3" to (KEYMOD_SHIFT or KEYCODE_F1),
        "F4" to (KEYMOD_SHIFT or KEYCODE_F2),
        "F5" to (KEYMOD_SHIFT or KEYCODE_F3),
        "F6" to (KEYMOD_SHIFT or KEYCODE_F4),
        "F7" to (KEYMOD_SHIFT or KEYCODE_F5),
        "F8" to (KEYMOD_SHIFT or KEYCODE_F6),
        "F9" to (KEYMOD_SHIFT or KEYCODE_F7),
        "FA" to (KEYMOD_SHIFT or KEYCODE_F8),
        "FB" to (KEYMOD_SHIFT or KEYCODE_F9),
        "FC" to (KEYMOD_SHIFT or KEYCODE_F10),
        "FD" to (KEYMOD_SHIFT or KEYCODE_F11),
        "FE" to (KEYMOD_SHIFT or KEYCODE_F12),
        "kb" to KEYCODE_DEL,
        "kd" to KEYCODE_DPAD_DOWN,
        "kh" to KEYCODE_MOVE_HOME,
        "kl" to KEYCODE_DPAD_LEFT,
        "kr" to KEYCODE_DPAD_RIGHT,
        "K1" to KEYCODE_MOVE_HOME,
        "K3" to KEYCODE_PAGE_UP,
        "K4" to KEYCODE_MOVE_END,
        "K5" to KEYCODE_PAGE_DOWN,
        "ku" to KEYCODE_DPAD_UP,
        "kB" to (KEYMOD_SHIFT or KEYCODE_TAB),
        "kD" to KEYCODE_FORWARD_DEL,
        "kDN" to (KEYMOD_SHIFT or KEYCODE_DPAD_DOWN),
        "kF" to (KEYMOD_SHIFT or KEYCODE_DPAD_DOWN),
        "kI" to KEYCODE_INSERT,
        "kP" to KEYCODE_PAGE_UP,
        "kN" to KEYCODE_PAGE_DOWN,
        "kR" to (KEYMOD_SHIFT or KEYCODE_DPAD_UP),
        "kUP" to (KEYMOD_SHIFT or KEYCODE_DPAD_UP),
        "@7" to KEYCODE_MOVE_END,
        "@8" to KEYCODE_NUMPAD_ENTER,
    )

    @JvmStatic
    fun getCodeFromTermcap(termcap: String, cursorKeysApplication: Boolean, keypadApplication: Boolean): String? {
        val keyCodeAndMod = TERMCAP_TO_KEYCODE[termcap] ?: return null
        var keyCode = keyCodeAndMod
        var keyMod = 0
        if (keyCode and KEYMOD_SHIFT != 0) {
            keyMod = keyMod or KEYMOD_SHIFT
            keyCode = keyCode and KEYMOD_SHIFT.inv()
        }
        if (keyCode and KEYMOD_CTRL != 0) {
            keyMod = keyMod or KEYMOD_CTRL
            keyCode = keyCode and KEYMOD_CTRL.inv()
        }
        if (keyCode and KEYMOD_ALT != 0) {
            keyMod = keyMod or KEYMOD_ALT
            keyCode = keyCode and KEYMOD_ALT.inv()
        }
        if (keyCode and KEYMOD_NUM_LOCK != 0) {
            keyMod = keyMod or KEYMOD_NUM_LOCK
            keyCode = keyCode and KEYMOD_NUM_LOCK.inv()
        }
        return getCode(keyCode, keyMod, cursorKeysApplication, keypadApplication)
    }

    @JvmStatic
    fun getCode(keyCode: Int, keyMode: Int, cursorApp: Boolean, keypadApplication: Boolean): String? {
        val numLockOn = keyMode and KEYMOD_NUM_LOCK != 0
        var mode = keyMode and KEYMOD_NUM_LOCK.inv()
        fun cursorOrMod(cursorApply: String, normal: String, last: Char): String =
            if (mode == 0) cursorApply else transformForModifiers(normal, mode, last)

        return when (keyCode) {
            KEYCODE_DPAD_CENTER -> "\r"
            KEYCODE_DPAD_UP -> cursorOrMod(if (cursorApp) "\u001bOA" else "\u001b[A", "\u001b[1", 'A')
            KEYCODE_DPAD_DOWN -> cursorOrMod(if (cursorApp) "\u001bOB" else "\u001b[B", "\u001b[1", 'B')
            KEYCODE_DPAD_RIGHT -> cursorOrMod(if (cursorApp) "\u001bOC" else "\u001b[C", "\u001b[1", 'C')
            KEYCODE_DPAD_LEFT -> cursorOrMod(if (cursorApp) "\u001bOD" else "\u001b[D", "\u001b[1", 'D')
            KEYCODE_MOVE_HOME -> cursorOrMod(if (cursorApp) "\u001bOH" else "\u001b[H", "\u001b[1", 'H')
            KEYCODE_MOVE_END -> cursorOrMod(if (cursorApp) "\u001bOF" else "\u001b[F", "\u001b[1", 'F')
            KEYCODE_F1 -> if (mode == 0) "\u001bOP" else transformForModifiers("\u001b[1", mode, 'P')
            KEYCODE_F2 -> if (mode == 0) "\u001bOQ" else transformForModifiers("\u001b[1", mode, 'Q')
            KEYCODE_F3 -> if (mode == 0) "\u001bOR" else transformForModifiers("\u001b[1", mode, 'R')
            KEYCODE_F4 -> if (mode == 0) "\u001bOS" else transformForModifiers("\u001b[1", mode, 'S')
            KEYCODE_F5 -> transformForModifiers("\u001b[15", mode, '~')
            KEYCODE_F6 -> transformForModifiers("\u001b[17", mode, '~')
            KEYCODE_F7 -> transformForModifiers("\u001b[18", mode, '~')
            KEYCODE_F8 -> transformForModifiers("\u001b[19", mode, '~')
            KEYCODE_F9 -> transformForModifiers("\u001b[20", mode, '~')
            KEYCODE_F10 -> transformForModifiers("\u001b[21", mode, '~')
            KEYCODE_F11 -> transformForModifiers("\u001b[23", mode, '~')
            KEYCODE_F12 -> transformForModifiers("\u001b[24", mode, '~')
            KEYCODE_SYSRQ -> "\u001b[32~"
            KEYCODE_BREAK -> "\u001b[34~"
            KEYCODE_ESCAPE, KEYCODE_BACK -> "\u001b"
            KEYCODE_INSERT -> transformForModifiers("\u001b[2", mode, '~')
            KEYCODE_FORWARD_DEL -> transformForModifiers("\u001b[3", mode, '~')
            KEYCODE_PAGE_UP -> transformForModifiers("\u001b[5", mode, '~')
            KEYCODE_PAGE_DOWN -> transformForModifiers("\u001b[6", mode, '~')
            KEYCODE_DEL -> {
                val prefix = if (mode and KEYMOD_ALT == 0) "" else "\u001b"
                val tail = if (mode and KEYMOD_CTRL == 0) "\u007f" else "\u0008"
                prefix + tail
            }
            KEYCODE_NUM_LOCK -> if (keypadApplication) "\u001bOP" else null
            KEYCODE_SPACE -> if (mode and KEYMOD_CTRL == 0) null else "\u0000"
            KEYCODE_TAB -> if (mode and KEYMOD_SHIFT == 0) "\u0009" else "\u001b[Z"
            KEYCODE_ENTER -> if (mode and KEYMOD_ALT == 0) "\r" else "\u001b\r"
            KEYCODE_NUMPAD_ENTER -> if (keypadApplication) transformForModifiers("\u001bO", mode, 'M') else "\n"
            KEYCODE_NUMPAD_MULTIPLY -> if (keypadApplication) transformForModifiers("\u001bO", mode, 'j') else "*"
            KEYCODE_NUMPAD_ADD -> if (keypadApplication) transformForModifiers("\u001bO", mode, 'k') else "+"
            KEYCODE_NUMPAD_COMMA -> ","
            KEYCODE_NUMPAD_DOT -> if (numLockOn) {
                if (keypadApplication) "\u001bOn" else "."
            } else {
                transformForModifiers("\u001b[3", mode, '~')
            }
            KEYCODE_NUMPAD_SUBTRACT -> if (keypadApplication) transformForModifiers("\u001bO", mode, 'm') else "-"
            KEYCODE_NUMPAD_DIVIDE -> if (keypadApplication) transformForModifiers("\u001bO", mode, 'o') else "/"
            KEYCODE_NUMPAD_0 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 'p') else "0"
            } else {
                transformForModifiers("\u001b[2", mode, '~')
            }
            KEYCODE_NUMPAD_1 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 'q') else "1"
            } else {
                cursorOrMod(if (cursorApp) "\u001bOF" else "\u001b[F", "\u001b[1", 'F')
            }
            KEYCODE_NUMPAD_2 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 'r') else "2"
            } else {
                cursorOrMod(if (cursorApp) "\u001bOB" else "\u001b[B", "\u001b[1", 'B')
            }
            KEYCODE_NUMPAD_3 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 's') else "3"
            } else {
                "\u001b[6~"
            }
            KEYCODE_NUMPAD_4 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 't') else "4"
            } else {
                cursorOrMod(if (cursorApp) "\u001bOD" else "\u001b[D", "\u001b[1", 'D')
            }
            KEYCODE_NUMPAD_5 -> if (keypadApplication) transformForModifiers("\u001bO", mode, 'u') else "5"
            KEYCODE_NUMPAD_6 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 'v') else "6"
            } else {
                cursorOrMod(if (cursorApp) "\u001bOC" else "\u001b[C", "\u001b[1", 'C')
            }
            KEYCODE_NUMPAD_7 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 'w') else "7"
            } else {
                cursorOrMod(if (cursorApp) "\u001bOH" else "\u001b[H", "\u001b[1", 'H')
            }
            KEYCODE_NUMPAD_8 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 'x') else "8"
            } else {
                cursorOrMod(if (cursorApp) "\u001bOA" else "\u001b[A", "\u001b[1", 'A')
            }
            KEYCODE_NUMPAD_9 -> if (numLockOn) {
                if (keypadApplication) transformForModifiers("\u001bO", mode, 'y') else "9"
            } else {
                "\u001b[5~"
            }
            KEYCODE_NUMPAD_EQUALS -> if (keypadApplication) transformForModifiers("\u001bO", mode, 'X') else "="
            else -> null
        }
    }

    private fun transformForModifiers(start: String, keymod: Int, lastChar: Char): String {
        val modifier = when (keymod) {
            KEYMOD_SHIFT -> 2
            KEYMOD_ALT -> 3
            KEYMOD_SHIFT or KEYMOD_ALT -> 4
            KEYMOD_CTRL -> 5
            KEYMOD_SHIFT or KEYMOD_CTRL -> 6
            KEYMOD_ALT or KEYMOD_CTRL -> 7
            KEYMOD_SHIFT or KEYMOD_ALT or KEYMOD_CTRL -> 8
            else -> return start + lastChar
        }
        return "$start;$modifier$lastChar"
    }
}
