// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! guest 系统身份与 `/proc` 白名单：把 hostname、`/proc/sys/kernel/hostname` 和
//! `/proc/meminfo` 收敛为 guest 自己的稳定视图，避免 Agent 工具读到 Android 宿主的
//! 主机名或物理内存后做出错误判断。
//!
//! 物化文件放在 rootfs 私有盘的 `run/zd-proc/`，由 PRoot 精确路径 bind 覆盖
//! `/proc/meminfo` 与 `/proc/sys/kernel/hostname`；`uname(2)` 的 `nodename` 由
//! `zd_proot` 同步改写，三处保持同一个值。

use std::fs;
use std::path::{Path, PathBuf};

/// guest 固定主机名；`ops::proot_env_entries` 与 `zd_proot` 的默认值必须与之一致。
pub const GUEST_HOSTNAME: &str = "zhengdao";
const MIN_MEM_BUDGET_KB: u64 = 512 * 1024;
const MAX_MEM_BUDGET_KB: u64 = 1024 * 1024;
const FALLBACK_HOST_MEM_KB: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestIdentity {
    pub hostname: String,
    pub hostname_file: PathBuf,
    pub meminfo_file: PathBuf,
    pub mem_budget_kb: u64,
}

fn ensure_real_dir(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(md) if md.is_dir() && !md.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(format!("{} 不是真实目录", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(path).map_err(|e| format!("创建 {} 失败: {e}", path.display()))
        }
        Err(e) => Err(format!("读取 {} 失败: {e}", path.display())),
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

fn write_regular_if_changed(path: &Path, content: &str, readonly: bool) -> Result<bool, String> {
    let mut changed = false;
    match fs::symlink_metadata(path) {
        Ok(md) if md.file_type().is_symlink() || !md.is_file() => {
            return Err(format!("{} 不是普通文件", path.display()));
        }
        Ok(_) => {
            if fs::read(path).ok().as_deref() != Some(content.as_bytes()) {
                // 上一次已设成 0444 时需要先恢复写权限。
                set_mode(path, 0o644);
                fs::write(path, content)
                    .map_err(|e| format!("写入 {} 失败: {e}", path.display()))?;
                changed = true;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = path.parent() {
                ensure_real_dir(parent)?;
            }
            fs::write(path, content)
                .map_err(|e| format!("写入 {} 失败: {e}", path.display()))?;
            changed = true;
        }
        Err(e) => return Err(format!("读取 {} 失败: {e}", path.display())),
    }
    if readonly {
        set_mode(path, 0o444);
    }
    Ok(changed)
}

/// 从宿主 `/proc/meminfo` 取物理内存总量，按审计口径构造 guest 可见预算：
/// `host_total / 12`，并夹在 512 MiB..=1 GiB。多个 pane 共用同一份合成文件，
/// 因此每个 pane 看到的是同一份“单会话预算”，不会超过自身额度。
pub fn guest_mem_budget_kb_from_host(host_meminfo: &str) -> u64 {
    let host_kb = host_meminfo
        .lines()
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            if parts.next() == Some("MemTotal:") {
                parts.next()?.parse::<u64>().ok()
            } else {
                None
            }
        })
        .unwrap_or(FALLBACK_HOST_MEM_KB);
    (host_kb / 12).clamp(MIN_MEM_BUDGET_KB, MAX_MEM_BUDGET_KB)
}

fn synthetic_meminfo(budget_kb: u64) -> String {
    let total = budget_kb;
    let available = total * 3 / 4;
    let free = total / 2;
    let cached = available / 4;
    let buffers = available / 16;
    format!(
        "MemTotal:       {total:8} kB\n\
         MemFree:        {free:8} kB\n\
         MemAvailable:   {available:8} kB\n\
         Buffers:        {buffers:8} kB\n\
         Cached:         {cached:8} kB\n\
         SwapCached:            0 kB\n\
         SwapTotal:             0 kB\n\
         SwapFree:              0 kB\n\
         Shmem:                 0 kB\n"
    )
}

/// 准备 guest 身份文件并返回需要追加到 PRoot 参数表的 bind 参数。
/// 返回值形如 `["-b", "<hostfile>:/proc/meminfo", "-b", "<hostfile>:/proc/sys/kernel/hostname"]`。
pub fn prepare_binds(rootfs: &Path) -> Result<(GuestIdentity, Vec<String>), String> {
    let proc_dir = rootfs.join("run/zd-proc");
    let hostname_file = proc_dir.join("hostname");
    let meminfo_file = proc_dir.join("meminfo");
    // 计划生成路径（如 ACP 离线计划测试）可能传入尚未物化的虚拟 rootfs；
    // 此时不落盘、不追加 bind，由真实启动路径负责准备。
    if !rootfs.exists() {
        return Ok((
            GuestIdentity {
                hostname: GUEST_HOSTNAME.to_string(),
                hostname_file,
                meminfo_file,
                mem_budget_kb: MIN_MEM_BUDGET_KB,
            },
            Vec::new(),
        ));
    }
    ensure_real_dir(&proc_dir)?;
    let host_meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mem_budget_kb = guest_mem_budget_kb_from_host(&host_meminfo);

    write_regular_if_changed(&hostname_file, &format!("{GUEST_HOSTNAME}\n"), true)?;
    write_regular_if_changed(&meminfo_file, &synthetic_meminfo(mem_budget_kb), true)?;

    // `/etc/hostname` 与 uname / proc 视图保持一致；旧 rootfs 里可能是 debian 或空。
    let etc_dir = rootfs.join("etc");
    if etc_dir.is_dir() {
        match write_regular_if_changed(
            &etc_dir.join("hostname"),
            &format!("{GUEST_HOSTNAME}\n"),
            false,
        ) {
            Ok(_) => {}
            Err(e) => return Err(format!("同步 /etc/hostname 失败: {e}")),
        }
    }

    let binds = vec![
        "-b".to_string(),
        format!("{}:/proc/meminfo", meminfo_file.to_string_lossy()),
        "-b".to_string(),
        format!(
            "{}:/proc/sys/kernel/hostname",
            hostname_file.to_string_lossy()
        ),
    ];
    Ok((
        GuestIdentity {
            hostname: GUEST_HOSTNAME.to_string(),
            hostname_file,
            meminfo_file,
            mem_budget_kb,
        },
        binds,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem_budget_follows_audit_formula_with_clamps() {
        assert_eq!(guest_mem_budget_kb_from_host("MemTotal:       1000000 kB\n"), MIN_MEM_BUDGET_KB);
        assert_eq!(guest_mem_budget_kb_from_host("MemTotal:      12582912 kB\n"), MAX_MEM_BUDGET_KB);
        assert_eq!(guest_mem_budget_kb_from_host("MemTotal:       8388608 kB\n"), 699_050);
        assert_eq!(guest_mem_budget_kb_from_host(""), FALLBACK_HOST_MEM_KB / 12);
    }

    #[test]
    fn synthetic_meminfo_is_self_consistent() {
        let text = synthetic_meminfo(786_432);
        let get = |name: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(name))
                .and_then(|v| v.split_whitespace().next())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap()
        };
        let total = get("MemTotal:");
        let free = get("MemFree:");
        let avail = get("MemAvailable:");
        let cached = get("Cached:");
        assert_eq!(total, 786_432);
        assert!(free <= avail && avail <= total);
        assert!(cached <= avail);
        assert!(text.contains("SwapTotal:             0 kB"));
    }
}