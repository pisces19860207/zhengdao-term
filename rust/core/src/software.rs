// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! P2 软件页的 Rust 纯逻辑：解析 dpkg 状态、基线/自动安装口径、筛选与 apt 命令规划。
//!
//! Kotlin 只负责把本模块返回的行渲染成卡片，以及把 `software.plan` 返回的 argv 交给
//! `GuestExec` 执行；判定/过滤/命令拼装全部在这里，避免 Kotlin/Rust 双实现漂移。

use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub size_kb: u64,
    pub section: String,
    pub priority: String,
    pub essential: bool,
    pub base: bool,
    pub auto: bool,
    pub desc: String,
}

impl Package {
    /// 是否像 Windows「已安装的应用」一样对用户可见：排除基线、自动依赖、X11/lib*、-dev 等。
    pub fn user_installed(&self) -> bool {
        let key = base_key(&self.name);
        if self.base || self.auto || self.essential {
            return false;
        }
        if matches!(self.priority.as_str(), "required" | "important" | "standard") {
            return false;
        }
        let section = self.section.to_ascii_lowercase();
        if section.starts_with("libs") || section.starts_with("x11") || section.starts_with("oldlibs") {
            return false;
        }
        let lname = key.to_ascii_lowercase();
        if lname.starts_with("lib") || lname.starts_with("x11") || lname.starts_with("xfonts") {
            return false;
        }
        if lname.ends_with("-dev") || lname.ends_with("-dbgsym") || lname.ends_with("-dbg") {
            return false;
        }
        true
    }
}

fn base_key(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

fn clean_one_line(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\t' | '\r' | '\n' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// 解析 `/var/lib/dpkg/status`（只保留 Status 为 installed 的包）。
pub fn parse_dpkg_status(text: &str) -> Vec<Package> {
    let mut out = Vec::new();
    let mut pkg = Package {
        name: String::new(),
        version: String::new(),
        size_kb: 0,
        section: String::new(),
        priority: String::new(),
        essential: false,
        base: false,
        auto: false,
        desc: String::new(),
    };
    let mut installed = false;
    let mut in_desc = false;
    let mut has_any = false;
    let flush = |pkg: &mut Package, installed: bool, out: &mut Vec<Package>| {
        if installed && !pkg.name.is_empty() && !pkg.version.is_empty() {
            out.push(pkg.clone());
        }
        *pkg = Package {
            name: String::new(),
            version: String::new(),
            size_kb: 0,
            section: String::new(),
            priority: String::new(),
            essential: false,
            base: false,
            auto: false,
            desc: String::new(),
        };
    };
    for raw in text.lines() {
        if raw.trim().is_empty() {
            flush(&mut pkg, installed, &mut out);
            installed = false;
            in_desc = false;
            has_any = false;
            continue;
        }
        has_any = true;
        if raw.starts_with(' ') || raw.starts_with('\t') {
            if in_desc && pkg.desc.is_empty() {
                pkg.desc = clean_one_line(raw);
            }
            continue;
        }
        in_desc = false;
        let Some((key, value)) = raw.split_once(':') else { continue };
        let value = value.trim();
        match key {
            "Package" => pkg.name = clean_one_line(value),
            "Version" => pkg.version = clean_one_line(value),
            "Status" => installed = value.split_whitespace().last() == Some("installed"),
            "Installed-Size" => pkg.size_kb = value.parse::<u64>().unwrap_or(0),
            "Section" => pkg.section = clean_one_line(value),
            "Priority" => pkg.priority = clean_one_line(value).to_ascii_lowercase(),
            "Essential" => pkg.essential = value.eq_ignore_ascii_case("yes"),
            "Description" => {
                in_desc = true;
                pkg.desc = clean_one_line(value);
            }
            _ => {}
        }
    }
    if has_any {
        flush(&mut pkg, installed, &mut out);
    }
    out
}

pub fn parse_base_packages(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| base_key(l).to_string())
        .collect()
}

/// 解析 `/var/lib/apt/extended_states`，返回 Auto-Installed: 1 的包名集合。
pub fn parse_auto_installed(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut pkg: Option<String> = None;
    let mut auto = false;
    let mut flush = |pkg: &mut Option<String>, auto: &mut bool, out: &mut Vec<String>| {
        if *auto {
            if let Some(p) = pkg.take() {
                out.push(base_key(&p).to_string());
            }
        }
        *pkg = None;
        *auto = false;
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            flush(&mut pkg, &mut auto, &mut out);
        } else if let Some(v) = line.strip_prefix("Package:") {
            pkg = Some(clean_one_line(v));
        } else if let Some(v) = line.strip_prefix("Auto-Installed:") {
            auto = v.trim() == "1";
        }
    }
    flush(&mut pkg, &mut auto, &mut out);
    out
}

fn apply_baselines(packages: &mut [Package], base: &[String], auto: &[String]) {
    use std::collections::HashSet;
    let base_set: HashSet<&str> = base.iter().map(|s| s.as_str()).collect();
    let auto_set: HashSet<&str> = auto.iter().map(|s| s.as_str()).collect();
    for p in packages.iter_mut() {
        let key = base_key(&p.name);
        p.base = base_set.contains(key);
        p.auto = auto_set.contains(key);
    }
}

/// 软件页主查询：返回 TSV 行（无表头，字段内已清掉制表符/换行）：
/// `name version size_kb section priority essential base user description`
pub fn list_installed(rootfs: &Path, include_system: bool, query: &str) -> Result<String, String> {
    let status_path = rootfs.join("var/lib/dpkg/status");
    let status = fs::read_to_string(&status_path).map_err(|e| format!("读取 dpkg 状态失败: {e}"))?;
    let base = fs::read_to_string(rootfs.join("var/lib/zhengdao/base-packages"))
        .map(|s| parse_base_packages(&s))
        .unwrap_or_default();
    let auto = fs::read_to_string(rootfs.join("var/lib/apt/extended_states"))
        .map(|s| parse_auto_installed(&s))
        .unwrap_or_default();
    let mut packages = parse_dpkg_status(&status);
    apply_baselines(&mut packages, &base, &auto);
    let q = query.trim().to_lowercase();
    let mut rows: Vec<Package> = packages
        .into_iter()
        .filter(|p| include_system || p.user_installed())
        .filter(|p| {
            if q.is_empty() {
                true
            } else {
                p.name.to_lowercase().contains(&q)
                    || p.desc.to_lowercase().contains(&q)
                    || p.version.to_lowercase().contains(&q)
            }
        })
        .collect();
    rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.name.cmp(&b.name)));
    let mut out = String::new();
    for p in rows {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            clean_one_line(&p.name),
            clean_one_line(&p.version),
            p.size_kb,
            clean_one_line(&p.section),
            clean_one_line(&p.priority),
            if p.essential { 1 } else { 0 },
            if p.base { 1 } else { 0 },
            if p.user_installed() { 1 } else { 0 },
            clean_one_line(&p.desc),
        ));
    }
    Ok(out)
}

fn validate_pkg_name(pkg: &str) -> Result<(), String> {
    if pkg.is_empty() || pkg.len() > 128 || pkg.starts_with('-') {
        return Err("软件包名非法".to_string());
    }
    let mut chars = pkg.chars();
    let Some(first) = chars.next() else { return Err("软件包名非法".to_string()) };
    if !first.is_ascii_alphanumeric() {
        return Err("软件包名非法".to_string());
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '_' | '-' | ':')) {
        return Err("软件包名含非法字符".to_string());
    }
    Ok(())
}

/// 查询已安装 apt 包的 dpkg 版本；未安装返回空串（与调用失败区分）。
pub fn installed_version(rootfs: &Path, pkg: &str) -> Result<String, String> {
    let pkg = pkg.trim();
    validate_pkg_name(pkg)?;
    let status_path = rootfs.join("var/lib/dpkg/status");
    let status = fs::read_to_string(&status_path).map_err(|e| format!("读取 dpkg 状态失败: {e}"))?;
    let key = base_key(pkg);
    let packages = parse_dpkg_status(&status);
    if let Some(p) = packages.iter().find(|p| p.name == pkg) {
        return Ok(p.version.clone());
    }
    if let Some(p) = packages.iter().find(|p| base_key(&p.name) == key) {
        return Ok(p.version.clone());
    }
    Ok(String::new())
}

/// 生成管理面板可执行的 guest argv（每行一个参数；第一行是绝对路径程序）。
/// action: install / uninstall / update / update_lists / search / repair
pub fn plan_action(rootfs: &Path, action: &str, arg: &str) -> Result<Vec<String>, String> {
    let s = |x: &str| x.to_string();
    match action {
        // 中断/超时后的 dpkg 未完成配置恢复；由 guestexec 白名单限定唯一参数形态。
        "repair" => Ok(vec![
            s("/usr/bin/dpkg"), s("--configure"), s("-a"),
        ]),
        // PRoot 下 apt 无法把沙箱用户切到 _apt（setgroups 失败），显式指定 root 沙箱用户。
        // 该参数由 guestexec 校验白名单，拒绝其它任何 -o 配置注入。
        "update_lists" => Ok(vec![
            s("/usr/bin/apt-get"), s("-o"), s("APT::Sandbox::User=root"), s("update"),
        ]),
        "search" => {
            let keyword = arg.trim();
            if keyword.is_empty() || keyword.len() > 128 || keyword.starts_with('-') {
                return Err("搜索关键词非法".to_string());
            }
            if keyword.chars().any(|c| c.is_control()) {
                return Err("搜索关键词含控制字符".to_string());
            }
            let mut argv = vec![s("/usr/bin/apt-cache"), s("search")];
            argv.push(keyword.to_string());
            Ok(argv)
        }
        "install" => {
            let pkg = arg.trim();
            validate_pkg_name(pkg)?;
            Ok(vec![
                s("/usr/bin/apt-get"),
                s("-o"),
                s("APT::Sandbox::User=root"),
                s("install"),
                s("-y"),
                s("--no-install-recommends"),
                pkg.to_string(),
            ])
        }
        "uninstall" | "update" => {
            let pkg = arg.trim();
            validate_pkg_name(pkg)?;
            let status = fs::read_to_string(rootfs.join("var/lib/dpkg/status"))
                .map_err(|e| format!("读取 dpkg 状态失败: {e}"))?;
            let mut packages = parse_dpkg_status(&status);
            let base = fs::read_to_string(rootfs.join("var/lib/zhengdao/base-packages"))
                .map(|s| parse_base_packages(&s))
                .unwrap_or_default();
            let auto = fs::read_to_string(rootfs.join("var/lib/apt/extended_states"))
                .map(|s| parse_auto_installed(&s))
                .unwrap_or_default();
            apply_baselines(&mut packages, &base, &auto);
            let key = base_key(pkg);
            let Some(found) = packages.iter().find(|p| base_key(&p.name) == key || p.name == pkg) else {
                return Err(format!("未安装软件包：{pkg}"));
            };
            if action == "uninstall" && found.base {
                return Err("该软件属于系统基线，已锁定禁止卸载".to_string());
            }
            if action == "uninstall" {
                Ok(vec![
                    s("/usr/bin/apt-get"), s("-o"), s("APT::Sandbox::User=root"),
                    s("purge"), s("-y"), found.name.clone(),
                ])
            } else {
                Ok(vec![
                    s("/usr/bin/apt-get"), s("-o"), s("APT::Sandbox::User=root"),
                    s("install"),
                    s("-y"),
                    s("--only-upgrade"),
                    found.name.clone(),
                ])
            }
        }
        _ => Err(format!("不支持的软件操作：{action}")),
    }
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    match op {
        "software.list" => Some((|| {
            let rootfs = a.filter(|s| !s.is_empty()).ok_or("rootfs 为空")?;
            let include_system = matches!(b, Some("1" | "true"));
            let query = c.unwrap_or("");
            list_installed(Path::new(rootfs), include_system, query)
        })()),
        "software.plan" => Some((|| {
            let rootfs = a.filter(|s| !s.is_empty()).ok_or("rootfs 为空")?;
            let action = b.filter(|s| !s.is_empty()).ok_or("action 为空")?;
            let arg = c.unwrap_or("");
            let argv = plan_action(Path::new(rootfs), action, arg)?;
            if argv.iter().any(|x| x.contains('\n') || x.contains('\0')) {
                return Err("参数非法".to_string());
            }
            Ok(argv.join("\n"))
        })()),
        "software.installed_version" => Some((|| {
            let rootfs = a.filter(|s| !s.is_empty()).ok_or("rootfs 为空")?;
            let pkg = b.filter(|s| !s.is_empty()).ok_or("软件包为空")?;
            installed_version(Path::new(rootfs), pkg)
        })()),
        "software.ensure_apt_repo" => Some((|| {
            let rootfs = a.filter(|s| !s.is_empty()).ok_or("rootfs 为空")?;
            let pkg = b.filter(|s| !s.is_empty()).ok_or("软件包为空")?;
            crate::aptrepo::ensure_agent_repo(Path::new(rootfs), pkg, c.filter(|s| !s.is_empty()))
        })()),
        "software.remove_apt_repo" => Some((|| {
            let rootfs = a.filter(|s| !s.is_empty()).ok_or("rootfs 为空")?;
            let pkg = b.filter(|s| !s.is_empty()).ok_or("软件包为空")?;
            crate::aptrepo::remove_agent_repo(Path::new(rootfs), pkg)
        })()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const STATUS: &str = "Package: base-files\nStatus: install ok installed\nPriority: required\nSection: admin\nInstalled-Size: 350\nVersion: 13.8\nDescription: Debian base system miscellaneous files\n long line\n\n\
Package: ripgrep\nStatus: install ok installed\nPriority: optional\nSection: utils\nInstalled-Size: 5200\nVersion: 14.1.1\nDescription: line-oriented search tool\n\n\
Package: libssl3\nStatus: install ok installed\nPriority: optional\nSection: libs\nInstalled-Size: 7000\nVersion: 3.5\nDescription: secure communication\n\n\
Package: nodejs\nStatus: deinstall ok config-files\nPriority: optional\nSection: web\nInstalled-Size: 1\nVersion: 22\nDescription: removed\n";

    fn tmp(name: &str) -> std::path::PathBuf {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("zd_sw_{name}_{n}"));
        fs::create_dir_all(p.join("var/lib/dpkg")).unwrap();
        fs::create_dir_all(p.join("var/lib/zhengdao")).unwrap();
        fs::create_dir_all(p.join("var/lib/apt")).unwrap();
        p
    }

    #[test]
    fn parses_installed_and_hides_system_by_default() {
        let root = tmp("list");
        fs::write(root.join("var/lib/dpkg/status"), STATUS).unwrap();
        fs::write(root.join("var/lib/zhengdao/base-packages"), "base-files\n").unwrap();
        fs::write(root.join("var/lib/apt/extended_states"), "Package: libssl3\nAuto-Installed: 1\n").unwrap();
        let user = list_installed(&root, false, "").unwrap();
        assert!(user.contains("ripgrep\t14.1.1\t5200"));
        assert!(!user.contains("base-files"));
        assert!(!user.contains("libssl3"));
        assert!(!user.contains("nodejs"));
        let all = list_installed(&root, true, "rip").unwrap();
        assert!(all.contains("ripgrep"));
        assert!(!all.contains("base-files"));
        #[cfg(not(windows))]
    let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plans_apt_actions_and_locks_base_uninstall() {
        let root = tmp("plan");
        fs::write(root.join("var/lib/dpkg/status"), STATUS).unwrap();
        fs::write(root.join("var/lib/zhengdao/base-packages"), "base-files\n").unwrap();
        let argv = plan_action(&root, "install", "jq").unwrap();
        assert_eq!(argv[0], "/usr/bin/apt-get");
        assert!(argv.contains(&"APT::Sandbox::User=root".to_string()));
        assert!(argv.contains(&"jq".to_string()));
        let argv = plan_action(&root, "update", "ripgrep").unwrap();
        assert!(argv.contains(&"--only-upgrade".to_string()));
        assert!(plan_action(&root, "uninstall", "base-files").is_err());
        assert!(plan_action(&root, "uninstall", "ripgrep").is_ok());
        assert!(plan_action(&root, "install", "--option").is_err());
        assert!(plan_action(&root, "install", "a;rm").is_err());
        let repair = plan_action(&root, "repair", "").unwrap();
        assert_eq!(repair, ["/usr/bin/dpkg", "--configure", "-a"]);
    }

    #[test]
    fn installed_version_reads_only_installed_packages() {
        let root = tmp("ver");
        fs::write(root.join("var/lib/dpkg/status"), STATUS).unwrap();
        assert_eq!(installed_version(&root, "ripgrep").unwrap(), "14.1.1");
        assert_eq!(installed_version(&root, "claude-code").unwrap(), "");
        assert_eq!(installed_version(&root, "nodejs").unwrap(), "");
        assert!(installed_version(&root, "--help").is_err());
        #[cfg(not(windows))]
    let _ = fs::remove_dir_all(&root);
    }
}