// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 计算 Rust 源码指纹并注入 `ZD_JNI_SOURCE_DIGEST`，供 CI 校验入库 `libzd_jni.so`
//! 与当前 Rust 源码一致（跨平台不依赖逐字节可复现）。

use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

fn normalize_lf(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'\r' && i + 1 < data.len() && data[i + 1] == b'\n' {
            i += 1;
            continue;
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("读取源码目录失败 {}: {e}", dir.display()));
    let mut paths: Vec<PathBuf> = entries
        .map(|entry| {
            entry
                .unwrap_or_else(|e| panic!("遍历源码目录失败 {}: {e}", dir.display()))
                .path()
        })
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let repo = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("rust/zdjni 应位于仓库 rust 目录下")
        .to_path_buf();

    let mut files: Vec<PathBuf> = Vec::new();
    for dir in [
        "rust/zdjni/src",
        "rust/core/src",
        "rust/scene3d/src",
        "rust/vt/src",
        "rust/pty/src",
        "rust/probe/src",
        "rust/session/src",
        "tools/zd-sv/vseat-host/src",
        "tools/zd-sv/vpath-launch/src",
    ] {
        let path = repo.join(dir);
        println!("cargo:rerun-if-changed={}", path.display());
        collect_rs(&path, &mut files);
    }
    for crate_name in ["zdjni", "core", "scene3d", "vt", "pty", "probe", "session"] {
        for file_name in ["Cargo.toml", "Cargo.lock"] {
            let path = repo.join("rust").join(crate_name).join(file_name);
            if path.is_file() {
                println!("cargo:rerun-if-changed={}", path.display());
                files.push(path);
            }
        }
    }
    for crate_dir in ["tools/zd-sv/vseat-host", "tools/zd-sv/vpath-launch"] {
        for file_name in ["Cargo.toml", "Cargo.lock"] {
            let path = repo.join(crate_dir).join(file_name);
            if path.is_file() {
                println!("cargo:rerun-if-changed={}", path.display());
                files.push(path);
            }
        }
    }
    println!("cargo:rerun-if-changed=build.rs");

    let mut rel_files: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|path| {
            let rel = path
                .strip_prefix(&repo)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            (rel, path)
        })
        .collect();
    rel_files.sort_by(|a, b| a.0.cmp(&b.0));
    rel_files.dedup_by(|a, b| a.0 == b.0);

    let mut hasher = Sha256::new();
    for (rel, path) in rel_files {
        hasher.update(rel.as_bytes());
        hasher.update([0u8]);
        let contents = fs::read(&path)
            .unwrap_or_else(|e| panic!("读取源码文件失败 {}: {e}", path.display()));
        // 统一按 LF 计算，Windows CRLF 与 Linux CI 检出保持同一指纹。
        hasher.update(normalize_lf(&contents));
        hasher.update([0u8]);
    }
    let digest = format!("{:x}", hasher.finalize());
    println!("cargo:rustc-env=ZD_JNI_SOURCE_DIGEST={digest}");
}