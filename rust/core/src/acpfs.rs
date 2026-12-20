// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! ACP 客户端文件能力与 guest 路径解析（第一方 Rust 纯逻辑）。
//!
//! 关键约束：
//! - 路径解析按 proot guest 语义逐段跟随软链（软链目标中的绝对路径从 guest `/` 解析），
//!   因此 rootfs 内 `/bin -> usr/bin`、`/etc/alternatives/...` 这类 guest 软链不会误判成宿主逃逸；
//! - 只有 `/root`、`/workspace`、`/opt/zhengdao`、共享存储开启时的 `/sdcard` 与
//!   `/storage/emulated/0`（含 `/storage/self/primary`）这些 proot bind 视图可映射到对应宿主目录，
//!   其余路径落在 rootfs 内；
//! - `..` 一律拒绝；软链逃逸到未授权区（如共享存储关闭时的 `/sdcard`）即失败；
//! - `/dev`、`/proc`、`/sys` 属于运行时虚拟文件系统，不通过 fs/terminal 文本能力直接读写。

use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(unix)]
use std::ffi::CString;
#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::io::Read;
#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;

pub const MAX_FS_READ_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_FS_WRITE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_GUEST_PATH_BYTES: usize = 1024;
pub const MAX_SYMLINK_HOPS: usize = 40;

#[derive(Debug, Clone, Default)]
pub struct GuestEnv {
    pub rootfs: PathBuf,
    pub home: PathBuf,
    pub workspace: Option<PathBuf>,
    pub store_root: Option<PathBuf>,
    pub shared_storage: bool,
}

impl GuestEnv {
    pub fn new(
        rootfs: &str,
        home: &str,
        workspace: Option<&str>,
        store_root: Option<&str>,
        shared_storage: bool,
    ) -> Self {
        fn canon(p: &str) -> PathBuf {
            let pb = PathBuf::from(p);
            fs::canonicalize(&pb).unwrap_or(pb)
        }
        Self {
            rootfs: canon(rootfs),
            home: canon(home),
            workspace: workspace
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(canon),
            store_root: store_root
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(canon),
            shared_storage,
        }
    }

    pub fn shared_host_root(&self) -> PathBuf {
        PathBuf::from("/storage/emulated/0")
    }
}

pub fn split_guest_path(path: &str) -> Result<Vec<String>, String> {
    if path.is_empty() || path.len() > MAX_GUEST_PATH_BYTES {
        return Err("guest 路径为空或过长".into());
    }
    if path.contains('\0') {
        return Err("guest 路径包含 NUL".into());
    }
    if !path.starts_with('/') {
        return Err("必须使用 guest 绝对路径".into());
    }
    let mut parts = Vec::new();
    for seg in path.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err("路径不允许包含 ..".into());
        }
        if seg.chars().any(|c| (c as u32) < 0x20 || c == '\u{7f}') {
            return Err("路径包含控制字符".into());
        }
        parts.push(seg.to_string());
    }
    Ok(parts)
}

fn is_prefix(stack: &[String], prefix: &[&str]) -> bool {
    stack.len() >= prefix.len() && prefix.iter().enumerate().all(|(i, p)| stack[i] == *p)
}

fn join_base(base: &Path, rest: &[String]) -> PathBuf {
    let mut out = base.to_path_buf();
    for seg in rest {
        out.push(seg);
    }
    out
}

fn base_for_stack(env: &GuestEnv, stack: &[String]) -> Result<PathBuf, String> {
    if is_prefix(stack, &["dev"]) || is_prefix(stack, &["proc"]) || is_prefix(stack, &["sys"]) {
        return Err("不允许访问 /dev、/proc、/sys 虚拟文件系统".into());
    }
    if is_prefix(stack, &["root"]) {
        return Ok(env.home.clone());
    }
    if is_prefix(stack, &["workspace"]) {
        return env
            .workspace
            .clone()
            .ok_or_else(|| "未挂载 /workspace".to_string());
    }
    if is_prefix(stack, &["opt", "zhengdao"]) {
        return env
            .store_root
            .clone()
            .ok_or_else(|| "未挂载 /opt/zhengdao".to_string());
    }
    if is_prefix(stack, &["sdcard"]) {
        if !env.shared_storage {
            return Err("共享存储未授权或未开启，/sdcard 不可访问".into());
        }
        return Ok(env.shared_host_root());
    }
    if is_prefix(stack, &["storage", "emulated", "0"]) {
        if !env.shared_storage {
            return Err("共享存储未授权或未开启，/storage/emulated/0 不可访问".into());
        }
        return Ok(env.shared_host_root());
    }
    if is_prefix(stack, &["storage", "self", "primary"]) {
        if !env.shared_storage {
            return Err("共享存储未授权或未开启，/storage/self/primary 不可访问".into());
        }
        return Ok(env.shared_host_root());
    }
    Ok(env.rootfs.clone())
}

fn stack_to_host(env: &GuestEnv, stack: &[String]) -> Result<PathBuf, String> {
    let base = base_for_stack(env, stack)?;
    let rest: &[String] = if is_prefix(stack, &["root"]) {
        &stack[1..]
    } else if is_prefix(stack, &["workspace"]) {
        &stack[1..]
    } else if is_prefix(stack, &["opt", "zhengdao"]) {
        &stack[2..]
    } else if is_prefix(stack, &["sdcard"]) {
        &stack[1..]
    } else if is_prefix(stack, &["storage", "emulated", "0"])
        || is_prefix(stack, &["storage", "self", "primary"])
    {
        &stack[3..]
    } else {
        stack
    };
    Ok(join_base(&base, rest))
}

fn host_to_guest_prefix(env: &GuestEnv, stack: &[String]) -> &'static str {
    if is_prefix(stack, &["root"]) {
        "/root"
    } else if is_prefix(stack, &["workspace"]) {
        "/workspace"
    } else if is_prefix(stack, &["opt", "zhengdao"]) {
        "/opt/zhengdao"
    } else if is_prefix(stack, &["sdcard"]) {
        "/sdcard"
    } else if is_prefix(stack, &["storage", "emulated", "0"]) {
        "/storage/emulated/0"
    } else if is_prefix(stack, &["storage", "self", "primary"]) {
        "/storage/self/primary"
    } else {
        ""
    }
}

/// 逐段按 guest 语义解析路径并跟随软链；返回 `(规范化 guest 路径, 宿主路径)`。
pub fn resolve_guest_host(env: &GuestEnv, guest_path: &str) -> Result<(String, PathBuf), String> {
    let parts = split_guest_path(guest_path)?;
    let mut pending: VecDeque<String> = parts.into();
    let mut stack: Vec<String> = Vec::new();
    let mut links = 0usize;

    while let Some(seg) = pending.pop_front() {
        if seg == ".." {
            stack.pop();
            continue;
        }
        if seg == "." || seg.is_empty() {
            continue;
        }
        stack.push(seg);
        let host = stack_to_host(env, &stack)?;
        let md = match fs::symlink_metadata(&host) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if md.file_type().is_symlink() {
            if links >= MAX_SYMLINK_HOPS {
                return Err("符号链接层级过深".into());
            }
            links += 1;
            let target = fs::read_link(&host).map_err(|e| format!("读取符号链接失败：{e}"))?;
            let target_str = target
                .to_str()
                .ok_or_else(|| "符号链接目标不是 UTF-8".to_string())?;
            stack.pop();
            if target_str.starts_with('/') {
                stack.clear();
            }
            let mut target_parts: Vec<String> = Vec::new();
            for p in target_str.split('/') {
                if p.is_empty() || p == "." {
                    continue;
                }
                target_parts.push(p.to_string());
            }
            for p in target_parts.into_iter().rev() {
                pending.push_front(p);
            }
        }
    }

    let host = stack_to_host(env, &stack)?;
    let base = base_for_stack(env, &stack)?;
    if !host.starts_with(&base) && host != base {
        return Err("路径逃出允许的 guest 视图".into());
    }
    let guest_norm = if stack.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", stack.join("/"))
    };
    Ok((guest_norm, host))
}

pub fn guest_file_exists(env: &GuestEnv, guest_path: &str) -> bool {
    match resolve_guest_host(env, guest_path) {
        Ok((_, host)) => match fs::symlink_metadata(&host) {
            Ok(md) => md.is_file() || md.file_type().is_symlink(),
            Err(_) => false,
        },
        Err(_) => false,
    }
}

pub fn guest_is_dir(env: &GuestEnv, guest_path: &str) -> bool {
    match resolve_guest_host(env, guest_path) {
        Ok((_, host)) => fs::metadata(&host).map(|m| m.is_dir()).unwrap_or(false),
        Err(_) => false,
    }
}

/// 把宿主路径按 guest 视图反推为 guest 路径（用于工具输出/位置展示与命令展示）。
pub fn host_to_guest(env: &GuestEnv, host: &Path) -> Option<String> {
    let canon = fs::canonicalize(host).unwrap_or_else(|_| host.to_path_buf());
    let pairs: [(Option<&PathBuf>, &str); 3] = [
        (Some(&env.home), "/root"),
        (env.workspace.as_ref(), "/workspace"),
        (env.store_root.as_ref(), "/opt/zhengdao"),
    ];
    for (base, guest) in pairs {
        if let Some(base) = base {
            if let Ok(rest) = canon.strip_prefix(base) {
                let rel = rest.to_string_lossy().replace('\\', "/");
                return Some(if rel.is_empty() {
                    guest.to_string()
                } else {
                    format!("{guest}/{rel}")
                });
            }
        }
    }
    if env.shared_storage {
        if let Ok(rest) = canon.strip_prefix("/storage/emulated/0") {
            let rel = rest.to_string_lossy().replace('\\', "/");
            return Some(if rel.is_empty() {
                "/sdcard".to_string()
            } else {
                format!("/sdcard/{rel}")
            });
        }
    }
    if let Ok(rest) = canon.strip_prefix(&env.rootfs) {
        let rel = rest.to_string_lossy().replace('\\', "/");
        return Some(if rel.is_empty() {
            "/".to_string()
        } else {
            format!("/{rel}")
        });
    }
    let _ = host_to_guest_prefix(env, &[]);
    None
}

#[cfg(unix)]
mod fdwalk {
    use super::*;
    use std::os::fd::BorrowedFd;

    #[derive(Clone, Copy)]
    enum View {
        Rootfs,
        Home,
        Workspace,
        Store,
        Shared,
    }

    fn exact_view(stack: &[String]) -> Option<View> {
        if stack == ["root"] {
            Some(View::Home)
        } else if stack == ["workspace"] {
            Some(View::Workspace)
        } else if stack == ["opt", "zhengdao"] {
            Some(View::Store)
        } else if stack == ["sdcard"]
            || stack == ["storage", "emulated", "0"]
            || stack == ["storage", "self", "primary"]
        {
            Some(View::Shared)
        } else {
            None
        }
    }

    fn open_path_dir(path: &Path, what: &str) -> Result<OwnedFd, String> {
        let c = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| format!("{what} 路径包含 NUL"))?;
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
        let fd = unsafe {
            libc::open(
                c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(format!("{what} 不可访问：{}", std::io::Error::last_os_error()));
        }
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    fn open_view(env: &GuestEnv, v: View) -> Result<OwnedFd, String> {
        match v {
            View::Rootfs => open_path_dir(&env.rootfs, "rootfs"),
            View::Home => open_path_dir(&env.home, "/root"),
            View::Workspace => env
                .workspace
                .as_ref()
                .ok_or_else(|| "未挂载 /workspace".to_string())
                .and_then(|p| open_path_dir(p, "/workspace")),
            View::Store => env
                .store_root
                .as_ref()
                .ok_or_else(|| "未挂载 /opt/zhengdao".to_string())
                .and_then(|p| open_path_dir(p, "/opt/zhengdao")),
            View::Shared => {
                if !env.shared_storage {
                    return Err("共享存储未授权或未开启".into());
                }
                open_path_dir(&env.shared_host_root(), "共享存储")
            }
        }
    }

    fn ensure_root(env: &GuestEnv, fd_stack: &mut Vec<OwnedFd>) -> Result<(), String> {
        if fd_stack.is_empty() {
            fd_stack.push(open_path_dir(&env.rootfs, "rootfs")?);
        }
        Ok(())
    }

    fn check_virtual(stack: &[String]) -> Result<(), String> {
        if is_prefix(stack, &["dev"]) || is_prefix(stack, &["proc"]) || is_prefix(stack, &["sys"]) {
            return Err("不允许访问 /dev、/proc、/sys 虚拟文件系统".into());
        }
        Ok(())
    }

    fn readlink_at(dir: &OwnedFd, seg: &str) -> Result<String, String> {
        let name = CString::new(seg).map_err(|_| "路径段包含 NUL".to_string())?;
        let mut buf = vec![0u8; 4096];
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
        let n = unsafe {
            libc::readlinkat(
                dir.as_raw_fd(),
                name.as_ptr(),
                buf.as_mut_ptr() as *mut libc::c_char,
                buf.len(),
            )
        };
        if n < 0 {
            return Err(format!("读取符号链接失败: {}", std::io::Error::last_os_error()));
        }
        buf.truncate(n as usize);
        String::from_utf8(buf).map_err(|_| "符号链接目标不是 UTF-8".to_string())
    }

    fn push_target(
        target: &str,
        stack: &mut Vec<String>,
        fd_stack: &mut Vec<OwnedFd>,
        pending: &mut VecDeque<String>,
    ) {
        if target.starts_with('/') {
            stack.clear();
            fd_stack.clear();
        }
        let mut parts: Vec<String> = Vec::new();
        for p in target.split('/') {
            if p.is_empty() || p == "." {
                continue;
            }
            parts.push(p.to_string());
        }
        for p in parts.into_iter().rev() {
            pending.push_front(p);
        }
    }

    fn openat_dir(dir: &OwnedFd, seg: &str) -> Result<OwnedFd, i32> {
        let name = CString::new(seg).unwrap_or_else(|_| CString::new("").unwrap());
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO))
        } else {
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
            Ok(unsafe { OwnedFd::from_raw_fd(fd) })
        }
    }

    pub struct ResolvedParent {
        pub parent: OwnedFd,
        pub name: String,
        pub guest_norm: String,
    }

    /// 以 rootfs/home/workspace/... 目录 fd 为根逐段 openat(O_NOFOLLOW) 解析 guest 路径，
    /// 软链仍按 guest 语义处理（绝对目标从 guest `/` 回到 rootfs fd），但每一步都绑定
    /// 到已打开的目录 fd，不再用字符串路径二次查找。
    pub fn resolve_parent(
        env: &GuestEnv,
        guest_path: &str,
        create_dirs: bool,
    ) -> Result<ResolvedParent, String> {
        let parts = split_guest_path(guest_path)?;
        if parts.is_empty() {
            return Err("目标路径是目录".into());
        }
        let mut pending: VecDeque<String> = parts.into();
        let mut stack: Vec<String> = Vec::new();
        let mut fd_stack: Vec<OwnedFd> = Vec::new();
        let mut links = 0usize;

        while let Some(seg) = pending.pop_front() {
            if seg == ".." {
                if stack.pop().is_some() && !fd_stack.is_empty() {
                    fd_stack.truncate(stack.len() + 1);
                }
                continue;
            }
            if seg == "." || seg.is_empty() {
                continue;
            }
            let mut cand = stack.clone();
            cand.push(seg.clone());
            check_virtual(&cand)?;

            let is_final = pending.is_empty();
            if let Some(view) = exact_view(&cand) {
                if is_final {
                    return Err(format!("目标路径是目录：/{}", cand.join("/")));
                }
                ensure_root(env, &mut fd_stack)?;
                let fd = open_view(env, view)?;
                fd_stack.push(fd);
                stack.push(seg);
                continue;
            }
            ensure_root(env, &mut fd_stack)?;
            let dir_fd = fd_stack.last().unwrap();
            let dir_raw = dir_fd.as_raw_fd();

            // 非最终段始终按目录打开；最终段先 lstat，若是软链继续跟随。
            if !is_final {
                match openat_dir(dir_fd, &seg) {
                    Ok(next) => {
                        fd_stack.push(next);
                        stack.push(seg);
                        continue;
                    }
                    Err(libc::ELOOP) | Err(libc::ENOTDIR) if {
                        let name = CString::new(seg.as_str()).unwrap();
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
                        let mut st: libc::stat = unsafe { std::mem::zeroed() };
                        let r = unsafe {
                            libc::fstatat(dir_raw, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW)
                        };
                        r == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFLNK
                    } =>
                    {
                        if links >= MAX_SYMLINK_HOPS {
                            return Err("符号链接层级过深".into());
                        }
                        links += 1;
                        let target = readlink_at(dir_fd, &seg)?;
                        push_target(&target, &mut stack, &mut fd_stack, &mut pending);
                        continue;
                    }
                    Err(libc::ENOENT) if create_dirs => {
                        let name = CString::new(seg.as_str()).map_err(|_| "路径段包含 NUL".to_string())?;
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
                        let r = unsafe { libc::mkdirat(dir_raw, name.as_ptr(), 0o755) };
                        if r < 0 {
                            let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO);
                            if e != libc::EEXIST {
                                return Err(format!("创建目录失败: {}", std::io::Error::from_raw_os_error(e)));
                            }
                        }
                        match openat_dir(dir_fd, &seg) {
                            Ok(next) => {
                                fd_stack.push(next);
                                stack.push(seg);
                                continue;
                            }
                            Err(e) => return Err(format!("创建/打开目录失败: {}", std::io::Error::from_raw_os_error(e))),
                        }
                    }
                    Err(e) => return Err(format!("打开目录失败: {}", std::io::Error::from_raw_os_error(e))),
                }
            }

            let name = CString::new(seg.as_str()).map_err(|_| "路径段包含 NUL".to_string())?;
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            let r = unsafe { libc::fstatat(dir_raw, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
            if r == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFLNK {
                if links >= MAX_SYMLINK_HOPS {
                    return Err("符号链接层级过深".into());
                }
                links += 1;
                let target = readlink_at(dir_fd, &seg)?;
                push_target(&target, &mut stack, &mut fd_stack, &mut pending);
                continue;
            }
            if r == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFDIR {
                // 最终是已存在目录：写入/读取普通文本都应拒绝。
                return Err("目标路径是目录".into());
            }
            // 其余情况（普通文件/不存在）返回父目录 fd + 最终名。
            let parent = fd_stack.pop().ok_or_else(|| "父目录句柄缺失".to_string())?;
            stack.push(seg.clone());
            let guest_norm = format!("/{}", stack.join("/"));
            return Ok(ResolvedParent {
                parent,
                name: seg,
                guest_norm,
            });
        }
        Err("目标路径是目录".into())
    }

    pub fn open_final_readonly(rp: &ResolvedParent) -> Result<File, String> {
        let name = CString::new(rp.name.as_str()).map_err(|_| "文件名包含 NUL".to_string())?;
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
        let fd = unsafe {
            libc::openat(
                rp.parent.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!("打开文件失败：{e}"));
        }
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub fn write_atomic_in(rp: &ResolvedParent, content: &[u8]) -> Result<(), String> {
        let parent_raw = rp.parent.as_raw_fd();
        // 竞态下最终名被换成软链也绝不再跟随；目录直接拒绝。
        let final_c = CString::new(rp.name.as_str()).map_err(|_| "文件名包含 NUL".to_string())?;
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let sr = unsafe { libc::fstatat(parent_raw, final_c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
        if sr == 0 {
            let ft = st.st_mode & libc::S_IFMT;
            if ft == libc::S_IFDIR {
                return Err("目标路径是目录".into());
            }
            if ft == libc::S_IFLNK {
                return Err("目标路径在写入前被替换为符号链接，已拒绝".into());
            }
        }
        let mut last_err = String::new();
        for _ in 0..128 {
            let n = TMP_COUNTER.fetch_add(1, Ordering::SeqCst);
            let tmp_name = format!(".zd-acp-tmp-{}-{n}", std::process::id());
            let tmp_c = CString::new(tmp_name.as_str()).unwrap();
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
            let fd = unsafe {
                libc::openat(
                    parent_raw,
                    tmp_c.as_ptr(),
                    libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                    0o600 as libc::c_uint,
                )
            };
            if fd < 0 {
                let e = std::io::Error::last_os_error();
                if e.raw_os_error() == Some(libc::EEXIST) {
                    last_err = e.to_string();
                    continue;
                }
                return Err(format!("创建临时文件失败：{e}"));
            }
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
            let mut f = unsafe { File::from_raw_fd(fd) };
            let write_res = f
                .write_all(content)
                .and_then(|_| f.sync_all())
                .map_err(|e| format!("写入临时文件失败：{e}"));
            drop(f);
            if let Err(e) = write_res {
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
                unsafe { libc::unlinkat(parent_raw, tmp_c.as_ptr(), 0) };
                return Err(e);
            }
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
            let rr = unsafe { libc::renameat(parent_raw, tmp_c.as_ptr(), parent_raw, final_c.as_ptr()) };
            if rr < 0 {
                let e = std::io::Error::last_os_error();
// SAFETY: 仅对经 sanitize/逐段校验的 guest 路径调用 libc 目录句柄 syscall；CString 无 NUL、fd 由 OwnedFd RAII 持有，返回值立即检查 errno。
                unsafe { libc::unlinkat(parent_raw, tmp_c.as_ptr(), 0) };
                return Err(format!("原子替换失败：{e}"));
            }
            return Ok(());
        }
        Err(format!("无法创建临时文件：{last_err}"))
    }
}

#[cfg(unix)]
fn read_text_file_unix(env: &GuestEnv, guest_path: &str) -> Result<Vec<u8>, String> {
    let rp = fdwalk::resolve_parent(env, guest_path, false)?;
    let f = fdwalk::open_final_readonly(&rp)?;
    let md = f.metadata().map_err(|e| format!("读取文件失败：{e}"))?;
    if md.is_dir() {
        return Err("目标不是文本文件（是目录）".into());
    }
    if !md.is_file() {
        return Err("目标不是普通文件".into());
    }
    if md.len() as usize > MAX_FS_READ_BYTES {
        return Err(format!("文件超过读取上限（{} 字节）", MAX_FS_READ_BYTES));
    }
    let mut out = Vec::new();
    let mut limited = f.take(MAX_FS_READ_BYTES as u64 + 1);
    limited
        .read_to_end(&mut out)
        .map_err(|e| format!("读取文件失败：{e}"))?;
    if out.len() > MAX_FS_READ_BYTES {
        return Err(format!("文件超过读取上限（{} 字节）", MAX_FS_READ_BYTES));
    }
    Ok(out)
}

pub fn read_text_file(
    env: &GuestEnv,
    guest_path: &str,
    line: Option<usize>,
    limit: Option<usize>,
) -> Result<String, String> {
    if matches!(line, Some(0)) {
        return Err("line 必须从 1 开始".into());
    }
    if matches!(limit, Some(0)) {
        return Err("limit 必须大于 0".into());
    }
    #[cfg(unix)]
    let bytes = read_text_file_unix(env, guest_path)?;
    #[cfg(not(unix))]
    let bytes = {
        let (_norm, host) = resolve_guest_host(env, guest_path)?;
        let md = fs::symlink_metadata(&host).map_err(|e| format!("读取文件失败：{e}"))?;
        if md.is_dir() {
            return Err("目标不是文本文件（是目录）".into());
        }
        if !md.is_file() {
            return Err("目标不是普通文件".into());
        }
        if md.len() as usize > MAX_FS_READ_BYTES {
            return Err(format!("文件超过读取上限（{} 字节）", MAX_FS_READ_BYTES));
        }
        fs::read(&host).map_err(|e| format!("读取文件失败：{e}"))?
    };
    let content = String::from_utf8(bytes).map_err(|_| "文件不是 UTF-8 文本".to_string())?;
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let start = line.unwrap_or(1).saturating_sub(1);
    if start >= lines.len() {
        return Ok(String::new());
    }
    let out = match limit {
        Some(n) => lines[start..].iter().take(n).copied().collect::<String>(),
        None => lines[start..].join(""),
    };
    Ok(out)
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn write_atomic(host: &Path, content: &[u8]) -> Result<(), String> {
    let parent = host.parent().ok_or_else(|| "目标路径没有父目录".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    if let Ok(md) = fs::symlink_metadata(host) {
        if md.is_dir() {
            return Err("目标路径是目录".into());
        }
    }
    let mut last_err = String::new();
    for _ in 0..128 {
        let n = TMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let tmp = parent.join(format!(".zd-acp-tmp-{}-{n}", std::process::id()));
        let mut f = match fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                last_err = e.to_string();
                continue;
            }
            Err(e) => return Err(format!("创建临时文件失败：{e}")),
        };
        let write_res = f
            .write_all(content)
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("写入临时文件失败：{e}"));
        drop(f);
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = fs::rename(&tmp, host) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("原子替换失败：{e}"));
        }
        return Ok(());
    }
    Err(format!("无法创建临时文件：{last_err}"))
}

pub fn write_text_file(env: &GuestEnv, guest_path: &str, content: &str) -> Result<(), String> {
    if content.len() > MAX_FS_WRITE_BYTES {
        return Err(format!("写入内容超过上限（{} 字节）", MAX_FS_WRITE_BYTES));
    }
    #[cfg(unix)]
    {
        let rp = fdwalk::resolve_parent(env, guest_path, true)?;
        return fdwalk::write_atomic_in(&rp, content.as_bytes());
    }
    #[cfg(not(unix))]
    {
        let (_norm, host) = resolve_guest_host(env, guest_path)?;
        write_atomic(&host, content.as_bytes())
    }
}

pub fn is_text_mime(mime: &str) -> bool {
    let m = mime.to_ascii_lowercase();
    m.starts_with("text/")
        || matches!(
            m.as_str(),
            "application/json"
                | "application/xml"
                | "application/javascript"
                | "application/x-javascript"
                | "application/x-ndjson"
                | "application/yaml"
                | "application/x-yaml"
                | "application/toml"
                | "application/x-sh"
                | "application/sql"
        )
        || m.ends_with("+json")
        || m.ends_with("+xml")
}

pub fn b64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    let mut i = 0usize;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = (bytes[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

fn b64_val(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn b64_decode(input: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let raw = input.as_bytes();
    if raw.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(raw.len() / 4 * 3);
    let mut i = 0usize;
    while i < raw.len() {
        let a = b64_val(raw[i])?;
        let b = b64_val(raw[i + 1])?;
        let c = raw[i + 2];
        let d = raw[i + 3];
        let pad = (c == b'=') as u8 + (d == b'=') as u8;
        if pad > 2 || (c == b'=' && d != b'=') || i + 4 != raw.len() && pad > 0 {
            return None;
        }
        let cc = if c == b'=' { 0 } else { b64_val(c)? };
        let dd = if d == b'=' { 0 } else { b64_val(d)? };
        let n = ((a as u32) << 18) | ((b as u32) << 12) | ((cc as u32) << 6) | dd as u32;
        out.push(((n >> 16) & 0xff) as u8);
        if pad < 2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if pad == 0 {
            out.push((n & 0xff) as u8);
        }
        if out.len() > max_bytes {
            return None;
        }
        i += 4;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zd-acpfs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn guest_path_mapping_and_dotdot_rejection() {
        let root = temp_root("map");
        let rootfs = root.join("rootfs");
        let home = root.join("home");
        let ws = root.join("ws");
        fs::create_dir_all(rootfs.join("etc")).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&ws).unwrap();
        fs::write(rootfs.join("etc/hostname"), "debian").unwrap();
        fs::write(ws.join("a.txt"), "ws").unwrap();
        let env = GuestEnv::new(
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            Some(ws.to_str().unwrap()),
            None,
            false,
        );
        let (_, h) = resolve_guest_host(&env, "/etc/hostname").unwrap();
        assert_eq!(fs::read_to_string(h).unwrap(), "debian");
        let (_, h2) = resolve_guest_host(&env, "/workspace/a.txt").unwrap();
        assert_eq!(fs::read_to_string(h2).unwrap(), "ws");
        assert!(resolve_guest_host(&env, "/root/../etc").is_err());
        assert!(resolve_guest_host(&env, "/sdcard/a").is_err());
        assert!(resolve_guest_host(&env, "/proc/self/status").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn text_read_line_limit_and_atomic_write() {
        let root = temp_root("rw");
        let rootfs = root.join("rootfs");
        let home = root.join("home");
        fs::create_dir_all(&rootfs).unwrap();
        fs::create_dir_all(&home).unwrap();
        let env = GuestEnv::new(
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            None,
            None,
            false,
        );
        write_text_file(&env, "/root/a.txt", "one\ntwo\nthree\n").unwrap();
        assert_eq!(
            read_text_file(&env, "/root/a.txt", Some(2), Some(2)).unwrap(),
            "two\nthree\n"
        );
        assert_eq!(
            read_text_file(&env, "/root/a.txt", Some(1), Some(1)).unwrap(),
            "one\n"
        );
        write_text_file(&env, "/root/sub/new.txt", "x").unwrap();
        assert_eq!(read_text_file(&env, "/root/sub/new.txt", None, None).unwrap(), "x");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn base64_roundtrip_and_limits() {
        for (src, enc) in [
            (b"hello".as_slice(), "aGVsbG8="),
            (b"a".as_slice(), "YQ=="),
            (b"ab".as_slice(), "YWI="),
            (b"".as_slice(), ""),
        ] {
            assert_eq!(b64_encode(src), enc);
            assert_eq!(b64_decode(enc, 100).unwrap(), src);
        }
        assert!(b64_decode("!!!", 100).is_none());
        assert!(b64_decode("aGVsbG8=", 4).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn fd_walker_keeps_guest_symlink_semantics_and_blocks_escape() {
        use std::os::unix::fs::symlink;
        let root = temp_root("fdwalk");
        let rootfs = root.join("rootfs");
        let home = root.join("home");
        fs::create_dir_all(rootfs.join("usr/bin")).unwrap();
        fs::create_dir_all(rootfs.join("etc")).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(rootfs.join("etc/hostname"), "debian").unwrap();
        fs::write(home.join("h.txt"), "home-file").unwrap();
        // guest 绝对软链 /bin -> usr/bin：写入必须落到 rootfs/usr/bin，而不是宿主 /bin。
        symlink("usr/bin", rootfs.join("bin")).unwrap();
        let env = GuestEnv::new(
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            None,
            None,
            false,
        );
        write_text_file(&env, "/bin/tool", "ok").unwrap();
        assert_eq!(fs::read_to_string(rootfs.join("usr/bin/tool")).unwrap(), "ok");
        assert_eq!(read_text_file(&env, "/bin/tool", None, None).unwrap(), "ok");
        // guest 绝对软链 /root 视图可读，../ 已由 split 拒绝，软链 .. 只能在 guest rootfs 视图内回退。
        assert_eq!(read_text_file(&env, "/etc/../etc/hostname", None, None).is_err(), true);
        symlink("/root/h.txt", rootfs.join("etc/rootlink")).unwrap();
        assert_eq!(read_text_file(&env, "/etc/rootlink", None, None).unwrap(), "home-file");
        symlink("../../../../../../etc/hostname", rootfs.join("etc/rel")).unwrap();
        assert_eq!(read_text_file(&env, "/etc/rel", None, None).unwrap(), "debian");
        // 指向未授权共享存储 / 虚拟文件系统的软链必须拒绝。
        symlink("/proc/self/status", rootfs.join("etc/proclink")).unwrap();
        assert!(read_text_file(&env, "/etc/proclink", None, None).is_err());
        symlink("/sdcard/secret", rootfs.join("etc/sdlink")).unwrap();
        assert!(read_text_file(&env, "/etc/sdlink", None, None).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn read_budget_is_enforced_on_single_fd_and_parent_symlink_swap_rejected() {
        use std::os::unix::fs::symlink;
        let root = temp_root("budget");
        let rootfs = root.join("rootfs");
        let home = root.join("home");
        fs::create_dir_all(rootfs.join("usr")).unwrap();
        fs::create_dir_all(&home).unwrap();
        let env = GuestEnv::new(
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            None,
            None,
            false,
        );
        let big = home.join("big.txt");
        let f = fs::File::create(&big).unwrap();
        f.set_len(MAX_FS_READ_BYTES as u64 + 1).unwrap();
        drop(f);
        let err = read_text_file(&env, "/root/big.txt", None, None).unwrap_err();
        assert!(err.contains("读取上限"), "err={err}");

        // 中间目录在解析后被换成指向 rootfs 外的软链：fd 解析拒绝 FOLLOW，不能逃出 rootfs。
        let outside = root.join("outside");
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, rootfs.join("usr/bin")).unwrap();
        // 宿主绝对路径作为 guest 软链目标时必须重新落回 guest `/`（rootfs fd），
        // 不允许跟随到宿主 outside；结果只可能是拒绝或写到 rootfs 内。
        let _ = write_text_file(&env, "/usr/bin/evil.txt", "x");
        assert!(!outside.join("evil.txt").exists(), "父目录软链逃逸到宿主 outside");
        // 换回真实目录后正常写入仍可用。
        fs::remove_file(rootfs.join("usr/bin")).unwrap();
        fs::create_dir_all(rootfs.join("usr/bin")).unwrap();
        write_text_file(&env, "/usr/bin/evil.txt", "x").unwrap();
        assert_eq!(fs::read_to_string(rootfs.join("usr/bin/evil.txt")).unwrap(), "x");
        let _ = fs::remove_dir_all(&root);
    }
}
