// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 第一方极简 glTF 2.0 / GLB 导入器。
//!
//! 只实现 3D 工作台需要的静态网格子集：`.glb` 二进制容器、`.gltf` JSON、
//! 外部/内嵌（data URI）buffer、节点 TRS/matrix 层级、TRIANGLES 图元、
//! POSITION/NORMAL/indices 与材质 baseColorFactor。不引入 gltf / serde 等第三方解析库，
//! 因此 Agent 生成的通用 GLB（如 three.js 导出）仍可直接放入 `/root/3d/` 查看。

use crate::math::{Mat4, Vec3};
use crate::mesh::{TriMesh, Vertex};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// 导入上限：不可信模型可能用超大文件/超大顶点数把手机内存打满，这里一律拒绝。
const MAX_MODEL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXTERNAL_BUFFER_BYTES: u64 = 64 * 1024 * 1024;
/// 总 buffer 上限 192 MiB：所有 buffer 在分配前累计核对，超限直接拒绝。
/// 它是单次导入的峰值内存上限（顶点/索引/JSON 还另有各自上限）；真机（可用内存约 3.8GB 时）
/// 探针可 malloc + memset 写满 192 MiB 并通过校验，但未在 gltf 导入满载路径上实测峰值。
const MAX_TOTAL_BUFFER_BYTES: usize = 192 * 1024 * 1024;
const MAX_BUFFERS: usize = 32;
const MAX_VERTICES: usize = 2_000_000;
const MAX_INDICES: usize = 8_000_000;
const MAX_MESHES: usize = 4096;
const MAX_PRIMITIVES: usize = 16384;
const MAX_NODES: usize = 4096;
/// JSON AST 最多生成多少个值（对象/数组/标量都算一个）。
const MAX_JSON_VALUES: usize = 4_000_000;

// ───────────────────────────── 极简 JSON 解析 ─────────────────────────────

#[derive(Clone, Debug)]
enum Json {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_arr(&self) -> &[Json] {
        match self {
            Json::Arr(v) => v,
            _ => &[],
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    fn as_usize(&self) -> Option<usize> {
        self.as_f64().filter(|n| *n >= 0.0).map(|n| n as usize)
    }

    fn as_f32_vec(&self) -> Vec<f32> {
        self.as_arr().iter().filter_map(|j| j.as_f64()).map(|v| v as f32).collect()
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    /// 剩余可创建的 JSON 值个数。glTF 的 AST 常比原文大数倍，先给总量封顶再解析。
    budget: usize,
}

impl<'a> JsonParser<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0, budget: MAX_JSON_VALUES }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 96 {
            return Err("JSON 嵌套过深".to_string());
        }
        if self.budget == 0 {
            return Err("glTF JSON 值数量超过上限（疑似膨胀文件）".to_string());
        }
        self.budget -= 1;
        match self.peek().ok_or_else(|| "JSON 意外结束".to_string())? {
            b'n' => {
                self.expect_literal(b"null")?;
                Ok(Json::Null)
            }
            b't' => {
                self.expect_literal(b"true")?;
                Ok(Json::Bool)
            }
            b'f' => {
                self.expect_literal(b"false")?;
                Ok(Json::Bool)
            }
            b'"' => Ok(Json::Str(self.parse_string()?)),
            b'[' => self.parse_array(depth),
            b'{' => self.parse_object(depth),
            _ => self.parse_number(),
        }
    }

    fn expect_literal(&mut self, lit: &[u8]) -> Result<(), String> {
        let end = self.pos + lit.len();
        if end <= self.bytes.len() && &self.bytes[self.pos..end] == lit {
            self.pos = end;
            Ok(())
        } else {
            Err(format!("JSON 非法字面量 @{}", self.pos))
        }
    }

    fn parse_number(&mut self) -> Result<Json, String> {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("JSON 非法字符 @{}", self.pos));
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "JSON 数字非 UTF-8".to_string())?;
        let n: f64 = s.parse().map_err(|_| format!("JSON 数字非法: {s}"))?;
        Ok(Json::Num(n))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err("JSON 字符串缺少引号".to_string());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos).ok_or_else(|| "JSON 转义截断".to_string())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let cu = self.parse_hex4()?;
                            if (0xD800..0xDC00).contains(&cu) {
                                // UTF-16 代理对
                                if self.bytes.get(self.pos) == Some(&b'\\')
                                    && self.bytes.get(self.pos + 1) == Some(&b'u')
                                {
                                    self.pos += 2;
                                    let low = self.parse_hex4()?;
                                    if (0xDC00..0xE000).contains(&low) {
                                        let cp = 0x10000
                                            + (((cu as u32) - 0xD800) << 10)
                                            + ((low as u32) - 0xDC00);
                                        if let Some(ch) = char::from_u32(cp) {
                                            out.push(ch);
                                            continue;
                                        }
                                    }
                                }
                                out.push('\u{FFFD}');
                            } else if let Some(ch) = char::from_u32(cu as u32) {
                                out.push(ch);
                            } else {
                                out.push('\u{FFFD}');
                            }
                        }
                        _ => return Err(format!("JSON 未知转义 \\{}", esc as char)),
                    }
                }
                _ => {
                    // UTF-8 多字节序列按原字节收集
                    let start = self.pos - 1;
                    let need = if b < 0x80 {
                        1
                    } else if b & 0xE0 == 0xC0 {
                        2
                    } else if b & 0xF0 == 0xE0 {
                        3
                    } else {
                        4
                    };
                    let end = start + need;
                    if end > self.bytes.len() {
                        return Err("JSON UTF-8 截断".to_string());
                    }
                    let s = std::str::from_utf8(&self.bytes[start..end])
                        .map_err(|_| "JSON 字符串非法 UTF-8".to_string())?;
                    out.push_str(s);
                    self.pos = end;
                }
            }
        }
        Err("JSON 字符串未闭合".to_string())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("JSON \\u 转义截断".to_string());
        }
        let s = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "JSON \\u 非法".to_string())?;
        let v = u16::from_str_radix(s, 16).map_err(|_| format!("JSON \\u 非法: {s}"))?;
        self.pos += 4;
        Ok(v)
    }

    fn parse_array(&mut self, depth: usize) -> Result<Json, String> {
        self.pos += 1; // [
        let mut items = Vec::new();
        loop {
            match self.peek() {
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Arr(items));
                }
                Some(_) => {
                    items.push(self.parse_value(depth + 1)?);
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(Json::Arr(items));
                        }
                        _ => return Err(format!("JSON 数组分隔符非法 @{}", self.pos)),
                    }
                }
                None => return Err("JSON 数组未闭合".to_string()),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Json, String> {
        self.pos += 1; // {
        let mut entries = Vec::new();
        loop {
            match self.peek() {
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Obj(entries));
                }
                Some(b'"') => {
                    let key = self.parse_string()?;
                    if self.peek() != Some(b':') {
                        return Err("JSON 对象缺少冒号".to_string());
                    }
                    self.pos += 1;
                    let value = self.parse_value(depth + 1)?;
                    entries.push((key, value));
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(Json::Obj(entries));
                        }
                        _ => return Err(format!("JSON 对象分隔符非法 @{}", self.pos)),
                    }
                }
                _ => return Err(format!("JSON 对象键非法 @{}", self.pos)),
            }
        }
    }
}

fn parse_json(bytes: &[u8]) -> Result<Json, String> {
    let mut p = JsonParser::new(bytes);
    p.parse_value(0)
}

// ───────────────────────────── GLB 容器与 buffer ─────────────────────────────

fn u32_le(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn parse_glb(bytes: &[u8]) -> Result<(Json, Option<Vec<u8>>), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"glTF" {
        return Err("不是 GLB 文件（缺少 glTF 魔数）".to_string());
    }
    let version = u32_le(bytes, 4);
    if version != 2 {
        return Err(format!("不支持的 GLB 版本 {version}（只支持 glTF 2.0）"));
    }
    // 声明长度必须自洽：太小说明头部伪造，太大说明文件被截断；块末端一律不得超过声明长度。
    let declared = u32_le(bytes, 8) as usize;
    if declared < 12 {
        return Err(format!("GLB 声明长度非法（{declared} < 12 字节头）"));
    }
    if declared > bytes.len() {
        return Err(format!(
            "GLB 声明长度 {declared} 超过实际文件长度 {}（截断或伪造）",
            bytes.len()
        ));
    }
    let mut pos = 12usize;
    let mut json: Option<Json> = None;
    let mut bin: Option<Vec<u8>> = None;
    while pos + 8 <= declared {
        let chunk_len = u32_le(bytes, pos) as usize;
        let chunk_type = u32_le(bytes, pos + 4);
        let start = pos + 8;
        let end = start.checked_add(chunk_len).ok_or_else(|| "GLB 块长度溢出".to_string())?;
        if end > declared {
            return Err(format!("GLB 块末端 {end} 超出声明长度 {declared}（畸形文件）"));
        }
        let data = &bytes[start..end];
        match chunk_type {
            0x4E4F534A /* JSON */ => {
                if json.is_none() {
                    json = Some(parse_json(data).map_err(|e| format!("GLB JSON 解析失败: {e}"))?);
                }
            }
            0x004E4942 /* BIN */ => {
                if bin.is_none() {
                    bin = Some(data.to_vec());
                }
            }
            _ => {}
        }
        pos = end;
    }
    let json = json.ok_or_else(|| "GLB 缺少 JSON 块".to_string())?;
    Ok((json, bin))
}

fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut buf: u32 = 0;
    let mut bits = 0u32;
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let v = val(c).ok_or_else(|| "data URI base64 含非法字符".to_string())?;
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// buffer 来源：预扫描阶段只记来源和长度，不碰数据，避免"先读进来再拒绝"。
/// File 分支在预扫描时就把文件打开成稳定 `File` 句柄，后续 metadata 复核与限长读取
/// 都基于同一个句柄：路径随后被替换/增长不会绕过预算，`take(limit+1)` 保证读取过程
/// 增长也不会一次性把内存打满。
enum BufSource {
    Inline,
    DataUri,
    File { path: PathBuf, file: fs::File },
    Empty,
}

struct PlannedBuffer {
    index: usize,
    need: usize,
    source: BufSource,
}

fn open_external_readonly(path: &Path) -> Result<fs::File, String> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(any(target_os = "android", target_os = "linux"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NOFOLLOW：canonicalize 之后若最终组件被换成软链，打开直接失败，不跟随出模型目录。
        opts.custom_flags(0x20000);
    }
    opts.open(path)
        .map_err(|e| format!("读取外部 buffer 失败 {}: {e}", path.display()))
}

/// 从已打开的句柄限长读取：最多读 `limit+1` 字节，超过即拒绝（即使读取期间文件增长）。
fn read_external_buffer_limited<R: std::io::Read>(
    reader: R,
    limit: u64,
) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    reader.take(limit.saturating_add(1)).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("实得 {} 字节，超过单块上限 {limit}", data.len()),
        ));
    }
    Ok(data)
}

fn plan_buffers(
    doc: &Json,
    glb_bin_len: usize,
    dir: &Path,
) -> Result<Vec<PlannedBuffer>, String> {
    let buffers = doc.get("buffers").map(Json::as_arr).unwrap_or(&[]);
    if buffers.len() > MAX_BUFFERS {
        return Err(format!("buffer 数量 {} 超过上限 {MAX_BUFFERS}", buffers.len()));
    }

    // ── 第一阶段：只看元信息（同一 File 句柄 / base64 编码长度 / byteLength 声明），
    //    估算总字节数并核对预算。超限就在分配之前拒绝，不会先读 64MB 再丢弃。
    let mut plan: Vec<PlannedBuffer> = Vec::with_capacity(buffers.len());
    let mut planned_total = 0usize;
    for (i, b) in buffers.iter().enumerate() {
        let need = b.get("byteLength").and_then(Json::as_usize).unwrap_or(0);
        let uri = b.get("uri").and_then(Json::as_str);
        let (source, est) = match uri {
            Some(u) => {
                if let Some(rest) = u.strip_prefix("data:") {
                    let b64 = rest
                        .split_once(',')
                        .map(|(_, x)| x)
                        .ok_or_else(|| "data URI 缺少逗号".to_string())?;
                    // base64 原文 ≈ 编码长度 × 3/4，取上界估算，先比预算再解码。
                    let est = ((b64.len() / 4) * 3 + 3) as u64;
                    (BufSource::DataUri, est)
                } else {
                    let p = resolve_external(dir, u)?;
                    let file = open_external_readonly(&p)?;
                    let md = file
                        .metadata()
                        .map_err(|e| format!("读取外部 buffer 元信息失败 {}: {e}", p.display()))?;
                    if !md.is_file() {
                        return Err(format!("外部 buffer 不是普通文件：{}", p.display()));
                    }
                    (BufSource::File { path: p, file }, md.len())
                }
            }
            None if i == 0 => (BufSource::Inline, glb_bin_len as u64),
            None => (BufSource::Empty, 0),
        };
        let est = est.max(need as u64);
        if est > MAX_EXTERNAL_BUFFER_BYTES {
            return Err(format!(
                "buffer[{i}] 预计 {est} 字节，超过单块上限 {MAX_EXTERNAL_BUFFER_BYTES}（读取前拒绝）"
            ));
        }
        planned_total = planned_total
            .checked_add(est as usize)
            .ok_or_else(|| "buffer 总字节数溢出".to_string())?;
        if planned_total > MAX_TOTAL_BUFFER_BYTES {
            return Err(format!(
                "buffer 预计累计 {planned_total} 字节，超过上限 {MAX_TOTAL_BUFFER_BYTES}（读取前拒绝）"
            ));
        }
        plan.push(PlannedBuffer {
            index: i,
            need,
            source,
        });
    }
    Ok(plan)
}

fn read_planned_buffers(
    doc: &Json,
    glb_bin: Option<Vec<u8>>,
    plan: Vec<PlannedBuffer>,
) -> Result<Vec<Vec<u8>>, String> {
    let buffers = doc.get("buffers").map(Json::as_arr).unwrap_or(&[]);
    let mut out = Vec::with_capacity(plan.len());
    let mut total_bytes = 0usize;
    for PlannedBuffer { index: i, need, source } in plan {
        let data = match source {
            BufSource::Inline => glb_bin
                .clone()
                .ok_or_else(|| "GLB 引用内置 BIN 块但文件缺失".to_string())?,
            BufSource::DataUri => {
                let u = buffers[i].get("uri").and_then(Json::as_str).unwrap_or("");
                let b64 = u
                    .strip_prefix("data:")
                    .and_then(|r| r.split_once(','))
                    .map(|(_, x)| x)
                    .ok_or_else(|| "data URI 缺少逗号".to_string())?;
                base64_decode(b64)?
            }
            BufSource::File { path, file } => {
                let data = read_external_buffer_limited(&file, MAX_EXTERNAL_BUFFER_BYTES)
                    .map_err(|e| format!("buffer[{i}] 读取外部 buffer 失败 {}: {e}", path.display()))?;
                data
            }
            BufSource::Empty => Vec::new(),
        };
        if data.len() > MAX_EXTERNAL_BUFFER_BYTES as usize {
            return Err(format!(
                "buffer[{i}] 实得 {} 字节，超过单块上限 {MAX_EXTERNAL_BUFFER_BYTES}",
                data.len()
            ));
        }
        total_bytes = total_bytes
            .checked_add(data.len())
            .ok_or_else(|| "buffer 总字节数溢出".to_string())?;
        if total_bytes > MAX_TOTAL_BUFFER_BYTES {
            return Err(format!(
                "所有 buffer 累计 {total_bytes} 字节，超过上限 {MAX_TOTAL_BUFFER_BYTES}"
            ));
        }
        if data.len() < need {
            return Err(format!("buffer[{i}] 长度不足：需要 {need}，实得 {}", data.len()));
        }
        out.push(data);
    }
    Ok(out)
}

fn load_buffers(doc: &Json, glb_bin: Option<Vec<u8>>, dir: &Path) -> Result<Vec<Vec<u8>>, String> {
    let glb_len = glb_bin.as_ref().map(|v| v.len()).unwrap_or(0);
    let plan = plan_buffers(doc, glb_len, dir)?;
    read_planned_buffers(doc, glb_bin, plan)
}

/// 解析 glTF 里外部 buffer 的相对 URI：只允许相对路径，规范化后必须仍在模型目录内。
/// 拒绝绝对路径、`..`、盘符与非普通组件，避免不可信模型把读取范围拽到模型目录之外。
fn resolve_external(dir: &Path, uri: &str) -> Result<PathBuf, String> {
    let rel = percent_decode(uri);
    let rel = rel.trim();
    if rel.is_empty() {
        return Err("外部 buffer 的 URI 为空".to_string());
    }
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(format!("外部 buffer 不允许绝对路径：{rel}"));
    }
    for comp in p.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            _ => return Err(format!("外部 buffer 路径不允许包含上级目录或根组件：{rel}")),
        }
    }
    let base = dir.canonicalize().map_err(|e| format!("模型目录不可用 {}: {e}", dir.display()))?;
    let target = base.join(p);
    let real = target.canonicalize().map_err(|e| format!("读取外部 buffer 失败 {}: {e}", target.display()))?;
    if !real.starts_with(&base) {
        return Err(format!("外部 buffer 越出模型目录：{rel}"));
    }
    if !real.is_file() {
        return Err(format!("外部 buffer 不是普通文件：{}", real.display()));
    }
    Ok(real)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h = (bytes[i + 1] as char).to_digit(16);
            let l = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (h, l) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

// ───────────────────────────── accessor 读取 ─────────────────────────────

struct ViewInfo {
    buffer: usize,
    offset: usize,
    len: usize,
    stride: Option<usize>,
}

fn view_of(doc: &Json, view_idx: usize) -> Result<ViewInfo, String> {
    let views = doc.get("bufferViews").map(Json::as_arr).unwrap_or(&[]);
    let v = views.get(view_idx).ok_or_else(|| format!("bufferView[{view_idx}] 不存在"))?;
    Ok(ViewInfo {
        buffer: v.get("buffer").and_then(Json::as_usize).ok_or_else(|| "bufferView 缺少 buffer".to_string())?,
        offset: v.get("byteOffset").and_then(Json::as_usize).unwrap_or(0),
        len: v.get("byteLength").and_then(Json::as_usize).ok_or_else(|| "bufferView 缺少 byteLength".to_string())?,
        stride: v.get("byteStride").and_then(Json::as_usize),
    })
}

fn accessor_of(doc: &Json, accessor_idx: usize) -> Result<(&Json, usize), String> {
    let accessors = doc.get("accessors").map(Json::as_arr).unwrap_or(&[]);
    let a = accessors.get(accessor_idx).ok_or_else(|| format!("accessor[{accessor_idx}] 不存在"))?;
    let count = a.get("count").and_then(Json::as_usize).ok_or_else(|| "accessor 缺少 count".to_string())?;
    Ok((a, count))
}

fn read_vec3(doc: &Json, buffers: &[Vec<u8>], accessor_idx: usize) -> Result<Vec<Vec3>, String> {
    let (acc, count) = accessor_of(doc, accessor_idx)?;
    let ct = acc.get("componentType").and_then(Json::as_usize).unwrap_or(0);
    if ct != 5126 {
        return Err(format!("POSITION/NORMAL 仅支持 FLOAT(5126)，实为 {ct}"));
    }
    let ty = acc.get("type").and_then(Json::as_str).unwrap_or("");
    if ty != "VEC3" {
        return Err(format!("accessor 类型 {ty} 不是 VEC3"));
    }
    let view_idx = acc.get("bufferView").and_then(Json::as_usize)
        .ok_or_else(|| "accessor 缺少 bufferView（不支持 sparse）".to_string())?;
    let view = view_of(doc, view_idx)?;
    let acc_off = acc.get("byteOffset").and_then(Json::as_usize).unwrap_or(0);
    let buf = buffers.get(view.buffer).ok_or_else(|| format!("buffer[{}] 不存在", view.buffer))?;
    if count > MAX_VERTICES {
        return Err(format!("顶点数 {count} 超过上限 {MAX_VERTICES}"));
    }
    let stride = view.stride.unwrap_or(12).max(12);
    let start = view
        .offset
        .checked_add(acc_off)
        .ok_or_else(|| "accessor 偏移溢出".to_string())?;
    let view_end = view
        .offset
        .checked_add(view.len)
        .ok_or_else(|| "bufferView 范围溢出".to_string())?;
    if view_end > buf.len() {
        return Err(format!("bufferView 越界：止于 {view_end}，buffer 只有 {}", buf.len()));
    }
    // 严格用 checked 运算核对 accessor 的末端，不允许越过所属 bufferView。
    let end = count
        .saturating_sub(1)
        .checked_mul(stride)
        .and_then(|v| start.checked_add(v))
        .and_then(|v| v.checked_add(12))
        .ok_or_else(|| "accessor 范围溢出".to_string())?;
    if count > 0 && end > view_end {
        return Err(format!("accessor 越出 bufferView：需要到 {end}，视图止于 {view_end}"));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let p = start + i * stride;
        let x = f32::from_le_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]]);
        let y = f32::from_le_bytes([buf[p + 4], buf[p + 5], buf[p + 6], buf[p + 7]]);
        let z = f32::from_le_bytes([buf[p + 8], buf[p + 9], buf[p + 10], buf[p + 11]]);
        out.push(Vec3::new(x, y, z));
    }
    Ok(out)
}

fn read_indices(doc: &Json, buffers: &[Vec<u8>], accessor_idx: usize) -> Result<Vec<u32>, String> {
    let (acc, count) = accessor_of(doc, accessor_idx)?;
    let ct = acc.get("componentType").and_then(Json::as_usize).unwrap_or(0);
    let size = match ct {
        5121 => 1usize,
        5123 => 2,
        5125 => 4,
        _ => return Err(format!("不支持的索引分量类型 {ct}")),
    };
    let view_idx = acc.get("bufferView").and_then(Json::as_usize)
        .ok_or_else(|| "索引 accessor 缺少 bufferView".to_string())?;
    let view = view_of(doc, view_idx)?;
    let acc_off = acc.get("byteOffset").and_then(Json::as_usize).unwrap_or(0);
    let buf = buffers.get(view.buffer).ok_or_else(|| format!("buffer[{}] 不存在", view.buffer))?;
    if count > MAX_INDICES {
        return Err(format!("索引数 {count} 超过上限 {MAX_INDICES}"));
    }
    let stride = view.stride.unwrap_or(size).max(size);
    let start = view
        .offset
        .checked_add(acc_off)
        .ok_or_else(|| "accessor 偏移溢出".to_string())?;
    let view_end = view
        .offset
        .checked_add(view.len)
        .ok_or_else(|| "bufferView 范围溢出".to_string())?;
    if view_end > buf.len() {
        return Err(format!("bufferView 越界：止于 {view_end}，buffer 只有 {}", buf.len()));
    }
    let end = count
        .saturating_sub(1)
        .checked_mul(stride)
        .and_then(|v| start.checked_add(v))
        .and_then(|v| v.checked_add(size))
        .ok_or_else(|| "索引 accessor 范围溢出".to_string())?;
    if count > 0 && end > view_end {
        return Err(format!("索引 accessor 越出 bufferView：需要到 {end}，视图止于 {view_end}"));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let p = start + i * stride;
        let v = match ct {
            5121 => buf[p] as u32,
            5123 => u16::from_le_bytes([buf[p], buf[p + 1]]) as u32,
            _ => u32_le(buf, p),
        };
        out.push(v);
    }
    Ok(out)
}

// ───────────────────────────── 场景节点遍历 ─────────────────────────────

fn node_local(node: &Json) -> Mat4 {
    if let Some(m) = node.get("matrix") {
        let arr = m.as_f32_vec();
        if arr.len() == 16 {
            let mut a = [0.0f32; 16];
            a.copy_from_slice(&arr);
            return Mat4::from_cols_array(&a);
        }
    }
    let tr = node.get("translation").map(Json::as_f32_vec).unwrap_or_default();
    let ro = node.get("rotation").map(Json::as_f32_vec).unwrap_or_default();
    let sc = node.get("scale").map(Json::as_f32_vec).unwrap_or_default();
    let t = Vec3::new(
        *tr.first().unwrap_or(&0.0),
        *tr.get(1).unwrap_or(&0.0),
        *tr.get(2).unwrap_or(&0.0),
    );
    let q = [
        *ro.first().unwrap_or(&0.0),
        *ro.get(1).unwrap_or(&0.0),
        *ro.get(2).unwrap_or(&0.0),
        *ro.get(3).unwrap_or(&1.0),
    ];
    let s = Vec3::new(
        *sc.first().unwrap_or(&1.0),
        *sc.get(1).unwrap_or(&1.0),
        *sc.get(2).unwrap_or(&1.0),
    );
    Mat4::from_trs(t, q, s)
}

struct LoadCtx<'a> {
    doc: &'a Json,
    buffers: &'a [Vec<u8>],
    /// 已处理的节点/图元个数：在真正分配大块内存之前先封顶。
    nodes: std::cell::Cell<usize>,
    prims: std::cell::Cell<usize>,
}

impl<'a> LoadCtx<'a> {
    fn material_color(&self, prim: &Json) -> [f32; 4] {
        let Some(idx) = prim.get("material").and_then(Json::as_usize) else {
            return [0.8, 0.8, 0.82, 1.0];
        };
        let mats = self.doc.get("materials").map(Json::as_arr).unwrap_or(&[]);
        let Some(mat) = mats.get(idx) else {
            return [0.8, 0.8, 0.82, 1.0];
        };
        let factor = mat
            .get("pbrMetallicRoughness")
            .and_then(|p| p.get("baseColorFactor"))
            .map(Json::as_f32_vec)
            .unwrap_or_default();
        [
            *factor.first().unwrap_or(&1.0),
            *factor.get(1).unwrap_or(&1.0),
            *factor.get(2).unwrap_or(&1.0),
            *factor.get(3).unwrap_or(&1.0),
        ]
    }

    fn append_mesh(&self, mesh_idx: usize, world: Mat4, out: &mut TriMesh) -> Result<(), String> {
        let meshes = self.doc.get("meshes").map(Json::as_arr).unwrap_or(&[]);
        let mesh = meshes.get(mesh_idx).ok_or_else(|| format!("mesh[{mesh_idx}] 不存在"))?;
        let prims = mesh.get("primitives").map(Json::as_arr).unwrap_or(&[]);
        for prim in prims {
            let seen = self.prims.get() + 1;
            if seen > MAX_PRIMITIVES {
                return Err(format!("图元数量超过上限 {MAX_PRIMITIVES}"));
            }
            self.prims.set(seen);
            let mode = prim.get("mode").and_then(Json::as_usize).unwrap_or(4);
            if mode != 4 {
                continue; // 只渲染三角形列表
            }
            let Some(attrs) = prim.get("attributes") else { continue };
            let Some(pos_accessor) = attrs.get("POSITION").and_then(Json::as_usize) else {
                continue;
            };
            let raw_pos = read_vec3(self.doc, self.buffers, pos_accessor)?;
            if raw_pos.is_empty() {
                continue;
            }
            let raw_norm = match attrs.get("NORMAL").and_then(Json::as_usize) {
                Some(i) => read_vec3(self.doc, self.buffers, i)?,
                None => Vec::new(),
            };
            let indices: Vec<u32> = match prim.get("indices").and_then(Json::as_usize) {
                Some(i) => read_indices(self.doc, self.buffers, i)?,
                None => (0..raw_pos.len() as u32).collect(),
            };
            if indices.len() < 3 {
                continue;
            }
            // 在分配/追加之前就核对全局预算，避免大量 primitive 叠到最终检查才报错。
            if out.vertices.len() + raw_pos.len() > MAX_VERTICES {
                return Err(format!(
                    "模型顶点总数超过上限 {MAX_VERTICES}（当前 {} + 本图元 {}）",
                    out.vertices.len(),
                    raw_pos.len()
                ));
            }
            if out.indices.len() + indices.len() > MAX_INDICES {
                return Err(format!(
                    "模型索引总数超过上限 {MAX_INDICES}（当前 {} + 本图元 {}）",
                    out.indices.len(),
                    indices.len()
                ));
            }
            let color = self.material_color(prim);
            let world_pos: Vec<Vec3> = raw_pos.iter().map(|p| world.transform_point3(*p)).collect();
            let mut normals: Vec<Vec3> = if raw_norm.len() == raw_pos.len() {
                raw_norm
                    .iter()
                    .map(|n| world.transform_dir3(*n).normalize_or_zero())
                    .collect()
            } else {
                vec![Vec3::ZERO; world_pos.len()]
            };
            if normals.iter().all(|n| n.length_squared() < 1e-8) {
                let mut acc = vec![Vec3::ZERO; world_pos.len()];
                for tri in indices.chunks_exact(3) {
                    let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                    if a >= world_pos.len() || b >= world_pos.len() || c >= world_pos.len() {
                        continue;
                    }
                    let n = (world_pos[b] - world_pos[a]).cross(world_pos[c] - world_pos[a]);
                    acc[a] += n;
                    acc[b] += n;
                    acc[c] += n;
                }
                normals = acc.into_iter().map(|n| n.normalize_or_zero()).collect();
            }
            let base = out.vertices.len() as u32;
            for i in 0..world_pos.len() {
                out.vertices.push(Vertex::new(world_pos[i], normals[i], color));
            }
            for idx in indices {
                if (idx as usize) < world_pos.len() {
                    out.indices.push(base + idx);
                }
            }
        }
        Ok(())
    }

    fn visit_node(&self, node_idx: usize, parent: Mat4, depth: usize, out: &mut TriMesh) -> Result<(), String> {
        if depth > 64 {
            return Err("节点层级过深（疑似循环引用）".to_string());
        }
        let seen = self.nodes.get() + 1;
        if seen > MAX_NODES {
            return Err(format!("节点数量超过上限 {MAX_NODES}"));
        }
        self.nodes.set(seen);
        let nodes = self.doc.get("nodes").map(Json::as_arr).unwrap_or(&[]);
        let node = nodes.get(node_idx).ok_or_else(|| format!("node[{node_idx}] 不存在"))?;
        let world = parent * node_local(node);
        if let Some(mesh_idx) = node.get("mesh").and_then(Json::as_usize) {
            self.append_mesh(mesh_idx, world, out)?;
        }
        if let Some(children) = node.get("children") {
            for child in children.as_arr() {
                if let Some(ci) = child.as_usize() {
                    self.visit_node(ci, world, depth + 1, out)?;
                }
            }
        }
        Ok(())
    }
}

/// 读取 GLB 或 `.gltf` 静态网格，归一化到 1.8m 高并落到地面。
pub fn load_gltf_mesh(path: &str) -> Result<TriMesh, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("模型路径为空".to_string());
    }
    let file = Path::new(trimmed);
    if !file.is_file() {
        return Err(format!("模型文件不存在: {trimmed}"));
    }
    let model_size = fs::metadata(file).map_err(|e| format!("读取模型元信息失败: {e}"))?.len();
    if model_size > MAX_MODEL_BYTES {
        return Err(format!("模型文件过大（{model_size} 字节，上限 {MAX_MODEL_BYTES}）"));
    }
    let bytes = fs::read(file).map_err(|e| format!("读取模型失败: {e}"))?;
    let (doc, glb_bin) = if bytes.len() >= 4 && &bytes[0..4] == b"glTF" {
        parse_glb(&bytes).map_err(|e| format!("GLB 解析失败: {e}"))?
    } else {
        let doc = parse_json(&bytes).map_err(|e| format!("glTF JSON 解析失败: {e}"))?;
        (doc, None)
    };
    let dir = file.parent().unwrap_or_else(|| Path::new("."));
    let buffers = load_buffers(&doc, glb_bin, dir)?;
    let meshes_len = doc.get("meshes").map(Json::as_arr).map(|a| a.len()).unwrap_or(0);
    if meshes_len > MAX_MESHES {
        return Err(format!("mesh 数量 {meshes_len} 超过上限 {MAX_MESHES}"));
    }
    let nodes_len = doc.get("nodes").map(Json::as_arr).map(|a| a.len()).unwrap_or(0);
    if nodes_len > MAX_NODES {
        return Err(format!("node 数量 {nodes_len} 超过上限 {MAX_NODES}"));
    }
    let ctx = LoadCtx {
        doc: &doc,
        buffers: &buffers,
        nodes: std::cell::Cell::new(0),
        prims: std::cell::Cell::new(0),
    };

    let mut mesh = TriMesh::default();
    let scenes = doc.get("scenes").map(Json::as_arr).unwrap_or(&[]);
    if !scenes.is_empty() {
        let scene_idx = doc.get("scene").and_then(Json::as_usize).unwrap_or(0);
        let roots = scenes
            .get(scene_idx)
            .and_then(|s| s.get("nodes"))
            .map(Json::as_arr)
            .unwrap_or(&[]);
        for r in roots {
            if let Some(idx) = r.as_usize() {
                ctx.visit_node(idx, Mat4::IDENTITY, 0, &mut mesh)?;
            }
        }
    } else {
        // 没有 scenes 时退化为遍历全部节点
        let n = doc.get("nodes").map(Json::as_arr).map(|a| a.len()).unwrap_or(0);
        for idx in 0..n {
            ctx.visit_node(idx, Mat4::IDENTITY, 0, &mut mesh)?;
        }
    }
    if mesh.indices.is_empty() {
        return Err("模型里没有可渲染的三角网格".to_string());
    }
    if mesh.vertices.len() > MAX_VERTICES || mesh.indices.len() > MAX_INDICES {
        return Err(format!(
            "模型规模过大（顶点 {} / 索引 {}，上限 {MAX_VERTICES} / {MAX_INDICES}）",
            mesh.vertices.len(),
            mesh.indices.len()
        ));
    }
    mesh.normalize_height(1.8);
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle_glb() -> Vec<u8> {
        let json = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"translation":[0,1,0]}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":0}]}],"materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.2,0.4,0.6,1.0]}}],"buffers":[{"byteLength":42}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":6}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}]}"#;
        let mut bin = Vec::new();
        for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for f in p {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }
        for i in [0u16, 1, 2] {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        let mut json_bytes = json.as_bytes().to_vec();
        while json_bytes.len() % 4 != 0 {
            json_bytes.push(b' ');
        }
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E4942u32.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    #[test]
    fn loads_minimal_glb_with_node_transform_and_material() {
        let dir = std::env::temp_dir().join("zd_scene3d_test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("triangle.glb");
        fs::write(&path, triangle_glb()).unwrap();
        let mesh = load_gltf_mesh(path.to_string_lossy().as_ref()).unwrap();
        assert_eq!(mesh.vertices.len(), 3);
        assert_eq!(mesh.indices.len(), 3);
        let (min, max) = mesh.bounds().unwrap();
        // 三角形原始高度 1（y 0..1 + 平移 1 => 1..2），归一化到 1.8 高
        assert!((max.y - min.y - 1.8).abs() < 1e-3, "height={}", max.y - min.y);
        let (bottom, _) = mesh.bounds().unwrap();
        assert!(bottom.y.abs() < 1e-3);
        let c = mesh.vertices[0].color;
        assert!((c[0] - 0.2).abs() < 1e-3 && (c[1] - 0.4).abs() < 1e-3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn base64_decodes_data_uri_payload() {
        let out = base64_decode("AQIDBA==").unwrap();
        assert_eq!(out, vec![1, 2, 3, 4]);
    }

    #[test]
    fn external_buffer_must_stay_inside_model_dir() {
        let dir = std::env::temp_dir().join("zd_scene3d_path_guard");
        let inner = dir.join("models");
        let _ = fs::create_dir_all(&inner);
        fs::write(dir.join("outside.bin"), [0u8; 12]).unwrap();
        fs::write(inner.join("inside.bin"), [0u8; 12]).unwrap();

        // 合法相对路径可以解析
        let ok = resolve_external(&inner, "inside.bin").unwrap();
        assert!(ok.starts_with(inner.canonicalize().unwrap()));

        // 上级目录、绝对路径、URL 编码的 ../ 一律拒绝
        for bad in ["../outside.bin", "%2e%2e/outside.bin", "/etc/passwd", "sub/../../outside.bin"] {
            assert!(resolve_external(&inner, bad).is_err(), "应拒绝 {bad}");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn accessor_beyond_buffer_view_is_rejected() {
        // bufferView 只有 12 字节，却声明 3 个 VEC3 顶点（需要 36 字节）→ 必须报错而不是越界读
        let doc = parse_json(
            br#"{"buffers":[{"byteLength":12}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":12}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}]}"#,
        )
        .unwrap();
        let buffers = vec![vec![0u8; 12]];
        let err = read_vec3(&doc, &buffers, 0).unwrap_err();
        assert!(err.contains("越出 bufferView"), "错误信息应指出越界：{err}");
    }

    #[test]
    fn too_many_buffers_is_rejected_before_allocation() {
        let dir = std::env::temp_dir().join("zd_scene3d_buffer_budget");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("many.gltf");
        let bufs: Vec<String> = (0..=MAX_BUFFERS)
            .map(|_| r#"{"byteLength":0,"uri":"data:application/octet-stream;base64,"}"#.to_string())
            .collect();
        let json = format!(r#"{{"asset":{{"version":"2.0"}},"buffers":[{}]}}"#, bufs.join(","));
        fs::write(&path, json).unwrap();
        let err = load_gltf_mesh(path.to_string_lossy().as_ref()).unwrap_err();
        assert!(err.contains("buffer 数量"), "应拒绝过多 buffer：{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_value_budget_is_enforced() {
        // 造一个超出值预算的数组（比 4M 个值便宜很多倍：直接把预算调小验证逻辑）
        let mut p = JsonParser::new(b"[1,2,3,4,5]");
        p.budget = 3;
        let err = p.parse_value(0).unwrap_err();
        assert!(err.contains("值数量超过上限"), "{err}");
    }

    #[test]
    fn buffer_budget_is_planned_before_reading() {
        // 四块各声明 50MB（单块没超 64MB 上限），累计 200MB 超 192MB：
        // 必须在读取/解码之前就拒绝，且不产生任何大块分配。
        let one = format!(
            "{{\"byteLength\":{},\"uri\":\"data:application/octet-stream;base64,\"}}",
            50 * 1024 * 1024
        );
        let doc = parse_json(
            format!(r#"{{"buffers":[{}]}}"#, (0..4).map(|_| one.as_str()).collect::<Vec<_>>().join(","))
                .as_bytes(),
        )
        .unwrap();
        let err = load_buffers(&doc, None, Path::new(".")).unwrap_err();
        assert!(err.contains("预计累计"), "应在读取前按预估拒绝：{err}");
    }

    #[test]
    fn single_buffer_over_limit_is_planned_before_reading() {
        let doc = parse_json(
            br#"{"buffers":[{"byteLength":0,"uri":"data:application/octet-stream;base64,"},{"byteLength":73400320,"uri":"data:application/octet-stream;base64,"}]}"#,
        )
        .unwrap();
        // 70MB 单块：est 取 max(实际 0, 声明 70MB) → 未读数据即拒绝
        let err = load_buffers(&doc, None, Path::new(".")).unwrap_err();
        assert!(err.contains("单块上限"), "{err}");
    }

    #[test]
    fn glb_declared_length_must_match_file() {
        let mut bytes = triangle_glb();
        // 声明长度大于实际文件长度（截断/伪造）→ 必须拒绝
        let inflated = (bytes.len() + 4096) as u32;
        bytes[8..12].copy_from_slice(&inflated.to_le_bytes());
        let err = parse_glb(&bytes).unwrap_err();
        assert!(err.contains("声明长度"), "{err}");
    }

    #[test]
    fn glb_chunk_must_not_exceed_declared_length() {
        let mut bytes = triangle_glb();
        // 头里只声明 12 字节（不含任何块），但文件里真有块数据 → 块会超出声明长度
        bytes[8..12].copy_from_slice(&12u32.to_le_bytes());
        let err = parse_glb(&bytes).unwrap_err();
        assert!(err.contains("缺少 JSON 块") || err.contains("超出声明长度"), "{err}");
    }

    #[test]
    fn external_buffer_normal_path_reads_inside_model_dir() {
        let dir = std::env::temp_dir().join(format!("zd_scene3d_ext_normal_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("data.bin"), [7u8; 16]).unwrap();
        let doc = parse_json(br#"{"buffers":[{"byteLength":16,"uri":"data.bin"}]}"#).unwrap();
        let out = load_buffers(&doc, None, &dir).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0], vec![7u8; 16]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_buffer_over_single_limit_rejected_before_reading() {
        let dir = std::env::temp_dir().join(format!("zd_scene3d_ext_limit_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // 稀疏文件：metadata 长度即超限，不需要真的写 64MB。
        fs::File::create(dir.join("huge.bin"))
            .unwrap()
            .set_len(MAX_EXTERNAL_BUFFER_BYTES + 1)
            .unwrap();
        let doc = parse_json(br#"{"buffers":[{"byteLength":0,"uri":"huge.bin"}]}"#).unwrap();
        let err = load_buffers(&doc, None, &dir).unwrap_err();
        assert!(err.contains("单块上限"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_buffers_total_budget_is_checked_before_reading() {
        let dir = std::env::temp_dir().join(format!("zd_scene3d_ext_total_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for name in ["a.bin", "b.bin", "c.bin", "d.bin"] {
            fs::File::create(dir.join(name))
                .unwrap()
                .set_len(50 * 1024 * 1024)
                .unwrap();
        }
        let json = format!(
            r#"{{"buffers":[{}]}}"#,
            ["a.bin", "b.bin", "c.bin", "d.bin"]
                .iter()
                .map(|n| format!(r#"{{"byteLength":0,"uri":"{n}"}}"#))
                .collect::<Vec<_>>()
                .join(",")
        );
        let doc = parse_json(json.as_bytes()).unwrap();
        let err = load_buffers(&doc, None, &dir).unwrap_err();
        assert!(err.contains("预计累计"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_read_growth_is_hard_capped_even_for_endless_reader() {
        // 模拟读取期间文件持续增长：始终只允许读到 limit+1 字节就拒绝。
        let reader = std::io::repeat(0u8).take(9);
        let err = read_external_buffer_limited(reader, 8).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("单块上限"), "{err}");
        // 正常等于上限的输入可读。
        let ok = read_external_buffer_limited(std::io::repeat(0u8).take(8), 8).unwrap();
        assert_eq!(ok.len(), 8);
    }

    #[cfg(unix)]
    #[test]
    fn external_buffer_uses_opened_handle_when_path_is_replaced() {
        let dir = std::env::temp_dir().join(format!("zd_scene3d_ext_toctou_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data.bin");
        fs::write(&path, b"ORIGINAL").unwrap();
        let doc = parse_json(br#"{"buffers":[{"byteLength":8,"uri":"data.bin"}]}"#).unwrap();
        let plan = plan_buffers(&doc, 0, &dir).unwrap();
        // 计划阶段已打开句柄；随后把路径替换成另一份文件（不同 inode），读取仍来自原句柄。
        fs::remove_file(&path).unwrap();
        fs::write(&path, vec![b'X'; 4096]).unwrap();
        let out = read_planned_buffers(&doc, None, plan).unwrap();
        assert_eq!(out[0], b"ORIGINAL");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn external_buffer_symlink_escaping_dir_is_rejected() {
        let dir = std::env::temp_dir().join(format!("zd_scene3d_ext_link_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let inner = dir.join("models");
        fs::create_dir_all(&inner).unwrap();
        fs::write(dir.join("outside.bin"), [0u8; 8]).unwrap();
        std::os::unix::fs::symlink(dir.join("outside.bin"), inner.join("link.bin")).unwrap();
        let err = resolve_external(&inner, "link.bin").unwrap_err();
        assert!(err.contains("越出模型目录"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_buffer_missing_file_fails_without_partial_result() {
        let dir = std::env::temp_dir().join(format!("zd_scene3d_ext_missing_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let doc = parse_json(br#"{"buffers":[{"byteLength":8,"uri":"missing.bin"}]}"#).unwrap();
        assert!(load_buffers(&doc, None, &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}