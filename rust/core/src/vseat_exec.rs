// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! 虚径执行规划桥：把一次性 guest 执行（ACP / ACP 终端 / 软件面板 / AppImage 解包）
//! 统一收口到 `zd_vpath_launch::plan_launch`，生成 `libzd_sv_launch.so` 的启动计划。
//!
//! 本模块只做参数校验、默认路径补齐与 `LaunchPlan` 字段投影；真正的 rootfs 锚点校验、
//! bind 映射、环境变量基线、可执行文件校验全部复用 `zd_vpath_launch` 唯一真源，
//! 不再拼装旧 proot 参数。

use std::path::PathBuf;

use zd_vpath_launch::{plan_launch, LaunchConfig, LaunchRequest};

/// 一次性 guest 执行的启动计划（供 `Command::new(program).args(args)` 使用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VseatPlan {
    /// 宿主机可执行的虚径启动器（`libzd_sv_launch.so`）路径。
    pub program: String,
    /// 完整 argv：`argv[0]` 为启动器路径，随后是 guest program 与 guest args。
    pub args: Vec<String>,
    /// 宿主侧 cwd 锚点（`LaunchPlan.cwd`，位于 rootfs 内，供 `Command::current_dir`）。
    pub cwd: String,
    /// 完整环境变量（含 `ZD_SV_ROOT` / `ZD_SV_BINDS` / `ZD_SV_FAKE_ROOT` 与基线/覆盖）。
    pub env: Vec<(String, String)>,
}

fn reject_nul(label: &str, value: &str) -> Result<(), String> {
    if value.contains('\0') {
        return Err(format!("{label} 不能包含 NUL 字节"));
    }
    Ok(())
}

fn reject_option_nul(label: &str, value: &str) -> Result<(), String> {
    reject_nul(label, value)
}

fn resolve_dir(raw: &str, fallback: PathBuf) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback
    } else {
        PathBuf::from(trimmed)
    }
}

/// 规划一次虚径 guest 执行。
///
/// - `launcher`：`libzd_sv_launch.so` 宿主可执行路径（必填）。
/// - `rootfs` / `home`：guest 根文件系统与 `/root` 宿主目录（必填且须为目录）。
/// - `workspace` / `store_root`：共享工作区与 `/opt/zhengdao` 宿主目录；为空时分别
///   退回 `home/.zhengdao/workspace`、`home/.zhengdao/store`（仅兼容无共享目录的旧调用）。
/// - `shared_storage`：是否已获共享存储授权（同时决定 `ws_shared` 与 `storage_granted`）。
/// - `program` / `args` / `cwd` / `env_overrides`：guest 程序、参数、cwd、环境覆盖。
#[allow(clippy::too_many_arguments)]
pub fn plan_vseat(
    launcher: &str,
    rootfs: &str,
    home: &str,
    workspace: &str,
    store_root: &str,
    shared_storage: bool,
    program: &str,
    args: &[String],
    cwd: &str,
    env_overrides: &[(String, String)],
) -> Result<VseatPlan, String> {
    reject_nul("launcher", launcher)?;
    reject_nul("rootfs", rootfs)?;
    reject_nul("home", home)?;
    reject_option_nul("workspace", workspace)?;
    reject_option_nul("store_root", store_root)?;
    reject_nul("program", program)?;
    reject_nul("cwd", cwd)?;
    if launcher.trim().is_empty() {
        return Err("缺少虚径启动器路径（libzd_sv_launch.so）".to_string());
    }
    if rootfs.trim().is_empty() {
        return Err("rootfs 路径不能为空".to_string());
    }
    if home.trim().is_empty() {
        return Err("home 路径不能为空".to_string());
    }
    if program.trim().is_empty() {
        return Err("guest 程序路径不能为空".to_string());
    }
    if cwd.trim().is_empty() {
        return Err("guest cwd 不能为空".to_string());
    }
    for (i, arg) in args.iter().enumerate() {
        reject_nul(&format!("argv[{i}]"), arg)?;
    }
    for (k, v) in env_overrides {
        if k.is_empty() || k.contains('=') || k.contains('\0') {
            return Err(format!("非法环境变量名：{k:?}"));
        }
        if v.contains('\0') {
            return Err(format!("环境变量 {k} 的值不能包含 NUL 字节"));
        }
    }

    let home_path = PathBuf::from(home.trim());
    if !home_path.is_dir() {
        return Err(format!("home 目录不存在或不是目录：{}", home_path.display()));
    }
    let workspace_path = resolve_dir(workspace, home_path.join(".zhengdao").join("workspace"));
    let store_path = resolve_dir(store_root, home_path.join(".zhengdao").join("store"));

    let mut cfg = LaunchConfig::new(
        PathBuf::from(rootfs.trim()),
        home_path,
        workspace_path,
        store_path,
        PathBuf::from(launcher.trim()),
        PathBuf::new(),
    );
    cfg.fake_root = true;
    cfg.ws_shared = shared_storage;
    cfg.storage_granted = shared_storage;

    let env_pairs: Vec<String> = env_overrides
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let req = LaunchRequest {
        program: program.to_string(),
        args: args.to_vec(),
        cwd: cwd.to_string(),
        env_overrides: env_pairs,
        mem_limit_mb: 0,
        shell_login: false,
    };

    let plan = plan_launch(&cfg, &req).map_err(|e| e.to_string())?;
    let env = plan
        .env
        .iter()
        .map(|kv| match kv.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (kv.clone(), String::new()),
        })
        .collect::<Vec<_>>();

    Ok(VseatPlan {
        program: plan.cmd,
        args: plan.args,
        cwd: plan.cwd,
        env,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn fixture(tag: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!(
            "zd_vseat_exec_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&base);
        let rootfs = base.join("rootfs");
        let home = base.join("home");
        let workspace = base.join("workspace");
        let store = base.join("store");
        fs::create_dir_all(rootfs.join("usr").join("bin")).unwrap();
        fs::create_dir_all(rootfs.join("root")).unwrap();
        fs::create_dir_all(home.join("bin")).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        fs::create_dir_all(&store).unwrap();
        let launcher = base.join("libzd_sv_launch.so");
        fs::write(&launcher, b"fake launcher").unwrap();
        let mut perm = fs::metadata(&launcher).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&launcher, perm).unwrap();
        let guest_bin = home.join("bin").join("demo");
        fs::write(&guest_bin, b"fake guest").unwrap();
        let mut perm = fs::metadata(&guest_bin).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&guest_bin, perm).unwrap();
        (base, rootfs, home, workspace, store)
    }

    #[test]
    fn plan_vseat_uses_launcher_and_virtual_path_env() {
        let (base, rootfs, home, workspace, store) = fixture("ok");
        let launcher = base.join("libzd_sv_launch.so");
        let plan = plan_vseat(
            launcher.to_str().unwrap(),
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            workspace.to_str().unwrap(),
            store.to_str().unwrap(),
            false,
            "/root/bin/demo",
            &["--probe".to_string(), "中文".to_string()],
            "/root",
            &[("TERM".to_string(), "dumb".to_string())],
        )
        .expect("plan should succeed");
        assert_eq!(plan.program, launcher.canonicalize().unwrap().to_string_lossy());
        assert_eq!(plan.args[0], plan.program);
        assert_eq!(plan.args[1], "/root/bin/demo");
        assert_eq!(plan.args[2], "--probe");
        assert_eq!(plan.args[3], "中文");
        assert!(plan.cwd.starts_with(&rootfs.canonicalize().unwrap().to_string_lossy().to_string()));
        let env = plan.env.into_iter().collect::<std::collections::HashMap<_, _>>();
        assert_eq!(env.get("ZD_SV_ROOT").map(String::as_str), Some(rootfs.canonicalize().unwrap().to_string_lossy().as_ref()));
        assert_eq!(env.get("ZD_SV_FAKE_ROOT").map(String::as_str), Some("1"));
        assert_eq!(env.get("TERM").map(String::as_str), Some("dumb"));
        assert!(env.get("ZD_SV_BINDS").map(|v| v.contains("/root") && v.contains(&store.canonicalize().unwrap().to_string_lossy().to_string())).unwrap_or(false));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn plan_vseat_rejects_missing_launcher_or_bad_cwd() {
        let (base, rootfs, home, workspace, store) = fixture("bad");
        let err = plan_vseat(
            "",
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            workspace.to_str().unwrap(),
            store.to_str().unwrap(),
            false,
            "/root/bin/demo",
            &[],
            "/root",
            &[],
        )
        .unwrap_err();
        assert!(err.contains("缺少虚径启动器"), "{err}");
        let launcher = base.join("libzd_sv_launch.so");
        let err = plan_vseat(
            launcher.to_str().unwrap(),
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            workspace.to_str().unwrap(),
            store.to_str().unwrap(),
            false,
            "/root/bin/demo",
            &[],
            "/../etc",
            &[],
        )
        .unwrap_err();
        assert!(err.contains("cwd") || err.contains(".."), "{err}");
        let _ = fs::remove_dir_all(&base);
    }
}
