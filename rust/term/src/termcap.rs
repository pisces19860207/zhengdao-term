// 本文件移植自 Termux terminal-emulator 的 KeyHandler.java 中 DCS `+q` 应答所需部分
// （Apache-2.0，v0.119.0-beta.3）：termcap/terminfo 名字 → 按键转义序列。
//! DCS `ESC P + q <hex names> ST` 查询（termcap/terminfo 能力）用。

pub const KEYMOD_ALT: u32 = 0x8000_0000;
pub const KEYMOD_CTRL: u32 = 0x4000_0000;
pub const KEYMOD_SHIFT: u32 = 0x2000_0000;
pub const KEYMOD_NUM_LOCK: u32 = 0x1000_0000;

// Android KeyEvent.KEYCODE_* 数值
const KEYCODE_BACK: u32 = 4;
const KEYCODE_DPAD_UP: u32 = 19;
const KEYCODE_DPAD_DOWN: u32 = 20;
const KEYCODE_DPAD_LEFT: u32 = 21;
const KEYCODE_DPAD_RIGHT: u32 = 22;
const KEYCODE_DPAD_CENTER: u32 = 23;
const KEYCODE_TAB: u32 = 61;
const KEYCODE_SPACE: u32 = 62;
const KEYCODE_ENTER: u32 = 66;
const KEYCODE_DEL: u32 = 67;
const KEYCODE_PAGE_UP: u32 = 92;
const KEYCODE_PAGE_DOWN: u32 = 93;
const KEYCODE_ESCAPE: u32 = 111;
const KEYCODE_FORWARD_DEL: u32 = 112;
const KEYCODE_SYSRQ: u32 = 120;
const KEYCODE_BREAK: u32 = 121;
const KEYCODE_MOVE_HOME: u32 = 122;
const KEYCODE_MOVE_END: u32 = 123;
const KEYCODE_INSERT: u32 = 124;
const KEYCODE_F1: u32 = 131;
const KEYCODE_F2: u32 = 132;
const KEYCODE_F3: u32 = 133;
const KEYCODE_F4: u32 = 134;
const KEYCODE_F5: u32 = 135;
const KEYCODE_F6: u32 = 136;
const KEYCODE_F7: u32 = 137;
const KEYCODE_F8: u32 = 138;
const KEYCODE_F9: u32 = 139;
const KEYCODE_F10: u32 = 140;
const KEYCODE_F11: u32 = 141;
const KEYCODE_F12: u32 = 142;
const KEYCODE_NUM_LOCK: u32 = 143;
const KEYCODE_NUMPAD_0: u32 = 144;
const KEYCODE_NUMPAD_1: u32 = 145;
const KEYCODE_NUMPAD_2: u32 = 146;
const KEYCODE_NUMPAD_3: u32 = 147;
const KEYCODE_NUMPAD_4: u32 = 148;
const KEYCODE_NUMPAD_5: u32 = 149;
const KEYCODE_NUMPAD_6: u32 = 150;
const KEYCODE_NUMPAD_7: u32 = 151;
const KEYCODE_NUMPAD_8: u32 = 152;
const KEYCODE_NUMPAD_9: u32 = 153;
const KEYCODE_NUMPAD_DIVIDE: u32 = 154;
const KEYCODE_NUMPAD_MULTIPLY: u32 = 155;
const KEYCODE_NUMPAD_SUBTRACT: u32 = 156;
const KEYCODE_NUMPAD_ADD_KEY: u32 = 157;
const KEYCODE_NUMPAD_DOT: u32 = 158;
const KEYCODE_NUMPAD_COMMA: u32 = 159;
const KEYCODE_NUMPAD_ENTER: u32 = 160;
const KEYCODE_NUMPAD_EQUALS: u32 = 161;

fn keycode_for_termcap(termcap: &str) -> Option<u32> {
    let v = match termcap {
        "%i" => KEYMOD_SHIFT | KEYCODE_DPAD_RIGHT,
        "#2" => KEYMOD_SHIFT | KEYCODE_MOVE_HOME,
        "#4" => KEYMOD_SHIFT | KEYCODE_DPAD_LEFT,
        "*7" => KEYMOD_SHIFT | KEYCODE_MOVE_END,
        "k1" => KEYCODE_F1,
        "k2" => KEYCODE_F2,
        "k3" => KEYCODE_F3,
        "k4" => KEYCODE_F4,
        "k5" => KEYCODE_F5,
        "k6" => KEYCODE_F6,
        "k7" => KEYCODE_F7,
        "k8" => KEYCODE_F8,
        "k9" => KEYCODE_F9,
        "k;" => KEYCODE_F10,
        "F1" => KEYCODE_F11,
        "F2" => KEYCODE_F12,
        "F3" => KEYMOD_SHIFT | KEYCODE_F1,
        "F4" => KEYMOD_SHIFT | KEYCODE_F2,
        "F5" => KEYMOD_SHIFT | KEYCODE_F3,
        "F6" => KEYMOD_SHIFT | KEYCODE_F4,
        "F7" => KEYMOD_SHIFT | KEYCODE_F5,
        "F8" => KEYMOD_SHIFT | KEYCODE_F6,
        "F9" => KEYMOD_SHIFT | KEYCODE_F7,
        "FA" => KEYMOD_SHIFT | KEYCODE_F8,
        "FB" => KEYMOD_SHIFT | KEYCODE_F9,
        "FC" => KEYMOD_SHIFT | KEYCODE_F10,
        "FD" => KEYMOD_SHIFT | KEYCODE_F11,
        "FE" => KEYMOD_SHIFT | KEYCODE_F12,
        "kb" => KEYCODE_DEL,
        "kd" => KEYCODE_DPAD_DOWN,
        "kh" => KEYCODE_MOVE_HOME,
        "kl" => KEYCODE_DPAD_LEFT,
        "kr" => KEYCODE_DPAD_RIGHT,
        "K1" => KEYCODE_MOVE_HOME,
        "K3" => KEYCODE_PAGE_UP,
        "K4" => KEYCODE_MOVE_END,
        "K5" => KEYCODE_PAGE_DOWN,
        "ku" => KEYCODE_DPAD_UP,
        "kB" => KEYMOD_SHIFT | KEYCODE_TAB,
        "kD" => KEYCODE_FORWARD_DEL,
        "kDN" => KEYMOD_SHIFT | KEYCODE_DPAD_DOWN,
        "kF" => KEYMOD_SHIFT | KEYCODE_DPAD_DOWN,
        "kI" => KEYCODE_INSERT,
        "kP" => KEYCODE_PAGE_UP,
        "kN" => KEYCODE_PAGE_DOWN,
        "kR" => KEYMOD_SHIFT | KEYCODE_DPAD_UP,
        "kUP" => KEYMOD_SHIFT | KEYCODE_DPAD_UP,
        "@7" => KEYCODE_MOVE_END,
        "@8" => KEYCODE_NUMPAD_ENTER,
        _ => return None,
    };
    Some(v)
}

pub fn get_code_from_termcap(
    termcap: &str,
    cursor_keys_application: bool,
    keypad_application: bool,
) -> Option<String> {
    let mut key_code_and_mod = keycode_for_termcap(termcap)?;
    let mut key_mod: u32 = 0;
    if key_code_and_mod & KEYMOD_SHIFT != 0 {
        key_mod |= KEYMOD_SHIFT;
        key_code_and_mod &= !KEYMOD_SHIFT;
    }
    if key_code_and_mod & KEYMOD_CTRL != 0 {
        key_mod |= KEYMOD_CTRL;
        key_code_and_mod &= !KEYMOD_CTRL;
    }
    if key_code_and_mod & KEYMOD_ALT != 0 {
        key_mod |= KEYMOD_ALT;
        key_code_and_mod &= !KEYMOD_ALT;
    }
    if key_code_and_mod & KEYMOD_NUM_LOCK != 0 {
        key_mod |= KEYMOD_NUM_LOCK;
        key_code_and_mod &= !KEYMOD_NUM_LOCK;
    }
    get_code(key_code_and_mod, key_mod, cursor_keys_application, keypad_application)
}

fn transform_for_modifiers(start: &str, key_mod: u32, last_char: char) -> String {
    let modifier = match key_mod {
        KEYMOD_SHIFT => 2,
        KEYMOD_ALT => 3,
        m if m == (KEYMOD_SHIFT | KEYMOD_ALT) => 4,
        KEYMOD_CTRL => 5,
        m if m == (KEYMOD_SHIFT | KEYMOD_CTRL) => 6,
        m if m == (KEYMOD_ALT | KEYMOD_CTRL) => 7,
        m if m == (KEYMOD_SHIFT | KEYMOD_ALT | KEYMOD_CTRL) => 8,
        _ => return format!("{start}{last_char}"),
    };
    format!("{start};{modifier}{last_char}")
}

fn cursor_or_mod(
    cursor_apply: &str,
    normal: &str,
    key_mod: u32,
    last: char,
) -> String {
    if key_mod == 0 {
        cursor_apply.to_string()
    } else {
        transform_for_modifiers(normal, key_mod, last)
    }
}

pub fn get_code(
    key_code: u32,
    mut key_mode: u32,
    cursor_app: bool,
    keypad_application: bool,
) -> Option<String> {
    let num_lock_on = (key_mode & KEYMOD_NUM_LOCK) != 0;
    key_mode &= !KEYMOD_NUM_LOCK;
    let s = match key_code {
        KEYCODE_DPAD_CENTER => "\r".to_string(),
        KEYCODE_DPAD_UP => cursor_or_mod(
            if cursor_app { "\x1bOA" } else { "\x1b[A" },
            "\x1b[1",
            key_mode,
            'A',
        ),
        KEYCODE_DPAD_DOWN => cursor_or_mod(
            if cursor_app { "\x1bOB" } else { "\x1b[B" },
            "\x1b[1",
            key_mode,
            'B',
        ),
        KEYCODE_DPAD_RIGHT => cursor_or_mod(
            if cursor_app { "\x1bOC" } else { "\x1b[C" },
            "\x1b[1",
            key_mode,
            'C',
        ),
        KEYCODE_DPAD_LEFT => cursor_or_mod(
            if cursor_app { "\x1bOD" } else { "\x1b[D" },
            "\x1b[1",
            key_mode,
            'D',
        ),
        KEYCODE_MOVE_HOME => cursor_or_mod(
            if cursor_app { "\x1bOH" } else { "\x1b[H" },
            "\x1b[1",
            key_mode,
            'H',
        ),
        KEYCODE_MOVE_END => cursor_or_mod(
            if cursor_app { "\x1bOF" } else { "\x1b[F" },
            "\x1b[1",
            key_mode,
            'F',
        ),
        KEYCODE_F1 => {
            if key_mode == 0 {
                "\x1bOP".to_string()
            } else {
                transform_for_modifiers("\x1b[1", key_mode, 'P')
            }
        }
        KEYCODE_F2 => {
            if key_mode == 0 {
                "\x1bOQ".to_string()
            } else {
                transform_for_modifiers("\x1b[1", key_mode, 'Q')
            }
        }
        KEYCODE_F3 => {
            if key_mode == 0 {
                "\x1bOR".to_string()
            } else {
                transform_for_modifiers("\x1b[1", key_mode, 'R')
            }
        }
        KEYCODE_F4 => {
            if key_mode == 0 {
                "\x1bOS".to_string()
            } else {
                transform_for_modifiers("\x1b[1", key_mode, 'S')
            }
        }
        KEYCODE_F5 => transform_for_modifiers("\x1b[15", key_mode, '~'),
        KEYCODE_F6 => transform_for_modifiers("\x1b[17", key_mode, '~'),
        KEYCODE_F7 => transform_for_modifiers("\x1b[18", key_mode, '~'),
        KEYCODE_F8 => transform_for_modifiers("\x1b[19", key_mode, '~'),
        KEYCODE_F9 => transform_for_modifiers("\x1b[20", key_mode, '~'),
        KEYCODE_F10 => transform_for_modifiers("\x1b[21", key_mode, '~'),
        KEYCODE_F11 => transform_for_modifiers("\x1b[23", key_mode, '~'),
        KEYCODE_F12 => transform_for_modifiers("\x1b[24", key_mode, '~'),
        KEYCODE_SYSRQ => "\x1b[32~".to_string(),
        KEYCODE_BREAK => "\x1b[34~".to_string(),
        KEYCODE_ESCAPE | KEYCODE_BACK => "\x1b".to_string(),
        KEYCODE_INSERT => transform_for_modifiers("\x1b[2", key_mode, '~'),
        KEYCODE_FORWARD_DEL => transform_for_modifiers("\x1b[3", key_mode, '~'),
        KEYCODE_PAGE_UP => transform_for_modifiers("\x1b[5", key_mode, '~'),
        KEYCODE_PAGE_DOWN => transform_for_modifiers("\x1b[6", key_mode, '~'),
        KEYCODE_DEL => {
            let prefix = if key_mode & KEYMOD_ALT == 0 { "" } else { "\x1b" };
            let tail = if key_mode & KEYMOD_CTRL == 0 { "\u{7f}" } else { "\u{8}" };
            format!("{prefix}{tail}")
        }
        KEYCODE_NUM_LOCK => {
            if keypad_application {
                "\x1bOP".to_string()
            } else {
                return None;
            }
        }
        KEYCODE_SPACE => {
            if key_mode & KEYMOD_CTRL == 0 {
                return None;
            }
            "\0".to_string()
        }
        KEYCODE_TAB => {
            if key_mode & KEYMOD_SHIFT == 0 {
                "\u{9}".to_string()
            } else {
                "\x1b[Z".to_string()
            }
        }
        KEYCODE_ENTER => {
            if key_mode & KEYMOD_ALT == 0 {
                "\r".to_string()
            } else {
                "\x1b\r".to_string()
            }
        }
        KEYCODE_NUMPAD_ENTER => {
            if keypad_application {
                transform_for_modifiers("\x1bO", key_mode, 'M')
            } else {
                "\n".to_string()
            }
        }
        KEYCODE_NUMPAD_MULTIPLY => {
            if keypad_application {
                transform_for_modifiers("\x1bO", key_mode, 'j')
            } else {
                "*".to_string()
            }
        }
        KEYCODE_NUMPAD_ADD_KEY => {
            if keypad_application {
                transform_for_modifiers("\x1bO", key_mode, 'k')
            } else {
                "+".to_string()
            }
        }
        KEYCODE_NUMPAD_COMMA => ",".to_string(),
        KEYCODE_NUMPAD_DOT => {
            if num_lock_on {
                if keypad_application {
                    "\x1bOn".to_string()
                } else {
                    ".".to_string()
                }
            } else {
                transform_for_modifiers("\x1b[3", key_mode, '~')
            }
        }
        KEYCODE_NUMPAD_SUBTRACT => {
            if keypad_application {
                transform_for_modifiers("\x1bO", key_mode, 'm')
            } else {
                "-".to_string()
            }
        }
        KEYCODE_NUMPAD_DIVIDE => {
            if keypad_application {
                transform_for_modifiers("\x1bO", key_mode, 'o')
            } else {
                "/".to_string()
            }
        }
        KEYCODE_NUMPAD_0 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 'p')
                } else {
                    "0".to_string()
                }
            } else {
                transform_for_modifiers("\x1b[2", key_mode, '~')
            }
        }
        KEYCODE_NUMPAD_1 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 'q')
                } else {
                    "1".to_string()
                }
            } else {
                cursor_or_mod(
                    if cursor_app { "\x1bOF" } else { "\x1b[F" },
                    "\x1b[1",
                    key_mode,
                    'F',
                )
            }
        }
        KEYCODE_NUMPAD_2 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 'r')
                } else {
                    "2".to_string()
                }
            } else {
                cursor_or_mod(
                    if cursor_app { "\x1bOB" } else { "\x1b[B" },
                    "\x1b[1",
                    key_mode,
                    'B',
                )
            }
        }
        KEYCODE_NUMPAD_3 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 's')
                } else {
                    "3".to_string()
                }
            } else {
                "\x1b[6~".to_string()
            }
        }
        KEYCODE_NUMPAD_4 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 't')
                } else {
                    "4".to_string()
                }
            } else {
                cursor_or_mod(
                    if cursor_app { "\x1bOD" } else { "\x1b[D" },
                    "\x1b[1",
                    key_mode,
                    'D',
                )
            }
        }
        KEYCODE_NUMPAD_5 => {
            if keypad_application {
                transform_for_modifiers("\x1bO", key_mode, 'u')
            } else {
                "5".to_string()
            }
        }
        KEYCODE_NUMPAD_6 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 'v')
                } else {
                    "6".to_string()
                }
            } else {
                cursor_or_mod(
                    if cursor_app { "\x1bOC" } else { "\x1b[C" },
                    "\x1b[1",
                    key_mode,
                    'C',
                )
            }
        }
        KEYCODE_NUMPAD_7 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 'w')
                } else {
                    "7".to_string()
                }
            } else {
                cursor_or_mod(
                    if cursor_app { "\x1bOH" } else { "\x1b[H" },
                    "\x1b[1",
                    key_mode,
                    'H',
                )
            }
        }
        KEYCODE_NUMPAD_8 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 'x')
                } else {
                    "8".to_string()
                }
            } else {
                cursor_or_mod(
                    if cursor_app { "\x1bOA" } else { "\x1b[A" },
                    "\x1b[1",
                    key_mode,
                    'A',
                )
            }
        }
        KEYCODE_NUMPAD_9 => {
            if num_lock_on {
                if keypad_application {
                    transform_for_modifiers("\x1bO", key_mode, 'y')
                } else {
                    "9".to_string()
                }
            } else {
                "\x1b[5~".to_string()
            }
        }
        KEYCODE_NUMPAD_EQUALS => {
            if keypad_application {
                transform_for_modifiers("\x1bO", key_mode, 'X')
            } else {
                "=".to_string()
            }
        }
        _ => return None,
    };
    Some(s)
}
