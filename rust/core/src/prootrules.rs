// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! Proot 启动计划纯逻辑（Kotlin `ProotLaunchRules` 的 Rust 对等实现，2026-12 第四轮 Rust 化）。
//! 只做「值进值出」：env 表、argv 拼接、路径/内存上限/会话命令判定；不碰 Android Context 与文件系统。

const MAIN_TMUX_SESSION: &str = "zhengdao";
pub const MEM_LIMIT_MAX_MB: i32 = 1024 * 1024;

pub fn base_args(proot_bin: &str, rootfs: &str, home: &str) -> Vec<String> {
    vec![
        proot_bin.to_string(),
        "--kill-on-exit".to_string(),
        "--link2symlink".to_string(),
        "-r".to_string(),
        rootfs.to_string(),
        "-0".to_string(),
        "-w".to_string(),
        "/root".to_string(),
        "-b".to_string(),
        "/dev".to_string(),
        "-b".to_string(),
        "/proc".to_string(),
        "-b".to_string(),
        "/sys".to_string(),
        "-b".to_string(),
        format!("{home}:/root"),
    ]
}

pub fn shared_storage_bind_args() -> Vec<String> {
    vec![
        "-b".to_string(),
        "/storage/emulated/0:/storage/emulated/0".to_string(),
        "-b".to_string(),
        "/sdcard:/sdcard".to_string(),
    ]
}

pub fn guest_symlink_target_for(host_abs: &str) -> String {
    format!("/sdcard{}", host_abs.strip_prefix("/storage/emulated/0").unwrap_or(host_abs))
}

pub fn workspace_bind_arg(ws_host: &str) -> Vec<String> {
    vec!["-b".to_string(), format!("{ws_host}:/workspace")]
}

pub fn store_root_bind_arg(store_root: &str, guest_root: &str) -> Vec<String> {
    vec!["-b".to_string(), format!("{store_root}:{guest_root}")]
}

pub fn parse_mem_limit_mb(raw: Option<&str>) -> i32 {
    raw.and_then(|s| s.parse::<i32>().ok()).unwrap_or(0)
}

pub fn mem_limit_prefix(mem_limit_mb: i32) -> String {
    if mem_limit_mb > 0 {
        let clamped = mem_limit_mb.min(MEM_LIMIT_MAX_MB) as i64;
        format!("ulimit -v {}; ", clamped * 1024)
    } else {
        String::new()
    }
}

pub fn guest_command_args(tmux_session: &str, mem_prefix: &str, has_tmux: bool) -> Vec<String> {
    if has_tmux {
        if tmux_session == MAIN_TMUX_SESSION {
            vec![
                "/bin/bash".to_string(),
                "-lc".to_string(),
                format!(
                    "{mem_prefix}tmux kill-server 2>/dev/null; exec tmux new-session -A -s {MAIN_TMUX_SESSION}"
                ),
            ]
        } else {
            vec![
                "/bin/bash".to_string(),
                "-lc".to_string(),
                format!("{mem_prefix}exec tmux new-session -A -s '{tmux_session}' /bin/bash -l"),
            ]
        }
    } else {
        vec![
            "/bin/bash".to_string(),
            "-lc".to_string(),
            format!("{mem_prefix}exec /bin/bash -l"),
        ]
    }
}

pub fn shared_storage_allowed(granted: bool, ws_shared: bool) -> bool {
    granted && ws_shared
}

pub fn rootfs_ready(proot_is_file: bool, proot_exec: bool, marker_is_file: bool) -> bool {
    proot_is_file && proot_exec && marker_is_file
}

pub fn tz_name_for(zoneinfo_present: bool) -> &'static str {
    if zoneinfo_present { "Asia/Shanghai" } else { "CST-8" }
}

fn bool_arg(v: Option<&str>) -> bool {
    matches!(v, Some("1") | Some("true"))
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "proot.base_args" => (|| {
            let bin = a.ok_or("prootBinPath 为空")?;
            let rootfs = b.ok_or("rootfsPath 为空")?;
            let home = c.ok_or("homePath 为空")?;
            Ok(base_args(bin, rootfs, home).join("\n"))
        })(),
        "proot.shared_storage_bind_args" => Ok(shared_storage_bind_args().join("\n")),
        "proot.guest_symlink_target" => (|| {
            let p = a.ok_or("hostPath 为空")?;
            Ok(guest_symlink_target_for(p))
        })(),
        "proot.workspace_bind_arg" => (|| {
            let p = a.ok_or("wsHostPath 为空")?;
            Ok(workspace_bind_arg(p).join("\n"))
        })(),
        "proot.store_root_bind_arg" => (|| {
            let root = a.ok_or("storeRootPath 为空")?;
            let guest = b.ok_or("guestRoot 为空")?;
            Ok(store_root_bind_arg(root, guest).join("\n"))
        })(),
        "proot.parse_mem_limit_mb" => Ok(parse_mem_limit_mb(a).to_string()),
        "proot.mem_limit_prefix" => (|| {
            let mb: i32 = a.ok_or("memLimitMb 为空")?.parse().map_err(|_| "memLimitMb 非整数".to_string())?;
            Ok(mem_limit_prefix(mb))
        })(),
        "proot.guest_command_args" => (|| {
            let session = a.ok_or("tmuxSession 为空")?;
            let mem_prefix = b.unwrap_or("");
            let has_tmux = bool_arg(c);
            Ok(guest_command_args(session, mem_prefix, has_tmux).join("\n"))
        })(),
        "proot.shared_storage_allowed" => Ok(if shared_storage_allowed(bool_arg(a), bool_arg(b)) {
            "1".to_string()
        } else {
            "0".to_string()
        }),
        "proot.rootfs_ready" => Ok(if rootfs_ready(bool_arg(a), bool_arg(b), bool_arg(c)) {
            "1".to_string()
        } else {
            "0".to_string()
        }),
        "proot.tz_name" => Ok(tz_name_for(bool_arg(a)).to_string()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_args_match_kotlin_literal() {
        assert_eq!(
            base_args("/bin/zd_proot", "/r", "/h").join("|"),
            "/bin/zd_proot|--kill-on-exit|--link2symlink|-r|/r|-0|-w|/root|-b|/dev|-b|/proc|-b|/sys|-b|/h:/root"
        );
    }

    #[test]
    fn bind_paths_preserve_spaces_and_cjk() {
        assert_eq!(workspace_bind_arg("/storage/emulated/0/工作区 备份"), vec!["-b", "/storage/emulated/0/工作区 备份:/workspace"]);
        assert_eq!(guest_symlink_target_for("/storage/emulated/0/Download/证道"), "/sdcard/Download/证道");
        assert_eq!(guest_symlink_target_for("/storage/emulated/0"), "/sdcard");
        assert_eq!(guest_symlink_target_for("/data/private"), "/sdcard/data/private");
    }

    #[test]
    fn mem_limit_clamps_and_avoids_overflow() {
        assert_eq!(parse_mem_limit_mb(Some("512")), 512);
        assert_eq!(parse_mem_limit_mb(Some("x")), 0);
        assert_eq!(mem_limit_prefix(0), "");
        assert_eq!(mem_limit_prefix(-1), "");
        assert_eq!(mem_limit_prefix(512), "ulimit -v 524288; ");
        assert_eq!(mem_limit_prefix(2_097_152), format!("ulimit -v {}; ", 1_048_576i64 * 1024));
    }

    #[test]
    fn guest_commands_match_kotlin() {
        assert_eq!(
            guest_command_args("zhengdao", "ulimit -v 524288; ", true)[2],
            "ulimit -v 524288; tmux kill-server 2>/dev/null; exec tmux new-session -A -s zhengdao"
        );
        assert_eq!(
            guest_command_args("taiji", "", true)[2],
            "exec tmux new-session -A -s 'taiji' /bin/bash -l"
        );
        assert_eq!(guest_command_args("x", "", false)[2], "exec /bin/bash -l");
    }

    #[test]
    fn boolean_helpers() {
        assert!(shared_storage_allowed(true, true));
        assert!(!shared_storage_allowed(true, false));
        assert!(rootfs_ready(true, true, true));
        assert!(!rootfs_ready(true, true, false));
        assert_eq!(tz_name_for(true), "Asia/Shanghai");
        assert_eq!(tz_name_for(false), "CST-8");
    }
}