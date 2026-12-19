// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! zd_proot 可执行入口（同时充当 tracer 与用户态 loader 两个角色）。
//!
//! 用法（兼容本项目 ProotLaunchRules.baseArgs 的参数子集）：
//! `zd_proot [--kill-on-exit] [--link2symlink] [-0] [-r rootfs] [-w guest_cwd] [-b host[:guest]]... <cmd> [args...]`
//!
//! 内部 loader 模式（由 tracer 重写 execve 后调用）：
//! `zd_proot --zd-loader <host_exe> <host_interp_or_-> <fake_root> <guest_exe_path> <argv0>...`

use std::ffi::OsString;

/// 解析 `-b host[:guest]`（按原始字节，不经 UTF-8 转写）。
///
/// 分隔符 `:` 只有在后面紧跟 `/`（guest 为绝对路径）时才当 host/guest 分隔：
/// 这样宿主路径自身含冒号（如 `/storage/.../a:b` 不带 guest）不会被误拆；
/// 本仓调用方（ProotLaunchRules）所有 guest 路径都是绝对路径。
/// 找不到「`:` + `/`」时整个 spec 视为 host，guest 同 host。
fn split_bind_spec(spec: &[u8]) -> (Vec<u8>, Vec<u8>) {
    for i in 0..spec.len() {
        if spec[i] == b':' && spec.get(i + 1) == Some(&b'/') {
            let host = spec[..i].to_vec();
            let guest = spec[i + 1..].to_vec();
            return (host, guest);
        }
    }
    (spec.to_vec(), spec.to_vec())
}

fn main() {
    #[cfg(all(unix, target_arch = "aarch64"))]
    {
        let code = real_main();
        std::process::exit(code);
    }
    #[cfg(not(all(unix, target_arch = "aarch64")))]
    {
        let _ = std::env::args_os();
        eprintln!("zd_proot: 仅支持 aarch64 Unix/Android");
        std::process::exit(127);
    }
}

#[cfg(all(unix, target_arch = "aarch64"))]
fn real_main() -> i32 {
    use std::os::unix::ffi::OsStringExt;
    let raw_args: Vec<Vec<u8>> = std::env::args_os()
        .map(|a: OsString| a.into_vec())
        .collect();
    if raw_args.len() >= 2 && raw_args[1] == b"--zd-loader" {
        zd_proot::loader::run_loader(&raw_args);
    }

    let mut rootfs_path: Option<Vec<u8>> = None;
    let mut cwd: Vec<u8> = b"/".to_vec();
    let mut binds: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut opts = zd_proot::tracer::Options {
        fake_root: false,
        kill_on_exit: false,
        link2symlink: false,
    };
    let mut i = 1usize;
    while i < raw_args.len() {
        match raw_args[i].as_slice() {
            b"--kill-on-exit" => {
                opts.kill_on_exit = true;
                i += 1;
            }
            b"--link2symlink" => {
                opts.link2symlink = true;
                i += 1;
            }
            b"-0" | b"--fake-root" => {
                opts.fake_root = true;
                i += 1;
            }
            b"-r" | b"--rootfs" => {
                if i + 1 >= raw_args.len() {
                    eprintln!("zd_proot: -r 缺参数");
                    return 127;
                }
                // 原始字节保存：非 UTF-8 路径不在入口被有损转写
                rootfs_path = Some(raw_args[i + 1].clone());
                i += 2;
            }
            b"-w" => {
                if i + 1 >= raw_args.len() {
                    eprintln!("zd_proot: -w 缺参数");
                    return 127;
                }
                let mut c = raw_args[i + 1].clone();
                if !c.starts_with(b"/") {
                    c.insert(0, b'/');
                }
                cwd = c;
                i += 2;
            }
            b"-b" | b"--bind" => {
                if i + 1 >= raw_args.len() {
                    eprintln!("zd_proot: -b 缺参数");
                    return 127;
                }
                binds.push(split_bind_spec(&raw_args[i + 1]));
                i += 2;
            }
            b"--" => {
                i += 1;
                break;
            }
            s if s.starts_with(b"-") => {
                eprintln!("zd_proot: 未知选项 {}", String::from_utf8_lossy(s));
                return 127;
            }
            _ => break,
        }
    }
    if i >= raw_args.len() {
        eprintln!("zd_proot: 缺少要执行的命令");
        return 127;
    }
    let Some(rootfs) = rootfs_path else {
        eprintln!("zd_proot: 缺少 -r <rootfs>");
        return 127;
    };
    // 宿主路径先按真实文件系统规范化：/proc/<tid>/fd 的 readlink 会解开路径里的软链，
    // 不规范化的话 dirfd 反查会因前缀不一致被误判越界（EXDEV）。
    let rootfs = zd_proot::path::canonicalize_host_bytes(&rootfs);
    let binds: Vec<(Vec<u8>, Vec<u8>)> = binds
        .into_iter()
        .map(|(host, guest)| (zd_proot::path::canonicalize_host_bytes(&host), guest))
        .collect();
    let rootfs = zd_proot::path::Rootfs::new_bytes(&rootfs, &binds);
    let command: Vec<Vec<u8>> = raw_args[i..].to_vec();
    zd_proot::tracer::run(opts, rootfs, &cwd, command)
}

#[cfg(test)]
mod tests {
    use super::split_bind_spec;

    #[test]
    fn bind_spec_splits_absolute_guest() {
        assert_eq!(
            split_bind_spec(b"/data/home:/root"),
            (b"/data/home".to_vec(), b"/root".to_vec())
        );
        assert_eq!(
            split_bind_spec(b"/storage/emulated/0:/storage/emulated/0"),
            (b"/storage/emulated/0".to_vec(), b"/storage/emulated/0".to_vec())
        );
    }

    #[test]
    fn bind_spec_keeps_colon_inside_host_path() {
        assert_eq!(
            split_bind_spec(b"/storage/a:b"),
            (b"/storage/a:b".to_vec(), b"/storage/a:b".to_vec())
        );
        assert_eq!(
            split_bind_spec(b"/storage/a:b:/mnt/x"),
            (b"/storage/a:b".to_vec(), b"/mnt/x".to_vec())
        );
    }

    #[test]
    fn bind_spec_single_path_is_identity() {
        assert_eq!(
            split_bind_spec(b"/dev"),
            (b"/dev".to_vec(), b"/dev".to_vec())
        );
        assert_eq!(
            split_bind_spec(b"/data/\xffdir"),
            (b"/data/\xffdir".to_vec(), b"/data/\xffdir".to_vec())
        );
    }
}