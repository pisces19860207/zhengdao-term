// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! `StorageAudit` 分类与自检纯逻辑（2026-12 第四轮 Rust 化）：
//! 工具目录归类、说明文案、facts.json 缺包判定。文件枚举/体积统计/删除仍在 Kotlin。

use std::path::Path;

pub const REQUIRED_TOOL_NAMES: &[&str] = &["ffmpeg"];
pub const PINNED_TOOL_NAMES: &[&str] = &["chromium", "agent-browser", "cua-driver"];
pub const OPTIONAL_TOOL_NAMES: &[&str] = &[];
pub const CORE_TOOL_NAMES: &[&str] = &[
    "python", "node", "uv", "npm", "ripgrep", "rg", "busybox", "git", "tmux", "hermes",
];

fn hit(name: &str, names: &[&str]) -> bool {
    names.iter().any(|n| {
        let nb = n.as_bytes();
        let b = name.as_bytes();
        if b.len() == nb.len() {
            return b.eq_ignore_ascii_case(nb);
        }
        b.len() > nb.len()
            && b[..nb.len()].eq_ignore_ascii_case(nb)
            && b[nb.len()] == b'-'
    })
}

/// 返回 `REQUIRED` / `PINNED` / `OPTIONAL` / `CORE` / `OTHER`。
pub fn tool_kind(dir_name: &str) -> &'static str {
    if hit(dir_name, REQUIRED_TOOL_NAMES) {
        "REQUIRED"
    } else if hit(dir_name, PINNED_TOOL_NAMES) {
        "PINNED"
    } else if hit(dir_name, OPTIONAL_TOOL_NAMES) {
        "OPTIONAL"
    } else if hit(dir_name, CORE_TOOL_NAMES) {
        "CORE"
    } else {
        "OTHER"
    }
}

pub fn note(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "REQUIRED" => "hermes 必需：缺了它启动自检会报错（系统层那份它不认）：不动",
        "PINNED" => "hermes 自己装的扩展（浏览器 agent-browser + chromium／桌面自动化 cua-driver）：用户点名保留，不提供清理",
        "OPTIONAL" => "可选：删了不会自己回来，要用时在终端跑 hermes pm install",
        "CORE" => "核心运行时：不动",
        "OTHER" => "未归类：不动",
        _ => return None,
    })
}

// ── 极简 JSON 解析（仅 facts.json 用；字符串/布尔/对象/数组/数字/字面量）──

#[derive(Debug, Clone)]
enum Val {
    Null,
    Bool(bool),
    Str(String),
    Other,
    Arr(Vec<Val>),
    Obj(Vec<(String, Val)>),
}

impl Val {
    fn get(&self, key: &str) -> Option<&Val> {
        match self {
            Val::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    /// 与 `ops.rs::JsonParser` 保持同一上限：facts.json 在 guest 内可写，
    /// 不能让它用十万层嵌套把栈打爆（递归爆栈是 abort，catch_unwind 拦不住）。
    depth: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while let Some(&c) = self.s.get(self.i) {
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
                self.i += 1;
            } else {
                break;
            }
        }
    }
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn expect(&mut self, b: u8) -> Option<()> {
        if self.peek()? == b {
            self.i += 1;
            Some(())
        } else {
            None
        }
    }
    fn value(&mut self) -> Option<Val> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Val::Str),
            b't' => {
                self.lit(b"true")?;
                Some(Val::Bool(true))
            }
            b'f' => {
                self.lit(b"false")?;
                Some(Val::Bool(false))
            }
            b'n' => {
                self.lit(b"null")?;
                Some(Val::Null)
            }
            b'-' | b'0'..=b'9' => {
                self.i += 1;
                while matches!(self.peek(), Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')) {
                    self.i += 1;
                }
                Some(Val::Other)
            }
            _ => None,
        }
    }
    fn lit(&mut self, lit: &[u8]) -> Option<()> {
        if self.s.get(self.i..self.i + lit.len())? == lit {
            self.i += lit.len();
            Some(())
        } else {
            None
        }
    }
    fn string(&mut self) -> Option<String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut code = 0u32;
                            for _ in 0..4 {
                                let h = *self.s.get(self.i)?;
                                self.i += 1;
                                code = code * 16 + (h as char).to_digit(16)?;
                            }
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // 保留 UTF-8 原字节
                    self.i -= 1;
                    let rest = std::str::from_utf8(&self.s[self.i..]).ok()?;
                    let ch = rest.chars().next()?;
                    out.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
    }
    fn object(&mut self) -> Option<Val> {
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        self.expect(b'{')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            self.depth -= 1;
            return Some(Val::Obj(items));
        }
        loop {
            self.skip_ws();
            let k = self.string()?;
            self.skip_ws();
            self.expect(b':')?;
            let v = self.value()?;
            items.push((k, v));
            self.skip_ws();
            match self.peek()? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    self.depth -= 1;
                    return Some(Val::Obj(items));
                }
                _ => return None,
            }
        }
    }
    fn array(&mut self) -> Option<Val> {
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            self.depth -= 1;
            return Some(Val::Arr(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_ws();
            match self.peek()? {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    self.depth -= 1;
                    return Some(Val::Arr(items));
                }
                _ => return None,
            }
        }
    }
}

pub fn missing_registered_packages(facts_json: &Path) -> Vec<(String, String)> {
    if !facts_json.is_file() {
        return Vec::new();
    }
    let Some(store) = facts_json.parent() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(facts_json) else {
        return Vec::new();
    };
    let mut p = Parser { s: text.as_bytes(), i: 0, depth: 0 };
    let Some(root) = p.value() else {
        return Vec::new();
    };
    let Some(Val::Obj(pkgs)) = root.get("packages") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, pkg) in pkgs {
        let Val::Obj(_) = pkg else { continue };
        if matches!(pkg.get("internal"), Some(Val::Bool(true))) {
            continue;
        }
        let Some(Val::Str(entry)) = pkg.get("entry") else {
            continue;
        };
        if entry.is_empty() {
            continue;
        }
        if !store.join(entry).exists() {
            out.push((name.clone(), entry.clone()));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    _b: Option<&str>,
    _c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "storageaudit.tool_kind" => Ok(tool_kind(a.unwrap_or("")).to_string()),
        "storageaudit.note" => (|| {
            let k = a.ok_or("kind 为空")?;
            note(k).map(|s| s.to_string()).ok_or_else(|| format!("未知 kind: {k}"))
        })(),
        "storageaudit.missing_packages" => (|| {
            let path = a.ok_or("factsJson 为空")?;
            Ok(missing_registered_packages(Path::new(path))
                .into_iter()
                .map(|(n, e)| format!("{n}\t{e}"))
                .collect::<Vec<_>>()
                .join("\n"))
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_kind_word_boundaries() {
        assert_eq!(tool_kind("chromium-1208-linux-arm64"), "PINNED");
        assert_eq!(tool_kind("agent-browser-0.5.1"), "PINNED");
        assert_eq!(tool_kind("cua-driver-0.3.0-linux-arm64"), "PINNED");
        assert_eq!(tool_kind("ffmpeg-7.1.5-linux-arm64"), "REQUIRED");
        assert_eq!(tool_kind("python-3.14.7"), "CORE");
        assert_eq!(tool_kind("uv-0.12.3-linux-arm64"), "CORE");
        assert_eq!(tool_kind("uvicorn-1.0"), "OTHER");
        assert_eq!(tool_kind("nodejs-tools"), "OTHER");
        assert_eq!(tool_kind("ffmpegx"), "OTHER");
        assert_eq!(tool_kind(""), "OTHER");
    }

    #[test]
    fn notes_present_for_all_kinds() {
        for k in ["REQUIRED", "PINNED", "OPTIONAL", "CORE", "OTHER"] {
            assert!(note(k).is_some());
        }
        assert!(note("NOPE").is_none());
    }

    #[test]
    fn deeply_nested_json_is_rejected_at_depth_limit_not_stack_overflow() {
        // 33 层即拒绝；十万层也必须快速返回 None，而不是递归爆栈 abort。
        let at_limit = format!("{}{}", "[".repeat(32), "]".repeat(32));
        let mut ok = Parser { s: at_limit.as_bytes(), i: 0, depth: 0 };
        assert!(ok.value().is_some());
        let over = format!("{}{}", "[".repeat(33), "]".repeat(33));
        let mut bad = Parser { s: over.as_bytes(), i: 0, depth: 0 };
        assert!(bad.value().is_none());
        let mut deep = String::with_capacity(200_000);
        for _ in 0..100_000 {
            deep.push('[');
        }
        let mut p = Parser { s: deep.as_bytes(), i: 0, depth: 0 };
        assert!(p.value().is_none());
    }

    #[test]
    fn missing_packages_skips_internal_and_existing() {
        let dir = std::env::temp_dir().join(format!("zd-storageaudit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(dir.join("python-3.14.7-linux-arm64")).unwrap();
        std::fs::write(
            dir.join("facts.json"),
            r#"{"schema":1,"packages":{"python":{"entry":"python-3.14.7-linux-arm64"},"ffmpeg":{"entry":"ffmpeg-9.0.1-linux-arm64"},"internal-ish":{"entry":"nope","internal":true}}}"#,
        )
        .unwrap();
        let got = missing_registered_packages(&dir.join("facts.json"));
        assert_eq!(got, vec![("ffmpeg".to_string(), "ffmpeg-9.0.1-linux-arm64".to_string())]);
        assert!(missing_registered_packages(&dir.join("no-such.json")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}