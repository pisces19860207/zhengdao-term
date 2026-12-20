// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 本文件只按 Android NDK 官方 JNI 文档与 POSIX 标准接口实现，未参考任何第三方同类应用（含同类终端项目）的源码。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
// JNI 薄层（仅 Android 目标编译）。收编前是两份独立实现
// （sha256poc 的 nativeSha256Hex、extract 的 nativeExtract + report_progress；
// 2026-12 新增 install 模块的 finalizeInstall / swap / cleanupPartial / readFirstMember），
// R1 合并进同一个 .so、同一个 Kotlin 类：
//   符号名前缀 Java_com_example_zhengdao_rust_Sha256Native_* / _ExtractNative_*
//   → 统一为 Java_com_example_zhengdao_zdjni_ZdJni_*；
//   进度回调的查找类同步改为 com/example/zhengdao/rust/CoreNative。
//
// 两条约定（R2 已固化，收编后逐字不变）：
// - **错误不跨 FFI panic**：哈希失败返回 null（Kotlin 回退 MessageDigest）；
//   解压失败返回 JSON {"ok":false,"error":"..."}——Android 的 stderr 不进 logcat，
//   用 null 协议会让错误无迹可查。
// - **数据常驻 native，边界只跨一次**：解压整条流水线在 native 内完成，
//   Java 只收 JSON 摘要 + 限频进度事件。
use crate::callback::report_progress;
use crate::error::ZdError;
use crate::jni_support::{read_byte_array, throw_runtime, to_json_raw, MAX_BYTE_ARRAY_BYTES};
use zhengdao_core::extract::{extract_pipeline_skip, Progress};

use crate::jni_compat::objects::{JByteArray, JClass, JString};
use crate::jni_compat::JNIEnv;

/// 进度回调限频：每 +200 条目通知 Java 一次（避免 JNI 边界成为热点）。
const PROGRESS_STEP: u64 = 200;

/// Kotlin: `CoreNative.nativeSha256Hex(ByteArray) -> String?`
/// 错误时返回 null（调用方回退 MessageDigest），绝不 panic 跨 FFI。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSha256Hex(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
) -> crate::jni_compat::sys::jstring {
    let bytes = match read_byte_array(&mut env, &data, MAX_BYTE_ARRAY_BYTES, "data") {
        Ok(b) => b,
        Err(_) => return std::ptr::null_mut(),
    };
    match env.new_string(zhengdao_core::sha256::sha256_hex(&bytes)) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Kotlin: `CoreNative.nativeSha256File(path) -> String?`
///
/// 对大文件（rootfs 归档 192 MB）做流式摘要，常驻内存只有一个 128 KB 缓冲。
/// 与 `nativeSha256Hex` 同一条契约：**错误返回 null**（Kotlin 回退平台流式实现），
/// 绝不 panic 跨 FFI——文件不存在、无读权限、被并发删除都只算"这条路走不通"。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSha256File(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> crate::jni_compat::sys::jstring {
    let result = (|| -> Result<String, String> {
        let p: String = String::from(
            env.get_string(&path).map_err(|e| e.to_string())?,
        );
        zhengdao_core::sha256::sha256_file_hex(std::path::Path::new(&p)).map_err(|e| e.to_string())
    })();

    match result {
        Ok(hex) => match env.new_string(hex) {
            Ok(s) => s.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

/// Kotlin: `CoreNative.nativeVerifyEd25519(pubKey, sig, msg) -> Boolean`
///
/// Ed25519 验签（RFC 8032 §5.1）——信任根那类纯计算，常驻 native。
/// 契约：**任何异常都返回 false**（参数数量不对、字节数组转换失败都算"验不过"），
/// 绝不 panic 跨 FFI；调用方还会拿平台实现对拍，见 `CoreNative.verifyEd25519`。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeVerifyEd25519(
    mut env: JNIEnv,
    _class: JClass,
    pub_key: JByteArray,
    sig: JByteArray,
    msg: JByteArray,
) -> crate::jni_compat::sys::jboolean {
    // 验签参数也有边界：公钥/签名固定 32/64 字节，消息按统一字节数组上限读取。
    const MAX_KEY_BYTES: usize = 4096;
    let (Ok(pub_key), Ok(sig), Ok(msg)) = (
        read_byte_array(&mut env, &pub_key, MAX_KEY_BYTES, "pubKey"),
        read_byte_array(&mut env, &sig, MAX_KEY_BYTES, "sig"),
        read_byte_array(&mut env, &msg, MAX_BYTE_ARRAY_BYTES, "msg"),
    ) else {
        return crate::jni_compat::sys::JNI_FALSE;
    };
    if zhengdao_core::ed25519::verify(&pub_key, &sig, &msg) {
        crate::jni_compat::sys::JNI_TRUE
    } else {
        crate::jni_compat::sys::JNI_FALSE
    }
}

/// Kotlin: `CoreNative.nativeDirSizeBytes(path) -> Long`
///
/// 递归统计目录树里普通文件的字节数总和（跳过符号链接子树、无权限条目静默跳过）。
///
/// 契约与 `nativeSha256Hex` 同类但**哨兵值不同**：
/// - 成功返回 ≥ 0 的字节数；
/// - **失败返回 `-1`**（JString 转换失败 / 路径传不进来）——
///   刻意不用 `0`：`0` 是"目录真的空"的合法结果，用它当错误码会让调用方
///   把"读不了"误判成"占用为零"（这正是本项目最怕的静默错）。
///   Kotlin 侧见 `-1` 才回退 Java 的 `walkFileTree`。
///
/// 纯逻辑层 [`zhengdao_core::dirsize::dir_size_bytes`] 不做"路径不存在 ⇒ 0"以外的报错，
/// 所以这个 JNI 入口唯一的失败来源是 JNI 字符串转换本身，绝不 panic 跨 FFI。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeDirSizeBytes(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> crate::jni_compat::sys::jlong {
    let p: String = match env.get_string(&path) {
        Ok(s) => String::from(s),
        Err(_) => return -1,
    };
    // u64 超过 i64::MAX 在现实中不可能（那是 8 EB），直接饱和转换。
    zhengdao_core::dirsize::dir_size_bytes(std::path::Path::new(&p)) as i64
}

/// Kotlin: `CoreNative.nativeExtract(archivePath, targetDir, expectedSha256) -> String`
/// 永远返回 JSON（Android 的 stderr 不进 logcat，null 协议会让错误无迹可查）：
/// 成功 {"ok":true,"entries":N,"bytes":N,"sha256":"...","skipped":N}；失败 {"ok":false,"error":"..."}
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeExtract(
    mut env: JNIEnv,
    _class: JClass,
    archive_path: JString,
    target_dir: JString,
    expected_sha: JString,
) -> crate::jni_compat::sys::jstring {
    let result = extract_impl(&mut env, &archive_path, &target_dir, &expected_sha, &[]);
    to_json(&mut env, result)
}

/// Kotlin: `CoreNative.nativeExtractSkip(archivePath, targetDir, expectedSha256, skipNamesJoined) -> String`
///
/// 与 `nativeExtract` 同一流水线，额外跳过 `skipNamesJoined` 里以 `\n` 连接列出的成员
/// （补丁包顶部的元数据 `.zhengdao-patch-info` 只给 Kotlin 读，不该落进目标树）。
///
/// 取舍：跳过清单用「`\n` 连接的字符串」而不是 `JObjectArray`（清单永远只有一两个名字，
/// 把跨边界的数据形状压到最小）；新增符号而不改 `nativeExtract` 签名，旧 .so 不会连累全量入口。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeExtractSkip(
    mut env: JNIEnv,
    _class: JClass,
    archive_path: JString,
    target_dir: JString,
    expected_sha: JString,
    skip_names: JString,
) -> crate::jni_compat::sys::jstring {
    let skips = read_skip_names(&mut env, &skip_names);
    let result = match skips {
        Ok(list) => extract_impl(&mut env, &archive_path, &target_dir, &expected_sha, &list),
        Err(msg) => Err(msg),
    };
    to_json(&mut env, result)
}

/// 解包 `\n` 连接的跳过清单（null / 空串 = 不跳过任何成员）。
fn read_skip_names(env: &mut JNIEnv, skip_names: &JString) -> Result<Vec<String>, String> {
    if skip_names.is_null() {
        return Ok(Vec::new());
    }
    let joined = String::from(
        env.get_string(skip_names).map_err(|e| e.to_string())?,
    );
    Ok(joined
        .split('\n')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect())
}

/// 解压流水线的共用实现：成功回 JSON 摘要，失败回错误串（由 `to_json` 统一封壳）。
fn extract_impl(
    env: &mut JNIEnv,
    archive_path: &JString,
    target_dir: &JString,
    expected_sha: &JString,
    skip_names: &[String],
) -> Result<String, String> {
    let archive: String = String::from(
        env.get_string(archive_path).map_err(|e| e.to_string())?,
    );
    let target: String = String::from(
        env.get_string(target_dir).map_err(|e| e.to_string())?,
    );
    let sha: Option<String> = if expected_sha.is_null() {
        None
    } else {
        Some(String::from(
            env.get_string(expected_sha).map_err(|e| e.to_string())?,
        ))
    };

    let mut last_entries = 0u64;
    let mut callback_env = unsafe { env.unsafe_clone() };
    let report = extract_pipeline_skip(
        std::path::Path::new(&archive),
        std::path::Path::new(&target),
        sha.as_deref(),
        skip_names,
        &mut |p: Progress| {
            // 限频回调：每 PROGRESS_STEP 个条目通知 Java 一次
            if p.entries >= last_entries + PROGRESS_STEP {
                last_entries = p.entries;
                report_progress(&mut callback_env, p.entries, &p.current_name);
            }
        },
    )
    .map_err(|e| e.to_string())?;

    Ok(format!(
        "{{\"ok\":true,\"entries\":{},\"bytes\":{},\"sha256\":\"{}\",\"skipped\":{},\"semantics\":{}}}",
        report.entries,
        report.bytes_written,
        report.archive_sha256,
        report.skipped,
        report.semantics.to_json()
    ))
}

fn opt_string(env: &mut JNIEnv, s: &JString) -> Result<Option<String>, String> {
    // 参数转换统一走 jni_support；旧协议仍按字符串错误返回，由 to_json 收敛为 ZdError。
    crate::jni_support::opt_string(env, s).map_err(|e| e.message)
}

fn req_string(env: &mut JNIEnv, s: &JString, what: &str) -> Result<String, String> {
    crate::jni_support::req_string(env, s, what).map_err(|e| e.message)
}

fn json_opt_str(v: Option<&str>) -> String {
    match v {
        Some(s) => format!("\"{}\"", zhengdao_core::json::json_escape(s)),
        None => "null".to_string(),
    }
}

/// Kotlin: `CoreNative.nativeWriteMarker(tmpDir, distro, env, installedAt, archiveSha256) -> String`
///
/// 写 `.zhengdao-rootfs-ok`（行序与 `RootfsMarker.render` 一致）。
/// 成功 `{"ok":true,"markerSha":...}`。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeWriteMarker(
    mut env: JNIEnv,
    _class: JClass,
    tmp_dir: JString,
    distro: JString,
    env_id: JString,
    installed_at: JString,
    archive_sha: JString,
) -> crate::jni_compat::sys::jstring {
    let result = (|| -> Result<String, String> {
        let tmp = req_string(&mut env, &tmp_dir, "tmpDir")?;
        let distro = opt_string(&mut env, &distro)?;
        let env_id = opt_string(&mut env, &env_id)?;
        let installed_at = opt_string(&mut env, &installed_at)?;
        let archive_sha = opt_string(&mut env, &archive_sha)?;
        let marker_sha = zhengdao_core::install::write_marker_file(
            std::path::Path::new(&tmp),
            distro.as_deref(),
            env_id.as_deref(),
            installed_at.as_deref(),
            archive_sha.as_deref(),
        )
        .map_err(|e| e.to_string())?;
        Ok(format!(
            "{{\"ok\":true,\"markerSha\":{}}}",
            json_opt_str(marker_sha.as_deref())
        ))
    })();
    to_json(&mut env, result)
}

/// Kotlin: `CoreNative.nativeWriteLastArchiveSha(filesDir, sha256) -> Boolean`
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeWriteLastArchiveSha(
    mut env: JNIEnv,
    _class: JClass,
    files_dir: JString,
    sha256: JString,
) -> crate::jni_compat::sys::jboolean {
    let outcome = (|| -> Result<bool, ZdError> {
        let dir = req_string(&mut env, &files_dir, "filesDir")?;
        let sha = opt_string(&mut env, &sha256)?;
        zhengdao_core::install::write_last_archive_sha(
            std::path::Path::new(&dir),
            sha.as_deref(),
        )
        .map_err(|e| ZdError::internal(e.to_string()))
    })();
    match outcome {
        Ok(ok) => {
            if ok {
                crate::jni_compat::sys::JNI_TRUE
            } else {
                crate::jni_compat::sys::JNI_FALSE
            }
        }
        Err(e) => {
            // I/O 失败不再静默吞成 false：让上层显式处理（调用方仍可捕获后继续安装）。
            throw_runtime(&mut env, e);
            crate::jni_compat::sys::JNI_FALSE
        }
    }
}

/// Kotlin: `CoreNative.nativeSwap(tmpDir, rootfsDir, deferOld) -> String`
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeSwap(
    mut env: JNIEnv,
    _class: JClass,
    tmp_dir: JString,
    rootfs_dir: JString,
    defer_old: crate::jni_compat::sys::jboolean,
) -> crate::jni_compat::sys::jstring {
    let result = (|| -> Result<String, String> {
        let tmp = req_string(&mut env, &tmp_dir, "tmpDir")?;
        let rootfs = req_string(&mut env, &rootfs_dir, "rootfsDir")?;
        let out = zhengdao_core::install::swap_dirs(
            std::path::Path::new(&tmp),
            std::path::Path::new(&rootfs),
            defer_old != 0,
        )
        .map_err(|e| e.to_string())?;
        let old_tree = out.old_tree.as_ref().map(|p| p.to_string_lossy().to_string());
        Ok(format!(
            "{{\"ok\":true,\"oldTree\":{},\"restoredPrevious\":{},\"oldDeleteFailed\":{},\"usedCopyFallback\":{},\"copySemantics\":{}}}",
            json_opt_str(old_tree.as_deref()),
            out.restored_previous,
            out.old_delete_failed,
            out.used_copy_fallback,
            out.copy_semantics.to_json()
        ))
    })();
    to_json(&mut env, result)
}

/// Kotlin: `CoreNative.nativeCleanupPartial(filesDir) -> String`
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeCleanupPartial(
    mut env: JNIEnv,
    _class: JClass,
    files_dir: JString,
) -> crate::jni_compat::sys::jstring {
    let result = (|| -> Result<String, String> {
        let dir = req_string(&mut env, &files_dir, "filesDir")?;
        let out = zhengdao_core::install::cleanup_partial(std::path::Path::new(&dir));
        Ok(format!(
            "{{\"ok\":true,\"tmpExisted\":{},\"restoredPrevious\":{},\"removedBackup\":{}}}",
            out.tmp_existed, out.restored_previous, out.removed_backup
        ))
    })();
    to_json(&mut env, result)
}

/// Kotlin: `CoreNative.nativeReadFirstMember(archivePath, memberName, maxBytes) -> String?`
/// 读归档第一个成员文本（补丁元数据）；失败/缺失返回 null。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeReadFirstMember(
    mut env: JNIEnv,
    _class: JClass,
    archive_path: JString,
    member_name: JString,
    max_bytes: crate::jni_compat::sys::jint,
) -> crate::jni_compat::sys::jstring {
    let result = (|| -> Result<Option<String>, String> {
        let archive = req_string(&mut env, &archive_path, "archivePath")?;
        let name = req_string(&mut env, &member_name, "memberName")?;
        let limit = if max_bytes <= 0 { 1024 * 1024 } else { max_bytes as usize };
        zhengdao_core::install::read_first_member_text(std::path::Path::new(&archive), &name, limit)
            .map_err(|e| e.to_string())
    })();
    match result {
        Ok(Some(text)) => match env.new_string(text) {
            Ok(s) => s.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        _ => std::ptr::null_mut(),
    }
}

/// Kotlin: `CoreNative.nativeOp(op, a, b, c, d) -> String?`
///
/// 通用纯逻辑/文件系统操作入口。成功 `{"ok":true,"value":"..."}`；失败 `{"ok":false,"error":"..."}`。
/// 任何 panic 都被 catch_unwind 拦住，绝不跨 FFI。
#[no_mangle]
pub extern "system" fn Java_com_example_zhengdao_zdjni_ZdJni_nativeOp(
    mut env: JNIEnv,
    _class: JClass,
    op: JString,
    a: JString,
    b: JString,
    c: JString,
    d: JString,
) -> crate::jni_compat::sys::jstring {
    let result = (|| -> Result<String, ZdError> {
        let op_s = req_string(&mut env, &op, "op")?;
        let a_s = opt_string(&mut env, &a)?;
        let b_s = opt_string(&mut env, &b)?;
        let c_s = opt_string(&mut env, &c)?;
        let d_s = opt_string(&mut env, &d)?;
        // 阶段 3a：高层 op（如 runtime.rootfs_install_local）在 core 内解包时，
        // 通过线程内进度桥把累计条目转发给既有 ZdJni.onProgress（限频与旧 extract 一致）。
        let mut last_entries = 0u64;
        // SAFETY: env 是当前已附着线程的 JNIEnv 副本；JNIEnv 只是 env_ptr 的 Copy 包装，
        // 放宽生命周期仅用于存入本次同步 dispatch 内的线程局部回调，返回前即摘除，不逃逸。
        let mut callback_env: JNIEnv<'static> = unsafe {
            let cloned = env.unsafe_clone();
            std::mem::transmute::<JNIEnv<'_>, JNIEnv<'static>>(cloned)
        };
        crate::jni_support::guard(|| {
            zhengdao_core::progress_hook::scope(
                Some(Box::new(move |entries: u64, name: &str| {
                    if entries >= last_entries + PROGRESS_STEP {
                        last_entries = entries;
                        report_progress(&mut callback_env, entries, name);
                    }
                })),
                || {
                    crate::dispatch::dispatch(
                        &op_s,
                        a_s.as_deref(),
                        b_s.as_deref(),
                        c_s.as_deref(),
                        d_s.as_deref(),
                    )
                },
            )
        })
    })();
    let json = match result {
        Ok(value) => format!(
            "{{\"ok\":true,\"value\":\"{}\"}}",
            zhengdao_core::json::json_escape(&value)
        ),
        Err(e) => e.to_json(),
    };
    crate::jni_support::jstring_from(&mut env, &json)
}

/// 统一把结果封成 JSON 字符串交给 Kotlin（失败也绝不 panic 跨 FFI）。
///
/// 失败分支走 [`zhengdao_core::json::error_json`]（P2-18：消息必须转义，否则 Kotlin 侧
/// JSONObject 解析崩，真正的错误原因反而丢了）；纯逻辑与单测都在 json.rs
/// （PC 上 `cargo test` 直接跑——JNI 薄层只在 android 目标编译，跑不了测试）。
fn to_json(env: &mut JNIEnv, result: Result<String, String>) -> crate::jni_compat::sys::jstring {
    to_json_raw(env, result.map_err(ZdError::from_message))
}

