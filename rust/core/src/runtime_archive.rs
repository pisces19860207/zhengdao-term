// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! T13 阶段 3d：`runtime.rootfs_ensure_archive` —— rootfs 安装包/补丁包下载的唯一状态机。
//!
//! 接管原 Kotlin `RootfsDownloader.download` 的编排：
//! - 多候选源顺序回退与单源内重试完全由 `zdhttp::download` 完成（含分片/续传/限速判慢）；
//! - 索引只给 sha256 的侧车文件时由 Rust 拉取 sha（最多 3 轮重取，失败拒绝安装未校验包）；
//! - 取消集合复用 `zdhttp` 的进程级原子取消标记（`cancel_token`）；
//! - 下载进度由 `runtime.rootfs_archive_progress` 从 Rust 侧读取 `.part`/分片状态；
//! - 成败统一返回结构化行载荷，Kotlin 只做异常类型映射、日志与 UI 进度回调调度。
//!
//! 另提供 `runtime.rootfs_archive_progress`（只读、无锁）供 Kotlin 展示进度。

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::hexcodec;
use crate::zdhttp::{self, DlErrKind, DownloadCfg};

const FETCH_SHA_MAX_BYTES: usize = 4 * 1024 * 1024;
const FETCH_SHA_TIMEOUT_MS: u64 = 60_000;
const DOWNLOAD_ROUNDS_WITH_SHA: usize = 3;

struct Request {
    dest: String,
    urls: Vec<String>,
    sha_urls: Vec<String>,
    proxy: Option<String>,
    token: String,
}

fn decode_hex(raw: &str) -> Result<String, String> {
    let bytes = hexcodec::decode(raw.as_bytes()).map_err(|e| format!("字段解码失败: {e}"))?;
    String::from_utf8(bytes).map_err(|_| "字段不是有效 UTF-8".to_string())
}

fn decode_opt(raw: &str) -> Result<Option<String>, String> {
    if raw == "-" {
        Ok(None)
    } else {
        decode_hex(raw).map(|s| Some(s).filter(|v| !v.trim().is_empty()))
    }
}

fn encode_opt(v: Option<&str>) -> String {
    match v {
        Some(s) => hexcodec::encode(s.as_bytes()),
        None => "-".to_string(),
    }
}

fn split_list(raw: &str) -> Vec<String> {
    raw.split('\n')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_request(payload: &str) -> Result<Request, String> {
    let lines: Vec<&str> = payload.split('\n').collect();
    if lines.len() < 5 {
        return Err("rootfs_ensure_archive 字段数不足".to_string());
    }
    let dest = decode_hex(lines[0])?;
    let urls = split_list(&decode_hex(lines[1])?);
    let sha_urls = split_list(&decode_opt(lines[2])?.unwrap_or_default());
    let proxy = decode_opt(lines[3])?;
    let token = decode_opt(lines[4])?
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            let n = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("zd-dl-rust-{}-{n}", std::process::id())
        });
    Ok(Request {
        dest,
        urls,
        sha_urls,
        proxy,
        token,
    })
}

#[derive(Default)]
struct Report {
    verified: bool,
    sha256: Option<String>,
    actual_sha256: Option<String>,
    rounds: usize,
    logs: Vec<String>,
}

impl Report {
    fn encode(
        &self,
        status: &str,
        failure_kind: &str,
        message: &str,
    ) -> String {
        let logs = self.logs.join("\n");
        format!(
            "status={status}\n\
failureKind={failure_kind}\n\
message={}\n\
verified={}\n\
sha256={}\n\
actualSha256={}\n\
rounds={}\n\
logs={}\n",
            hexcodec::encode(message.as_bytes()),
            if self.verified { 1 } else { 0 },
            encode_opt(self.sha256.as_deref()),
            encode_opt(self.actual_sha256.as_deref()),
            self.rounds,
            encode_opt(Some(logs.as_str()).filter(|s| !s.is_empty())),
        )
    }

    fn ok(&self) -> String {
        self.encode("ok", "-", "")
    }

    fn fail(&self, failure_kind: &str, message: &str) -> String {
        self.encode("fail", failure_kind, message)
    }
}

fn fetch_first_sha(sha_urls: &[String], proxy: Option<&str>) -> Option<String> {
    for url in sha_urls {
        if let Ok(bytes) = zdhttp::fetch_bytes(url, FETCH_SHA_MAX_BYTES, proxy, FETCH_SHA_TIMEOUT_MS) {
            let text = String::from_utf8_lossy(&bytes).trim().to_string();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn ensure_archive_locked(req: &Request, rep: &mut Report) -> String {
    if req.urls.is_empty() {
        return rep.fail("no_urls", "没有可用的下载地址");
    }
    let dest = Path::new(&req.dest);
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                return rep.fail("prepare", &format!("无法创建下载目录：{}（{e}）", parent.display()));
            }
        }
    }

    let mut expected: Option<String> = if req.sha_urls.is_empty() {
        None
    } else {
        match fetch_first_sha(&req.sha_urls, req.proxy.as_deref()) {
            Some(sha) => Some(sha),
            None => {
                return rep.fail(
                    "sha_source",
                    &format!(
                        "无法获取 SHA256 校验值（已尝试 {} 个源），拒绝安装未校验的包",
                        req.sha_urls.len()
                    ),
                );
            }
        }
    };
    if expected.is_none() {
        rep.logs.push("未提供 SHA256，跳过完整性校验".to_string());
    }
    let rounds = if req.sha_urls.is_empty() {
        1
    } else {
        DOWNLOAD_ROUNDS_WITH_SHA
    };

    for round in 1..=rounds {
        rep.rounds = round;
        zdhttp::reset_cancel(&req.token);
        let mut cfg = DownloadCfg::default();
        cfg.proxy = req.proxy.clone();
        cfg.cancel_token = Some(req.token.clone());
        match zdhttp::download(&req.urls, dest, expected.as_deref(), &cfg) {
            Ok(actual) => {
                rep.actual_sha256 = Some(actual.clone());
                if let Some(exp) = expected.as_deref() {
                    rep.verified = true;
                    rep.sha256 = Some(exp.trim().to_string());
                }
                return rep.ok();
            }
            Err(e) => match e.kind {
                DlErrKind::ShaMismatch => {
                    let msg = if e.message.trim().is_empty() {
                        "SHA256 校验失败".to_string()
                    } else {
                        e.message.clone()
                    };
                    rep.logs.push(format!(
                        "SHA256 不匹配，残件已清理并重取校验值重试：{msg}"
                    ));
                    if round < rounds {
                        if let Some(refreshed) = fetch_first_sha(&req.sha_urls, req.proxy.as_deref()) {
                            expected = Some(refreshed);
                        }
                        continue;
                    }
                    return rep.fail("sha_mismatch", &msg);
                }
                DlErrKind::Cancelled => {
                    let msg = if e.message.trim().is_empty() {
                        "下载已取消".to_string()
                    } else {
                        e.message.clone()
                    };
                    return rep.fail("cancelled", &msg);
                }
                DlErrKind::SlowTransfer => {
                    let msg = if e.message.trim().is_empty() {
                        "传输过慢，全部候选源已尝试".to_string()
                    } else {
                        e.message.clone()
                    };
                    return rep.fail("slow_transfer", &msg);
                }
                _ => {
                    let kind = e.kind_str();
                    let detail = if e.message.trim().is_empty() {
                        "未知错误".to_string()
                    } else {
                        e.message.clone()
                    };
                    return rep.fail(
                        "download_failed",
                        &format!("全部下载通道失败[{kind}]：{detail}"),
                    );
                }
            },
        }
    }
    rep.fail("download_failed", "全部下载通道失败")
}

pub fn ensure_archive(payload: &str) -> Result<String, String> {
    let req = parse_request(payload)?;
    let mut rep = Report::default();
    Ok(ensure_archive_locked(&req, &mut rep))
}

/// 读取 rootfs 下载的实时进度：返回 `done\ntotal`（total = -1 表示总量未知）。
///
/// 与旧 Kotlin `readProgress` 语义一致：优先读 `.part.total` 指示的总量（> 0 才认）；
/// 分片模式下 done 为 `.part.s0..s3` 长度之和，否则为 `.part` 长度；最终文件就位时
/// 返回 `dest.len \n dest.len`。任何路径缺失/不可读都按 0/-1 返回，不抛错、不阻塞 UI。
pub fn archive_progress(dest_raw: &str) -> String {
    let dest = Path::new(dest_raw.trim());
    if dest.as_os_str().is_empty() {
        return "0\n-1".to_string();
    }
    let Some(name) = dest.file_name() else {
        return "0\n-1".to_string();
    };
    let Some(dir) = dest.parent() else {
        return "0\n-1".to_string();
    };
    let part = dir.join(format!("{}.part", name.to_string_lossy()));
    let part_name = part
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut done: u64 = 0;
    let mut seg_bytes: u64 = 0;
    for i in 0..zdhttp::SEGMENT_PARTS {
        if let Ok(m) = fs::metadata(dir.join(format!("{part_name}.s{i}"))) {
            seg_bytes = seg_bytes.saturating_add(m.len());
        }
    }
    if seg_bytes > 0 {
        done = seg_bytes;
    } else if let Ok(m) = fs::metadata(&part) {
        done = m.len();
    } else if let Ok(m) = fs::metadata(dest) {
        done = m.len();
    }

    let total_from_marker = fs::read_to_string(dir.join(format!("{part_name}.total")))
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(-1);
    if total_from_marker > 0 {
        return format!("{done}\n{total_from_marker}");
    }
    if seg_bytes == 0 && dest.is_file() && !part.is_file() {
        return format!("{done}\n{done}");
    }
    format!("{done}\n-1")
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    _b: Option<&str>,
    _c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "runtime.rootfs_ensure_archive" => ensure_archive(a.unwrap_or("")),
        "runtime.rootfs_archive_progress" => Ok(archive_progress(a.unwrap_or(""))),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sha256::sha256_file_hex;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "zd-runtime-archive-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn spawn_server(body: Vec<u8>) -> (String, u16) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = Arc::new(body);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            }
        });
        (format!("http://127.0.0.1:{port}/archive"), port)
    }

    fn req(dest: &Path, urls: Vec<String>, sha_urls: Vec<String>, token: &str) -> Request {
        Request {
            dest: dest.to_string_lossy().to_string(),
            urls,
            sha_urls,
            proxy: None,
            token: token.to_string(),
        }
    }

    fn payload(r: &Request) -> String {
        format!(
            "{}\n{}\n{}\n{}\n{}",
            hexcodec::encode(r.dest.as_bytes()),
            hexcodec::encode(r.urls.join("\n").as_bytes()),
            encode_opt(Some(r.sha_urls.join("\n").as_str()).filter(|s| !s.is_empty())),
            encode_opt(r.proxy.as_deref()),
            encode_opt(Some(r.token.as_str())),
        )
    }

    fn field(out: &str, key: &str) -> String {
        out.lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap_or("")
            .to_string()
    }

    fn hex_field(out: &str, key: &str) -> String {
        let raw = field(out, key);
        if raw == "-" || raw.is_empty() {
            String::new()
        } else {
            decode_hex(&raw).unwrap_or_default()
        }
    }

    #[test]
    fn 无sha清单_下载并计算实际sha_返回未校验且不伪造sha() {
        let root = scratch("nosha");
        let dest = root.join("rootfs.tar");
        let body = b"hello-rootfs-archive".to_vec();
        let (url, _) = spawn_server(body.clone());
        let r = req(&dest, vec![url], vec![], "tok-nosha");
        let out = ensure_archive(&payload(&r)).unwrap();
        assert_eq!(field(&out, "status"), "ok", "{out}");
        assert_eq!(field(&out, "verified"), "0");
        assert_eq!(hex_field(&out, "sha256"), "");
        assert_eq!(hex_field(&out, "actualSha256"), sha256_file_hex(&dest).unwrap());
        assert_eq!(fs::read(&dest).unwrap(), body);
        assert!(hex_field(&out, "logs").contains("未提供 SHA256"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 通过sha侧车校验_返回校验值且进度最终等于总大小() {
        let root = scratch("withsha");
        let dest = root.join("rootfs.tar");
        let body = b"verified-archive-body".to_vec();
        let (url, _) = spawn_server(body.clone());
        let (sha_url, _) = spawn_server(
            format!("{}\n", crate::sha256::sha256_hex(&body)).into_bytes(),
        );
        let r = req(&dest, vec![url], vec![sha_url], "tok-withsha");
        let out = ensure_archive(&payload(&r)).unwrap();
        assert_eq!(field(&out, "status"), "ok", "{out}");
        assert_eq!(field(&out, "verified"), "1");
        assert_eq!(
            hex_field(&out, "sha256"),
            crate::sha256::sha256_hex(&body)
        );
        let prog = archive_progress(&dest.to_string_lossy());
        assert_eq!(prog, format!("{}\n{}", body.len(), body.len()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sha源全部不可达_拒绝下载且不创建目标文件() {
        let root = scratch("shafail");
        let dest = root.join("rootfs.tar");
        let body = b"x".to_vec();
        let (url, _) = spawn_server(body);
        let r = req(
            &dest,
            vec![url],
            vec!["http://127.0.0.1:1/sha256".to_string()],
            "tok-shafail",
        );
        let out = ensure_archive(&payload(&r)).unwrap();
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failureKind"), "sha_source");
        assert!(hex_field(&out, "message").contains("无法获取 SHA256 校验值"));
        assert!(!dest.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 预置取消标记_下载返回cancelled且不留下最终文件() {
        let root = scratch("cancel");
        let dest = root.join("rootfs.tar");
        let (url, _) = spawn_server(b"cancel-me".to_vec());
        let token = "tok-cancel-preexisting";
        // ensure_archive 每轮开始会 reset_cancel，因此预置 token 必须通过中途 cancel 触发；
        // 这里用慢速服务：先发头再拖延响应体，期间在另一线程调用 zdhttp::cancel。
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let slow_url = format!("http://127.0.0.1:{port}/slow");
        let accepted = Arc::new(AtomicUsize::new(0));
        let acc = accepted.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                acc.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\nabc",
                );
                let _ = s.flush();
                thread::sleep(std::time::Duration::from_millis(800));
            }
        });
        let tok = token.to_string();
        let canceller = thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(150));
            zdhttp::cancel(&tok);
        });
        let r = req(&dest, vec![slow_url, url], vec![], token);
        let out = ensure_archive(&payload(&r)).unwrap();
        canceller.join().unwrap();
        assert_eq!(field(&out, "status"), "fail", "{out}");
        assert_eq!(field(&out, "failureKind"), "cancelled");
        assert!(!dest.is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 进度读取_支持part标记与分片求和() {
        let root = scratch("progress");
        let dest = root.join("rootfs.tar");
        let part_name = "rootfs.tar.part";
        fs::write(root.join(format!("{part_name}.total")), "1000").unwrap();
        fs::write(root.join(format!("{part_name}.s0")), vec![0u8; 100]).unwrap();
        fs::write(root.join(format!("{part_name}.s1")), vec![0u8; 250]).unwrap();
        assert_eq!(archive_progress(&dest.to_string_lossy()), "350\n1000");
        let _ = fs::remove_file(root.join(format!("{part_name}.s1"))).unwrap();
        let _ = fs::remove_file(root.join(format!("{part_name}.s0"))).unwrap();
        fs::write(root.join(part_name), vec![0u8; 42]).unwrap();
        assert_eq!(archive_progress(&dest.to_string_lossy()), "42\n1000");
        fs::remove_file(root.join(format!("{part_name}.total"))).unwrap();
        fs::remove_file(root.join(part_name)).unwrap();
        fs::write(&dest, b"done").unwrap();
        assert_eq!(archive_progress(&dest.to_string_lossy()), "4\n4");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 空url列表和字段不足都明确失败() {
        let root = scratch("bad");
        let dest = root.join("x");
        let out = ensure_archive(&payload(&req(&dest, vec![], vec![], "t"))).unwrap();
        assert_eq!(field(&out, "failureKind"), "no_urls");
        assert!(ensure_archive("only-one-line").unwrap_err().contains("字段数不足"));
        let _ = fs::remove_dir_all(&root);
    }
}