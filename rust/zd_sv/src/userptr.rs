// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::userptr` —— M4 exec 依赖：guest 指针安全拷贝（原 `zd_sv.c:2654-2712`、
//! `4500-4547`；`zdsv_user_read/write/strcpy/copy_user_vec` + `pread_exact`）。
//!
//! 语义与 C oracle 逐项一致：
//! - guest 指针一律经 `process_vm_readv/writev`（以本线程 tid 寻址，规避已退出
//!   group leader 的僵尸 mm 问题）拷贝，不让 SIGSEGV 打死进程；失败 `-EFAULT`；
//! - `user_strcpy` 按页边界分块读取（避免在合法串恰好结束于映射页尾时触碰未映射页）；
//! - `copy_user_vec` 把 guest argv/envp 指针数组指向的串复制到引擎静态缓冲
//!   （`ENAMETOOLONG` 归一为 `-E2BIG`，与 Linux exec 报错一致）；
//! - 本模块零 `unsafe`（指针/切片/引擎态访问均在 `zd_sv::sys` 边界内）。

use crate::abi;
use crate::exec_abi as eabi;
use crate::sys;

/// C `struct zdsv_iovec_u { void *iov_base; size_t iov_len; }`（16 字节）。
#[repr(C)]
struct IoVecU {
    iov_base: *mut u8,
    iov_len: usize,
}

const _: () = assert!(core::mem::size_of::<IoVecU>() == 16);

/// C `zdsv_user_read`（zd_sv.c:3088）。
pub fn user_read(dst: &mut [u8], usrc: usize, len: usize) -> i32 {
    if len == 0 {
        return 0;
    }
    if usrc == 0 {
        return -abi::EFAULT;
    }
    if dst.len() < len {
        return -abi::EFAULT;
    }
    let mut li = IoVecU {
        iov_base: dst.as_mut_ptr(),
        iov_len: len,
    };
    let mut ri = IoVecU {
        iov_base: usrc as *mut u8,
        iov_len: len,
    };
    let self_tid = sys::gate6(abi::NR_GETTID, 0, 0, 0, 0, 0, 0);
    let n = sys::gate6(
        eabi::NR_PROCESS_VM_READV,
        self_tid,
        &mut li as *mut IoVecU as i64,
        1,
        &mut ri as *mut IoVecU as i64,
        1,
        0,
    );
    if n == len as i64 {
        0
    } else {
        -abi::EFAULT
    }
}

/// C `zdsv_user_write`（zd_sv.c:3100）。
pub fn user_write(udst: usize, src: &[u8]) -> i32 {
    if src.is_empty() {
        return 0;
    }
    if udst == 0 {
        return -abi::EFAULT;
    }
    let mut li = IoVecU {
        iov_base: src.as_ptr() as *mut u8,
        iov_len: src.len(),
    };
    let mut ri = IoVecU {
        iov_base: udst as *mut u8,
        iov_len: src.len(),
    };
    let self_tid = sys::gate6(abi::NR_GETTID, 0, 0, 0, 0, 0, 0);
    let n = sys::gate6(
        eabi::NR_PROCESS_VM_WRITEV,
        self_tid,
        &mut li as *mut IoVecU as i64,
        1,
        &mut ri as *mut IoVecU as i64,
        1,
        0,
    );
    if n == src.len() as i64 {
        0
    } else {
        -abi::EFAULT
    }
}

/// `user_strcpy` 页粒度裁剪用的页大小：必须是 2 的幂且 ≥4096；畸形 auxv 回落 4096，
/// 避免 `pg - (addr & (pg - 1))` 下溢（release 开 `overflow-checks` 会 abort）。
fn pagesz_for_strcpy(raw: usize) -> usize {
    if raw >= 4096 && raw.is_power_of_two() {
        raw
    } else {
        4096
    }
}

/// C `zdsv_user_strcpy`（zd_sv.c:4899）：页粒度读取 guest NUL 结尾串到 dst。
pub fn user_strcpy(dst: &mut [u8], usrc: usize) -> i32 {
    if usrc == 0 {
        return -abi::EFAULT;
    }
    let cap = dst.len();
    if cap <= 1 {
        return -abi::ENAMETOOLONG;
    }
    let pg = pagesz_for_strcpy(sys::pagesz() as usize);
    let mut off = 0usize;
    while off + 1 < cap {
        let addr = usrc.wrapping_add(off);
        let page_left = pg - (addr & (pg - 1));
        let mut want = cap - 1 - off;
        if want > page_left {
            want = page_left;
        }
        let rr = user_read(&mut dst[off..off + want], addr, want);
        if rr != 0 {
            return rr;
        }
        for i in 0..want {
            if dst[off + i] == 0 {
                return 0;
            }
        }
        off += want;
    }
    -abi::ENAMETOOLONG
}

/// C `zdsv_copy_user_vec`（zd_sv.c:4921）：把 guest argv/envp 向量复制进静态缓冲。
/// `uvec` 为 guest 指针数组地址（0 = NULL）；`out` 为 C 侧输出指针数组（容量 max_out）。
pub fn copy_user_vec(uvec: usize, out: sys::PtrMutList, buf: &mut [u8], used: &mut usize) -> i32 {
    let max_out = out.cap();
    out.zero_all();
    if uvec == 0 {
        return 0;
    }
    let cap = buf.len();
    for i in 0..max_out {
        let mut up: usize = 0;
        let rr = user_read(
            sys::bytes_mut_of(&mut up),
            uvec + i * core::mem::size_of::<usize>(),
            core::mem::size_of::<usize>(),
        );
        if rr != 0 {
            return rr;
        }
        if up == 0 {
            return 0;
        }
        if i + 1 >= max_out {
            return -eabi::E2BIG as i32;
        }
        if *used >= cap {
            return -eabi::E2BIG as i32;
        }
        let rr = user_strcpy(&mut buf[*used..], up);
        // Linux reports an overlong argv/envp string or total argument copy
        // as E2BIG rather than ENAMETOOLONG; align the error code.
        if rr == -abi::ENAMETOOLONG {
            return -eabi::E2BIG as i32;
        }
        if rr != 0 {
            return rr;
        }
        out.set(i, buf[*used..].as_ptr() as usize);
        let mut l = 0usize;
        while *used + l < cap && buf[*used + l] != 0 {
            l += 1;
        }
        *used += l + 1;
    }
    -eabi::E2BIG as i32
}

/// C `pread_exact`（zd_sv.c:4947）：向地址 dst 精确读入 len 字节。
pub fn pread_exact(fd: i32, dst: usize, len: usize, off: u64) -> i32 {
    let mut done = 0usize;
    let mut off = off;
    while done < len {
        let r = sys::gate6(
            eabi::NR_PREAD64,
            fd as i64,
            (dst + done) as i64,
            (len - done) as i64,
            off as i64,
            0,
            0,
        );
        if r <= 0 {
            return if r < 0 { r as i32 } else { -abi::EIO };
        }
        done += r as usize;
        off = off.wrapping_add(r as u64);
    }
    0
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    #[test]
    fn zero_len_and_null_fail_closed() {
        let mut d = [0u8; 8];
        assert_eq!(user_read(&mut d, 0, 0), 0);
        assert_eq!(user_read(&mut d, 0x1000, 1), -abi::EFAULT);
        assert_eq!(user_write(0x1000, &[]), 0);
        assert_eq!(user_write(0, b"x"), -abi::EFAULT);
        assert_eq!(user_strcpy(&mut d, 0), -abi::EFAULT);
        assert_eq!(user_strcpy(&mut [0u8; 1], 0x1000), -abi::ENAMETOOLONG);
    }

    #[test]
    fn strcpy_pagesz_falls_back_on_malformed_auxv() {
        assert_eq!(pagesz_for_strcpy(0), 4096);
        assert_eq!(pagesz_for_strcpy(1), 4096);
        assert_eq!(pagesz_for_strcpy(4097), 4096);
        assert_eq!(pagesz_for_strcpy(0x6000), 4096);
        assert_eq!(pagesz_for_strcpy(4096), 4096);
        assert_eq!(pagesz_for_strcpy(16384), 16384);
        assert_eq!(pagesz_for_strcpy(65536), 65536);
    }
}
