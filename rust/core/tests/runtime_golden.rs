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
fn launch_plan_fallback_plan_op_matches_golden_scenarios() {
    let root = load("launch_plan.golden.json");
    let paths = root.req("paths");
    let files_dir = paths.get_str("filesDir");
    let cache_dir = paths.get_str("cacheDir");
    let envs = root.req("env");
    let mut checked = 0;
    for raw in root.req("scenarios").as_arr() {
        let id = raw.get_str("id");
        let inp = raw.req("inputs");
        let exp = raw.req("expected");
        let ready = prootrules::rootfs_ready(
            inp.get_bool("prootIsFile"),
            inp.get_bool("prootExecutable"),
            inp.get_bool("markerIsFile"),
        );
        if ready {
            continue;
        }
        checked += 1;
        let out = op("proot.fallback_plan", Some(files_dir), Some(cache_dir), None, None);
        let mut cmd = String::new();
        let mut args: Vec<String> = Vec::new();
        let mut env: Vec<String> = Vec::new();
        let mut is_fallback = false;
        for line in lines(&out) {
            if line.is_empty() {
                continue;
            }
            let (k, v) = line.split_once('=').unwrap_or_else(|| panic!("[{id}] 非法回执行 {line}"));
            match k {
                "cmd" => cmd = hex_decode(v),
                "arg" => args.push(hex_decode(v)),
                "env" => env.push(hex_decode(v)),
                "is_fallback" => is_fallback = v == "1",
                "fatal_kind" => panic!("[{id}] fallback 不应有 fatal_kind={v}"),
                other => panic!("[{id}] 未知回执字段 {other}"),
            }
        }
        assert_eq!(cmd, exp.get_str("cmd"), "[{id}] fallback cmd");
        assert_eq!(args, exp.req("args").str_list(), "[{id}] fallback args");
        assert_eq!(env, envs.req(exp.get_str("env")).str_list(), "[{id}] fallback env");
        assert!(is_fallback, "[{id}] fallback is_fallback");
        assert_eq!(exp.get_str("writesProfile"), "none", "[{id}] writesProfile");
    }
    assert!(checked >= 1, "golden 至少要有一个回退场景");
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
fn hex_encode(s: &str) -> String {
    s.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn opt_hex(s: Option<&str>) -> String {
    match s {
        Some(v) => hex_encode(v),
        None => "-".to_string(),
    }
}

fn fetch_lines(c: &J, fx: &J) -> Vec<String> {
    let source = c.get_str_opt("fetchSource").unwrap_or("test");
    let mut out = Vec::new();
    match c.get_str("fetch") {
        "ok" => {
            out.push("ok".to_string());
            out.push(hex_encode(source));
            let patch_from = c.get_str_opt("patchFrom");
            let idx_sha = c.get_str_opt("indexSha").unwrap_or_else(|| fx.get_str("fullSha"));
            let idx_size = c.get("indexSize").map(|v| v.as_i64()).unwrap_or_else(|| fx.get_i64("fullSize"));
            out.push("2".to_string());
            out.push(hex_encode(fx.get_str("distro")));
            out.push(hex_encode(fx.get_str("version")));
            out.push(opt_hex(c.get_str_opt("indexEnv")));
            out.push(hex_encode(fx.get_str("indexUrl")));
            out.push(hex_encode(idx_sha));
            out.push(idx_size.to_string());
            out.push("-".to_string());
            match patch_from {
                None => out.push("0".to_string()),
                Some(from) => {
                    out.push("1".to_string());
                    out.push(hex_encode(from));
                    out.push(hex_encode(fx.get_str("patchUrl")));
                    out.push(hex_encode(fx.get_str("patchSha")));
                    out.push(fx.get_i64("patchSize").to_string());
                }
            }
        }
        "unsigned" => { out.push("unsigned".to_string()); out.push(hex_encode(source)); }
        "bad_signature" => { out.push("bad_signature".to_string()); out.push(hex_encode(source)); }
        "malformed" => { out.push("malformed".to_string()); out.push(hex_encode(source)); }
        "unreachable" => { out.push("unreachable".to_string()); out.push(String::new()); }
        other => panic!("未知 fetch 类型: {other}"),
    }
    out
}

fn append_marker_fields(c: &J, fx: &J, out: &mut Vec<String>) {
    match c.get("marker") {
        None | Some(J::Null) => out.push("0".to_string()),
        Some(m) => {
            out.push("1".to_string());
            out.push(opt_hex(m.get_str_opt("distro")));
            out.push(opt_hex(m.get_str_opt("env")));
            out.push(opt_hex(fx.get_str_opt("installedAt")));
            out.push(opt_hex(m.get_str_opt("archiveSha256")));
        }
    }
}

fn marker_payload_for_decide(c: &J, fx: &J) -> String {
    let mut lines = fetch_lines(c, fx);
    lines.push(opt_hex(c.get_str_opt("installedEnv")));
    append_marker_fields(c, fx, &mut lines);
    lines.join("\n")
}

#[test]
fn rootfs_policy_golden_matches_rust_ops() {
    let root = load("rootfs_matrix.golden.json");
    let fx = root.req("fixtures");

    // 更新决策矩阵
    let update_cases = root.req("updatePolicyCases").as_arr();
    assert!(update_cases.len() >= 10);
    for raw in update_cases {
        let id = raw.get_str("id");
        let payload = marker_payload_for_decide(raw, fx);
        let got = op("runtime.env_update_decide", Some(&payload), None, None, None);
        let p = lines(&got);
        let exp = raw.req("expected");
        match exp.get_str("kind") {
            "up_to_date" => {
                assert_eq!(p[0], "UP_TO_DATE", "[{id}] kind");
                assert_eq!(hex_decode(&p[1]), exp.get_str("distro"), "[{id}] distro");
                assert_eq!(hex_decode(&p[2]), exp.get_str("env"), "[{id}] env");
                assert_eq!(opt_hex_decode(&p[3]), exp.get_str_opt("backfillEnv").map(|s| s.to_string()), "[{id}] backfillEnv");
            }
            "update_available" => {
                assert_eq!(p[0], "UPDATE", "[{id}] kind");
                assert_eq!(hex_decode(&p[1]), exp.get_str("distro"), "[{id}] distro");
                assert_eq!(hex_decode(&p[2]), exp.get_str("latestEnv"), "[{id}] latestEnv");
                assert_eq!(opt_hex_decode(&p[3]), exp.get_str_opt("installedEnv").map(|s| s.to_string()), "[{id}] installedEnv");
                assert_eq!(p[4], if exp.get_bool("canUseDelta") { "1" } else { "0" }, "[{id}] canUseDelta");
                assert_eq!(p[5], if exp.get_bool("legacyMarker") { "1" } else { "0" }, "[{id}] legacyMarker");
                assert_eq!(p[6], exp.get_i64("fullSize").to_string(), "[{id}] fullSize");
                assert_eq!(p[7], exp.get_i64("patchSize").to_string(), "[{id}] patchSize");
            }
            "unavailable" => {
                assert_eq!(p[0], "UNAVAILABLE", "[{id}] kind");
                assert_eq!(hex_decode(&p[1]), exp.get_str("message"), "[{id}] message");
                assert_eq!(hex_decode(&p[2]), exp.get_str("log"), "[{id}] log");
            }
            other => panic!("未知期望 kind: {other} ({id})"),
        }
    }

    // 下载准入
    for raw in root.req("downloadGateCases").as_arr() {
        let id = raw.get_str("id");
        let payload = fetch_lines(raw, fx).join("\n");
        let got = op("runtime.index_gate_download", Some(&payload), None, None, None);
        let p = lines(&got);
        let exp = raw.req("expected");
        match exp.get_str("kind") {
            "allow" => {
                assert_eq!(p[0], "ALLOW", "[{id}] kind");
                assert_eq!(hex_decode(&p[1]), exp.get_str("sha256"), "[{id}] sha");
                assert_eq!(hex_decode(&p[2]), exp.get_str("source"), "[{id}] source");
                assert_eq!(opt_hex_decode(&p[3]), None, "[{id}] note");
                assert_eq!(p[4], if exp.get_bool("fromSignedIndex") { "1" } else { "0" }, "[{id}] fromSignedIndex");
            }
            "deny" => {
                assert_eq!(p[0], "DENY", "[{id}] kind");
                assert_eq!(hex_decode(&p[1]), exp.get_str("title"), "[{id}] title");
            }
            other => panic!("未知 gate 类型: {other}"),
        }
    }

    // 本地准入
    for raw in root.req("localGateCases").as_arr() {
        let id = raw.get_str("id");
        let mut payload_lines = fetch_lines(raw, fx);
        payload_lines.push(hex_encode(raw.get_str("localName")));
        payload_lines.push(raw.get_i64("localSize").to_string());
        payload_lines.push(opt_hex(raw.get_str_opt("sidecar")));
        payload_lines.push(opt_hex(raw.get_str_opt("remembered")));
        let payload = payload_lines.join("\n");
        let got = op("runtime.index_gate_local", Some(&payload), None, None, None);
        let p = lines(&got);
        let exp = raw.req("expected");
        match exp.get_str("kind") {
            "allow" => {
                assert_eq!(p[0], "ALLOW", "[{id}] kind");
                assert_eq!(hex_decode(&p[1]), exp.get_str("sha256"), "[{id}] sha");
                assert_eq!(hex_decode(&p[2]), exp.get_str("source"), "[{id}] source");
                assert_eq!(opt_hex_decode(&p[3]), exp.get_str_opt("note").map(|s| s.to_string()), "[{id}] note");
                assert_eq!(p[4], if exp.get_bool("fromSignedIndex") { "1" } else { "0" }, "[{id}] fromSignedIndex");
                let count: usize = p[5].parse().unwrap();
                let mut alts = Vec::new();
                for i in 0..count {
                    alts.push((hex_decode(&p[6 + i * 2]), hex_decode(&p[7 + i * 2])));
                }
                let want: Vec<(String, String)> = exp.req("alternates").as_arr().iter().map(|row| {
                    let a = row.as_arr();
                    (a[0].as_str().to_string(), a[1].as_str().to_string())
                }).collect();
                assert_eq!(alts, want, "[{id}] alternates");
            }
            "deny" => {
                assert_eq!(p[0], "DENY", "[{id}] kind");
                assert_eq!(hex_decode(&p[1]), exp.get_str("title"), "[{id}] title");
            }
            other => panic!("未知 gate 类型: {other}"),
        }
    }

    // SHA 候选链
    for raw in root.req("shaChoiceCases").as_arr() {
        let id = raw.get_str("id");
        let payload = [
            raw.get_str("localName").to_string(),
            raw.get_i64("localSize").to_string(),
            raw.get_str_opt("indexUrl").unwrap_or("").to_string(),
            raw.get_i64("indexSize").to_string(),
            raw.get_str_opt("indexSha").unwrap_or("").to_string(),
            raw.get_str_opt("sidecar").unwrap_or("").to_string(),
            raw.get_str_opt("onlineSha").unwrap_or("").to_string(),
            raw.get_str_opt("remembered").unwrap_or("").to_string(),
        ].join("\n");
        let got = op("rootfscache.pick_expected_sha", Some(&payload), None, None, None);
        let p = lines(&got);
        let exp = raw.req("expected");
        if exp.req("sha").as_str_opt().is_none() {
            assert_eq!(p[0], "NONE", "[{id}] sha");
            assert_eq!(exp.get_str("source"), "无", "[{id}] source");
        } else {
            assert_eq!(p[0], exp.get_str("sha"), "[{id}] sha");
            assert_eq!(p[1], exp.get_str("source"), "[{id}] source");
            assert_eq!(p[2], if exp.get_bool("staleSidecar") { "1" } else { "0" }, "[{id}] staleSidecar");
            let count: usize = p[3].parse().unwrap();
            let mut alts = Vec::new();
            for row in p.iter().skip(4).take(count) {
                let mut it = row.splitn(2, '\t');
                alts.push((it.next().unwrap().to_string(), it.next().unwrap_or("").to_string()));
            }
            let want: Vec<(String, String)> = exp.req("alternates").as_arr().iter().map(|row| {
                let a = row.as_arr();
                (a[0].as_str().to_string(), a[1].as_str().to_string())
            }).collect();
            assert_eq!(alts, want, "[{id}] alternates");
        }
    }

    // 补丁基线 can_apply
    for raw in root.req("deltaCases").as_arr() {
        if raw.get("text").is_some() { continue; }
        let id = raw.get_str("id");
        let got = op(
            "rootfsdelta.can_apply",
            raw.get_str_opt("installedEnv"),
            Some(raw.get_str("patchFrom")),
            None,
            None,
        );
        assert_eq!(got == "1", raw.req("expected").as_bool(), "[{id}] can_apply");
    }

    // 镜像链
    let dl = lines(&op("rootfs.mirror_chain", Some("download"), None, None, None));
    assert_eq!(dl, vec![
        "https://ghfast.top/".to_string(),
        "https://gh-proxy.org/".to_string(),
        "https://gh-proxy.com/".to_string(),
    ]);
    let git = lines(&op("rootfs.mirror_chain", Some("git"), None, None, None));
    assert_eq!(git, vec!["https://gh-proxy.com/".to_string(), "https://ghproxy.net/".to_string()]);
}

fn tmp_dir(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("zd-t13-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn rootfs_marker_and_cache_file_ops_roundtrip() {

    let base = tmp_dir("files");
    let files = base.join("files");
    let rootfs = files.join("rootfs");
    std::fs::create_dir_all(&rootfs).unwrap();
    let sha = "da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db";
    let env = "64e5e26d4fbe48f3";
    let rootfs_s = rootfs.to_string_lossy().to_string();
    let packed = [
        hex_encode("debian-13.8"),
        hex_encode(env),
        hex_encode("2026-12-18T20:49:18+08:00"),
        hex_encode(sha),
    ].join("\n");
    assert_eq!(op("marker.write_file", Some(&rootfs_s), Some(&packed), None, None), "1");
    assert_eq!(op("marker.installed_env", Some(&rootfs_s), None, None, None), env);
    assert_eq!(op("marker.installed_sha", Some(&rootfs_s), None, None, None), sha);
    assert_eq!(op("marker.remembered_sha", Some(&files.to_string_lossy()), None, None, None), sha);
    let read = op("marker.read_file", Some(&rootfs_s), None, None, None);
    assert_eq!(read, format!("debian-13.8\n{env}\n2026-12-18T20:49:18+08:00\n{sha}"));
    // 根外副本
    let files_s = files.to_string_lossy().to_string();
    let ok = zhengdao_core::install::write_last_archive_sha(std::path::Path::new(&files_s), Some(sha));
    assert!(ok.unwrap());
    std::fs::remove_dir_all(&rootfs).unwrap();
    assert_eq!(op("marker.installed_env", Some(&rootfs_s), None, None, None), "");
    assert_eq!(op("marker.remembered_sha", Some(&files_s), None, None, None), sha);
    assert_eq!(op("marker.read_last_sha", Some(&files_s), None, None, None), sha);

    // 缓存目录 ops
    let cache = base.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let cache_s = cache.to_string_lossy().to_string();
    let a = cache.join("debian-13.7-base-arm64.tar.zst");
    let b = cache.join("debian-13.8-base-arm64.tar.zst");
    let part = cache.join("debian-13.9-base-arm64.tar.zst.part");
    let delta = cache.join("rootfs-patch-aaaa-to-bbbb.tar.zst");
    for f in [&a, &b, &part, &delta] { std::fs::write(f, b"x").unwrap(); }
    // 调整 mtime 让 13.8 比 13.7 新（直接用内容长度无关，仅排序稳定检查集合）
    let listed = lines(&op("rootfscache.list_archives", Some(&cache_s), None, None, None));
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().any(|p| p.ends_with("debian-13.8-base-arm64.tar.zst")));
    assert!(listed.iter().any(|p| p.ends_with("debian-13.7-base-arm64.tar.zst")));
    let found = op("rootfscache.find_local_archive", Some(&cache_s), Some(&cache_s), Some(""), Some("0"));
    assert!(found.ends_with(".tar.zst"));
    assert!(!found.contains("rootfs-patch-"));
    let rb = lines(&op("rootfscache.rollback_candidates", Some(&cache_s), Some("13.8"), None, None));
    assert_eq!(rb.len(), 1);
    assert!(rb[0].ends_with("debian-13.7-base-arm64.tar.zst"));
    assert_eq!(op("rootfscache.cleanup_non_current", Some(&cache_s), Some("13.8"), None, None), "2");
    assert!(!a.exists());
    assert!(b.exists());
    assert!(!part.exists());
    assert!(delta.exists());
    // cleanup_delta
    let target = cache.join("rootfs-patch-c-d.tar.zst");
    std::fs::write(&target, b"x").unwrap();
    assert_eq!(op("rootfscache.cleanup_delta", Some(&cache_s), Some(&target.to_string_lossy()), None, None), "1");
    assert!(!target.exists());
    // 越界名拒绝
    let evil = cache.parent().unwrap().join("rootfs-patch-evil.tar.zst");
    std::fs::write(&evil, b"x").unwrap();
    assert_eq!(op("rootfscache.cleanup_delta", Some(&cache_s), Some(&evil.to_string_lossy()), None, None), "0");
    assert!(evil.exists());
    // migrate_legacy
    let legacy = base.join("legacy");
    std::fs::create_dir_all(&legacy).unwrap();
    let old = legacy.join("debian-13.6-base-arm64.tar.zst");
    std::fs::write(&old, b"y").unwrap();
    let moved = op("rootfscache.migrate_legacy", Some(&legacy.to_string_lossy()), Some(&cache_s), None, None);
    assert_eq!(moved, "1");
    assert!(cache.join("debian-13.6-base-arm64.tar.zst").is_file());
    // current_version
    let info = base.join("info");
    std::fs::write(&info, "xfce\ndistro=debian-13.8\n").unwrap();
    assert_eq!(op("rootfscache.current_version", Some(&info.to_string_lossy()), None, None, None), "13.8");
    let _ = std::fs::remove_dir_all(&base);
}