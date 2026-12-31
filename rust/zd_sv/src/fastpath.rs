// 证道终端第一方原型 · zd_sv M5 fastpath（v2 热路径：openat2 简单路径预检）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:7364-7517（zd_fast_simple_rel / zd_fast_open_simple /
// zd_fast_stat_simple / zd_fast_readlink_simple）。任何失败都回退原有
// resolve_at() 逐组件解析器（返回 0），不改变错误码与路径/exec 语义。

use crate::abi;
use crate::m5abi as m;
use crate::state;
use crate::sys;
use crate::userptr;

/// openat2 RESOLVE 标志组合（BENEATH|NO_SYMLINKS|NO_MAGICLINKS|NO_XDEV）。
fn fast_resolve() -> u64 {
    (m::RESOLVE_BENEATH | m::RESOLVE_NO_SYMLINKS | m::RESOLVE_NO_MAGICLINKS | m::RESOLVE_NO_XDEV) as u64
}

/// C `zd_fast_simple_rel`（zd_sv.c:7370）。
/// 返回 Some((base_fd, rel 字节, comp 数)) 或 None（不适用，走全解析器）。
pub fn fast_simple_rel(path: &[u8]) -> Option<(i32, usize, usize)> {
    // path 为 NUL 结尾前的内容字节；C 以 const char* 语义逐字符判断。
    if path.first() != Some(&b'/') || path.len() < 2 {
        return None;
    }
    let plen = path.len();
    if plen >= 2048 || path[plen - 1] == b'/' {
        return None;
    }
    let mut comps: usize = 0;
    let mut p = 1usize;
    while p < path.len() {
        let cs = p;
        while p < path.len() && path[p] != b'/' {
            p += 1;
        }
        let cl = p - cs;
        if cl == 0 || cl > 255 {
            return None;
        }
        if cl == 1 && path[cs] == b'.' {
            return None;
        }
        if cl == 2 && path[cs] == b'.' && path[cs + 1] == b'.' {
            return None;
        }
        comps += 1;
        if p < path.len() && path[p] == b'/' {
            if p + 1 >= path.len() || path[p + 1] == b'/' {
                return None;
            }
            p += 1;
        }
    }
    sys::ensure_rootfd();
    let rootfd = sys::rootfd();
    if rootfd < 0 {
        return None;
    }
    let mut base_fd = rootfd;
    let mut rel_off = 1usize;
    // match_bind（最长 guest 前缀）。
    let mut best: i32 = -1;
    let mut best_len: usize = 0;
    let nb = sys::bind_count();
    for i in 0..nb {
        let g = sys::bind_guest(i);
        let n = g.len();
        if n == 0 || n <= best_len {
            continue;
        }
        if path.len() >= n
            && &path[..n] == g
            && (path.len() == n || path[n] == b'/')
        {
            best = i as i32;
            best_len = n;
        }
    }
    if best >= 0 {
        sys::ensure_bindfd(best as usize);
        let bfd = sys::bind_fd(best as usize);
        let kind = sys::bind_kind(best as usize);
        if kind != abi::ZD_BIND_NORMAL {
            return None;
        }
        if bfd < 0 || path.len() <= best_len || path[best_len] != b'/' || best_len + 1 >= path.len() {
            return None;
        }
        base_fd = bfd;
        rel_off = best_len + 1;
    }
    if rel_off >= path.len() {
        return None;
    }
    Some((base_fd, rel_off, comps))
}

/// C `zd_fast_open_simple`（zd_sv.c:7410）。返回 Some(fd) 表示已处理。
pub fn fast_open_simple(path: &[u8], flags: i32, mode: u64) -> Option<i64> {
    let (base_fd, rel_off, comps) = fast_simple_rel(path)?;
    let need_mode = (flags & abi::O_CREAT) != 0 || (flags & abi::O_TMPFILE) == abi::O_TMPFILE;
    let how = OpenHow {
        flags: flags as u64,
        mode: if need_mode { mode & 0o7777 } else { 0 },
        resolve: fast_resolve(),
    };
    let fd = sys::gate6(
        m::NR_OPENAT2,
        base_fd as i64,
        (path.as_ptr() as usize + rel_off) as i64,
        &how as *const OpenHow as i64,
        core::mem::size_of::<OpenHow>() as i64,
        0,
        0,
    );
    if fd < 0 {
        return None;
    }
    if state::STATS_ENABLED.load(core::sync::atomic::Ordering::Relaxed) != 0 {
        state::stats_inc(0); // resolve_calls
        // resolve_steps += comps（C 直接加 comps；这里逐次循环保持计数核等价）。
        for _ in 0..comps {
            state::stats_inc(1);
        }
    }
    Some(fd)
}

/// C `struct zd_open_how` 的 Rust 镜像（24 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenHow {
    pub flags: u64,
    pub mode: u64,
    pub resolve: u64,
}

const _: () = assert!(core::mem::size_of::<OpenHow>() == 24);

/// C `zd_fast_stat_simple`（zd_sv.c:7437）。返回 Some(ret) 表示已处理。
pub fn fast_stat_simple(path: &[u8], follow: bool, guest_flags: i64, guest_st: usize) -> Option<i64> {
    let known_flags = (m::AT_SYMLINK_NOFOLLOW | m::AT_EMPTY_PATH) as u64;
    if (guest_flags as u64) & !known_flags != 0 {
        return None;
    }
    let (base_fd, rel_off, comps) = fast_simple_rel(path)?;
    let how = OpenHow {
        flags: (abi::O_PATH | abi::O_CLOEXEC | if follow { 0 } else { abi::O_NOFOLLOW }) as u64,
        mode: 0,
        resolve: fast_resolve(),
    };
    let pfd = sys::gate6(
        m::NR_OPENAT2,
        base_fd as i64,
        (path.as_ptr() as usize + rel_off) as i64,
        &how as *const OpenHow as i64,
        core::mem::size_of::<OpenHow>() as i64,
        0,
        0,
    );
    if pfd < 0 {
        return None;
    }
    let mut st = abi::Stat::zeroed();
    let fr = sys::gate6(m::NR_FSTAT, pfd, &mut st as *mut abi::Stat as i64, 0, 0, 0, 0);
    let _ = sys::gate6(m::NR_CLOSE, pfd, 0, 0, 0, 0, 0);
    if fr < 0 {
        return None;
    }
    if state::FAKE_ROOT.load(core::sync::atomic::Ordering::Relaxed) != 0 {
        st.st_uid = 0;
        st.st_gid = 0;
    }
    let ret = if userptr::user_write(guest_st, sys::bytes_of(&st)) != 0 {
        -(abi::EFAULT as i64)
    } else {
        0
    };
    if state::STATS_ENABLED.load(core::sync::atomic::Ordering::Relaxed) != 0 {
        state::stats_inc(0);
        for _ in 0..comps {
            state::stats_inc(1);
        }
    }
    Some(ret)
}

/// C `zd_fast_readlink_simple`（zd_sv.c:7477）。返回 Some(ret) 表示已处理。
pub fn fast_readlink_simple(path: &[u8], guest_buf: usize, bufsiz: usize) -> Option<i64> {
    let (base_fd, rel_off, comps) = fast_simple_rel(path)?;
    let rel = &path[rel_off..];
    let mut slash: Option<usize> = None;
    for (i, &c) in rel.iter().enumerate() {
        if c == b'/' {
            slash = Some(i);
        }
    }
    let mut pfd: i32 = -1;
    let mut name_addr = (path.as_ptr() as usize) + rel_off;
    if let Some(si) = slash {
        let plen = si;
        if plen == 0 || plen >= 2048 {
            return None;
        }
        let mut parent = [0u8; 2048];
        parent[..plen].copy_from_slice(&rel[..plen]);
        let how = OpenHow {
            flags: (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC | abi::O_NOFOLLOW) as u64,
            mode: 0,
            resolve: fast_resolve(),
        };
        let fd = sys::gate6(
            m::NR_OPENAT2,
            base_fd as i64,
            parent.as_ptr() as i64,
            &how as *const OpenHow as i64,
            core::mem::size_of::<OpenHow>() as i64,
            0,
            0,
        );
        if fd < 0 {
            return None;
        }
        pfd = fd as i32;
        name_addr = (path.as_ptr() as usize) + rel_off + si + 1;
    }
    let rr = sys::gate6(
        m::NR_READLINKAT,
        if pfd >= 0 { pfd as i64 } else { base_fd as i64 },
        name_addr as i64,
        guest_buf as i64,
        bufsiz as i64,
        0,
        0,
    );
    if pfd >= 0 {
        let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
    }
    if state::STATS_ENABLED.load(core::sync::atomic::Ordering::Relaxed) != 0 {
        state::stats_inc(0);
        for _ in 0..comps {
            state::stats_inc(1);
        }
    }
    Some(rr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_rel_rejects_unsuitable_paths() {
        // 空路径/相对路径/以 / 结尾/含 . 或 ..：一律 None（回退全解析器）。
        assert!(fast_simple_rel(b"").is_none());
        assert!(fast_simple_rel(b"/").is_none());
        assert!(fast_simple_rel(b"rel/path").is_none());
        assert!(fast_simple_rel(b"/a/b/").is_none());
        assert!(fast_simple_rel(b"/a/./b").is_none());
        assert!(fast_simple_rel(b"/a/../b").is_none());
        assert!(fast_simple_rel(b"/a//b").is_none());
        // /usr/bin/python3.13 在无 binds 的 host 桩下（rootfd=-1）也回退。
        assert!(fast_simple_rel(b"/usr/bin/python3.13").is_none());
    }

    #[test]
    fn open_how_layout() {
        assert_eq!(core::mem::size_of::<OpenHow>(), 24);
    }
}
