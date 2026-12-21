// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! T13 阶段 3a：`runtime.rootfs_install_local` —— 本地/缓存包安装的唯一状态机。
//!
//! 接管原 Kotlin `RootfsInstaller.installInto` 的全部落盘与编排：
//! 安装锁（与 `runtime.prepare_launch` 共用进程级 Gate）→ 残局清理（tmp）→
//! 存储预检（statvfs）→ 临时树 → Rust 解包（流式 SHA 对账）→ 写完成标记 →
//! 原子换树（旧树 defer 给上层后台删）→ 根外 sha 副本。
//!
//! Kotlin 只做两件事：把结果映射到 `InstallTrace` / 日志；拿到旧树路径后交给
//! `OldTreeCleaner` 调度。锁与进度分离：解包进度经 [`crate::progress_hook`] 在当前线程
//! 上报，JNI 薄层挂载 `ZdJni.onProgress` 桥（不回调进 Rust，不会重入安装锁）。

use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::extract::{self, ExtractError};
use crate::hexcodec;
use crate::install;
use crate::runtime_launch;

/// 全量安装后的 distro 标记（与旧 Kotlin 常量一致）。
pub const DEFAULT_DISTRO: &str = "debian-13.8";

/// 落盘约 1.5–2GB + 余量（旧 Kotlin `REQUIRED_FREE_BYTES`）。
pub const REQUIRED_FREE_BYTES: u64 = 2_500_000_000;

const BUSY_MESSAGE: &str = "已有安装/更新任务在跑，本次「安装环境」未执行（等它结束后再试）";

struct Request {
    rootfs_dir: String,
    tmp_dir: String,
    archive: String,
    archive_sha256: Option<String>,
    env: Option<String>,
    reinstall_env: bool,
}

fn decode_hex(raw: &str) -> Result<String, String> {
    let bytes = hexcodec::decode(raw.as_bytes()).map_err(|e| format!("字段解码失败: {e}"))?;
    String::from_utf8(bytes).map_err(|_| "字段不是有效 UTF-8".to_string())
}

fn decode_opt(raw: &str) -> Result<Option<String>, String> {
    if raw == "-" {
        Ok(None)
    } else {
        decode_hex(raw).map(Some)
    }
}

fn encode_opt(v: Option<&str>) -> String {
    match v {
        Some(s) => hexcodec::encode(s.as_bytes()),
        None => "-".to_string(),
    }
}

fn parse_request(payload: &str) -> Result<Request, String> {
    let lines: Vec<&str> = payload.split('\n').collect();
    if lines.len() < 6 {
        return Err("rootfs_install_local 字段数不足".to_string());
    }
    Ok(Request {
        rootfs_dir: decode_hex(lines[0])?,
        tmp_dir: decode_hex(lines[1])?,
        archive: decode_hex(lines[2])?,
        archive_sha256: decode_opt(lines[3])?.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        env: decode_opt(lines[4])?,
        reinstall_env: lines[5].trim() == "1",
    })
}

fn elapsed_ms(t: &Instant) -> u64 {
    t.elapsed().as_millis().min(u64::MAX as u128) as u64
}

/// 纯计算（主机全平台可测）：可用空间不足时返回与旧 Kotlin 逐字一致的用户文案。
pub fn space_error(needed: u64, free: u64) -> Option<String> {
    if free >= needed {
        return None;
    }
    Some(format!(
        "存储空间不足：本次安装约需 {}MB，当前可用 {}MB",
        (needed.saturating_add(511)) / 1_000_000,
        (free.saturating_add(511)) / 1_000_000
    ))
}

#[cfg(unix)]
pub fn check_free_space(files_dir: &Path, archive_bytes: u64) -> Result<(), String> {
    let free = crate::tmpmanager::available_bytes(files_dir).ok_or_else(|| {
        format!(
            "无法读取存储空间信息，本次安装未开始（目录不可访问）：{}",
            files_dir.display()
        )
    })?;
    match space_error(REQUIRED_FREE_BYTES.saturating_add(archive_bytes), free) {
        Some(msg) => Err(msg),
        None => Ok(()),
    }
}

#[cfg(not(unix))]
pub fn check_free_space(_files_dir: &Path, _archive_bytes: u64) -> Result<(), String> {
    // 生产目标（Android/Linux）走 statvfs；Windows 主机仅跑逻辑单测，不做磁盘阈值判断。
    Ok(())
}

/// 重装同一份包时沿用旧标记里的 env（T13 阶段 4：Rust 唯一实现，经 `reuseReinstallEnv=1` 触发）。
fn resolve_reinstall_env(rootfs_dir: &Path, actual_sha: &str) -> Option<String> {
    let want = actual_sha.trim().to_ascii_lowercase();
    if want.len() != 64 || !want.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let data = crate::ops::read_marker_file(rootfs_dir)?;
    let recorded = data.archive_sha256.as_deref()?.trim().to_ascii_lowercase();
    if recorded != want {
        return None;
    }
    let env = data.env.as_deref()?.trim().to_ascii_lowercase();
    if env.len() == 16 && env.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(env)
    } else {
        None
    }
}

#[derive(Default)]
struct Report {
    attempted: Vec<&'static str>,
    prepare_ms: u64,
    extract_ms: u64,
    marker_ms: u64,
    swap_ms: u64,
    entries: u64,
    bytes: u64,
    sha256: String,
    marker_sha: Option<String>,
    extract_ok: bool,
    old_tree: Option<String>,
    restored_previous: bool,
    old_delete_failed: bool,
    copy_fallback: bool,
    last_write: &'static str,
    last_error: Option<String>,
}

impl Report {
    fn encode(
        &self,
        status: &str,
        failed_stage: &str,
        failure_kind: &str,
        message: &str,
        why: Option<&str>,
    ) -> String {
        let attempted = self.attempted.join(",");
        format!(
            "status={status}\n\
failedStage={failed_stage}\n\
failureKind={failure_kind}\n\
message={}\n\
why={}\n\
attempted={attempted}\n\
prepareMs={}\nextractMs={}\nmarkerMs={}\nswapMs={}\n\
entries={}\nbytes={}\nsha256={}\nmarkerSha={}\nextractOk={}\n\
oldTree={}\nrestoredPrevious={}\noldDeleteFailed={}\ncopyFallback={}\n\
lastWrite={}\nlastError={}\n",
            hexcodec::encode(message.as_bytes()),
            encode_opt(why),
            self.prepare_ms,
            self.extract_ms,
            self.marker_ms,
            self.swap_ms,
            self.entries,
            self.bytes,
            self.sha256,
            encode_opt(self.marker_sha.as_deref()),
            if self.extract_ok { 1 } else { 0 },
            encode_opt(self.old_tree.as_deref()),
            if self.restored_previous { 1 } else { 0 },
            if self.old_delete_failed { 1 } else { 0 },
            if self.copy_fallback { 1 } else { 0 },
            self.last_write,
            encode_opt(self.last_error.as_deref()),
        )
    }

    fn ok(&self) -> String {
        self.encode("ok", "-", "-", "", None)
    }

    fn fail(
        mut self,
        tmp_dir: &Path,
        failed_stage: &str,
        failure_kind: &str,
        message: &str,
        why: Option<&str>,
    ) -> String {
        // 失败路径的收尾清理：盘上不留半截临时树；清理本身失败也不能吞掉，记入 lastError。
        if let Err(e) = install::remove_tree(tmp_dir) {
            if self.last_error.is_none() {
                self.last_error = Some(format!("失败后清理临时目录失败：{e}"));
            }
        }
        self.encode("fail", failed_stage, failure_kind, message, why)
    }
}

/// 本地包安装唯一实现。成功/失败都返回结构化行载荷（`status=ok|fail`）。
pub fn install_local(payload: &str) -> Result<String, String> {
    let req = parse_request(payload)?;

    // 进程级安装锁：与 runtime.prepare_launch 共用 Gate（安装/准备互斥）。
    let Some(_lease) = runtime_launch::try_acquire_install() else {
        return Ok(Report::default().encode("fail", "lock", "busy", BUSY_MESSAGE, None));
    };

    let mut rep = Report::default();
    let rootfs_dir = Path::new(&req.rootfs_dir);
    let tmp_dir = Path::new(&req.tmp_dir);
    let archive = Path::new(&req.archive);
    let Some(parent) = rootfs_dir.parent() else {
        rep.attempted.push("prepare");
        return Ok(rep.fail(
            tmp_dir,
            "prepare",
            "prepare",
            &format!("环境目录没有父目录，已放弃替换：{}", rootfs_dir.display()),
            None,
        ));
    };

    // ── PREPARE：清残局 tmp → 存储预检 → 建临时树 ──
    rep.attempted.push("prepare");
    let t = Instant::now();
    if let Err(e) = install::prepare_empty_dir(tmp_dir) {
        rep.prepare_ms = elapsed_ms(&t);
        let msg = format!(
            "临时解包目录清理或创建失败，安装未开始（旧临时树可能残留，已拒绝继续解包）：{}（{e}）",
            tmp_dir.display()
        );
        return Ok(rep.fail(tmp_dir, "prepare", "prepare_tmp", &msg, None));
    }
    let archive_bytes = fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
    if let Err(msg) = check_free_space(parent, archive_bytes) {
        rep.prepare_ms = elapsed_ms(&t);
        return Ok(rep.fail(tmp_dir, "prepare", "space", &msg, None));
    }
    rep.prepare_ms = elapsed_ms(&t);

    // ── EXTRACT：Rust 解包 + 流式 SHA 对账（进度经线程内桥上报） ──
    rep.attempted.push("extract");
    let t = Instant::now();
    let mut on_progress = |p: extract::Progress| {
        crate::progress_hook::emit(p.entries, &p.current_name);
    };
    match extract::extract_pipeline_skip(
        archive,
        tmp_dir,
        req.archive_sha256.as_deref(),
        &[],
        &mut on_progress,
    ) {
        Ok(r) => {
            rep.entries = r.entries;
            rep.bytes = r.bytes_written;
            rep.sha256 = r.archive_sha256;
            rep.extract_ok = true;
            rep.extract_ms = elapsed_ms(&t);
        }
        Err(e) => {
            rep.extract_ms = elapsed_ms(&t);
            let (kind, msg, why) = match &e {
                ExtractError::EmptyArchive { .. } => (
                    "extract_empty",
                    format!("压缩包不含任何条目或格式不受支持（Rust 核心）：Rust 解压失败: {e}"),
                    None,
                ),
                ExtractError::ShaMismatch { .. } => (
                    "extract_sha",
                    format!("安装包完整性校验失败（Rust 核心）：Rust 解压失败: {e}"),
                    None,
                ),
                _ => (
                    "extract_refused",
                    String::new(),
                    Some(format!("Rust 解包流水线失败：Rust 解压失败: {e}")),
                ),
            };
            return Ok(rep.fail(tmp_dir, "extract", kind, &msg, why.as_deref()));
        }
    }

    // ── MARKER：写完成标记（Rust install 模块，行序与旧实现逐字节一致） ──
    rep.attempted.push("marker");
    let t = Instant::now();
    let actual_sha = rep.sha256.clone();
    let sha_for_marker = req
        .archive_sha256
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| actual_sha.clone());
    let env_to_write = match req.env.clone() {
        Some(v) => Some(v),
        None if req.reinstall_env => resolve_reinstall_env(rootfs_dir, &actual_sha),
        None => None,
    };
    match install::write_marker_file(
        tmp_dir,
        Some(DEFAULT_DISTRO),
        env_to_write.as_deref(),
        None,
        Some(&sha_for_marker),
    ) {
        Ok(marker_sha) => {
            rep.marker_sha = marker_sha;
            rep.marker_ms = elapsed_ms(&t);
        }
        Err(e) => {
            rep.marker_ms = elapsed_ms(&t);
            return Ok(rep.fail(tmp_dir, "marker", "marker", &e.to_string(), None));
        }
    }

    // ── SWAP：旧树让位 → 新树就位（旧树 defer 给 Kotlin 后台清理） ──
    rep.attempted.push("swap");
    let t = Instant::now();
    match install::swap_dirs(tmp_dir, rootfs_dir, true) {
        Ok(out) => {
            rep.old_tree = out.old_tree.map(|p| p.to_string_lossy().to_string());
            rep.restored_previous = out.restored_previous;
            rep.old_delete_failed = out.old_delete_failed;
            rep.copy_fallback = out.used_copy_fallback;
            rep.swap_ms = elapsed_ms(&t);
        }
        Err(e) => {
            rep.swap_ms = elapsed_ms(&t);
            return Ok(rep.fail(tmp_dir, "swap", "swap", &e.to_string(), None));
        }
    }

    // ── 根外 sha 副本（失败不使安装失败，与旧实现一致；状态交 Kotlin 记日志） ──
    match install::write_last_archive_sha(parent, rep.marker_sha.as_deref()) {
        Ok(true) => rep.last_write = "ok",
        Ok(false) => rep.last_write = "skipped",
        Err(e) => {
            rep.last_write = "error";
            rep.last_error = Some(e.to_string());
        }
    }

    Ok(rep.ok())
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    _c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "runtime.rootfs_install_local" => install_local(a.unwrap_or("")),
        "runtime.rootfs_ensure_free_space" => (|| {
            let dir = a.ok_or("filesDir 为空")?;
            let archive_bytes: u64 = b
                .ok_or("archiveBytes 为空")?
                .trim()
                .parse()
                .map_err(|_| "archiveBytes 非整数".to_string())?;
            check_free_space(Path::new(dir), archive_bytes)?;
            Ok("1".to_string())
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn scratch(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "zd-runtime-install-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn make_tar(path: &Path, files: &[(&str, &[u8])]) {
        let mut b = tar::Builder::new(fs::File::create(path).unwrap());
        for (name, body) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, *name, *body).unwrap();
        }
        b.finish().unwrap();
    }

    fn payload(req: &Request) -> String {
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            hexcodec::encode(req.rootfs_dir.as_bytes()),
            hexcodec::encode(req.tmp_dir.as_bytes()),
            hexcodec::encode(req.archive.as_bytes()),
            encode_opt(req.archive_sha256.as_deref()),
            encode_opt(req.env.as_deref()),
            if req.reinstall_env { "1" } else { "0" },
        )
    }

    fn field(out: &str, key: &str) -> String {
        out.lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap_or("")
            .to_string()
    }

    fn hex_field(out: &str, key: &str) -> String {
        decode_hex(&field(out, key)).unwrap_or_default()
    }

    struct Fixture {
        root: std::path::PathBuf,
        archive: std::path::PathBuf,
        sha: String,
    }

    fn fixture(tag: &str) -> Fixture {
        let root = scratch(tag);
        let archive = root.join("debian.tar");
        make_tar(&archive, &[("etc/os-release", b"NAME=Debian\n")]);
        let sha = crate::sha256::sha256_file_hex(&archive).unwrap();
        Fixture { root, archive, sha }
    }

    #[test]
    fn 空间不足文案与旧实现逐字一致() {
        let msg = space_error(2_500_000_000 + 1000, 100_000_000).unwrap();
        assert_eq!(msg, "存储空间不足：本次安装约需 2500MB，当前可用 100MB");
        assert!(space_error(2_500_000_000, 2_500_000_000).is_none());
    }

    #[test]
    fn 成功安装_落盘标记根外副本并返回旧树() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let fx = fixture("ok");
        let rootfs = fx.root.join("rootfs");
        let tmp = fx.root.join("rootfs.tmp");
        fs::create_dir_all(rootfs.join("old")).unwrap();
        fs::write(rootfs.join("old/keep"), b"old").unwrap();
        let req = Request {
            rootfs_dir: rootfs.to_string_lossy().to_string(),
            tmp_dir: tmp.to_string_lossy().to_string(),
            archive: fx.archive.to_string_lossy().to_string(),
            archive_sha256: Some(fx.sha.clone()),
            env: Some("0123456789abcdef".to_string()),
            reinstall_env: false,
        };
        let out = install_local(&payload(&req)).unwrap();
        assert_eq!(field(&out, "status"), "ok", "{out}");
        assert_eq!(field(&out, "failedStage"), "-");
        assert_eq!(field(&out, "entries"), "1");
        assert_eq!(field(&out, "sha256"), fx.sha);
        assert_eq!(field(&out, "extractOk"), "1");
        assert_eq!(field(&out, "lastWrite"), "ok");
        assert_eq!(field(&out, "attempted"), "prepare,extract,marker,swap");
        assert!(fs::read_to_string(rootfs.join("etc/os-release")).unwrap().contains("Debian"));
        let marker = fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap();
        assert!(marker.contains("distro=debian-13.8"), "{marker}");
        assert!(marker.contains("env=0123456789abcdef"), "{marker}");
        assert!(marker.contains(&format!("archive-sha256={}", fx.sha)), "{marker}");
        assert_eq!(
            fs::read_to_string(fx.root.join(install::LAST_ARCHIVE_NAME)).unwrap().trim(),
            fx.sha
        );
        // 旧树 defer 返回给上层，tmp 已就位消失
        let old_tree = hex_field(&out, "oldTree");
        assert_eq!(old_tree, fx.root.join("rootfs.old").to_string_lossy());
        assert!(Path::new(&old_tree).join("old/keep").is_file());
        assert!(!tmp.exists());
        let _ = fs::remove_dir_all(&fx.root);
    }

    #[test]
    fn sha不符_失败且不碰现有环境也不留tmp() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let fx = fixture("sha");
        let rootfs = fx.root.join("rootfs");
        fs::create_dir_all(&rootfs).unwrap();
        fs::write(rootfs.join("existing"), b"keep").unwrap();
        let tmp = fx.root.join("rootfs.tmp");
        let req = Request {
            rootfs_dir: rootfs.to_string_lossy().to_string(),
            tmp_dir: tmp.to_string_lossy().to_string(),
            archive: fx.archive.to_string_lossy().to_string(),
            archive_sha256: Some("0".repeat(64)),
            env: None,
            reinstall_env: false,
        };
        let out = install_local(&payload(&req)).unwrap();
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failedStage"), "extract");
        assert_eq!(field(&out, "failureKind"), "extract_sha");
        assert_eq!(field(&out, "extractOk"), "0");
        assert!(hex_field(&out, "message").contains("安装包完整性校验失败"));
        assert_eq!(field(&out, "entries"), "0");
        assert!(!tmp.exists(), "失败后不得留下半截临时树");
        assert!(rootfs.join("existing").is_file());
        assert!(!rootfs.join(install::MARKER_NAME).exists());
        let _ = fs::remove_dir_all(&fx.root);
    }

    #[test]
    fn 临时目录清理失败_拒绝安装且旧环境完全不变() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let fx = fixture("tmp-clean-fail");
        let rootfs = fx.root.join("rootfs");
        let tmp = fx.root.join("rootfs.tmp");
        fs::create_dir_all(rootfs.join("old")).unwrap();
        fs::write(rootfs.join("old/keep"), b"old-rootfs").unwrap();
        let marker_before = install::render_marker(
            Some("debian-13.8"),
            Some("0123456789abcdef"),
            None,
            Some(&"a".repeat(64)),
        );
        fs::write(rootfs.join(install::MARKER_NAME), &marker_before).unwrap();
        fs::create_dir_all(tmp.join("stale")).unwrap();
        fs::write(tmp.join("stale/leak"), b"stale-tmp").unwrap();
        let req = Request {
            rootfs_dir: rootfs.to_string_lossy().to_string(),
            tmp_dir: tmp.to_string_lossy().to_string(),
            archive: fx.archive.to_string_lossy().to_string(),
            archive_sha256: Some(fx.sha.clone()),
            env: Some("fedcba9876543210".to_string()),
            reinstall_env: false,
        };
        install::inject_prepare_tmp_failure_once();
        let out = install_local(&payload(&req)).unwrap();
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failedStage"), "prepare");
        assert_eq!(field(&out, "failureKind"), "prepare_tmp");
        assert!(hex_field(&out, "message").contains("已拒绝继续解包"));
        assert_eq!(field(&out, "attempted"), "prepare");
        assert_eq!(field(&out, "extractOk"), "0");
        assert_eq!(field(&out, "entries"), "0");
        assert_eq!(field(&out, "sha256"), "");
        assert_eq!(field(&out, "oldTree"), "-");
        // 旧 rootfs 原样：没有解包新文件、没有换入、没有改 marker、没有产生 old 备份
        assert_eq!(fs::read(rootfs.join("old/keep")).unwrap(), b"old-rootfs");
        assert!(!rootfs.join("etc/os-release").exists());
        assert_eq!(
            fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap(),
            marker_before
        );
        assert!(!fx.root.join("rootfs.old").exists());
        let _ = fs::remove_dir_all(&fx.root);
    }

    #[test]
    fn 损坏归档_extract_refused带原始why交上层记FALLBACK_REFUSED() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("corrupt");
        let archive = root.join("bad.tar");
        fs::write(&archive, b"not a tar archive at all, still gets sha scanned").unwrap();
        let sha = crate::sha256::sha256_file_hex(&archive).unwrap();
        let req = Request {
            rootfs_dir: root.join("rootfs").to_string_lossy().to_string(),
            tmp_dir: root.join("rootfs.tmp").to_string_lossy().to_string(),
            archive: archive.to_string_lossy().to_string(),
            archive_sha256: Some(sha),
            env: None,
            reinstall_env: false,
        };
        let out = install_local(&payload(&req)).unwrap();
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failureKind"), "extract_refused");
        let why = hex_field(&out, "why");
        assert!(why.starts_with("Rust 解包流水线失败："), "{why}");
        assert!(!root.join("rootfs").exists());
        assert!(!root.join("rootfs.tmp").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 重装同包_沿用旧标记env() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let fx = fixture("reinstall");
        let rootfs = fx.root.join("rootfs");
        fs::create_dir_all(&rootfs).unwrap();
        fs::write(
            rootfs.join(install::MARKER_NAME),
            install::render_marker(Some("debian-13.8"), Some("0123456789abcdef"), None, Some(&fx.sha)),
        )
        .unwrap();
        let req = Request {
            rootfs_dir: rootfs.to_string_lossy().to_string(),
            tmp_dir: fx.root.join("rootfs.tmp").to_string_lossy().to_string(),
            archive: fx.archive.to_string_lossy().to_string(),
            archive_sha256: None,
            env: None,
            reinstall_env: true,
        };
        let out = install_local(&payload(&req)).unwrap();
        assert_eq!(field(&out, "status"), "ok", "{out}");
        let marker = fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap();
        assert!(marker.contains("env=0123456789abcdef"), "{marker}");
        assert!(marker.contains(&format!("archive-sha256={}", fx.sha)), "{marker}");
        let _ = fs::remove_dir_all(&fx.root);
    }

    #[test]
    fn 进度桥在安装期间收到条目累计() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let fx = fixture("progress");
        let req = Request {
            rootfs_dir: fx.root.join("rootfs").to_string_lossy().to_string(),
            tmp_dir: fx.root.join("rootfs.tmp").to_string_lossy().to_string(),
            archive: fx.archive.to_string_lossy().to_string(),
            archive_sha256: Some(fx.sha.clone()),
            env: None,
            reinstall_env: false,
        };
        let seen = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let seen_in = seen.clone();
        let out = crate::progress_hook::scope(
            Some(Box::new(move |entries, name| {
                assert!(!name.is_empty());
                seen_in.set(entries);
            })),
            || install_local(&payload(&req)),
        )
        .unwrap();
        assert_eq!(field(&out, "status"), "ok", "{out}");
        assert_eq!(seen.get(), 1);
        let _ = fs::remove_dir_all(&fx.root);
    }

    #[test]
    fn 安装中重入_忙碌拒绝且不碰盘() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let fx = fixture("busy");
        let req = Request {
            rootfs_dir: fx.root.join("rootfs").to_string_lossy().to_string(),
            tmp_dir: fx.root.join("rootfs.tmp").to_string_lossy().to_string(),
            archive: fx.archive.to_string_lossy().to_string(),
            archive_sha256: Some(fx.sha.clone()),
            env: None,
            reinstall_env: false,
        };
        let lease = runtime_launch::try_acquire_install().expect("测试应先拿到安装锁");
        let out = install_local(&payload(&req)).unwrap();
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failedStage"), "lock");
        assert_eq!(field(&out, "failureKind"), "busy");
        assert!(hex_field(&out, "message").contains("已有安装/更新任务在跑"));
        assert!(!fx.root.join("rootfs").exists());
        drop(lease);
        let _ = fs::remove_dir_all(&fx.root);
    }

    #[cfg(unix)]
    #[test]
    fn ensure_free_space_op_超大包被拒绝() {
        let root = scratch("space");
        let dir = root.to_string_lossy().to_string();
        let huge = u64::MAX.to_string();
        let err = dispatch("runtime.rootfs_ensure_free_space", Some(&dir), Some(&huge), None, None)
            .unwrap()
            .unwrap_err();
        assert!(err.contains("存储空间不足"), "{err}");
        let _ = fs::remove_dir_all(&root);
    }
}