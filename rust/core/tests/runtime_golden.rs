// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! T13 阶段 0：Rust host 视角消费 `fixtures/runtime/` 的 golden 行为冻结。
//!
//! 阶段 0 只验证**现有** Rust ops（`proot.*`、`marker.*`、`patchinfo.parse`、
//! `rootfs_index.parse`）与 golden 逐值一致；阶段 1/3 新增的更新决策/信任门/
//! 文件状态机 ops 落地后，应在本文件继续扩展同一批夹具的断言。

use std::path::PathBuf;
use zhengdao_core::ops;
use zhengdao_core::prootrules;

// ── 极简 JSON 解析（测试专用，不引 serde/新增依赖）──

#[derive(Debug, Clone)]
enum J {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn req(&self, key: &str) -> &J {
        self.get(key)
            .unwrap_or_else(|| panic!("fixture 缺少字段 {key}，当前节点：{self:?}"))
    }
    fn as_str(&self) -> &str {
        match self {
            J::Str(s) => s,
            other => panic!("期望 JSON 字符串，实际 {other:?}"),
        }
    }
    fn as_str_opt(&self) -> Option<&str> {
        match self {
            J::Null => None,
            J::Str(s) => Some(s),
            other => panic!("期望 JSON 字符串或 null，实际 {other:?}"),
        }
    }
    fn as_bool(&self) -> bool {
        match self {
            J::Bool(b) => *b,
            other => panic!("期望 JSON 布尔，实际 {other:?}"),
        }
    }
    fn as_i64(&self) -> i64 {
        match self {
            J::Num(n) => *n,
            other => panic!("期望 JSON 整数，实际 {other:?}"),
        }
    }
    fn as_arr(&self) -> &Vec<J> {
        match self {
            J::Arr(a) => a,
            other => panic!("期望 JSON 数组，实际 {other:?}"),
        }
    }
    fn get_str(&self, key: &str) -> &str {
        self.req(key).as_str()
    }
    fn get_str_opt(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(|v| v.as_str_opt())
    }
    fn get_bool(&self, key: &str) -> bool {
        self.req(key).as_bool()
    }
    fn get_i64(&self, key: &str) -> i64 {
        self.req(key).as_i64()
    }
    fn str_list(&self) -> Vec<String> {
        self.as_arr().iter().map(|v| v.as_str().to_string()).collect()
    }
}

struct P {
    c: Vec<char>,
    i: usize,
}

impl P {
    fn new(text: &str) -> Self {
        P { c: text.chars().collect(), i: 0 }
    }
    fn ws(&mut self) {
        while self.i < self.c.len() && self.c[self.i].is_whitespace() {
            self.i += 1;
        }
    }
    fn value(&mut self) -> J {
        self.ws();
        assert!(self.i < self.c.len(), "JSON 意外结束");
        match self.c[self.i] {
            '{' => self.obj(),
            '[' => self.arr(),
            '"' => J::Str(self.string()),
            't' => self.literal("true", J::Bool(true)),
            'f' => self.literal("false", J::Bool(false)),
            'n' => self.literal("null", J::Null),
            c if c == '-' || c.is_ascii_digit() => self.num(),
            c => panic!("JSON 非法字符 {c:?}（位置 {}）", self.i),
        }
    }
    fn literal(&mut self, word: &str, v: J) -> J {
        let s: String = self.c[self.i..].iter().collect();
        assert!(s.starts_with(word), "JSON 期望 {word}（位置 {}）", self.i);
        self.i += word.chars().count();
        v
    }
    fn obj(&mut self) -> J {
        self.i += 1;
        let mut m = Vec::new();
        self.ws();
        if self.c.get(self.i) == Some(&'}') {
            self.i += 1;
            return J::Obj(m);
        }
        loop {
            self.ws();
            assert_eq!(self.c.get(self.i), Some(&'"'), "JSON 对象键必须是字符串（位置 {}）", self.i);
            let k = self.string();
            self.ws();
            assert_eq!(self.c.get(self.i), Some(&':'), "JSON 期望 ':'（位置 {}）", self.i);
            self.i += 1;
            let v = self.value();
            m.push((k, v));
            self.ws();
            match self.c.get(self.i) {
                Some(',') => self.i += 1,
                Some('}') => {
                    self.i += 1;
                    return J::Obj(m);
                }
                other => panic!("JSON 对象期望 ',' 或 '}}'，实际 {other:?}（位置 {}）", self.i),
            }
        }
    }
    fn arr(&mut self) -> J {
        self.i += 1;
        let mut l = Vec::new();
        self.ws();
        if self.c.get(self.i) == Some(&']') {
            self.i += 1;
            return J::Arr(l);
        }
        loop {
            l.push(self.value());
            self.ws();
            match self.c.get(self.i) {
                Some(',') => self.i += 1,
                Some(']') => {
                    self.i += 1;
                    return J::Arr(l);
                }
                other => panic!("JSON 数组期望 ',' 或 ']'，实际 {other:?}（位置 {}）", self.i),
            }
        }
    }
    fn string(&mut self) -> String {
        self.i += 1;
        let mut out = String::new();
        while self.i < self.c.len() {
            let ch = self.c[self.i];
            self.i += 1;
            match ch {
                '"' => return out,
                '\\' => {
                    let e = *self.c.get(self.i).expect("JSON 转义未结束");
                    self.i += 1;
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000C}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let hex: String = self.c[self.i..self.i + 4].iter().collect();
                            self.i += 4;
                            let code = u32::from_str_radix(&hex, 16).expect("JSON \\u 十六进制非法");
                            out.push(char::from_u32(code).expect("JSON \\u 码点非法"));
                        }
                        other => panic!("JSON 非法转义 \\{other}"),
                    }
                }
                other => out.push(other),
            }
        }
        panic!("JSON 字符串未闭合");
    }
    fn num(&mut self) -> J {
        let start = self.i;
        if self.c[self.i] == '-' {
            self.i += 1;
        }
        while self.i < self.c.len() && self.c[self.i].is_ascii_digit() {
            self.i += 1;
        }
        let raw: String = self.c[start..self.i].iter().collect();
        J::Num(raw.parse().unwrap_or_else(|_| panic!("JSON 非整数数字 {raw}")))
    }
}

fn load(name: &str) -> J {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/runtime")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("读取 fixture 失败 {}：{e}", path.display()));
    let mut p = P::new(&text);
    let v = p.value();
    p.ws();
    assert_eq!(p.i, p.c.len(), "{} 尾部有多余内容", path.display());
    v
}

fn op(op: &str, a: Option<&str>, b: Option<&str>, c: Option<&str>, d: Option<&str>) -> String {
    ops::dispatch(op, a, b, c, d).unwrap_or_else(|e| panic!("op {op} 失败：{e}"))
}

fn lines(s: &str) -> Vec<String> {
    if s.is_empty() {
        Vec::new()
    } else {
        s.split('\n').map(|x| x.to_string()).collect()
    }
}

fn hex_decode(s: &str) -> String {
    assert!(s.len() % 2 == 0, "hex 长度非法：{s}");
    let bytes: Vec<u8> = (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).expect("hex 解码失败"))
        .collect();
    String::from_utf8(bytes).expect("hex 不是 UTF-8")
}

/// `encode_rootfs_index` 用 `-` 表示可选字段缺失。
fn opt_hex_decode(s: &str) -> Option<String> {
    if s == "-" {
        None
    } else {
        Some(hex_decode(s))
    }
}

#[test]
fn launch_plan_golden_matches_rust_proot_ops() {
    let root = load("launch_plan.golden.json");
    let paths = root.req("paths");
    let files_dir = paths.get_str("filesDir");
    let cache_dir = paths.get_str("cacheDir");
    let proot_bin = paths.get_str("prootBinPath");
    let rootfs = paths.get_str("rootfsDir");
    let home = paths.get_str("homeDir");
    let ws_host = paths.get_str("wsHost");
    let store_root = paths.get_str("storeRoot");
    let cache_root = paths.get_str("sharedCacheRoot");
    let envs = root.req("env");
    let writes = root.req("writes");
    let conditionals = writes.req("conditional").as_arr();
    let ws_link_target = conditionals
        .iter()
        .find(|c| c.get_str("path") == "{home}/工作区")
        .map(|c| c.get_str("target").to_string())
        .expect("fixture 缺少 {home}/工作区 条件软链");

    let scenarios = root.req("scenarios").as_arr();
    assert!(scenarios.len() >= 8);
    for raw in scenarios {
        let id = raw.get_str("id");
        let inp = raw.req("inputs");
        let exp = raw.req("expected");
        let proot_is_file = inp.get_bool("prootIsFile");
        let proot_exec = inp.get_bool("prootExecutable");
        let marker_is_file = inp.get_bool("markerIsFile");
        let ready = prootrules::rootfs_ready(proot_is_file, proot_exec, marker_is_file);
        assert_eq!(
            op(
                "proot.rootfs_ready",
                Some(if proot_is_file { "1" } else { "0" }),
                Some(if proot_exec { "1" } else { "0" }),
                Some(if marker_is_file { "1" } else { "0" }),
                None,
            ),
            if ready { "1" } else { "0" },
            "[{id}] rootfs_ready"
        );

        let env_key = exp.get_str("env");
        if !ready {
            let got = op("proot.fallback_env", Some(files_dir), Some(cache_dir), None, None);
            let want = envs.req(env_key).str_list().join("\n");
            assert_eq!(got, want, "[{id}] fallback env");
            assert_eq!(exp.get_str("writesProfile"), "none", "[{id}] writesProfile");
            continue;
        }

        let zoneinfo = inp.get_bool("zoneinfoPresent");
        let tz = prootrules::tz_name_for(zoneinfo);
        assert_eq!(
            op("proot.tz_name", Some(if zoneinfo { "1" } else { "0" }), None, None, None),
            tz,
            "[{id}] tz_name"
        );
        assert_eq!(
            op("proot.env", Some(tz), None, None, None),
            envs.req(env_key).str_list().join("\n"),
            "[{id}] env"
        );

        let storage_granted = inp.get_bool("storageGranted");
        let ws_shared = inp.get_bool("wsShared");
        let shared = prootrules::shared_storage_allowed(storage_granted, ws_shared);
        assert_eq!(
            op(
                "proot.shared_storage_allowed",
                Some(if storage_granted { "1" } else { "0" }),
                Some(if ws_shared { "1" } else { "0" }),
                None,
                None,
            ),
            if shared { "1" } else { "0" },
            "[{id}] sharedStorageAllowed"
        );

        let expected_args = exp.req("args").str_list();
        let mut head = lines(&op(
            "proot.base_args",
            Some(proot_bin),
            Some(rootfs),
            Some(home),
            None,
        ));
        if shared {
            head.extend(lines(&op("proot.shared_storage_bind_args", None, None, None, None)));
        }
        head.extend(lines(&op("proot.workspace_bind_arg", Some(ws_host), None, None, None)));
        head.extend(lines(&op(
            "proot.store_root_bind_arg",
            Some(store_root),
            Some("/opt/zhengdao"),
            None,
            None,
        )));
        let mem_mb = inp.get_i64("memLimitMb");
        let mem_prefix = op(
            "proot.mem_limit_prefix",
            Some(&mem_mb.to_string()),
            None,
            None,
            None,
        );
        let tail = lines(&op("proot.guest_command_args", None, Some(&mem_prefix), None, None));

        assert_eq!(exp.get_str("cmd"), proot_bin, "[{id}] cmd");
        assert_eq!(exp.get_bool("isFallback"), false, "[{id}] isFallback");
        assert_eq!(exp.get_str("writesProfile"), "installedCommon", "[{id}] writesProfile");
        assert!(
            expected_args.len() >= head.len() + tail.len(),
            "[{id}] 期望 args 长度不足"
        );
        assert_eq!(&expected_args[..head.len()], &head[..], "[{id}] args 前缀（Rust 规则段）");
        assert_eq!(
            &expected_args[expected_args.len() - tail.len()..],
            &tail[..],
            "[{id}] args 尾段（guest command）"
        );
        let middle = &expected_args[head.len()..expected_args.len() - tail.len()];
        if exp.get_bool("sharedCacheBinds") {
            let cache_binds = vec![
                "-b".to_string(),
                format!("{cache_root}/npm:/root/.npm"),
                "-b".to_string(),
                format!("{cache_root}/pip:/root/.cache/pip"),
            ];
            assert_eq!(middle, &cache_binds[..], "[{id}] 共享缓存 binds");
        } else {
            assert!(middle.is_empty(), "[{id}] 不应出现共享缓存 binds：{middle:?}");
        }

        assert_eq!(exp.get_bool("workspaceSymlink"), shared, "[{id}] workspaceSymlink 条件");
        if shared {
            assert_eq!(
                op("proot.guest_symlink_target", Some(ws_host), None, None, None),
                ws_link_target,
                "[{id}] 工作区软链目标"
            );
        }
    }
}

#[test]
fn rootfs_matrix_golden_matches_existing_rust_ops() {
    let root = load("rootfs_matrix.golden.json");

    // marker.render / marker.parse
    for raw in root.req("markerCases").as_arr() {
        let id = raw.get_str("id");
        if let Some(input) = raw.get("input") {
            let got = op(
                "marker.render",
                input.get_str_opt("distro"),
                input.get_str_opt("env"),
                input.get_str_opt("installedAt"),
                input.get_str_opt("archiveSha256"),
            );
            assert_eq!(got, raw.get_str("expectedText"), "[{id}] marker.render");
        } else {
            let exp = raw.req("expected");
            let got = op("marker.parse", Some(raw.get_str("inputText")), None, None, None);
            let p = lines(&got);
            assert_eq!(p.len(), 4, "[{id}] marker.parse 输出行数");
            assert_eq!(p[0], exp.get_str_opt("distro").unwrap_or(""), "[{id}] distro");
            assert_eq!(p[1], exp.get_str_opt("env").unwrap_or(""), "[{id}] env");
            assert_eq!(p[2], exp.get_str_opt("installedAt").unwrap_or(""), "[{id}] installedAt");
            assert_eq!(
                p[3],
                exp.get_str_opt("archiveSha256").unwrap_or(""),
                "[{id}] archiveSha256"
            );
        }
    }

    // patchinfo.parse
    for raw in root.req("deltaCases").as_arr() {
        let Some(text) = raw.get_str_opt("text") else { continue };
        let id = raw.get_str("id");
        let got = op("patchinfo.parse", Some(text), None, None, None);
        match raw.get("expected") {
            Some(J::Null) | None => assert!(got.is_empty(), "[{id}] 期望拒绝，实际 {got:?}"),
            Some(exp) => {
                let p = lines(&got);
                assert!(p.len() >= 2, "[{id}] patchinfo 输出过短：{got:?}");
                assert_eq!(p[0], exp.get_str("base"), "[{id}] base");
                assert_eq!(p[1], exp.get_str("new"), "[{id}] new");
                assert_eq!(p[2..].to_vec(), exp.req("deletes").str_list(), "[{id}] deletes");
            }
        }
    }

    // rootfs_index.parse
    for raw in root.req("indexParseCases").as_arr() {
        let id = raw.get_str("id");
        let got = op("rootfs_index.parse", Some(raw.get_str("json")), None, None, None);
        match raw.get("expected") {
            Some(J::Null) | None => assert!(got.is_empty(), "[{id}] 期望解析失败，实际 {got:?}"),
            Some(exp) => {
                let p = lines(&got);
                assert_eq!(p.len(), 13, "[{id}] rootfs_index.parse 输出行数：{got:?}");
                assert_eq!(p[0], exp.get_i64("schema").to_string(), "[{id}] schema");
                assert_eq!(hex_decode(&p[1]), exp.get_str("distro"), "[{id}] distro");
                assert_eq!(hex_decode(&p[2]), exp.get_str("version"), "[{id}] version");
                assert_eq!(
                    opt_hex_decode(&p[3]),
                    exp.get_str_opt("env").map(|s| s.to_string()),
                    "[{id}] env"
                );
                assert_eq!(hex_decode(&p[4]), exp.get_str("url"), "[{id}] url");
                assert_eq!(hex_decode(&p[5]), exp.get_str("sha256"), "[{id}] sha256");
                assert_eq!(p[6], exp.get_i64("size").to_string(), "[{id}] size");
                assert_eq!(
                    opt_hex_decode(&p[7]),
                    exp.get_str_opt("manifestUrl").map(|s| s.to_string()),
                    "[{id}] manifestUrl"
                );
                match exp.get_str_opt("patchFrom") {
                    None => assert_eq!(p[8], "0", "[{id}] 无补丁标志"),
                    Some(from) => {
                        assert_eq!(p[8], "1", "[{id}] 有补丁标志");
                        assert_eq!(hex_decode(&p[9]), from, "[{id}] patch.from");
                        assert_eq!(hex_decode(&p[10]), exp.get_str("patchUrl"), "[{id}] patch.url");
                        assert_eq!(hex_decode(&p[11]), exp.get_str("patchSha256"), "[{id}] patch.sha256");
                        assert_eq!(p[12], exp.get_i64("patchSize").to_string(), "[{id}] patch.size");
                    }
                }
            }
        }
    }
}