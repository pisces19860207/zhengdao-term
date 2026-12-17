// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! zd_proot 可执行入口（同时充当 tracer 与用户态 loader 两个角色）。
//!
//! 用法（兼容本项目 ProotLaunchRules.baseArgs 的参数子集）：
//! `zd_proot [--kill-on-exit] [--link2symlink] [-0] [-r rootfs] [-w guest_cwd] [-b host[:guest]]... <cmd> [args...]`
//!
//! 内部 loader 模式（由 tracer 重写 execve 后调用）：
//! `zd_proot --zd-loader <host_exe> <host_interp_or_-> <fake_root> <guest_exe_path> <argv0>...`

use std::ffi::OsString;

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

    let mut rootfs_path: Option<String> = None;
    let mut cwd = "/".to_string();
    let mut binds: Vec<(String, String)> = Vec::new();
    let mut opts = zd_proot::tracer::Options {
        fake_root: false,
        kill_on_exit: false,
        link2symlink: false,
    };
    let mut i = 1usize;
    while i < raw_args.len() {
        let a = String::from_utf8_lossy(&raw_args[i]).into_owned();
        match a.as_str() {
            "--kill-on-exit" => {
                opts.kill_on_exit = true;
                i += 1;
            }
            "--link2symlink" => {
                opts.link2symlink = true;
                i += 1;
            }
            "-0" | "--fake-root" => {
                opts.fake_root = true;
                i += 1;
            }
            "-r" | "--rootfs" => {
                if i + 1 >= raw_args.len() {
                    eprintln!("zd_proot: -r 缺参数");
                    return 127;
                }
                rootfs_path = Some(String::from_utf8_lossy(&raw_args[i + 1]).into_owned());
                i += 2;
            }
            "-w" => {
                if i + 1 >= raw_args.len() {
                    eprintln!("zd_proot: -w 缺参数");
                    return 127;
                }
                cwd = String::from_utf8_lossy(&raw_args[i + 1]).into_owned();
                if !cwd.starts_with('/') {
                    cwd = format!("/{cwd}");
                }
                i += 2;
            }
            "-b" | "--bind" => {
                if i + 1 >= raw_args.len() {
                    eprintln!("zd_proot: -b 缺参数");
                    return 127;
                }
                let spec = String::from_utf8_lossy(&raw_args[i + 1]).into_owned();
                let parts: Vec<&str> = spec.split(':').collect();
                let host = parts[0].to_string();
                let guest = if parts.len() >= 2 && !parts[1].is_empty() {
                    parts[1].to_string()
                } else {
                    host.clone()
                };
                binds.push((host, guest));
                i += 2;
            }
            "--" => {
                i += 1;
                break;
            }
            s if s.starts_with('-') => {
                eprintln!("zd_proot: 未知选项 {s}");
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
    let rootfs = zd_proot::path::Rootfs::new(&rootfs, &binds);
    let command: Vec<Vec<u8>> = raw_args[i..].to_vec();
    zd_proot::tracer::run(opts, rootfs, &cwd, command)
}
