// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! 纯逻辑 op 集合：缓存清理判定 + 终端视图层纯算法。
//! 所有输入输出均为字符串，避免改变 JNI 出口；Kotlin 侧保留 JVM 回退用于单测。

fn req<'a>(v: Option<&'a str>, what: &str) -> Result<&'a str, String> {
    v.ok_or_else(|| format!("{what} 为空"))
}

fn parse_i32(v: &str, what: &str) -> Result<i32, String> {
    v.trim().parse::<i32>().map_err(|_| format!("{what} 非整数"))
}

fn is_stale_temp_name(name: &str) -> bool {
    if name.starts_with("mat-debug-") && name.ends_with(".log") {
        return true;
    }
    if !name.starts_with('.') || !name.ends_with(".so") {
        return false;
    }
    let core = &name[1..name.len() - 3];
    let b = core.as_bytes();
    if b.len() != 25 || b[16] != b'-' {
        return false;
    }
    b[..16].iter().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
        && b[17..].iter().all(|c| c.is_ascii_digit())
}

fn cache_verdict(a: Option<&str>, b: Option<&str>, c: Option<&str>) -> Result<String, String> {
    let due = a.unwrap_or("0") == "1";
    let total_mb = b.unwrap_or("0").trim().parse::<i64>().unwrap_or(0);
    match c {
        Some(reason) if !reason.is_empty() => Ok(format!("busy\t{reason}")),
        _ if !due => Ok("not_due".to_string()),
        _ => Ok(format!("clean\t{total_mb}")),
    }
}

fn selection_row_range(a: Option<&str>) -> Result<String, String> {
    // y1,x1,y2,x2,row,columns
    let parts: Vec<i32> = req(a, "selection")?
        .split(',')
        .map(|s| s.trim().parse::<i32>().map_err(|_| "selection 参数非整数".to_string()))
        .collect::<Result<_, _>>()?;
    if parts.len() != 6 {
        return Err("selection 需要 6 个整数".to_string());
    }
    let (y1, x1, y2, x2, row, cols) = (parts[0], parts[1], parts[2], parts[3], parts[4], parts[5]);
    if cols <= 0 || row < y1 || row > y2 {
        return Ok(String::new());
    }
    let raw_start = if row == y1 { x1 } else { 0 };
    let raw_end = if row == y2 { x2 } else { cols - 1 };
    let start = raw_start.clamp(0, cols - 1);
    let end = raw_end.clamp(0, cols - 1);
    if end < start {
        Ok(String::new())
    } else {
        Ok(format!("{start},{end}"))
    }
}

fn selection_handles(a: Option<&str>) -> Result<String, String> {
    let parts: Vec<i32> = req(a, "selection")?
        .split(',')
        .map(|s| s.trim().parse::<i32>().map_err(|_| "selection 参数非整数".to_string()))
        .collect::<Result<_, _>>()?;
    if parts.len() != 6 {
        return Err("selection 需要 6 个整数".to_string());
    }
    let (y1, x1, y2, x2, row, cols) = (parts[0], parts[1], parts[2], parts[3], parts[4], parts[5]);
    if cols <= 0 {
        return Ok(String::new());
    }
    let start_col = if row == y1 { x1.clamp(0, cols - 1) } else { -1 };
    let end_col = if row == y2 { x2.clamp(0, cols - 1) } else { -1 };
    if start_col < 0 && end_col < 0 {
        Ok(String::new())
    } else {
        Ok(format!("{start_col}\t{end_col}"))
    }
}

fn term_input_transform(a: Option<&str>, b: Option<&str>) -> Result<String, String> {
    let mut cp = req(a, "codePoint")?.parse::<i32>().map_err(|_| "codePoint 非整数".to_string())?;
    let shift = b.unwrap_or("0") == "1";
    if shift {
        if let Some(ch) = char::from_u32(cp as u32) {
            if let Some(up) = ch.to_uppercase().next() {
                cp = up as i32;
            }
        }
    }
    let mut control_held = false;
    if cp <= 31 && cp != 27 {
        if cp == '\n' as i32 {
            cp = '\r' as i32;
        }
        control_held = true;
        cp = match cp {
            31 => '_' as i32,
            30 => '^' as i32,
            29 => ']' as i32,
            28 => '\\' as i32,
            _ => cp + 96,
        };
    }
    Ok(format!("{cp}\t{}", if control_held { 1 } else { 0 }))
}

fn term_apply_control(cp: i32, control: bool) -> i32 {
    if !control {
        return cp;
    }
    match cp {
        97..=122 => cp - 97 + 1,
        65..=90 => cp - 65 + 1,
        32 | 50 => 0,
        91 | 51 => 27,
        92 | 52 => 28,
        93 | 53 => 29,
        94 | 54 => 30,
        95 | 55 | 47 => 31,
        56 => 127,
        _ => cp,
    }
}

fn term_key_sequence(key: i32, meta: i32, cursor_app: bool, keypad_app: bool) -> String {
    let shift = meta & 1 != 0;
    let alt = meta & 2 != 0;
    let ctrl = meta & 4096 != 0;
    let modifier = 1 + (if shift { 1 } else { 0 }) + (if alt { 2 } else { 0 }) + (if ctrl { 4 } else { 0 });
    let cursor = |fin: char| -> String {
        if modifier == 1 && cursor_app {
            format!("\x1bO{fin}")
        } else if modifier == 1 {
            format!("\x1b[{fin}")
        } else {
            format!("\x1b[1;{modifier}{fin}")
        }
    };
    let tilde = |n: i32| -> String {
        if modifier == 1 {
            format!("\x1b[{n}~")
        } else {
            format!("\x1b[{n};{modifier}~")
        }
    };
    let fkey = |fin: char| -> String {
        if modifier == 1 {
            format!("\x1bO{fin}")
        } else {
            format!("\x1b[1;{modifier}{fin}")
        }
    };
    match key {
        19 => cursor('A'),
        20 => cursor('B'),
        21 => cursor('D'),
        22 => cursor('C'),
        122 => cursor('H'),
        123 => cursor('F'),
        124 => tilde(2),
        112 => tilde(3),
        92 => tilde(5),
        93 => tilde(6),
        67 => {
            let prefix = if alt { "\x1b" } else { "" };
            format!("{prefix}{}", if ctrl { "\x08" } else { "\x7f" })
        }
        66 => if alt { "\x1b\r".to_string() } else { "\r".to_string() },
        160 => {
            if !keypad_app {
                "\r".to_string()
            } else if modifier == 1 {
                "\x1bOM".to_string()
            } else {
                format!("\x1bO;{modifier}M")
            }
        }
        111 => "\x1b".to_string(),
        61 => if shift { "\x1b[Z".to_string() } else { "\t".to_string() },
        131 => fkey('P'),
        132 => fkey('Q'),
        133 => fkey('R'),
        134 => fkey('S'),
        135 => tilde(15),
        136 => tilde(17),
        137 => tilde(18),
        138 => tilde(19),
        139 => tilde(20),
        140 => tilde(21),
        141 => tilde(23),
        142 => tilde(24),
        _ => String::new(),
    }
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    match op {
        "fs.is_stale_temp_name" => Some(Ok(if is_stale_temp_name(a.unwrap_or("")) { "1" } else { "0" }.to_string())),
        "cache.verdict" => Some(cache_verdict(a, b, c)),
        "term.selection_row_range" => Some(selection_row_range(a)),
        "term.selection_handles" => Some(selection_handles(a)),
        "term.input_transform_committed" => Some(term_input_transform(a, b)),
        "term.input_apply_control" => Some((|| {
            let cp = parse_i32(req(a, "codePoint")?, "codePoint")?;
            let ctrl = b.unwrap_or("0") == "1";
            Ok(term_apply_control(cp, ctrl).to_string())
        })()),
        "term.input_resolve" => Some((|| {
            let cp = parse_i32(req(a, "codePoint")?, "codePoint")?;
            let ctrl = b.unwrap_or("0") == "1";
            let alt = c.unwrap_or("0") == "1";
            Ok(format!("{}\t{}", term_apply_control(cp, ctrl), if alt { 1 } else { 0 }))
        })()),
        "term.key_sequence" => Some((|| {
            let key = parse_i32(req(a, "keyCode")?, "keyCode")?;
            let meta = b.unwrap_or("0").parse::<i32>().unwrap_or(0);
            let cursor_app = c.unwrap_or("0") == "1";
            let keypad_app = d.unwrap_or("0") == "1";
            Ok(term_key_sequence(key, meta, cursor_app, keypad_app))
        })()),
        "term.metrics_column_for_x" => Some((|| {
            let x: f32 = req(a, "x")?.parse().map_err(|_| "x 非数字".to_string())?;
            let cell: f32 = req(b, "cellWidth")?.parse().map_err(|_| "cellWidth 非数字".to_string())?;
            if cell <= 0.0 || x.is_nan() {
                return Ok("0".to_string());
            }
            let v = (x / cell).floor();
            let out = if v.is_finite() && v > 0.0 { v.min(i32::MAX as f32) as i32 } else { 0 };
            Ok(out.to_string())
        })()),
        "term.metrics_row_for_y" => Some((|| {
            let y: f32 = req(a, "y")?.parse().map_err(|_| "y 非数字".to_string())?;
            let spacing: i32 = parse_i32(req(b, "lineSpacing")?, "lineSpacing")?;
            if spacing <= 0 || y.is_nan() {
                return Ok("0".to_string());
            }
            let v = (y / spacing as f32).floor();
            let out = if v.is_finite() && v > 0.0 { v.min(i32::MAX as f32) as i32 } else { 0 };
            Ok(out.to_string())
        })()),
        "term.metrics_columns_for_width" => Some((|| {
            let width = parse_i32(req(a, "widthPx")?, "widthPx")?;
            let cell: f32 = req(b, "cellWidth")?.parse().map_err(|_| "cellWidth 非数字".to_string())?;
            let min_cols = c.unwrap_or("4").parse::<i32>().unwrap_or(4);
            if cell <= 0.0 {
                return Ok(min_cols.to_string());
            }
            let floor = (width as f32 / cell).floor();
            let n = if floor.is_finite() { floor.min(i32::MAX as f32) as i32 } else { 0 };
            Ok(n.max(min_cols).to_string())
        })()),
        "term.metrics_rows_for_height" => Some((|| {
            let height = parse_i32(req(a, "heightPx")?, "heightPx")?;
            let spacing = parse_i32(req(b, "lineSpacing")?, "lineSpacing")?;
            let min_rows = c.unwrap_or("4").parse::<i32>().unwrap_or(4);
            if spacing <= 0 {
                return Ok(min_rows.to_string());
            }
            Ok((height / spacing).max(min_rows).to_string())
        })()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_temp_name_matches_rules() {
        assert!(is_stale_temp_name("mat-debug-123.log"));
        assert!(is_stale_temp_name(".0123456789abcdef-12345678.so"));
        assert!(!is_stale_temp_name("agent-0"));
        assert!(!is_stale_temp_name(".ses"));
        assert!(!is_stale_temp_name(".ABCDEF0123456789-12345678.so"));
    }

    #[test]
    fn selection_and_input_rules_match_kotlin() {
        assert_eq!(selection_row_range(Some("0,2,2,5,1,10")).unwrap(), "0,9");
        assert_eq!(selection_row_range(Some("0,2,2,5,3,10")).unwrap(), "");
        assert_eq!(selection_handles(Some("0,2,2,5,0,10")).unwrap(), "2\t-1");
        assert_eq!(term_input_transform(Some("10"), Some("0")).unwrap(), "109\t1");
        assert_eq!(term_input_transform(Some("65"), Some("1")).unwrap(), "65\t0");
        assert_eq!(term_apply_control('c' as i32, true), 3);
        assert_eq!(term_apply_control('8' as i32, true), 127);
    }

    #[test]
    fn key_sequences_match_xterm() {
        assert_eq!(term_key_sequence(19, 0, false, false), "\x1b[A");
        assert_eq!(term_key_sequence(19, 0, true, false), "\x1bOA");
        assert_eq!(term_key_sequence(19, 1 | 4096, false, false), "\x1b[1;6A");
        assert_eq!(term_key_sequence(131, 0, false, true), "\x1bOP");
        assert_eq!(term_key_sequence(61, 1, false, false), "\x1b[Z");
        assert_eq!(term_key_sequence(999, 0, false, false), "");
    }
}