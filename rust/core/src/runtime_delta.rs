// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! T13 阶段 3c：`runtime.rootfs_apply_delta` —— 增量补丁的唯一状态机。
//!
//! 接管原 Kotlin `RootfsDelta.applyTo` 的全部落盘与安全边界：
//! 安装锁（与安装/准备共用进程级 Gate）→ 基线校验（**动任何文件之前**）→
//! 读取并校验补丁元数据 → 清 tmp / 整树克隆 → Rust 解包（流式 SHA 对账 + 跳过元数据）→
//! 删除清单 → 写新标记 → 原子换树（旧树 defer 返回给 Kotlin 后台清理）。
//!
//! Kotlin 只保留入口编排（缓存下载由 `runtime.rootfs_ensure_archive` 负责）、
//! 异常类型映射、日志与旧树后台清理调度。失败一律清理 tmp，绝不留半装状态；
//! 基线/元数据校验失败发生在清理 tmp 之前，现场可原样检查。

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::extract::{self, ExtractError};
use crate::hexcodec;
use crate::install;
use crate::ops::{self, MarkerData};
use crate::runtime_launch;

/// 补丁元数据成员名（与旧 Kotlin `RootfsDelta.PATCH_INFO_NAME` 一致）。
pub const PATCH_INFO_NAME: &str = ".zhengdao-patch-info";
/// 读取补丁元数据的上限，与旧 Kotlin `CoreNative.readFirstTarMember` 默认值一致。
const PATCH_INFO_MAX_BYTES: usize = 1024 * 1024;

const BUSY_MESSAGE: &str = "已有安装/更新任务在跑，本次「增量更新」未执行（等它结束后再试）";
const PATCH_INFO_BAD: &str = "补丁元数据缺失或损坏";

struct Request {
    rootfs_dir: String,
    tmp_dir: String,
    patch_file: String,
    expected_sha256: Option<String>,
    new_distro: Option<String>,
    expected_base: Option<String>,
    expected_new_env: Option<String>,
    installed_at: Option<String>,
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

fn parse_request(payload: &str) -> Result<Request, String> {
    let lines: Vec<&str> = payload.split('\n').collect();
    if lines.len() < 8 {
        return Err("rootfs_apply_delta 字段数不足".to_string());
    }
    Ok(Request {
        rootfs_dir: decode_hex(lines[0])?,
        tmp_dir: decode_hex(lines[1])?,
        patch_file: decode_hex(lines[2])?,
        expected_sha256: decode_opt(lines[3])?.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        new_distro: decode_opt(lines[4])?,
        expected_base: decode_opt(lines[5])?.map(|s| s.trim().to_ascii_lowercase()),
        expected_new_env: decode_opt(lines[6])?.map(|s| s.trim().to_ascii_lowercase()),
        installed_at: decode_opt(lines[7])?,
    })
}

/// 与 Rust `marker.installed_env` 完全同一口径：只认合法 16 位十六进制 env，否则视为未记录。
fn installed_env(marker: Option<&MarkerData>) -> Option<String> {
    let v = marker?.env.as_deref()?.trim().to_ascii_lowercase();
    if v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(v)
    } else {
        None
    }
}

fn utc_now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant civil_from_days，纯整数算术，不引入时间库。
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

#[derive(Default)]
struct Report {
    base: Option<String>,
    new_env: Option<String>,
    entries: u64,
    bytes: u64,
    sha256: String,
    extract_ok: bool,
    old_tree: Option<String>,
    restored_previous: bool,
    old_delete_failed: bool,
    copy_fallback: bool,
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
        format!(
            "status={status}\n\
failedStage={failed_stage}\n\
failureKind={failure_kind}\n\
message={}\n\
why={}\n\
base={}\n\
newEnv={}\n\
entries={}\nbytes={}\nsha256={}\nextractOk={}\n\
oldTree={}\nrestoredPrevious={}\noldDeleteFailed={}\ncopyFallback={}\n",
            hexcodec::encode(message.as_bytes()),
            encode_opt(why),
            encode_opt(self.base.as_deref()),
            encode_opt(self.new_env.as_deref()),
            self.entries,
            self.bytes,
            self.sha256,
            if self.extract_ok { 1 } else { 0 },
            encode_opt(self.old_tree.as_deref()),
            if self.restored_previous { 1 } else { 0 },
            if self.old_delete_failed { 1 } else { 0 },
            if self.copy_fallback { 1 } else { 0 },
        )
    }

    fn ok(&self) -> String {
        self.encode("ok", "-", "-", "", None)
    }

    fn fail(
        &self,
        tmp_dir: &Path,
        failed_stage: &str,
        failure_kind: &str,
        message: &str,
        why: Option<&str>,
    ) -> String {
        // 失败路径的收尾清理：清理失败不能吞掉，并入 why 供上层诊断。
        let cleanup = match install::remove_tree(tmp_dir) {
            Ok(()) => None,
            Err(e) => Some(format!("清理临时目录失败：{e}")),
        };
        let merged;
        let why_eff = match (why, cleanup.as_deref()) {
            (Some(w), Some(c)) => {
                merged = format!("{w}；{c}");
                Some(merged.as_str())
            }
            (None, Some(c)) => Some(c),
            (Some(w), None) => Some(w),
            (None, None) => None,
        };
        self.encode("fail", failed_stage, failure_kind, message, why_eff)
    }

    fn fail_preserve_tmp(
        &self,
        failed_stage: &str,
        failure_kind: &str,
        message: &str,
    ) -> String {
        self.encode("fail", failed_stage, failure_kind, message, None)
    }
}

fn read_patch_info(patch: &Path) -> Result<ops::PatchInfo, String> {
    let text = install::read_first_member_text(patch, PATCH_INFO_NAME, PATCH_INFO_MAX_BYTES)
        .map_err(|_| PATCH_INFO_BAD.to_string())?
        .ok_or_else(|| PATCH_INFO_BAD.to_string())?;
    ops::parse_patch_info(&text).ok_or_else(|| PATCH_INFO_BAD.to_string())
}

fn base_mismatch_message(installed: Option<&str>, base: &str) -> String {
    format!(
        "本地环境（{}）与补丁基线（{base}）不一致，改走全量",
        installed.unwrap_or("未记录版本")
    )
}

fn apply_delta_locked(req: &Request, rep: &mut Report) -> String {
    let rootfs = Path::new(&req.rootfs_dir);
    let tmp = Path::new(&req.tmp_dir);
    let patch = Path::new(&req.patch_file);

    // ── 1. 基线预检：必须在清 tmp / 克隆 / 解包等任何写动作之前 ──
    let marker_before = ops::read_marker_file(rootfs);
    let installed = installed_env(marker_before.as_ref());
    if let Some(expected_base) = req.expected_base.as_deref() {
        if installed.as_deref() != Some(expected_base) {
            let msg = base_mismatch_message(installed.as_deref(), expected_base);
            return rep.fail_preserve_tmp("check", "base_mismatch", &msg);
        }
    }

    // ── 2. 读取补丁首成员元数据并核对索引契约（仍在动任何文件之前） ──
    let info = match read_patch_info(patch) {
        Ok(v) => v,
        Err(msg) => return rep.fail_preserve_tmp("patchinfo", "patchinfo", &msg),
    };
    rep.base = Some(info.base.clone());
    rep.new_env = Some(info.new_id.clone());
    if let Some(expected_base) = req.expected_base.as_deref() {
        if !info.base.eq_ignore_ascii_case(expected_base) {
            let msg = format!(
                "补丁元数据基线 {} 与索引 from={expected_base} 不一致",
                info.base
            );
            return rep.fail_preserve_tmp("patchinfo", "base_mismatch", &msg);
        }
    } else if installed.as_deref() != Some(info.base.as_str()) {
        let msg = base_mismatch_message(installed.as_deref(), &info.base);
        return rep.fail_preserve_tmp("check", "base_mismatch", &msg);
    }
    if let Some(expected_new) = req.expected_new_env.as_deref() {
        if !info.new_id.eq_ignore_ascii_case(expected_new) {
            let msg = format!(
                "补丁目标版本 {} 与索引 env={expected_new} 不一致",
                info.new_id
            );
            return rep.fail_preserve_tmp("patchinfo", "patch_target", &msg);
        }
    }

    // ── 3. 清 tmp 并整树克隆 ──
    if let Err(e) = install::prepare_empty_dir(tmp) {
        return rep.fail(
            tmp,
            "prepare",
            "prepare_tmp",
            &format!(
                "临时目录清理或创建失败，补丁未应用（旧临时树可能残留，已拒绝克隆和解包）：{}（{e}）",
                tmp.display()
            ),
            None,
        );
    }
    if let Err(e) = ops::clone_tree(rootfs, tmp) {
        return rep.fail(
            tmp,
            "clone",
            "clone",
            &format!("克隆目录树失败: {e}"),
            None,
        );
    }

    // ── 4. 解补丁（跳过元数据成员；流式 SHA 对账；进度经线程内桥上报） ──
    let mut on_progress = |p: extract::Progress| {
        crate::progress_hook::emit(p.entries, &p.current_name);
    };
    match extract::extract_pipeline_skip(
        patch,
        tmp,
        req.expected_sha256.as_deref(),
        &[PATCH_INFO_NAME.to_string()],
        &mut on_progress,
    ) {
        Ok(r) => {
            rep.entries = r.entries;
            rep.bytes = r.bytes_written;
            rep.sha256 = r.archive_sha256;
            rep.extract_ok = true;
        }
        Err(e) => {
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
            return rep.fail(tmp, "extract", kind, &msg, why.as_deref());
        }
    }

    // ── 5. 删除清单 ──
    for rel in &info.deletes {
        if ops::delete_relative(tmp, rel).is_err() {
            let msg = format!("删除路径非法或删除失败: {rel}");
            return rep.fail(tmp, "delete", "delete", &msg, None);
        }
    }

    // ── 6. 写新标记（env=info.new；distro 优先用索引发行版，缺失沿用旧值） ──
    let new_distro = req
        .new_distro
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| marker_before.as_ref().and_then(|m| m.distro.clone()));
    let installed_at = req
        .installed_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(utc_now_iso);
    if let Err(e) = install::write_marker_file(
        tmp,
        new_distro.as_deref(),
        Some(info.new_id.as_str()),
        Some(installed_at.as_str()),
        None,
    ) {
        return rep.fail(
            tmp,
            "marker",
            "marker",
            &format!("写环境标记失败: {e}"),
            None,
        );
    }

    // ── 7. 原子替换（旧树 defer 返回给 Kotlin 后台清理） ──
    match install::swap_dirs(tmp, rootfs, true) {
        Ok(out) => {
            rep.old_tree = out.old_tree.map(|p| p.to_string_lossy().to_string());
            rep.restored_previous = out.restored_previous;
            rep.old_delete_failed = out.old_delete_failed;
            rep.copy_fallback = out.used_copy_fallback;
        }
        Err(e) => {
            return rep.fail(tmp, "swap", "swap", &e.to_string(), None);
        }
    }

    rep.ok()
}

/// 增量补丁应用唯一实现。成功/失败都返回结构化行载荷（`status=ok|fail`）。
pub fn apply_delta(payload: &str) -> Result<String, String> {
    let req = parse_request(payload)?;
    // 进程级安装锁：与 runtime.rootfs_install_local / runtime.prepare_launch 共用 Gate。
    let Some(_lease) = runtime_launch::try_acquire_install() else {
        return Ok(Report::default().encode("fail", "lock", "busy", BUSY_MESSAGE, None));
    };
    let mut rep = Report::default();
    Ok(apply_delta_locked(&req, &mut rep))
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    _b: Option<&str>,
    _c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "runtime.rootfs_apply_delta" => apply_delta(a.unwrap_or("")),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn scratch(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "zd-runtime-delta-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn make_patch(path: &Path, info_text: &str, files: &[(&str, &[u8])]) {
        let mut b = tar::Builder::new(fs::File::create(path).unwrap());
        let mut all: Vec<(String, Vec<u8>)> = vec![(PATCH_INFO_NAME.to_string(), info_text.as_bytes().to_vec())];
        for (name, body) in files {
            all.push((name.to_string(), body.to_vec()));
        }
        for (name, body) in &all {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, name.as_str(), body.as_slice()).unwrap();
        }
        b.finish().unwrap();
    }

    fn write_marker(rootfs: &Path, env: Option<&str>) {
        fs::create_dir_all(rootfs).unwrap();
        fs::write(
            rootfs.join(install::MARKER_NAME),
            install::render_marker(Some("debian-13.7"), env, Some("2026-01-01T00:00:00+08:00"), None),
        )
        .unwrap();
    }

    fn request(rootfs: &Path, tmp: &Path, patch: &Path, sha: Option<&str>) -> Request {
        Request {
            rootfs_dir: rootfs.to_string_lossy().to_string(),
            tmp_dir: tmp.to_string_lossy().to_string(),
            patch_file: patch.to_string_lossy().to_string(),
            expected_sha256: sha.map(str::to_string),
            new_distro: Some("debian-13.8".to_string()),
            expected_base: Some("1111111111111111".to_string()),
            expected_new_env: Some("2222222222222222".to_string()),
            installed_at: Some("2026-12-21T10:00:00+08:00".to_string()),
        }
    }

    fn payload(req: &Request) -> String {
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            hexcodec::encode(req.rootfs_dir.as_bytes()),
            hexcodec::encode(req.tmp_dir.as_bytes()),
            hexcodec::encode(req.patch_file.as_bytes()),
            encode_opt(req.expected_sha256.as_deref()),
            encode_opt(req.new_distro.as_deref()),
            encode_opt(req.expected_base.as_deref()),
            encode_opt(req.expected_new_env.as_deref()),
            encode_opt(req.installed_at.as_deref()),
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
    fn 成功应用补丁_跳过元数据_删旧文件_写新标记并返回旧树() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("ok");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("1111111111111111"));
        fs::create_dir_all(rootfs.join("etc/old")).unwrap();
        fs::write(rootfs.join("etc/old/drop"), b"old").unwrap();
        fs::write(rootfs.join("etc/keep"), b"keep").unwrap();
        let patch = root.join("patch.tar");
        make_patch(
            &patch,
            "zhengdao-patch v1\nbase=1111111111111111\nnew=2222222222222222\ndeletes=1\netc/old\n",
            &[("etc/keep", b"new-keep"), ("usr/bin/new", b"newbin")],
        );
        let sha = crate::sha256::sha256_file_hex(&patch).unwrap();
        let tmp = root.join("rootfs.tmp");
        let req = request(&rootfs, &tmp, &patch, Some(&sha));
        let mut rep = Report::default();
        let out = apply_delta_locked(&req, &mut rep);
        assert_eq!(field(&out, "status"), "ok", "{out}");
        assert_eq!(field(&out, "extractOk"), "1");
        assert_eq!(field(&out, "entries"), "2");
        assert_eq!(field(&out, "sha256"), sha);
        assert_eq!(hex_field(&out, "base"), "1111111111111111");
        assert_eq!(hex_field(&out, "newEnv"), "2222222222222222");
        assert_eq!(fs::read(rootfs.join("etc/keep")).unwrap(), b"new-keep");
        assert_eq!(fs::read(rootfs.join("usr/bin/new")).unwrap(), b"newbin");
        assert!(!rootfs.join("etc/old").exists(), "删除清单必须生效");
        assert!(!rootfs.join(PATCH_INFO_NAME).exists(), "元数据成员不得落入 rootfs");
        let marker = fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap();
        assert!(marker.contains("distro=debian-13.8"), "{marker}");
        assert!(marker.contains("env=2222222222222222"), "{marker}");
        assert!(marker.contains("installed-at=2026-12-21T10:00:00+08:00"), "{marker}");
        assert!(!marker.contains("archive-sha256"), "增量更新不写补丁 sha 到 marker: {marker}");
        let old_tree = hex_field(&out, "oldTree");
        assert_eq!(old_tree, root.join(install::OLD_NAME).to_string_lossy());
        assert!(Path::new(&old_tree).join("etc/old/drop").is_file());
        assert!(!tmp.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 基线不匹配_在动任何文件之前失败并保留tmp() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("baseline");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("aaaaaaaaaaaaaaaa"));
        fs::write(rootfs.join("keep"), b"keep").unwrap();
        let tmp = root.join("rootfs.tmp");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("unfinished"), b"x").unwrap();
        let patch = root.join("patch.tar");
        fs::write(&patch, b"not-an-archive").unwrap();
        let req = request(&rootfs, &tmp, &patch, None);
        let mut rep = Report::default();
        let out = apply_delta_locked(&req, &mut rep);
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failedStage"), "check");
        assert_eq!(field(&out, "failureKind"), "base_mismatch");
        let msg = hex_field(&out, "message");
        assert_eq!(
            msg,
            "本地环境（aaaaaaaaaaaaaaaa）与补丁基线（1111111111111111）不一致，改走全量"
        );
        assert!(tmp.join("unfinished").is_file(), "基线失败不得动 tmp");
        assert_eq!(fs::read(rootfs.join("keep")).unwrap(), b"keep");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 补丁元数据与索引不一致_不碰tmp并给出对应失败类别() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("meta");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("1111111111111111"));
        let tmp = root.join("rootfs.tmp");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("sentinel"), b"s").unwrap();
        let patch = root.join("patch.tar");
        make_patch(&patch, "zhengdao-patch v1\nbase=3333333333333333\nnew=2222222222222222\ndeletes=0\n", &[]);
        let req = request(&rootfs, &tmp, &patch, None);
        let out = apply_delta_locked(&req, &mut Report::default());
        assert_eq!(field(&out, "failureKind"), "base_mismatch");
        assert!(tmp.join("sentinel").is_file());
        assert!(hex_field(&out, "message").contains("补丁元数据基线"));
        assert_eq!(field(&out, "base"), hexcodec::encode(b"3333333333333333"));

        let patch2 = root.join("patch2.tar");
        make_patch(&patch2, "zhengdao-patch v1\nbase=1111111111111111\nnew=4444444444444444\ndeletes=0\n", &[]);
        let req2 = request(&rootfs, &tmp, &patch2, None);
        let out2 = apply_delta_locked(&req2, &mut Report::default());
        assert_eq!(field(&out2, "failureKind"), "patch_target");
        assert!(tmp.join("sentinel").is_file());
        assert!(hex_field(&out2, "message").contains("补丁目标版本"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 畸形补丁元数据_超限或删除行数不符_动盘前拒绝且保留tmp() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("badmeta");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("1111111111111111"));
        fs::write(rootfs.join("keep"), b"keep-me").unwrap();
        let marker_before = fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap();
        let tmp = root.join("rootfs.tmp");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("sentinel"), b"s").unwrap();

        // 1) 声明 1 条删除，却多塞了一条非注释行：必须在 patchinfo 阶段拒绝，不能静默忽略
        let patch = root.join("extra-delete.tar");
        make_patch(
            &patch,
            "zhengdao-patch v1\nbase=1111111111111111\nnew=2222222222222222\ndeletes=1\nonly/one\nextra/two\n",
            &[("newfile", b"new")],
        );
        let req = request(&rootfs, &tmp, &patch, None);
        let out = apply_delta_locked(&req, &mut Report::default());
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failedStage"), "patchinfo");
        assert_eq!(field(&out, "failureKind"), "patchinfo");
        assert!(tmp.join("sentinel").is_file(), "元数据畸形不得清理 tmp");
        assert_eq!(fs::read(rootfs.join("keep")).unwrap(), b"keep-me");
        assert!(!rootfs.join("newfile").exists());

        // 2) 元数据首成员超过读取上限：整条拒绝，不能截断后当成合法元数据解析
        let huge = format!(
            "zhengdao-patch v1\nbase=1111111111111111\nnew=2222222222222222\ndeletes=0\n# {}",
            "x".repeat(PATCH_INFO_MAX_BYTES)
        );
        let patch2 = root.join("oversized.tar");
        make_patch(&patch2, &huge, &[("newfile", b"new")]);
        let req2 = request(&rootfs, &tmp, &patch2, None);
        let out2 = apply_delta_locked(&req2, &mut Report::default());
        assert_eq!(field(&out2, "status"), "fail");
        assert_eq!(field(&out2, "failedStage"), "patchinfo");
        assert_eq!(field(&out2, "failureKind"), "patchinfo");
        assert!(tmp.join("sentinel").is_file(), "超限元数据不得清理 tmp");
        assert_eq!(fs::read(rootfs.join("keep")).unwrap(), b"keep-me");
        assert!(!rootfs.join("newfile").exists());
        assert_eq!(
            fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap(),
            marker_before
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sha不符或解包损坏_清理tmp且旧环境原样保留() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("extract");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("1111111111111111"));
        fs::write(rootfs.join("keep"), b"keep-me").unwrap();
        let patch = root.join("patch.tar");
        make_patch(&patch, "zhengdao-patch v1\nbase=1111111111111111\nnew=2222222222222222\ndeletes=0\n", &[("newfile", b"x")]);
        let tmp = root.join("rootfs.tmp");
        let req = request(&rootfs, &tmp, &patch, Some(&"0".repeat(64)));
        let out = apply_delta_locked(&req, &mut Report::default());
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failedStage"), "extract");
        assert_eq!(field(&out, "failureKind"), "extract_sha");
        assert!(!tmp.exists());
        assert_eq!(fs::read(rootfs.join("keep")).unwrap(), b"keep-me");
        assert!(!rootfs.join("newfile").exists());
        assert!(fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap().contains("env=1111111111111111"));

        let root2 = scratch("corrupt");
        let rootfs2 = root2.join("rootfs");
        write_marker(&rootfs2, Some("1111111111111111"));
        fs::write(rootfs2.join("keep"), b"keep-me").unwrap();
        let bad = root2.join("bad.tar");
        fs::write(&bad, b"not a tar archive at all").unwrap();
        let tmp2 = root2.join("rootfs.tmp");
        let req2 = request(&rootfs2, &tmp2, &bad, None);
        let out2 = apply_delta_locked(&req2, &mut Report::default());
        assert_eq!(field(&out2, "failedStage"), "patchinfo");
        assert_eq!(field(&out2, "failureKind"), "patchinfo");
        assert!(hex_field(&out2, "message").contains("补丁元数据缺失或损坏"));
        assert!(!tmp2.exists());
        assert_eq!(fs::read(rootfs2.join("keep")).unwrap(), b"keep-me");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&root2);
    }

    #[test]
    fn 临时目录清理失败_拒绝克隆和解包且旧环境完全不变() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("tmp-clean-fail");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("1111111111111111"));
        fs::write(rootfs.join("keep"), b"keep-me").unwrap();
        let marker_before = fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap();
        let patch = root.join("patch.tar");
        make_patch(
            &patch,
            "zhengdao-patch v1\nbase=1111111111111111\nnew=2222222222222222\ndeletes=0\n",
            &[("newfile", b"new")],
        );
        let sha = crate::sha256::sha256_file_hex(&patch).unwrap();
        let tmp = root.join("rootfs.tmp");
        fs::create_dir_all(tmp.join("stale")).unwrap();
        fs::write(tmp.join("stale/leak"), b"stale-tmp").unwrap();
        let req = request(&rootfs, &tmp, &patch, Some(&sha));
        install::inject_prepare_tmp_failure_once();
        let out = apply_delta_locked(&req, &mut Report::default());
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failedStage"), "prepare");
        assert_eq!(field(&out, "failureKind"), "prepare_tmp");
        assert!(hex_field(&out, "message").contains("已拒绝克隆和解包"));
        assert_eq!(field(&out, "extractOk"), "0");
        assert_eq!(field(&out, "entries"), "0");
        assert_eq!(field(&out, "sha256"), "");
        assert_eq!(field(&out, "oldTree"), "-");
        assert_eq!(field(&out, "restoredPrevious"), "0");
        // 旧 rootfs 原样：没有克隆到 tmp、没有解包新文件、没有写新标记、没有换树/备份
        assert_eq!(fs::read(rootfs.join("keep")).unwrap(), b"keep-me");
        assert!(!rootfs.join("newfile").exists());
        assert_eq!(
            fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap(),
            marker_before
        );
        assert!(!root.join(install::OLD_NAME).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 删除清单越界_失败清理tmp并保持旧环境() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("delete");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("1111111111111111"));
        fs::write(rootfs.join("keep"), b"keep").unwrap();
        let patch = root.join("patch.tar");
        make_patch(
            &patch,
            "zhengdao-patch v1\nbase=1111111111111111\nnew=2222222222222222\ndeletes=1\n../escape\n",
            &[("etc/new", b"new")],
        );
        let tmp = root.join("rootfs.tmp");
        let req = request(&rootfs, &tmp, &patch, None);
        let out = apply_delta_locked(&req, &mut Report::default());
        assert_eq!(field(&out, "failureKind"), "delete");
        assert!(!tmp.exists());
        assert_eq!(fs::read(rootfs.join("keep")).unwrap(), b"keep");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 安装中重入_忙碌拒绝且不碰盘() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("busy");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("1111111111111111"));
        let tmp = root.join("rootfs.tmp");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("sentinel"), b"s").unwrap();
        let patch = root.join("patch.tar");
        fs::write(&patch, b"x").unwrap();
        let req = request(&rootfs, &tmp, &patch, None);
        let lease = runtime_launch::try_acquire_install().expect("测试应先拿到安装锁");
        let out = apply_delta(&payload(&req)).unwrap();
        assert_eq!(field(&out, "status"), "fail");
        assert_eq!(field(&out, "failedStage"), "lock");
        assert_eq!(field(&out, "failureKind"), "busy");
        assert!(hex_field(&out, "message").contains("已有安装/更新任务在跑"));
        assert!(tmp.join("sentinel").is_file(), "忙碌拒绝不得清理 tmp");
        drop(lease);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 进度桥在解包期间收到条目累计且无时间戳可用utc兜底() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = scratch("progress");
        let rootfs = root.join("rootfs");
        write_marker(&rootfs, Some("1111111111111111"));
        let patch = root.join("patch.tar");
        make_patch(
            &patch,
            "zhengdao-patch v1\nbase=1111111111111111\nnew=2222222222222222\ndeletes=0\n",
            &[("a", b"1"), ("b", b"2")],
        );
        let tmp = root.join("rootfs.tmp");
        let mut req = request(&rootfs, &tmp, &patch, None);
        req.installed_at = None;
        let seen = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let seen_in = seen.clone();
        let out = crate::progress_hook::scope(
            Some(Box::new(move |entries, _name| seen_in.set(entries))),
            || {
                let mut rep = Report::default();
                apply_delta_locked(&req, &mut rep)
            },
        );
        assert_eq!(field(&out, "status"), "ok", "{out}");
        assert_eq!(seen.get(), 2);
        let marker = fs::read_to_string(rootfs.join(install::MARKER_NAME)).unwrap();
        assert!(marker.contains("installed-at="), "{marker}");
        assert!(marker.contains("+00:00"), "{marker}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn 字段数不足_报错不panic() {
        let err = apply_delta("V1").unwrap_err();
        assert!(err.contains("字段数不足"), "{err}");
    }
}