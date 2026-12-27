// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的公开资料：tar(5)/USTAR 格式、zstd 帧格式（RFC 8878）、jli crate 官方文档。
//
//! extract 模块（v2.0 R2）：「归档 → zstd 解压 → tar 落盘 + SHA256 流式校验」流水线。
//!
//! 架构文档裁定（证道-v2.0架构设计.md §2）：数据常驻 native、JNI 边界只跨一次——
//! Java 传入归档路径 + 目标目录 + SHA256，native 完成全部工作，Java 只收结果与进度。
//!
//! 语义（已整体取代旧 Kotlin 解包实现，不再保留 Java tar 兜底）：
//! - 支持 zstd（主，纯 Rust 解码器 ruzstd；2026-12 前为 zstd crate→C libzstd）与 gzip（兜底）两种压缩壳的 tar
//! - 目录 / 符号链接 / 硬链接（前向引用二阶段补齐）/ 普通文件
//! - FIFO/设备节点跳过（proot -b /dev 方案下不需要）
//! - **可落盘 0 条目 = 错误**（`EmptyArchive`；BUG-1/E-083）
//! - 路径穿越防护（成员名 + 软链 linkname 都必须落在目标目录内；加固-1/加固-3，E-085）
//! - 标记文件与原子替换见 `install` 模块

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// 文件系统语义保留情况（能力矩阵的实测记账）。
///
/// 策略（extract / install 共用）：
/// - 普通文件、目录：**必须**完整落盘，失败即报错；
/// - 符号链接：Unix 上必须创建真软链（失败整包报错，不再静默用空文件冒充）；非 Unix 降级占位并计数；
/// - 硬链接：优先创建真硬链；文件系统不支持时降级为独立内容副本，但必须在 `hardlinks_copied` 记账；
/// - 权限位：设置后回读实际 mode 比对，被文件系统裁剪（如 SAF/Android 存储）记入 `modes_degraded`；
/// - 时间戳：记录实际回读是否一致（精度损失也计入降级）；符号链接时间戳暂不保留；
/// - 特殊文件（FIFO/字符/块设备）：按明确策略跳过，并计入 `special_files_skipped`（不静默丢弃）。
///
/// 只要 `is_lossless()` 为 false，调用方/日志就能明确知道本次落盘存在语义降级，而不是把
/// “复制/解包成功”伪装成“属性完整保留”。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticsReport {
    pub symlinks_preserved: u64,
    pub symlinks_degraded: u64,
    pub hardlinks_preserved: u64,
    pub hardlinks_copied: u64,
    pub modes_preserved: u64,
    pub modes_degraded: u64,
    pub timestamps_preserved: u64,
    pub timestamps_degraded: u64,
    pub special_files_skipped: u64,
}

impl SemanticsReport {
    pub fn is_lossless(&self) -> bool {
        self.symlinks_degraded == 0
            && self.hardlinks_copied == 0
            && self.modes_degraded == 0
            && self.timestamps_degraded == 0
            && self.special_files_skipped == 0
    }

    /// 固定字段顺序的手拼 JSON（核心 crate 不引 serde）。
    pub fn to_json(&self) -> String {
        format!(
            "{{\"lossless\":{},\"symlinksPreserved\":{},\"symlinksDegraded\":{},\"hardlinksPreserved\":{},\"hardlinksCopied\":{},\"modesPreserved\":{},\"modesDegraded\":{},\"timestampsPreserved\":{},\"timestampsDegraded\":{},\"specialFilesSkipped\":{}}}",
            self.is_lossless(),
            self.symlinks_preserved,
            self.symlinks_degraded,
            self.hardlinks_preserved,
            self.hardlinks_copied,
            self.modes_preserved,
            self.modes_degraded,
            self.timestamps_preserved,
            self.timestamps_degraded,
            self.special_files_skipped
        )
    }
}

/// 流水线结果。
#[derive(Debug, PartialEq)]
pub struct ExtractReport {
    pub entries: u64,
    pub bytes_written: u64,
    pub archive_sha256: String,
    /// 按 `skip_names` 主动跳过的成员数（补丁包的元数据成员；见 `extract_pipeline_skip`）
    pub skipped: u64,
    pub duration_hint_ms: u64, // 由 JNI 层计时填充；纯逻辑层为 0
    /// 本次落盘对权限/软链/硬链/时间戳/特殊文件的真实保留情况。
    pub semantics: SemanticsReport,
}

/// 错误统一枚举（JNI 层转 null + 错误消息；绝不 panic 跨 FFI——规范 #1）。
#[derive(Debug)]
pub enum ExtractError {
    Io(std::io::Error),
    BadArchive(String),
    ShaMismatch { expected: String, actual: String },
    /// 归档里没有任何**可落盘**的成员（空 tar，或成员全在 `skip_names` 里）。
    ///
    /// BUG-1（2026-10-10）：这条以前不存在——0 条目会被当成安装成功（`Ok`），于是上层
    /// `RootfsMarker.write` + `swapLocked` 把环境标成装好，实际是个空环境还报成功。
    /// 上层靠 `EMPTY_ARCHIVE_MARK` 认这条消息。
    EmptyArchive { skipped: u64 },
}

impl From<std::io::Error> for ExtractError {
    fn from(e: std::io::Error) -> Self {
        ExtractError::Io(e)
    }
}

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtractError::Io(e) => write!(f, "IO: {e}"),
            ExtractError::BadArchive(m) => write!(f, "归档异常: {m}"),
            ExtractError::EmptyArchive { skipped } => {
                write!(f, "归档不含任何条目: 可落盘 0 条（跳过 {skipped} 条）")
            }
            ExtractError::ShaMismatch { expected, actual } => {
                write!(f, "SHA256 不匹配: 期望 {expected} 实际 {actual}")
            }
        }
    }
}

/// 进度事件（JNI 层每 N 个条目回调一次 Java；纯逻辑层经闭包收集）。
pub struct Progress {
    pub entries: u64,
    pub current_name: String,
}

/// 主流水线：归档路径进（数据常驻 native），解压+校验+落盘，Java 只收报告。
///
/// * `archive`    —— .tar / .tar.zst / .tar.gz 归档路径（按魔数识别：zstd 主、gzip 兜底、其余按纯 tar 处理）
/// * `target_dir` —— 解压目标目录（须已存在或可创建；原子 rename 由调用方负责）
/// * `expected_sha256` —— 归档整体 SHA256（hex 小写）；None = 跳过校验
/// * `on_progress` —— 进度回调（JNI 层转为限频 Java 回调）
pub fn extract_pipeline(
    archive: &Path,
    target_dir: &Path,
    expected_sha256: Option<&str>,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<ExtractReport, ExtractError> {
    extract_pipeline_skip(archive, target_dir, expected_sha256, &[], on_progress)
}

/// 与 [`extract_pipeline`] 相同，额外支持**跳过指定成员**（名字用 tar 里的相对路径，
/// `./` 前缀已去掉，与 `Progress::current_name` 同一口径）。
///
/// 为什么需要它：补丁包（`rootfs-patch-*.tar.zst`）的第一个成员是元数据
/// `.zhengdao-patch-info`，它只给 Kotlin 侧读基线/删除清单，**不能落进目标树**。
/// 在 Rust 支持"跳过"之前，这条路径只能走 Java 版（`RootfsInstaller.openTar` 的
/// `skipNames`）—— 于是"全量走 Rust、补丁走 Java"长期分叉（见 E-050）。
pub fn extract_pipeline_skip(
    archive: &Path,
    target_dir: &Path,
    expected_sha256: Option<&str>,
    skip_names: &[String],
    on_progress: &mut dyn FnMut(Progress),
) -> Result<ExtractReport, ExtractError> {
    // 0) 目标目录必须先存在——路径穿越判定的 canonicalize 依赖它，
    //    也与 Kotlin 版 RootfsInstaller（tmpDir 预建）语义对齐
    fs::create_dir_all(target_dir).map_err(ExtractError::Io)?;

    // 1) 流式读归档 + 同步算 SHA256（一遍完成，不再整读第二遍）
    // D1 已知权衡：为了「SHA 不匹配时一条都不落盘」，必须先完整哈希再打开解压，
    // 归档因此被顺序读两遍（200MB 包约多 200MB 磁盘读）。这是有意的安全换性能取舍，
    // 不改成边解边算再删树——那会在校验失败时先把未信任内容写进目标目录。
    let mut file = fs::File::open(archive).map_err(ExtractError::Io)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(ExtractError::Io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let archive_sha = crate::hexcodec::encode(hasher.finalize());
    if let Some(expected) = expected_sha256 {
        let expected = expected.trim().to_lowercase();
        if archive_sha != expected {
            return Err(ExtractError::ShaMismatch {
                expected,
                actual: archive_sha,
            });
        }
    }

    // 2) 从头解压（与 Kotlin 版对拍：zstd 主、gzip 兜底，按魔数识别）
    let mut file = fs::File::open(archive).map_err(ExtractError::Io)?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).map_err(ExtractError::Io)?;
    file.seek(SeekFrom::Start(0)).map_err(ExtractError::Io)?;
    let mut decompressed = open_decompressed(file, magic)?;

    // 3) tar 遍历落盘
    let mut tar = tar::Archive::new(&mut decompressed);
    tar.set_preserve_permissions(true);
    let mut entries = 0u64;
    let mut skipped = 0u64;
    let mut bytes_written = 0u64;
    // R-04（第⑬刀）：「实际写出的成员数」。entries 统计的是解析到的成员（进度条口径），
    // 但成员可能最终没落盘（越界硬链被拒、前向硬链二阶段没补上）——空归档兜底若只看
    // entries，这些形状会被当成"装好了"，兜底失效。
    let mut written = 0u64;
    // 硬链前向引用：登记 (链接路径, 树内源路径, 请求 mode, tar mtime)。
    let mut pending_hardlinks: Vec<(String, PathBuf, u32, Option<u64>)> = Vec::new();
    // 目录时间戳要等子项全部写完后逆序统一回写（否则创建子项会刷新父目录 mtime）。
    let mut pending_dir_times: Vec<(PathBuf, Option<u64>)> = Vec::new();
    let mut semantics = SemanticsReport::default();

    for entry in tar.entries().map_err(|e| ExtractError::BadArchive(format!("tar: {e}")))? {
        let mut entry = entry.map_err(ExtractError::Io)?;
        let raw_path = entry
            .path()
            .map_err(ExtractError::Io)?
            .to_string_lossy()
            .to_string();
        let name = raw_path
            .trim_start_matches("./")
            .trim_end_matches('/')
            .to_string();
        if name.is_empty() || name == "." {
            continue;
        }
        // 显式跳过（补丁包的元数据成员）：不落盘、不计入 entries。
        // 归档 sha 是上面那次**独立前置扫描**算出来的，跳过成员不影响它。
        // e2b704c 起 name 去掉了尾部 /（同路径类型转换要用）；skip_names 来自补丁元数据（目录项可能带 /），
        // 两边都按同一口径归一后再比，否则 "data/" 目录项漏跳过 → 全跳空归档判定失效（CI #106）。
        if skip_names
            .iter()
            .any(|s| s.trim_start_matches("./").trim_end_matches('/') == name)
        {
            skipped += 1;
            continue;
        }
        check_path_inside(target_dir, Path::new(&name))?;
        let target = target_dir.join(&name);

        entries += 1;
        on_progress(Progress {
            entries,
            current_name: name.clone(),
        });

        let entry_type = entry.header().entry_type();
        let hdr_mode = entry.header().mode().ok();
        let hdr_mtime = entry.header().mtime().ok();
        match entry_type {
            tar::EntryType::Directory => {
                prepare_target(&target, true)?;
                if set_mode(&target, hdr_mode.unwrap_or(0o755)) {
                    semantics.modes_preserved += 1;
                } else {
                    semantics.modes_degraded += 1;
                }
                pending_dir_times.push((target.clone(), hdr_mtime));
                written += 1;
            }
            tar::EntryType::Symlink => {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(ExtractError::Io)?;
                }
                prepare_target(&target, false)?;
                // linkname 按 tar 规范是**相对链接所在目录**的路径（也可能是绝对路径，
                // 按 guest 根解释）。落盘前先判它没跑出解压根 —— 加固-1（E-085）：
                // 解出来的软链会被同一份包的后续成员或 guest 内程序跟随，越界链接
                // 等于一条写出环境目录的通道。与 Kotlin 版 `PathGuard.linkStaysInside` 对拍。
                // 越界在**所有平台**都整包报错（不再静默空文件占位，也不因 Windows 跳过判定）。
                let link = entry.link_name().map_err(ExtractError::Io)?.unwrap_or_default();
                if !link_stays_inside(target_dir, &target, &link) {
                    return Err(ExtractError::BadArchive(format!(
                        "压缩包含越界符号链接: {name} -> {}",
                        link.to_string_lossy()
                    )));
                }
                #[cfg(unix)]
                {
                    // 语义一致性：Unix 上软链建不出来就整包报错，不能用空文件冒充成功。
                    std::os::unix::fs::symlink(&link, &target).map_err(|e| {
                        ExtractError::BadArchive(format!("创建符号链接失败: {name} -> {}: {e}", link.to_string_lossy()))
                    })?;
                    semantics.symlinks_preserved += 1;
                }
                #[cfg(not(unix))]
                {
                    // 非 Unix 宿主不支持 symlink：明确降级为空文件占位，并在语义报告记账。
                    fs::write(&target, b"").map_err(ExtractError::Io)?;
                    semantics.symlinks_degraded += 1;
                }
                // 软链自身的时间戳目前不保留（记录为降级，避免“看起来全都保留了”）。
                semantics.timestamps_degraded += 1;
                // 软链分支的每条退路（真软链 / 空文件占位）都算实际写出
                written += 1;
            }
            tar::EntryType::Link => {
                // 硬链接 → 树内源必须已验过；优先真实硬链，不支持再安全降级为内容副本并记账。
                let link_target = entry
                    .link_name()
                    .map_err(ExtractError::Io)?
                    .unwrap_or_default()
                    .to_string_lossy()
                    .trim_start_matches("./")
                    .to_string();
                // A1：硬链 linkname 按 tar 规范相对**归档根**（不是链接所在目录），
                // 必须用与软链不同的判据：相对解压根归一后仍须在根内，绝对形式按 guest 根解释。
                // 判定走 normalize_lexical 且直接产出落盘用源路径，避免「判一个路径、用另一个路径」。
                let Some(src) = resolve_hardlink_source(target_dir, Path::new(&link_target)) else {
                    continue;
                };
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(ExtractError::Io)?;
                }
                if src.is_file() {
                    // R-02（第⑬刀）：写前先删目标 —— 与软链分支的 `let _ = fs::remove_file`
                    // 同一写法。不删的话 `fs::copy` 走"写穿"语义：目标若已是硬链接（与宿主
                    // 文件/旧树共享 inode，proot 布局下真实存在），改的是共享 inode 本身，
                    // 等于把树外文件也改了。
                    prepare_target(&target, false)?;
                    #[cfg(unix)]
                    let linked = fs::hard_link(&src, &target).is_ok();
                    #[cfg(not(unix))]
                    let linked = false;
                    if linked {
                        semantics.hardlinks_preserved += 1;
                        // 逻辑写出字节数仍计入该条目大小（真实只写了目录项，不重复占盘）。
                        bytes_written += fs::symlink_metadata(&target).map(|m| m.len()).unwrap_or(0);
                    } else {
                        bytes_written += fs::copy(&src, &target).map_err(ExtractError::Io)?;
                        semantics.hardlinks_copied += 1;
                        record_mode_and_time(&target, hdr_mode, hdr_mtime, &mut semantics);
                    }
                    written += 1;
                } else {
                    pending_hardlinks.push((name.clone(), src, hdr_mode.unwrap_or(0o644), hdr_mtime));
                }
            }
            tar::EntryType::Fifo | tar::EntryType::Char | tar::EntryType::Block => {
                // 设备节点与 FIFO：proot -b /dev 下不需要，按明确策略跳过并记账（不静默丢弃）。
                semantics.special_files_skipped += 1;
            }
            _ => {
                // 普通文件
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(ExtractError::Io)?;
                }
                // R-02（第⑬刀）：写前先删目标 —— `File::create` 对已存在的目标是截断写，
                // 目标若已是硬链接（与树外文件共享 inode），就把树外文件一起改了。
                prepare_target(&target, false)?;
                let mut out = fs::File::create(&target).map_err(ExtractError::Io)?;
                let n = std::io::copy(&mut entry, &mut out).map_err(ExtractError::Io)?;
                bytes_written += n;
                drop(out);
                record_mode_and_time(&target, hdr_mode, hdr_mtime, &mut semantics);
                written += 1;
            }
        }
    }

    // 4) 二阶段：补齐前向硬链接
    let root_norm = normalize_lexical(target_dir);
    for (link_path, src, mode, mtime) in &pending_hardlinks {
        // §B 顺序 20：登记时已验过一遍，这里再验一遍防「登记 → 使用」之间的漂移。
        // 源路径已由 resolve_hardlink_source 归一，必须仍在解压根内。
        if !src.starts_with(&root_norm) {
            continue;
        }
        let dst = target_dir.join(link_path);
        if src.is_file() {
            // R-02（第⑬刀）：同主循环，写前先删目标防写穿
            prepare_target(&dst, false)?;
            #[cfg(unix)]
            let linked = fs::hard_link(src, &dst).is_ok();
            #[cfg(not(unix))]
            let linked = false;
            if linked {
                semantics.hardlinks_preserved += 1;
                bytes_written += fs::symlink_metadata(&dst).map(|m| m.len()).unwrap_or(0);
            } else {
                bytes_written += fs::copy(src, &dst).map_err(ExtractError::Io)?;
                semantics.hardlinks_copied += 1;
                record_mode_and_time(&dst, Some(*mode), *mtime, &mut semantics);
            }
            written += 1;
        }
    }

    // 4b) 逆序回写目录时间戳（子目录先于父目录），并记录回读是否一致。
    for (dir, secs) in pending_dir_times.into_iter().rev() {
        if apply_mtime(&dir, secs) {
            semantics.timestamps_preserved += 1;
        } else {
            semantics.timestamps_degraded += 1;
        }
    }

    // 5) 空归档兜底（BUG-1，2026-10-10）：一条可落盘成员都没有就报错。
    //    为什么必须挡在这里：0 条目原本会被当成安装成功，上层接着写
    //    `.zhengdao-rootfs-ok` 并换树 —— 用户得到一个"装好了"的空环境。
    //    为什么用 `written`（R-04，第⑬刀）而不是 `entries`：entries 是「解析到的
    //    成员数」，成员可能最终没落盘（越界硬链被拒、前向硬链二阶段没补上）——
    //    这种形状 entries>0 而 written=0，用 entries 判就兜不住。skipped 的口径
    //    不变：不计入两者。
    if written == 0 {
        return Err(ExtractError::EmptyArchive { skipped });
    }

    Ok(ExtractReport {
        entries,
        bytes_written,
        archive_sha256: archive_sha,
        skipped,
        duration_hint_ms: 0,
        semantics,
    })
}

/// 按魔数套解压层（zstd 主 / gzip 兜底 / 其余按纯 tar）。
fn open_decompressed(file: fs::File, magic: [u8; 4]) -> Result<Box<dyn Read>, ExtractError> {
    Ok(match magic {
        [0x28, 0xB5, 0x2F, 0xFD, ..] => Box::new(
            ruzstd::decoding::StreamingDecoder::new(file)
                .map_err(|e| ExtractError::BadArchive(format!("zstd 帧头无效: {e}")))?,
        ),
        [0x1F, 0x8B, ..] => Box::new(flate2::read::GzDecoder::new(file)),
        // 其余一律按**纯 tar** 处理：补丁包/测试包可能是未压缩 tar，
        // 垃圾输入会由 tar 解析器报错，不必在这里先猜一遍。
        _ => Box::new(file),
    })
}

/// 只读归档第一个成员（普通文件且名字 == `wanted_name`，去掉 `./` 前缀后比较），
/// 最多读 `max_bytes` 字节。用于增量补丁元数据 `.zhengdao-patch-info`（不进目标树）。
pub fn read_first_member_bytes(
    archive: &Path,
    wanted_name: &str,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, ExtractError> {
    let mut file = fs::File::open(archive)?;
    let mut magic = [0u8; 4];
    if file.read_exact(&mut magic).is_err() {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(0)).map_err(ExtractError::Io)?;
    let mut decompressed = open_decompressed(file, magic)?;
    let mut tar = tar::Archive::new(&mut decompressed);
    let mut entries = tar
        .entries()
        .map_err(|e| ExtractError::BadArchive(format!("tar: {e}")))?;
    let Some(entry) = entries.next() else {
        return Ok(None);
    };
    let entry = entry.map_err(ExtractError::Io)?;
    let raw = entry.path().map_err(ExtractError::Io)?.to_string_lossy().to_string();
    let name = raw.trim_start_matches("./");
    if name != wanted_name || !entry.header().entry_type().is_file() {
        return Ok(None);
    }
    let mut buf = Vec::new();
    // 多读 1 字节判超限：宁可整条拒绝，也不能把被截断的元数据当成合法文本解析。
    let limit = max_bytes.saturating_add(1);
    entry
        .take(limit as u64)
        .read_to_end(&mut buf)
        .map_err(ExtractError::Io)?;
    if buf.len() > max_bytes {
        return Err(ExtractError::BadArchive(format!(
            "成员 {wanted_name} 超过读取上限 {max_bytes} 字节"
        )));
    }
    Ok(Some(buf))
}

/// 词法归一（**不碰文件系统**）：`.` 丢掉、`..` 弹一层。用于软链目标的边界判定。
///
/// 为什么不用 canonicalize：软链目标通常还不存在（同一份包里的后续成员），而 canonicalize
/// 一个不存在的路径会把它原样返回 ⇒ 判不出 `..` 逃逸。真实存在的软链被后续成员跟随时，
/// 威胁由 [`check_path_inside`]（canonicalize 版）兜住。
fn normalize_lexical(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 硬链接目标（tar 里 linkname 相对**归档根**）归一成树内绝对路径；越界返回 None。
///
/// A1：不能复用软链的 [`link_stays_inside`]（它的 base 是链接所在目录）。
/// 绝对形式按 guest 根（= 解压根）解释：跳过 RootDir 后从根起算。
fn resolve_hardlink_source(root: &Path, link: &Path) -> Option<PathBuf> {
    use std::path::Component;
    if link.as_os_str().is_empty() {
        return None;
    }
    let root_norm = normalize_lexical(root);
    let mut src = root_norm.clone();
    for c in link.components() {
        match c {
            Component::RootDir => {}
            Component::ParentDir => {
                src.pop();
            }
            Component::CurDir => {}
            other => src.push(other.as_os_str()),
        }
    }
    if src != root_norm && src.starts_with(&root_norm) {
        Some(src)
    } else {
        None
    }
}

/// 软链 linkname 是否落在解压根内（**加固-1**，2026-10-10 / E-085）。
///
/// tar 规范里 linkname 有两种合法写法：相对**链接所在目录**（`libfoo.so.1`，Debian 里的绝大多数），
/// 或绝对路径（`/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1`，基础镜像里也真实存在）。绝对路径按
/// **guest 根**（= 解压根）解释、相对路径按链接所在目录解释；两者归一后都必须仍在根内 ——
/// 否则解出来的软链会把后续成员或 guest 内程序引到树外。
///
/// 与 Kotlin 版 `PathGuard.linkStaysInside` 逐条对拍（同一条判据、同一组用例）。
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) fn link_stays_inside(root: &Path, link_path: &Path, link: &Path) -> bool {
    use std::path::Component;
    if link.as_os_str().is_empty() {
        return false;
    }
    let root_norm = normalize_lexical(root);
    let base = if link.is_absolute() {
        root_norm.clone()
    } else {
        match link_path.parent() {
            Some(p) => normalize_lexical(p),
            None => return false,
        }
    };
    let mut joined = base;
    for c in link.components() {
        match c {
            // 绝对路径的根：按 guest 根解释 ⇒ 直接落在解压根上，不做替换
            Component::RootDir => {}
            Component::ParentDir => {
                joined.pop();
            }
            Component::CurDir => {}
            other => joined.push(other.as_os_str()),
        }
    }
    joined.starts_with(&root_norm)
}

/// 防路径穿越：目标（上溯到已存在的最近祖先做 canonicalize）必须落在目标目录内。
/// Windows 下 canonicalize 会返回 \?\ 前缀的 verbatim 路径，比较前统一剥掉。
fn check_path_inside(root: &Path, name: &Path) -> Result<(), ExtractError> {
    let target = root.join(name);
    let strip_verbatim = |p: &Path| -> std::path::PathBuf {
        PathBuf::from(p.to_string_lossy().replace(r"\?\", ""))
    };
    let root_norm = strip_verbatim(&root.canonicalize().unwrap_or_else(|_| root.to_path_buf()));

    let mut cur = target.clone();
    loop {
        if let Ok(c) = cur.canonicalize() {
            if strip_verbatim(&c).starts_with(&root_norm) {
                return Ok(());
            }
            return Err(ExtractError::BadArchive(format!(
                "压缩包含越界路径: {}",
                target.display()
            )));
        }
        // 尚不存在 → 上溯最近已存在的祖先继续判定
        match cur.parent() {
            Some(parent) if parent != cur => cur = parent.to_path_buf(),
            _ => {
                return Err(ExtractError::BadArchive(format!(
                    "无法定位解压目标: {}",
                    target.display()
                )))
            }
        }
    }
}


/// 写入成员前整理目标路径：同路径文件↔目录↔软链发生类型转换时，
/// 先安全删除旧类型再创建新类型；否则 `remove_file` 遇上目录、或
/// `create_dir_all` 遇上文件都会失败，导致增量补丁无法应用。
fn prepare_target(target: &Path, want_dir: bool) -> Result<(), ExtractError> {
    let text = target.to_string_lossy();
    let lookup = Path::new(text.trim_end_matches(['/', '\\']));
    match fs::symlink_metadata(lookup) {
        Ok(meta) => {
            if meta.file_type().is_dir() {
                if !want_dir {
                    fs::remove_dir_all(lookup).map_err(ExtractError::Io)?;
                    ensure_path_gone(lookup)?;
                }
            } else {
                fs::remove_file(lookup).map_err(ExtractError::Io)?;
                ensure_path_gone(lookup)?;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(ExtractError::Io(e)),
    }
    if want_dir {
        fs::create_dir_all(target).map_err(ExtractError::Io)?;
    }
    Ok(())
}

/// 删除后等待路径真正消失；500ms 超时仍存在则返回错误（不再硬着头皮继续创建，
/// 避免后续 AlreadyExists 变成误导性错误）。
fn ensure_path_gone(path: &Path) -> Result<(), ExtractError> {
    for _ in 0..50 {
        if fs::symlink_metadata(path).is_err() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if fs::symlink_metadata(path).is_err() {
        Ok(())
    } else {
        Err(ExtractError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("目标路径删除后仍被占用: {}", path.display()),
        )))
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> bool {
    use std::os::unix::fs::PermissionsExt;
    // R-03（第⑬刀）：`fs::set_permissions` 会**跟随符号链接** —— 目标若是软链（同名
    // 软链可能先于目录/文件成员解出来），这里改的将是链接所指文件的权限，还可能
    // 借它把 mode 应用到树外文件。tar 的 mode 位对软链本身没有意义，一律跳过。
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => false,
        Ok(_) => {
            let want = mode & 0o7777;
            if fs::set_permissions(path, fs::Permissions::from_mode(want)).is_err() {
                return false;
            }
            // 回读校验：Android/SAF 等存储可能裁剪权限位，只有实际保留才记 preserved。
            fs::symlink_metadata(path)
                .map(|m| (m.permissions().mode() & 0o7777) == want)
                .unwrap_or(false)
        }
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> bool {
    // 非 Unix 宿主没有 POSIX 权限位语义：明确计为降级，而不是假装保留成功。
    false
}

/// 回写 tar 头里的 mtime（秒精度）并回读核对；精度/权限导致不一致返回 false 计入降级。
fn apply_mtime(path: &Path, secs: Option<u64>) -> bool {
    let Some(secs) = secs else {
        return false;
    };
    let Some(when) = std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(secs)) else {
        return false;
    };
    let times = fs::FileTimes::new().set_modified(when).set_accessed(when);
    #[cfg(unix)]
    let set_ok = fs::File::open(path)
        .map(|f| f.set_times(times).is_ok())
        .unwrap_or(false);
    #[cfg(not(unix))]
    let set_ok = fs::symlink_metadata(path)
        .map(|m| m.is_file())
        .unwrap_or(false)
        && fs::OpenOptions::new()
            .write(true)
            .open(path)
            .map(|f| f.set_times(times).is_ok())
            .unwrap_or(false);
    if !set_ok {
        return false;
    }
    // tar 常规头只有秒精度；以“回读 modified 与请求值一致”作为实际保留判据。
    fs::symlink_metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(|got| got == when)
        .unwrap_or(false)
}

fn record_mode_and_time(
    path: &Path,
    mode: Option<u32>,
    mtime: Option<u64>,
    semantics: &mut SemanticsReport,
) {
    if set_mode(path, mode.unwrap_or(0o644)) {
        semantics.modes_preserved += 1;
    } else {
        semantics.modes_degraded += 1;
    }
    if apply_mtime(path, mtime) {
        semantics.timestamps_preserved += 1;
    } else {
        semantics.timestamps_degraded += 1;
    }
}
