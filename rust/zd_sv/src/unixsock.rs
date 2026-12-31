// 证道终端第一方原型 · zd_sv M5 unixsock（AF_UNIX 地址翻译 / linkat 复制兜底）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:6965-7243（zdsv_msghdr_iov_total / translate_unix_sockaddr /
// unix_stored_to_guest / unix_rewrite_local / unix_copy_addr_to_guest /
// copy_link_fallback）。逐分支等价迁移；错误码/fail-closed 语义不变。

use crate::abi;
use crate::m5abi as m;
use crate::resolve;
use crate::sys;
use crate::util;
use crate::userptr;

/// C `struct zd_msghdr` 的 Rust 镜像（探针核验 56 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Msghdr {
    pub msg_name: u64,
    pub msg_namelen: u32,
    pub pad1: u32,
    pub msg_iov: u64,
    pub msg_iovlen: u64,
    pub msg_control: u64,
    pub msg_controllen: u64,
    pub msg_flags: u32,
    pub pad2: u32,
}

const _: () = assert!(core::mem::size_of::<Msghdr>() == 56);
const _: () = assert!(core::mem::offset_of!(Msghdr, msg_iov) == 16);
const _: () = assert!(core::mem::offset_of!(Msghdr, msg_flags) == 48);

/// C `struct zd_mmsghdr` 的 Rust 镜像（64 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Mmsghdr {
    pub msg: Msghdr,
    pub msg_len: u32,
    pub pad: u32,
}

const _: () = assert!(core::mem::size_of::<Mmsghdr>() == 64);
const _: () = assert!(core::mem::offset_of!(Mmsghdr, msg_len) == 56);

/// C `struct sockaddr_un` 的 Rust 镜像（110 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SockaddrUn {
    pub family: u16,
    pub path: [u8; 108],
}

const _: () = assert!(core::mem::size_of::<SockaddrUn>() == 110);

/// C `zdsv_msghdr_iov_total`（zd_sv.c:6965）。
pub fn msghdr_iov_total(mh: &Msghdr, total: &mut usize) -> i32 {
    *total = 0;
    if mh.msg_iovlen == 0 {
        return 0;
    }
    if mh.msg_iovlen > 1024 {
        return -(abi::EMSGSIZE as i32);
    }
    if mh.msg_iov == 0 {
        return -(abi::EFAULT as i32);
    }
    let mut off: usize = 0;
    let mut rem = mh.msg_iovlen as usize;
    while rem != 0 {
        // 16 项一组的 iovec 暂存（C 用 struct zd_iovec iov[16]）。
        let cnt = if rem > 16 { 16 } else { rem };
        let mut iov = [0u8; 16 * 16]; // 16 × sizeof(zd_iovec=16)
        if userptr::user_read(&mut iov, (mh.msg_iov as usize) + off * 16, cnt * 16) != 0 {
            return -(abi::EFAULT as i32);
        }
        for i in 0..cnt {
            let base = i * 16;
            let l = u64::from_le_bytes([
                iov[base + 8], iov[base + 9], iov[base + 10], iov[base + 11],
                iov[base + 12], iov[base + 13], iov[base + 14], iov[base + 15],
            ]);
            if usize::MAX - *total < l as usize {
                return -(abi::EMSGSIZE as i32);
            }
            *total += l as usize;
        }
        off += cnt;
        rem -= cnt;
    }
    0
}

/// C `translate_unix_sockaddr`（zd_sv.c:6997）。
/// 返回 0 = 已翻译；1 = 原样透传（非 UNIX/abstract/未命名）；负数 = errno。
#[allow(clippy::too_many_arguments)]
pub fn translate_unix_sockaddr(
    uaddr: usize,
    ulen: u32,
    is_bind: bool,
    follow_final: bool,
    out: &mut SockaddrUn,
    outlen: &mut u32,
    mut out_pin_fd: Option<&mut i32>,
) -> i32 {
    if let Some(o) = out_pin_fd.as_mut() {
        **o = -1;
    }
    if uaddr == 0 {
        return -(abi::EFAULT as i32);
    }
    if (ulen as usize) < m::SIZEOF_SA_FAMILY as usize {
        return 1;
    }
    let mut fam_buf = [0u8; 2];
    if userptr::user_read(&mut fam_buf, uaddr, 2) != 0 {
        return -(abi::EFAULT as i32);
    }
    let fam = u16::from_le_bytes(fam_buf);
    if fam as i64 != m::AF_UNIX {
        return 1;
    }
    let off = m::OFF_SOCKADDR_UN_PATH as usize;
    if (ulen as usize) <= off {
        return 1;
    }
    if (ulen as usize) > m::SIZEOF_SOCKADDR_UN as usize {
        return -(abi::EINVAL as i32);
    }
    let mut raw = [0u8; 110];
    if userptr::user_read(&mut raw[..ulen as usize], uaddr, ulen as usize) != 0 {
        return -(abi::EFAULT as i32);
    }
    let mut path = [0u8; 109];
    let plen = (ulen as usize) - off;
    if plen > path.len() - 1 {
        return -(abi::EINVAL as i32);
    }
    path[..plen].copy_from_slice(&raw[off..off + plen]);
    if path[0] == 0 {
        return 1; // abstract namespace or unnamed
    }

    let mut abspath = [0u8; 2048];
    let rr = if path[0] == b'/' {
        let src = util::zslen_slice(&path[..plen]);
        util::zscpy(&mut abspath, src)
    } else {
        resolve::guest_abs_for_at(abi::AT_FDCWD, Some(&path[..plen]), &mut abspath)
    };
    if rr != 0 {
        return rr;
    }
    let abspath = util::content(&abspath);

    if is_bind {
        let mut dfd = -1i32;
        let mut owned = 0i32;
        let mut ro = 0i32;
        let mut name = [0u8; 256];
        let rr = resolve::resolve_abs_ex(
            abspath,
            false,
            false,
            false,
            false,
            &mut dfd,
            Some(&mut owned),
            &mut name,
            Some(&mut ro),
        );
        if rr != 0 {
            return rr;
        }
        if ro != 0 {
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            return -(abi::EACCES as i32);
        }
        let mut dirhost = [0u8; 2048];
        let rr2 = resolve::fd_to_host_path(dfd, &mut dirhost);
        if owned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
        }
        if rr2 != 0 {
            return rr2;
        }
        let dh = util::content(&dirhost);
        if dh.first() != Some(&b'/') {
            return -(abi::EACCES as i32);
        }
        let mut spath = [0u8; 2048];
        if util::zscpy(&mut spath, dh) != 0
            || util::zscat(&mut spath, b"/") != 0
            || util::zscat(&mut spath, util::content(&name)) != 0
        {
            return -(abi::ENAMETOOLONG as i32);
        }
        let s = util::content(&spath);
        let hl = s.len();
        if hl + 1 > out.path.len() {
            return -(abi::ENAMETOOLONG as i32);
        }
        *out = SockaddrUn { family: m::AF_UNIX as u16, path: [0; 108] };
        out.path[..hl + 1].copy_from_slice(&s[..hl + 1]);
        *outlen = (off + hl + 1) as u32;
        return 0;
    }

    for _attempt in 0..8 {
        let mut dfd = -1i32;
        let mut owned = 0i32;
        let mut ro = 0i32;
        let mut name = [0u8; 256];
        let rr = resolve::resolve_abs_ex(
            abspath,
            follow_final,
            false,
            false,
            false,
            &mut dfd,
            Some(&mut owned),
            &mut name,
            Some(&mut ro),
        );
        if rr != 0 {
            return rr;
        }
        if ro != 0 {
            if owned != 0 {
                let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
            }
            return -(abi::EACCES as i32);
        }
        let mut pfd = -1i32;
        let pin = resolve::open_pinned_final(dfd, util::content(&name), &mut pfd);
        if owned != 0 {
            let _ = sys::gate6(m::NR_CLOSE, dfd as i64, 0, 0, 0, 0, 0);
        }
        if pin == -(abi::EAGAIN as i32) {
            continue;
        }
        if pin != 0 {
            return pin;
        }
        let mut spath = [0u8; 64];
        let pn = resolve::fd_proc_path(pfd, &mut spath);
        if pn != 0 {
            let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
            return pn;
        }
        let s = util::content(&spath);
        let hl = s.len();
        if hl + 1 > out.path.len() {
            let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
            return -(abi::ENAMETOOLONG as i32);
        }
        *out = SockaddrUn { family: m::AF_UNIX as u16, path: [0; 108] };
        out.path[..hl + 1].copy_from_slice(&s[..hl + 1]);
        *outlen = (off + hl + 1) as u32;
        match out_pin_fd {
            Some(o) => *o = pfd,
            None => {
                let _ = sys::gate6(m::NR_CLOSE, pfd as i64, 0, 0, 0, 0, 0);
            }
        }
        return 0;
    }
    -(abi::ELOOP as i32)
}

/// C `unix_stored_to_guest`（zd_sv.c:7101）。
pub fn stored_to_guest(stored: &[u8], out: &mut [u8]) -> i32 {
    if stored.first() != Some(&b'/') {
        return -(abi::EACCES as i32);
    }
    // Reject only procfs fd-magic strings; a literal rootfs filename ending
    // in " (deleted)" is a valid guest socket name and must still map back.
    if util::zsncmp(stored, b"/proc/self/fd/", 14) == 0 {
        return -(abi::EACCES as i32);
    }
    let rr = resolve::host_path_to_guest(stored, out);
    if rr == 0 {
        0
    } else if rr < 0 {
        rr
    } else {
        -(abi::EACCES as i32)
    }
}

/// C `unix_rewrite_local`（zd_sv.c:7114）。
pub fn rewrite_local(rawp: &[u8], rawlen: u32, out: &mut SockaddrUn, outlen: &mut u32) -> i32 {
    let off = m::OFF_SOCKADDR_UN_PATH as usize;
    if rawp.is_empty() || (rawlen as usize) < m::SIZEOF_SA_FAMILY as usize {
        return 1;
    }
    let fam = u16::from_le_bytes([rawp[0], rawp[1]]);
    if fam as i64 != m::AF_UNIX {
        return 1;
    }
    if (rawlen as usize) <= off {
        return 1;
    }
    let mut rl = (rawlen as usize).min(m::SIZEOF_SOCKADDR_UN as usize);
    let mut maxp = rl - off;
    if maxp > 108 {
        maxp = 108;
    }
    let p = &rawp[off..];
    if p.first() == Some(&0) {
        return 1;
    }
    let mut plen = 0usize;
    while plen < maxp && p[plen] != 0 {
        plen += 1;
    }
    if plen == 0 {
        return -(abi::EACCES as i32);
    }
    let mut stored = [0u8; 109];
    stored[..plen].copy_from_slice(&p[..plen]);
    let mut guest = [0u8; 2048];
    let rr = stored_to_guest(&stored[..plen], &mut guest);
    if rr != 0 {
        return rr;
    }
    let g = util::content(&guest);
    let gl = g.len();
    if gl + 1 > out.path.len() {
        return -(abi::ENAMETOOLONG as i32);
    }
    *out = SockaddrUn { family: m::AF_UNIX as u16, path: [0; 108] };
    out.path[..gl + 1].copy_from_slice(&g[..gl + 1]);
    *outlen = (off + gl + 1) as u32;
    let _ = rl;
    0
}

/// C `unix_copy_addr_to_guest`（zd_sv.c:7153）。
pub fn copy_addr_to_guest(ubuf: usize, ulenp: usize, cap: u32, rawp: &[u8], rawlen: u32) -> i32 {
    if ubuf == 0 || ulenp == 0 {
        return -(abi::EFAULT as i32);
    }
    let mut out = SockaddrUn { family: 0, path: [0; 108] };
    let mut outlen = rawlen;
    let rw = rewrite_local(rawp, rawlen, &mut out, &mut outlen);
    if rw < 0 {
        return rw;
    }
    let src: &[u8] = if rw == 0 {
        sys::bytes_of(&out)
    } else {
        rawp
    };
    let srclen = if rw == 0 { outlen as usize } else { rawlen as usize };
    let cp = srclen.min(cap as usize);
    if cp != 0 && userptr::user_write(ubuf, &src[..cp]) != 0 {
        return -(abi::EFAULT as i32);
    }
    if userptr::user_write(ulenp, &outlen.to_le_bytes()) != 0 {
        return -(abi::EFAULT as i32);
    }
    0
}

/// C `copy_link_fallback`（zd_sv.c:7173）：App 域 SELinux 拒绝硬链时的复制兜底。
pub fn copy_link_fallback(odfd: i32, oname: &[u8], ndfd: i32, nname: &[u8], flags: i32) -> i32 {
    if oname.is_empty() || nname.is_empty() {
        return -(abi::EACCES as i32);
    }
    let follow_old = (flags & m::AT_SYMLINK_FOLLOW as i32) != 0;
    if !follow_old {
        let mut lbuf = [0u8; 1024];
        let ln = sys::gate6(
            m::NR_READLINKAT,
            odfd as i64,
            oname.as_ptr() as i64,
            lbuf.as_mut_ptr() as i64,
            (lbuf.len() - 1) as i64,
            0,
            0,
        );
        if ln > 0 {
            if ln >= (lbuf.len() - 1) as i64 {
                return -(abi::ENAMETOOLONG as i32);
            }
            return sys::gate6(
                m::NR_SYMLINKAT,
                lbuf.as_ptr() as i64,
                ndfd as i64,
                nname.as_ptr() as i64,
                0,
                0,
                0,
            ) as i32;
        }
        if ln < 0 && ln != -(abi::EINVAL as i64) && ln != -(abi::ENOENT as i64) {
            return ln as i32;
        }
    }
    let oflags = abi::O_RDONLY | abi::O_CLOEXEC | if follow_old { 0 } else { abi::O_NOFOLLOW };
    let sfd = sys::gate6(m::NR_OPENAT, odfd as i64, oname.as_ptr() as i64, oflags as i64, 0, 0, 0);
    if sfd < 0 {
        return sfd as i32;
    }
    let mut st = abi::Stat::zeroed();
    let fr = sys::gate6(m::NR_FSTAT, sfd, &mut st as *mut abi::Stat as i64, 0, 0, 0, 0);
    if fr < 0 {
        let _ = sys::gate6(m::NR_CLOSE, sfd, 0, 0, 0, 0, 0);
        return fr as i32;
    }
    if (st.st_mode & abi::S_IFMT) != abi::S_IFREG {
        let _ = sys::gate6(m::NR_CLOSE, sfd, 0, 0, 0, 0, 0);
        return -(abi::EPERM as i32);
    }
    let dfd = sys::gate6(
        m::NR_OPENAT,
        ndfd as i64,
        nname.as_ptr() as i64,
        (abi::O_WRONLY | abi::O_CREAT | abi::O_EXCL | abi::O_CLOEXEC | abi::O_NOFOLLOW) as i64,
        (st.st_mode & 0o7777) as i64,
        0,
        0,
    );
    if dfd < 0 {
        let _ = sys::gate6(m::NR_CLOSE, sfd, 0, 0, 0, 0, 0);
        return dfd as i32;
    }
    let mut err = 0i32;
    let mut off: u64 = 0;
    let mut buf = [0u8; 8192];
    while off < st.st_size as u64 {
        let want = ((st.st_size as u64 - off) as usize).min(buf.len());
        let rn = loop {
            let r = sys::gate6(
                m::NR_PREAD64,
                sfd,
                buf.as_ptr() as i64,
                want as i64,
                off as i64,
                0,
                0,
            );
            if r < 0 && r == -(abi::EINTR as i64) {
                continue;
            }
            break r;
        };
        if rn <= 0 {
            err = if rn < 0 { rn as i32 } else { -(abi::EIO as i32) };
            break;
        }
        let mut done = 0usize;
        while done < rn as usize {
            let wn = loop {
                let w = sys::gate6(
                    m::NR_PWRITE64,
                    dfd,
                    (buf.as_ptr() as usize + done) as i64,
                    (rn as usize - done) as i64,
                    (off as usize + done) as i64,
                    0,
                    0,
                );
                if w < 0 && w == -(abi::EINTR as i64) {
                    continue;
                }
                break w;
            };
            if wn <= 0 {
                err = if wn < 0 { wn as i32 } else { -(abi::EIO as i32) };
                break;
            }
            done += wn as usize;
        }
        if err != 0 {
            break;
        }
        off += rn as u64;
    }
    if err == 0 {
        let cr = sys::gate6(
            m::NR_FCHMODAT,
            ndfd as i64,
            nname.as_ptr() as i64,
            (st.st_mode & 0o7777) as i64,
            0,
            0,
            0,
        );
        if cr < 0 {
            err = cr as i32;
        }
    }
    let _ = sys::gate6(m::NR_CLOSE, dfd, 0, 0, 0, 0, 0);
    let _ = sys::gate6(m::NR_CLOSE, sfd, 0, 0, 0, 0, 0);
    if err != 0 {
        let _ = sys::gate6(m::NR_UNLINKAT, ndfd as i64, nname.as_ptr() as i64, 0, 0, 0, 0);
        return err;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_layouts_match_c_probe() {
        assert_eq!(core::mem::size_of::<Msghdr>(), m::SIZEOF_ZD_MSGHDR as usize);
        assert_eq!(core::mem::size_of::<Mmsghdr>(), m::SIZEOF_ZD_MMSGHDR as usize);
        assert_eq!(core::mem::size_of::<SockaddrUn>(), m::SIZEOF_SOCKADDR_UN as usize);
        assert_eq!(core::mem::offset_of!(Msghdr, msg_name), m::OFF_MSGHDR_NAME as usize);
        assert_eq!(core::mem::offset_of!(Msghdr, msg_iovlen), m::OFF_MSGHDR_IOVLEN as usize);
        assert_eq!(core::mem::offset_of!(Mmsghdr, msg_len), m::OFF_MMSGHDR_MSGLEN as usize);
    }

    #[test]
    fn stored_to_guest_rejects_proc_magic() {
        let mut out = [0u8; 64];
        assert_eq!(stored_to_guest(b"/proc/self/fd/7", &mut out), -(abi::EACCES as i32));
        assert_eq!(stored_to_guest(b"relative/path", &mut out), -(abi::EACCES as i32));
    }
}
