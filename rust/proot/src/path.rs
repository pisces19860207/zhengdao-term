// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! guest ⇄ 宿主路径翻译（纯逻辑 + 只读文件系统探测；不依赖 ptrace，可在宿主机单测）。
//!
//! 规则：
//! - 挂载表 = 用户 `-b host[:guest]` + 隐式 `-r rootfs → /`；按 guest 前缀最长匹配（等长后者覆盖）；
//! - 对 rootfs 挂载点下的路径做 guest 侧符号链接解析（绝对目标按 guest 根重新解析），
//!   否则 rootfs 里的绝对软链（Debian `/usr/bin/awk → /etc/alternatives/awk`）会被宿主内核解析到宿主 `/`；
//! - `/proc`、`/sys`、`/dev` 直接 juice 宿主虚拟文件系统（guest==host 且不能按 guest 解析）；
//! - 其余 host==guest 的 bind（如 `/storage/emulated/0`、`/sdcard`）仍走 guest 解析，保证 guest 软链语义。

use std::collections::VecDeque;
use std::fs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub guest: String,
    pub host: String,
}

#[derive(Clone, Debug)]
pub struct Rootfs {
    pub root: String,
    pub mounts: Vec<Mount>,
}

const MAX_SYMLINK_DEPTH: usize = 40;

/// 字节路径 ⇄ PathBuf（Unix 上保留任意非 UTF-8 字节；非 Unix 仅用于宿主机单测，按有损转写）。
fn bytes_to_path(b: &[u8]) -> std::path::PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b))
    }
    #[cfg(not(unix))]
    {
        std::path::PathBuf::from(String::from_utf8_lossy(b).into_owned())
    }
}

fn path_to_bytes(p: &std::path::Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        p.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        p.to_string_lossy().as_bytes().to_vec()
    }
}

fn normalize_abs_bytes(p: &[u8]) -> Vec<u8> {
    let mut parts: Vec<&[u8]> = Vec::new();
    for c in p.split(|&b| b == b'/') {
        match c {
            b"" | b"." => {}
            b".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let mut out = Vec::new();
    if parts.is_empty() {
        out.push(b'/');
    } else {
        for p in parts {
            out.push(b'/');
            out.extend_from_slice(p);
        }
    }
    out
}

fn split_components_bytes(p: &[u8]) -> VecDeque<Vec<u8>> {
    p.split(|&b| b == b'/')
        .filter(|c| !c.is_empty() && *c != b".")
        .map(|c| c.to_vec())
        .collect()
}

fn join_guest_bytes(dir: &[u8], comp: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(dir.len() + 1 + comp.len());
    out.extend_from_slice(dir);
    if dir != b"/" {
        out.push(b'/');
    }
    out.extend_from_slice(comp);
    out
}

fn parent_guest_bytes(p: &[u8]) -> Vec<u8> {
    if p == b"/" || p.is_empty() {
        return b"/".to_vec();
    }
    match p.iter().rposition(|&b| b == b'/') {
        Some(0) | None => b"/".to_vec(),
        Some(idx) => p[..idx].to_vec(),
    }
}

fn is_under_bytes(guest: &[u8], prefix: &[u8]) -> bool {
    guest == prefix
        || (guest.starts_with(prefix)
            && (prefix == b"/" || guest.get(prefix.len()) == Some(&b'/')))
}

fn normalize_host_bytes(p: &[u8]) -> Vec<u8> {
    let mut end = p.len();
    while end > 0 && p[end - 1] == b'/' {
        end -= 1;
    }
    let trimmed = &p[..end];
    if trimmed.is_empty() {
        b"/".to_vec()
    } else if trimmed[0] == b'/' {
        trimmed.to_vec()
    } else {
        let mut out = Vec::with_capacity(trimmed.len() + 1);
        out.push(b'/');
        out.extend_from_slice(trimmed);
        out
    }
}

pub const ENOENT: i32 = 2;
pub const ELOOP: i32 = 40;
pub const EINVAL: i32 = 22;
pub const ENAMETOOLONG: i32 = 36;

fn normalize_abs(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", parts.join("/"))
    }
}

fn split_components(p: &str) -> VecDeque<String> {
    p.split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .map(|s| s.to_string())
        .collect()
}

fn join_guest(dir: &str, comp: &str) -> String {
    if dir == "/" {
        format!("/{comp}")
    } else {
        format!("{dir}/{comp}")
    }
}

fn parent_guest(p: &str) -> String {
    if p == "/" || p.is_empty() {
        return "/".to_string();
    }
    match p.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => p[..idx].to_string(),
    }
}

fn is_under(guest: &str, prefix: &str) -> bool {
    guest == prefix || (guest.starts_with(prefix) && (prefix == "/" || guest.as_bytes().get(prefix.len()) == Some(&b'/')))
}

impl Rootfs {
    /// `binds`：`(host, guest)`；调用方保证都是绝对路径。
    pub fn new(root: &str, binds: &[(String, String)]) -> Self {
        let mut mounts = Vec::new();
        for (host, guest) in binds {
            mounts.push(Mount {
                guest: normalize_abs(guest),
                host: normalize_host(host),
            });
        }
        Rootfs {
            root: normalize_host(root),
            mounts,
        }
    }

    fn map_guest_to_host_bytes(&self, guest: &[u8]) -> Vec<u8> {
        let root = self.root.as_bytes();
        let mut best: (&[u8], &[u8]) = (b"/", root);
        for m in &self.mounts {
            let mg = m.guest.as_bytes();
            if is_under_bytes(guest, mg) && mg.len() >= best.0.len() {
                best = (mg, m.host.as_bytes());
            }
        }
        let (g, h) = best;
        let mut base = h;
        while base.len() > 1 && base.last() == Some(&b'/') {
            base = &base[..base.len() - 1];
        }
        if base == b"/" {
            base = b"";
        }
        let rest: &[u8] = if g == b"/" {
            if guest == b"/" {
                return if base.is_empty() { b"/".to_vec() } else { base.to_vec() };
            }
            guest
        } else {
            &guest[g.len()..] // "" 或 "/..."
        };
        if rest.is_empty() {
            return if base.is_empty() { b"/".to_vec() } else { base.to_vec() };
        }
        let mut out = Vec::with_capacity(base.len() + rest.len());
        out.extend_from_slice(base);
        out.extend_from_slice(rest);
        out
    }

    /// 宿主路径（字节）→ guest 路径（字节，按 host 前缀最长匹配；找不到返回 None）。
    pub fn map_host_to_guest_bytes(&self, host_in: &[u8]) -> Option<Vec<u8>> {
        let host = normalize_host_bytes(host_in);
        let root = self.root.as_bytes();
        let mut candidates: Vec<(usize, &[u8], &[u8])> = vec![(root.len(), root, b"/")];
        for m in &self.mounts {
            candidates.push((m.host.len(), m.host.as_bytes(), m.guest.as_bytes()));
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, mut h, g) in candidates {
            while h.len() > 1 && h.last() == Some(&b'/') {
                h = &h[..h.len() - 1];
            }
            if h == b"/" {
                h = b"";
            }
            let matched = host == h
                || (h.is_empty() && host.starts_with(b"/"))
                || (host.starts_with(h) && host.get(h.len()) == Some(&b'/'));
            if matched {
                let rest = &host[h.len()..];
                if g == b"/" {
                    return Some(if rest.is_empty() { b"/".to_vec() } else { rest.to_vec() });
                }
                let mut out = Vec::with_capacity(g.len() + rest.len());
                out.extend_from_slice(g);
                out.extend_from_slice(rest);
                return Some(out);
            }
        }
        None
    }

    fn is_kernel_passthrough_bytes(&self, guest: &[u8]) -> bool {
        for prefix in [b"/proc".as_slice(), b"/sys".as_slice(), b"/dev".as_slice()] {
            if is_under_bytes(guest, prefix) {
                return true;
            }
        }
        // host==guest 的 identity bind（如 /sdcard、/storage/emulated/0）本身就是宿主视图，
        // 交给内核跟软链（Android 的 /sdcard 是指向 /storage/self/primary 的软链）。
        for m in &self.mounts {
            if m.host == m.guest && is_under_bytes(guest, m.guest.as_bytes()) {
                return true;
            }
        }
        false
    }

    /// 字节版 resolve：路径全程按原始字节处理，非 UTF-8 文件名/软链目标不经过有损 UTF-8 转换。
    pub fn resolve_bytes(
        &self,
        path: &[u8],
        base_guest: &[u8],
        follow_final: bool,
    ) -> Result<(Vec<u8>, Vec<u8>), i32> {
        if path.contains(&0) {
            return Err(EINVAL);
        }
        if path.len() > 4096 {
            return Err(ENAMETOOLONG);
        }
        let (mut current, mut queue) = if path.starts_with(b"/") {
            (b"/".to_vec(), split_components_bytes(path))
        } else {
            (normalize_abs_bytes(base_guest), split_components_bytes(path))
        };
        let mut link_depth = 0usize;

        while let Some(comp) = queue.pop_front() {
            if comp.is_empty() || comp == b"." {
                continue;
            }
            if comp == b".." {
                current = parent_guest_bytes(&current);
                continue;
            }
            let candidate = join_guest_bytes(&current, &comp);
            let is_last = queue.is_empty();

            if !self.is_kernel_passthrough_bytes(&candidate) {
                let host_candidate = self.map_guest_to_host_bytes(&candidate);
                let hp = bytes_to_path(&host_candidate);
                match fs::symlink_metadata(&hp) {
                    Ok(meta) if meta.file_type().is_symlink() && (!is_last || follow_final) => {
                        link_depth += 1;
                        if link_depth > MAX_SYMLINK_DEPTH {
                            return Err(ELOOP);
                        }
                        let Ok(target) = fs::read_link(&hp) else {
                            return Err(ENOENT);
                        };
                        let target = path_to_bytes(&target);
                        let (new_current, mut new_queue) = if target.starts_with(b"/") {
                            (b"/".to_vec(), split_components_bytes(&target))
                        } else {
                            (current.clone(), split_components_bytes(&target))
                        };
                        new_queue.extend(queue);
                        queue = new_queue;
                        current = new_current;
                        continue;
                    }
                    _ => {}
                }
            }
            current = candidate;
        }

        let host = self.map_guest_to_host_bytes(&current);
        Ok((host, current))
    }

    fn map_guest_to_host(&self, guest: &str) -> String {
        let h = self.map_guest_to_host_bytes(guest.as_bytes());
        String::from_utf8_lossy(&h).into_owned()
    }

    /// 宿主路径 → guest 路径（按 host 前缀最长匹配；找不到返回 None）。
    pub fn map_host_to_guest(&self, host: &str) -> Option<String> {
        self.map_host_to_guest_bytes(host.as_bytes())
            .map(|g| String::from_utf8_lossy(&g).into_owned())
    }

    /// 解析 `path`（绝对或相对 `base_guest`）为宿主路径，同时返回解析后的 guest 路径。
    /// `follow_final=false` 时保留最后一个分量的符号链接本身（lstat/readlink/unlink/rename/link 源）。
    pub fn resolve(&self, path: &str, base_guest: &str, follow_final: bool) -> Result<(String, String), i32> {
        let (h, g) = self.resolve_bytes(path.as_bytes(), base_guest.as_bytes(), follow_final)?;
        Ok((
            String::from_utf8_lossy(&h).into_owned(),
            String::from_utf8_lossy(&g).into_owned(),
        ))
    }

    /// 仅返回宿主路径（常用形态）。
    pub fn resolve_host(&self, path: &str, base_guest: &str, follow_final: bool) -> Result<String, i32> {
        self.resolve(path, base_guest, follow_final).map(|(h, _)| h)
    }

    pub fn host_path(&self, guest_abs: &str) -> String {
        let h = self.map_guest_to_host_bytes(guest_abs.as_bytes());
        String::from_utf8_lossy(&h).into_owned()
    }

    pub fn host_path_bytes(&self, guest_abs: &[u8]) -> Vec<u8> {
        self.map_guest_to_host_bytes(guest_abs)
    }

    pub fn reverse_host(&self, host_path: &str) -> Option<String> {
        self.map_host_to_guest(host_path)
    }

    pub fn reverse_host_bytes(&self, host_path: &[u8]) -> Option<Vec<u8>> {
        self.map_host_to_guest_bytes(host_path)
    }

    /// 相对路径直接用 guest 基目录拼接后的规范化 guest 路径（不解析软链）。
    pub fn join_guest_path(base_guest: &str, rel: &str) -> String {
        let out = Self::join_guest_path_bytes(base_guest.as_bytes(), rel.as_bytes());
        String::from_utf8_lossy(&out).into_owned()
    }

    /// 字节版 join_guest_path。
    pub fn join_guest_path_bytes(base_guest: &[u8], rel: &[u8]) -> Vec<u8> {
        if rel.starts_with(b"/") {
            normalize_abs_bytes(rel)
        } else {
            let base = normalize_abs_bytes(base_guest);
            let mut joined = base;
            if joined != b"/" {
                joined.push(b'/');
            }
            joined.extend_from_slice(rel);
            normalize_abs_bytes(&joined)
        }
    }
}

fn normalize_host(p: &str) -> String {
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rf() -> Rootfs {
        Rootfs::new(
            "/data/app/rootfs",
            &[
                ("/dev".to_string(), "/dev".to_string()),
                ("/proc".to_string(), "/proc".to_string()),
                ("/data/app/home".to_string(), "/root".to_string()),
                ("/storage/emulated/0/zd/cache/npm".to_string(), "/root/.npm".to_string()),
                ("/storage/emulated/0/zd/ws".to_string(), "/workspace".to_string()),
            ],
        )
    }

    #[test]
    fn maps_root_and_binds() {
        let r = rf();
        assert_eq!(r.host_path("/bin/bash"), "/data/app/rootfs/bin/bash");
        assert_eq!(r.host_path("/"), "/data/app/rootfs");
        assert_eq!(r.host_path("/root/.config"), "/data/app/home/.config");
        assert_eq!(r.host_path("/root/.npm/pkg"), "/storage/emulated/0/zd/cache/npm/pkg");
        // 最长前缀优先
        assert_eq!(r.host_path("/workspace/a"), "/storage/emulated/0/zd/ws/a");
        // /root 不应命中 /rootxxx
        assert_eq!(r.host_path("/rootless"), "/data/app/rootfs/rootless");
        // host==guest bind
        assert_eq!(r.host_path("/dev/null"), "/dev/null");
        assert_eq!(r.host_path("/proc/self/stat"), "/proc/self/stat");
    }

    #[test]
    fn reverse_maps_host_to_guest() {
        let r = rf();
        assert_eq!(r.reverse_host("/data/app/rootfs/usr/bin/bash").as_deref(), Some("/usr/bin/bash"));
        assert_eq!(r.reverse_host("/data/app/home/.bashrc").as_deref(), Some("/root/.bashrc"));
        assert_eq!(
            r.reverse_host("/storage/emulated/0/zd/cache/npm/a/b").as_deref(),
            Some("/root/.npm/a/b")
        );
        assert_eq!(r.reverse_host("/data/other/x"), None);
    }

    #[test]
    fn resolves_dotdot_and_relative() {
        let r = rf();
        let (host, guest) = r.resolve("/usr/bin/../lib/ld.so", "/", true).unwrap();
        assert_eq!(guest, "/usr/lib/ld.so");
        assert_eq!(host, "/data/app/rootfs/usr/lib/ld.so");
        let (_, guest) = r.resolve("a/b", "/root", true).unwrap();
        assert_eq!(guest, "/root/a/b");
        let (_, guest) = r.resolve("../etc/x", "/root/sub", false).unwrap();
        assert_eq!(guest, "/root/etc/x");
        let (_, guest) = r.resolve("/../../etc", "/root", true).unwrap();
        assert_eq!(guest, "/etc");
    }

    #[test]
    fn passthrough_keeps_proc_symlinks() {
        let r = rf();
        let (host, guest) = r.resolve("/proc/self/fd/0", "/", true).unwrap();
        assert_eq!(guest, "/proc/self/fd/0");
        assert_eq!(host, "/proc/self/fd/0");
        let r2 = Rootfs::new(
            "/data/app/rootfs",
            &[("/sdcard".to_string(), "/sdcard".to_string())],
        );
        let (host2, guest2) = r2.resolve("/sdcard/Download/x", "/", true).unwrap();
        assert_eq!(guest2, "/sdcard/Download/x");
        assert_eq!(host2, "/sdcard/Download/x");
    }

    #[test]
    fn join_guest_path_normalizes() {
        assert_eq!(Rootfs::join_guest_path("/root", "a/../b"), "/root/b");
        assert_eq!(Rootfs::join_guest_path("/root", "/etc/x"), "/etc/x");
    }

    #[cfg(unix)]
    #[test]
    fn preserves_non_utf8_paths_and_symlink_targets() {
        use std::ffi::OsString;
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("zd_proot_nonutf8_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("rootfs/dir")).unwrap();
        let name = b"bad\xff-name".to_vec();
        let real = base.join("rootfs/dir").join(OsString::from_vec(name.clone()));
        fs::write(&real, b"x").unwrap();
        let link = base
            .join("rootfs/dir")
            .join(OsString::from_vec(b"link\xfe".to_vec()));
        symlink(OsString::from_vec(name.clone()), &link).unwrap();
        let root = base.join("rootfs");
        let r = Rootfs::new(root.to_str().unwrap(), &[]);
        let input = b"/dir/bad\xff-name";
        let (host, guest) = r.resolve_bytes(input, b"/", true).unwrap();
        assert_eq!(guest, input);
        let mut expect = root.as_os_str().as_bytes().to_vec();
        expect.extend_from_slice(b"/dir/bad\xff-name");
        assert_eq!(host, expect);
        // 非 UTF-8 软链目标同样不被损坏
        let (host2, guest2) = r.resolve_bytes(b"/dir/link\xfe", b"/", true).unwrap();
        assert_eq!(guest2, b"/dir/bad\xff-name".to_vec());
        assert_eq!(host2, expect);
        let (host3, guest3) = r.resolve_bytes(b"/dir/link\xfe", b"/", false).unwrap();
        assert_eq!(guest3, b"/dir/link\xfe".to_vec());
        assert_eq!(
            host3,
            {
                let mut e = root.as_os_str().as_bytes().to_vec();
                e.extend_from_slice(b"/dir/link\xfe");
                e
            }
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn resolves_guest_absolute_symlink_inside_rootfs() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("zd_proot_path_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("rootfs/usr/bin")).unwrap();
        fs::create_dir_all(base.join("rootfs/etc/alternatives")).unwrap();
        fs::write(base.join("rootfs/etc/alternatives/awk"), b"x").unwrap();
        symlink("/etc/alternatives/awk", base.join("rootfs/usr/bin/awk")).unwrap();
        symlink("usr/bin", base.join("rootfs/bin")).unwrap();
        symlink("wc", base.join("rootfs/usr/bin/awk2")).unwrap();
        let root = base.join("rootfs");
        let r = Rootfs::new(root.to_str().unwrap(), &[]);
        let (host, guest) = r.resolve("/usr/bin/awk", "/", true).unwrap();
        assert_eq!(guest, "/etc/alternatives/awk");
        assert_eq!(host, root.join("etc/alternatives/awk").to_str().unwrap());
        let (_, guest2) = r.resolve("/bin/awk2", "/", true).unwrap();
        assert_eq!(guest2, "/usr/bin/wc");
        // no-follow 末分量保留链接本身
        let (host3, guest3) = r.resolve("/bin/awk2", "/", false).unwrap();
        assert_eq!(guest3, "/usr/bin/awk2");
        assert_eq!(host3, root.join("usr/bin/awk2").to_str().unwrap());
        let _ = fs::remove_dir_all(&base);
    }
}
