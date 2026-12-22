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

/// 挂载项与 rootfs 一律按原始字节保存：CLI 传进来的非 UTF-8 路径不经过有损转写。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub guest: Vec<u8>,
    pub host: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Rootfs {
    pub root: Vec<u8>,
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

/// 把宿主路径规范成内核 `/proc/<tid>/fd/<n>` 会回报的形态（解开路径中已有组件的软链）。
///
/// 典型场景：Android 上 App 私有目录可能经 `/data/data` ⇄ `/data/user/0` 之类软链访问；
/// 启动参数里若带的是软链路径，`fd_to_guest` 用 readlink 反查时会拿到规范路径而匹配不上
/// rootfs/bind 前缀，所有带 dirfd 的相对 syscall 都会被误判为「越界」返回 EXDEV。
/// 目录不存在或无权访问时保持原样（不阻断启动，留给后续正常路径翻译）。
pub fn canonicalize_host_bytes(raw: &[u8]) -> Vec<u8> {
    if raw.is_empty() || raw[0] != b'/' {
        return raw.to_vec();
    }
    match fs::canonicalize(bytes_to_path(raw)) {
        Ok(p) => path_to_bytes(&p),
        Err(_) => raw.to_vec(),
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

impl Rootfs {
    /// 字节入口：`root` 与 `binds` 的 `(host, guest)` 都按原始字节保存，不做 UTF-8 转换。
    /// 调用方保证都是绝对路径。
    pub fn new_bytes(root: &[u8], binds: &[(Vec<u8>, Vec<u8>)]) -> Self {
        let mut mounts = Vec::with_capacity(binds.len());
        for (host, guest) in binds {
            mounts.push(Mount {
                guest: normalize_abs_bytes(guest),
                host: normalize_host_bytes(host),
            });
        }
        Rootfs {
            root: normalize_host_bytes(root),
            mounts,
        }
    }

    /// 字符串便捷入口（仅适用于已经是合法 UTF-8 的路径；生产入口 `main.rs` 走 `new_bytes`）。
    pub fn new(root: &str, binds: &[(String, String)]) -> Self {
        let b: Vec<(Vec<u8>, Vec<u8>)> = binds
            .iter()
            .map(|(h, g)| (h.as_bytes().to_vec(), g.as_bytes().to_vec()))
            .collect();
        Self::new_bytes(root.as_bytes(), &b)
    }

    fn map_guest_to_host_bytes(&self, guest: &[u8]) -> Vec<u8> {
        let root = self.root.as_slice();
        let mut best: (&[u8], &[u8]) = (b"/", root);
        for m in &self.mounts {
            let mg = m.guest.as_slice();
            if is_under_bytes(guest, mg) && mg.len() >= best.0.len() {
                best = (mg, m.host.as_slice());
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
    ///
    /// 等长并列时按「后登记者优先」裁决（rootfs 记 0 号、`binds` 依次 1..n），
    /// 与正向 `map_guest_to_host_bytes` 的 `>=`（后者覆盖）保持互逆。
    pub fn map_host_to_guest_bytes(&self, host_in: &[u8]) -> Option<Vec<u8>> {
        let host = normalize_host_bytes(host_in);
        let mut candidates: Vec<(usize, usize, &[u8], &[u8])> = vec![(self.root.len(), 0, self.root.as_slice(), b"/")];
        for (i, m) in self.mounts.iter().enumerate() {
            candidates.push((m.host.len(), i + 1, m.host.as_slice(), m.guest.as_slice()));
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        for (_, _, mut h, g) in candidates {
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
            if m.host == m.guest && is_under_bytes(guest, m.guest.as_slice()) {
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

    /// guest 绝对路径（字节）→ 宿主路径（字节，不做软链解析）。
    pub fn host_path_bytes(&self, guest_abs: &[u8]) -> Vec<u8> {
        self.map_guest_to_host_bytes(guest_abs)
    }

    /// 宿主路径（字节）→ guest 路径（字节）；找不到返回 None。
    pub fn reverse_host_bytes(&self, host_path: &[u8]) -> Option<Vec<u8>> {
        self.map_host_to_guest_bytes(host_path)
    }

    /// 相对路径直接用 guest 基目录拼接后的规范化 guest 路径（不解析软链）。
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试辅助：把字节结果转成 &str 便于与字面量比较（仅限 UTF-8 用例）。
    fn s(v: Vec<u8>) -> String {
        String::from_utf8(v).expect("utf8")
    }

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
        assert_eq!(s(r.host_path_bytes(b"/bin/bash")), "/data/app/rootfs/bin/bash");
        assert_eq!(s(r.host_path_bytes(b"/")), "/data/app/rootfs");
        assert_eq!(s(r.host_path_bytes(b"/root/.config")), "/data/app/home/.config");
        assert_eq!(s(r.host_path_bytes(b"/root/.npm/pkg")), "/storage/emulated/0/zd/cache/npm/pkg");
        // 最长前缀优先
        assert_eq!(s(r.host_path_bytes(b"/workspace/a")), "/storage/emulated/0/zd/ws/a");
        // /root 不应命中 /rootxxx
        assert_eq!(s(r.host_path_bytes(b"/rootless")), "/data/app/rootfs/rootless");
        // host==guest bind
        assert_eq!(s(r.host_path_bytes(b"/dev/null")), "/dev/null");
        assert_eq!(s(r.host_path_bytes(b"/proc/self/stat")), "/proc/self/stat");
    }

    #[test]
    fn dev_shm_bind_overrides_dev_passthrough() {
        let r = Rootfs::new(
            "/data/app/rootfs",
            &[
                ("/dev".to_string(), "/dev".to_string()),
                ("/data/app/rootfs/run/zd-shm".to_string(), "/dev/shm".to_string()),
            ],
        );
        assert_eq!(
            s(r.host_path_bytes(b"/dev/shm/psm_123")),
            "/data/app/rootfs/run/zd-shm/psm_123"
        );
        assert_eq!(s(r.host_path_bytes(b"/dev/null")), "/dev/null");
    }

    #[test]
    fn reverse_maps_host_to_guest() {
        let r = rf();
        assert_eq!(
            r.reverse_host_bytes(b"/data/app/rootfs/usr/bin/bash").map(s),
            Some("/usr/bin/bash".to_string())
        );
        assert_eq!(
            r.reverse_host_bytes(b"/data/app/home/.bashrc").map(s),
            Some("/root/.bashrc".to_string())
        );
        assert_eq!(
            r.reverse_host_bytes(b"/storage/emulated/0/zd/cache/npm/a/b").map(s),
            Some("/root/.npm/a/b".to_string())
        );
        assert_eq!(r.reverse_host_bytes(b"/data/other/x"), None);
    }

    #[test]
    fn forward_and_reverse_tie_break_are_consistent() {
        // rootfs 与 bind 指向同一宿主目录且长度相等：正向按「后者覆盖」（/m 胜），
        // 反向也必须取同一方，保证正反向互逆。
        let r = Rootfs::new("/same", &[("/same".to_string(), "/m".to_string())]);
        assert_eq!(s(r.host_path_bytes(b"/m/x")), "/same/x");
        assert_eq!(s(r.host_path_bytes(b"/x")), "/same/x");
        assert_eq!(
            r.reverse_host_bytes(b"/same/x").map(s),
            Some("/m/x".to_string())
        );
        // 两个等长 bind 且 guest 不同、host 不同：各自正反互相一致。
        let r2 = Rootfs::new(
            "/root",
            &[
                ("/aaaa".to_string(), "/a".to_string()),
                ("/bbbb".to_string(), "/b".to_string()),
            ],
        );
        assert_eq!(s(r2.host_path_bytes(b"/a/1")), "/aaaa/1");
        assert_eq!(s(r2.host_path_bytes(b"/b/1")), "/bbbb/1");
        assert_eq!(r2.reverse_host_bytes(b"/aaaa/1").map(s), Some("/a/1".to_string()));
        assert_eq!(r2.reverse_host_bytes(b"/bbbb/1").map(s), Some("/b/1".to_string()));
    }

    #[test]
    fn new_bytes_preserves_non_utf8_root_and_binds() {
        let root = b"/data/\xffroot";
        let binds = vec![(b"/data/\xffbind".to_vec(), b"/m\xfe".to_vec())];
        let r = Rootfs::new_bytes(root, &binds);
        assert_eq!(r.host_path_bytes(b"/a"), b"/data/\xffroot/a".to_vec());
        assert_eq!(r.host_path_bytes(b"/m\xfe/b"), b"/data/\xffbind/b".to_vec());
        assert_eq!(
            r.reverse_host_bytes(b"/data/\xffbind/c"),
            Some(b"/m\xfe/c".to_vec())
        );
    }

    #[test]
    fn resolves_dotdot_and_relative() {
        let r = rf();
        let (host, guest) = r.resolve_bytes(b"/usr/bin/../lib/ld.so", b"/", true).unwrap();
        assert_eq!(s(guest), "/usr/lib/ld.so");
        assert_eq!(s(host), "/data/app/rootfs/usr/lib/ld.so");
        let (_, guest) = r.resolve_bytes(b"a/b", b"/root", true).unwrap();
        assert_eq!(s(guest), "/root/a/b");
        let (_, guest) = r.resolve_bytes(b"../etc/x", b"/root/sub", false).unwrap();
        assert_eq!(s(guest), "/root/etc/x");
        let (_, guest) = r.resolve_bytes(b"/../../etc", b"/root", true).unwrap();
        assert_eq!(s(guest), "/etc");
    }

    #[test]
    fn passthrough_keeps_proc_symlinks() {
        let r = rf();
        let (host, guest) = r.resolve_bytes(b"/proc/self/fd/0", b"/", true).unwrap();
        assert_eq!(s(guest), "/proc/self/fd/0");
        assert_eq!(s(host), "/proc/self/fd/0");
        let r2 = Rootfs::new(
            "/data/app/rootfs",
            &[("/sdcard".to_string(), "/sdcard".to_string())],
        );
        let (host2, guest2) = r2.resolve_bytes(b"/sdcard/Download/x", b"/", true).unwrap();
        assert_eq!(s(guest2), "/sdcard/Download/x");
        assert_eq!(s(host2), "/sdcard/Download/x");
    }

    #[test]
    fn join_guest_path_normalizes() {
        assert_eq!(s(Rootfs::join_guest_path_bytes(b"/root", b"a/../b")), "/root/b");
        assert_eq!(s(Rootfs::join_guest_path_bytes(b"/root", b"/etc/x")), "/etc/x");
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
        let r = Rootfs::new_bytes(root.as_os_str().as_bytes(), &[]);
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
        let (host, guest) = r.resolve_bytes(b"/usr/bin/awk", b"/", true).unwrap();
        assert_eq!(s(guest), "/etc/alternatives/awk");
        assert_eq!(s(host), root.join("etc/alternatives/awk").to_str().unwrap());
        let (_, guest2) = r.resolve_bytes(b"/bin/awk2", b"/", true).unwrap();
        assert_eq!(s(guest2), "/usr/bin/wc");
        // no-follow 末分量保留链接本身
        let (host3, guest3) = r.resolve_bytes(b"/bin/awk2", b"/", false).unwrap();
        assert_eq!(s(guest3), "/usr/bin/awk2");
        assert_eq!(s(host3), root.join("usr/bin/awk2").to_str().unwrap());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolve_rejects_embedded_nul_and_overlong_paths() {
        let r = rf();
        assert_eq!(r.resolve_bytes(b"/etc/a\0b", b"/", true), Err(EINVAL));
        let overlong = {
            let mut p = vec![b'/'];
            p.extend(std::iter::repeat(b'a').take(4096));
            p
        };
        assert_eq!(r.resolve_bytes(&overlong, b"/", true), Err(ENAMETOOLONG));
        let max_len = {
            let mut p = vec![b'/'];
            p.extend(std::iter::repeat(b'a').take(4095));
            p
        };
        let (host, guest) = r.resolve_bytes(&max_len, b"/", true).expect("4096 bytes path allowed");
        assert_eq!(guest.len(), 4096);
        assert_eq!(host.len(), "/data/app/rootfs".len() + 4096);
    }

    #[cfg(unix)]
    #[test]
    fn canonicalize_host_bytes_resolves_symlinked_root_and_keeps_missing() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("zd_proot_canon_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("real/rootfs")).unwrap();
        fs::create_dir_all(base.join("real/home")).unwrap();
        symlink(base.join("real"), base.join("alias")).unwrap();
        let via_alias = base.join("alias/rootfs");
        let got = canonicalize_host_bytes(via_alias.as_os_str().as_bytes());
        assert_eq!(got, base.join("real/rootfs").as_os_str().as_bytes());

        // 规范后的 rootfs 与 bind 能反查经 alias 打开的目录 fd 路径（readlink 给的是规范路径）。
        let root = canonicalize_host_bytes(via_alias.as_os_str().as_bytes());
        let home = canonicalize_host_bytes(base.join("alias/home").as_os_str().as_bytes());
        let r = Rootfs::new_bytes(&root, &[(home, b"/root".to_vec())]);
        let fd_path = base.join("real/home/.cache/x");
        assert_eq!(r.reverse_host_bytes(fd_path.as_os_str().as_bytes()), Some(b"/root/.cache/x".to_vec()));

        // 不存在的路径原样返回，不 panic。
        let missing = base.join("alias/nope");
        assert_eq!(
            canonicalize_host_bytes(missing.as_os_str().as_bytes()),
            missing.as_os_str().as_bytes()
        );
        let _ = fs::remove_dir_all(&base);
    }
}
