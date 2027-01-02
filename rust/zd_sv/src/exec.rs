// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::exec` —— M4：C oracle `tools/zd-sv/zd_sv.c` exec/ELF 区（原 4562-6183 行，
//! `open_guest_file_follow` … `emulate_vfork_clone`）的逐函数等价迁移。
//!
//! 迁移口径：
//! - ELF 解析/映射（PT_LOAD/PT_INTERP/PT_PHDR、W^X 逐页 mprotect、保护页隔离）、
//!   self-maps 基线快照与旧 guest 匿名映射回收、exec 锁与线程清理、CLOEXEC 关闭、
//!   信号复位、shebang 展开、AT_RANDOM 刷新、exec 栈/auxv 构造、vfork/clone 模拟
//!   逐分支对齐 C oracle；
//! - 本模块零 `unsafe`；引擎态全局、任意地址内存写、ucontext 寄存器/栈指针与
//!   raw syscall 门全部经 `zd_sv::sys`（唯一 unsafe 边界）；
//! - 与 C 的差异仅限语言层（切片/索引表达指针遍历；`at()` 越过内容等价于读 NUL）。

use crate::abi;
use crate::exec_abi as e;
use crate::resolve;
use crate::sys;
use crate::util::{zscpy, zsncmp};
use crate::userptr;

// --- errno（与 C 同值，由 exec ABI 自检逐项校验） ---
const ENOENT: i32 = e::ENOENT as i32;
const EIO: i32 = e::EIO as i32;
const EACCES: i32 = e::EACCES as i32;
const EFAULT: i32 = e::EFAULT as i32;
const EAGAIN: i32 = e::EAGAIN as i32;
const EEXIST: i32 = e::EEXIST as i32;
const EINVAL: i32 = e::EINVAL as i32;
const ELOOP: i32 = e::ELOOP as i32;
const ENAMETOOLONG: i32 = abi::ENAMETOOLONG;
const ENOSYS: i32 = e::ENOSYS as i32;
const ENOMEM: i32 = e::ENOMEM as i32;
const EPERM: i32 = e::EPERM as i32;
const EBADF: i32 = e::EBADF as i32;
const E2BIG: i32 = e::E2BIG as i32;
const ENOEXEC: i32 = e::ENOEXEC as i32;
const ECHILD: i32 = e::ECHILD as i32;
const EINTR: i32 = e::EINTR as i32;
const ESRCH: i32 = e::ESRCH as i32;

const ZD_MAX_PATH: usize = abi::ZD_MAX_PATH;
const ZD_MAX_PHDR: usize = 32;
const ZD_MAX_EXEC_VEC: usize = e::ZD_MAX_EXEC_VEC as usize;
const ZD_MAX_EXEC_ITEMS: usize = e::ZD_MAX_EXEC_ITEMS as usize;
const ZD_EXEC_STR_CAP: usize = e::ZD_EXEC_STR_CAP as usize;
const ZD_MAX_SHEBANG_DEPTH: i32 = e::ZD_MAX_SHEBANG_DEPTH as i32;
const ZD_MAX_BASE_MAPS: usize = e::ZD_MAX_BASE_MAPS as usize;
const ZD_MAX_RECLAIM_KEEP: usize = e::ZD_MAX_RECLAIM_KEEP as usize;
const ZD_MAX_TIMERS: usize = e::ZD_MAX_TIMERS as usize;
const ZD_ELF_SPAN_MAX: u64 = e::ZD_ELF_SPAN_MAX as u64;

const PLATFORM: &[u8] = b"aarch64\0";

// --- in-process exec 杀兄弟线程的可识别 SIGSYS 与 exec 锁等待上限 ---
/// aarch64 `__NR_rt_tgsigqueueinfo`：带 `SI_QUEUE` + 魔数 `sigval` 发线程定向 SIGSYS，
/// 使 `sigsys_handler` 能把「exec 清理兄弟线程」与我们发出的其它 SIGSYS 区分开
/// （`tgkill` 产生的 siginfo 只有 `SI_TKILL`，无负载可区分）。
const NR_RT_TGSIGQUEUEINFO: i64 = 240;
/// `rt_tgsigqueueinfo` 负载：`_sifields._rt.si_sigval`（siginfo 偏移 24，8 字节）。
pub const ZD_EXEC_KILL_MAGIC: u64 = 0x5a44_4b49_4c4c_3031; // "ZDKILL01"
/// Linux `SI_QUEUE`（`rt_*sigqueueinfo` 允许的 si_code）。
pub const SI_QUEUE: i32 = -1;
/// exec 清理兄弟线程的等待上限（500 × 2ms ≈ 1s，与原有行为一致）。
const EXEC_KILL_WAIT_ITERS: u32 = 500;
/// exec 锁的总等待上限（2500 × 2ms ≈ 5s）：持锁线程长期不释放（D 状态/被停止）时
/// 返回 `-EAGAIN`，避免 SIGSYS handler 内无限睡眠把本线程后续 syscall 全部拖死。
const EXEC_LOCK_WAIT_ITERS: u32 = 2500;

/// `siginfo_t`（arm64，128 字节，8 字节对齐）的 `rt_tgsigqueueinfo` 入参缓冲。
#[repr(align(8))]
struct KillSiginfo([u8; 128]);

impl KillSiginfo {
    /// `si_signo=SIGSYS, si_errno=0, si_code=SI_QUEUE, si_pid=tgid, si_uid=0, si_sigval=MAGIC`。
    /// `si_pid` 显式填当前 tgid：无论内核是否用发送者 tgid 覆写它，接收侧校验都成立。
    fn new(tgid: i64) -> Self {
        let mut b = [0u8; 128];
        b[0..4].copy_from_slice(&(e::SIGSYS as i32).to_le_bytes());
        b[8..12].copy_from_slice(&SI_QUEUE.to_le_bytes());
        b[16..20].copy_from_slice(&(tgid as i32).to_le_bytes());
        b[24..32].copy_from_slice(&ZD_EXEC_KILL_MAGIC.to_le_bytes());
        Self(b)
    }
}

// --- 小工具 ---
fn syscall_err(r: i64) -> i32 {
    if r < 0 && r >= -4095 {
        r as i32
    } else {
        0
    }
}

fn align_down(v: u64, a: u64) -> u64 {
    v & !(a - 1)
}

fn align_up(v: u64, a: u64) -> u64 {
    (v.wrapping_add(a - 1)) & !(a - 1)
}

fn zlen(s: &[u8]) -> usize {
    match s.iter().position(|&b| b == 0) {
        Some(n) => n,
        None => s.len(),
    }
}

fn content(s: &[u8]) -> &[u8] {
    &s[..zlen(s)]
}

fn at(s: &[u8], i: usize) -> u8 {
    if i < s.len() {
        s[i]
    } else {
        0
    }
}

fn rd16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn rd32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn rd64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes([
        b[o],
        b[o + 1],
        b[o + 2],
        b[o + 3],
        b[o + 4],
        b[o + 5],
        b[o + 6],
        b[o + 7],
    ])
}

fn close_fd(fd: i32) {
    let _ = sys::gate6(e::NR_CLOSE, fd as i64, 0, 0, 0, 0, 0);
}

fn munmap(addr: u64, len: u64) {
    if addr != 0 && len != 0 {
        let _ = sys::gate6(e::NR_MUNMAP, addr as i64, len as i64, 0, 0, 0, 0);
    }
}

fn has_prefix(s: &[u8], p: &[u8]) -> bool {
    s.len() >= p.len() && &s[..p.len()] == p
}

fn push_bytes(sp: u64, src: &[u8]) -> u64 {
    let n = src.len() as u64;
    let new_sp = sp - n;
    sys::write_mem(new_sp as usize, src);
    new_sp
}

fn push_u64(sp: u64, v: u64) -> u64 {
    push_bytes(sp, &v.to_le_bytes())
}

/// 追加十进制（tid/fd 数字串到缓冲）。
fn append_dec(buf: &mut [u8], mut v: u32) -> usize {
    let mut tmp = [0u8; 12];
    let mut n = 0usize;
    if v == 0 {
        buf[0] = b'0';
        return 1;
    }
    while v > 0 && n < tmp.len() {
        tmp[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
    }
    let mut i = 0usize;
    while i < n {
        buf[i] = tmp[n - 1 - i];
        i += 1;
    }
    n
}

pub fn zgettid() -> i32 {
    sys::gate6(e::NR_GETTID, 0, 0, 0, 0, 0, 0) as i32
}

fn zgetpid() -> i32 {
    sys::gate6(e::NR_GETPID, 0, 0, 0, 0, 0, 0) as i32
}

// ===========================================================================
// open_guest_file_follow / ELF 解析与映射
// ===========================================================================

/// C `open_guest_file_follow`（zd_sv.c:4961）。
pub fn open_guest_file_follow(guest_path: &[u8], follow: bool) -> i32 {
    if guest_path.is_empty() || guest_path[0] != b'/' {
        return -ENOENT;
    }
    let mut attempt = 0;
    while attempt < 8 {
        attempt += 1;
        let mut dfd: i32 = -1;
        let mut owned: i32 = 0;
        let mut name = [0u8; 256];
        let rr = resolve::resolve_abs(guest_path, follow, &mut dfd, Some(&mut owned), &mut name);
        if rr != 0 {
            return rr;
        }
        let nlen = zlen(&name);
        let mut retry: i32 = 0;
        let mut flags = (e::O_RDONLY | e::O_CLOEXEC) as i32;
        if !follow {
            flags |= e::O_NOFOLLOW as i32;
        }
        let fd = resolve::open_final_atomic(dfd, &name[..nlen], flags, 0, follow, &mut retry);
        if owned != 0 {
            close_fd(dfd);
        }
        if follow && (fd == -(e::ELOOP as i64) || (fd == -(e::EAGAIN as i64) && retry != 0)) {
            continue;
        }
        return fd as i32;
    }
    -ELOOP
}

#[derive(Clone, Copy, Default)]
struct Elf64Phdr {
    p_type: u32,
    p_flags: u32,
    p_offset: u64,
    p_vaddr: u64,
    p_paddr: u64,
    p_filesz: u64,
    p_memsz: u64,
    p_align: u64,
}

#[derive(Clone, Copy)]
struct ElfPlan {
    e_type: u16,
    e_machine: u16,
    e_entry: u64,
    e_phoff: u64,
    e_phentsize: u16,
    e_phnum: u16,
    ph: [Elf64Phdr; 32],
    is_exec: bool,
    has_interp: bool,
    interp: [u8; 64],
    min_v: u64,
    max_v: u64,
    span: u64,
    phdr_vaddr: u64,
}

impl ElfPlan {
    fn zeroed() -> ElfPlan {
        ElfPlan {
            e_type: 0,
            e_machine: 0,
            e_entry: 0,
            e_phoff: 0,
            e_phentsize: 0,
            e_phnum: 0,
            ph: [Elf64Phdr::default(); 32],
            is_exec: false,
            has_interp: false,
            interp: [0u8; 64],
            min_v: 0,
            max_v: 0,
            span: 0,
            phdr_vaddr: 0,
        }
    }
}

#[derive(Clone, Copy)]
struct MappedObj {
    base: u64,
    entry: u64,
    phdr: u64,
    phnum: u16,
    phent: u16,
    interp: [u8; 64],
}
impl Default for MappedObj {
    fn default() -> MappedObj {
        MappedObj {
            base: 0,
            entry: 0,
            phdr: 0,
            phnum: 0,
            phent: 0,
            interp: [0u8; 64],
        }
    }
}

/// C `parse_elf_fd`（zd_sv.c:4981）。
pub fn parse_elf_fd(fd: i32, pl: &mut ElfPlan) -> i32 {
    *pl = ElfPlan::zeroed();
    let cur = sys::gate6(e::NR_LSEEK, fd as i64, 0, e::SEEK_CUR, 0, 0, 0);
    let fsz = sys::gate6(e::NR_LSEEK, fd as i64, 0, e::SEEK_END, 0, 0, 0);
    if cur >= 0 {
        let _ = sys::gate6(e::NR_LSEEK, fd as i64, cur, e::SEEK_SET, 0, 0, 0);
    }
    if fsz < 0 {
        return fsz as i32;
    }
    if fsz < e::SIZEOF_EHDR {
        return -ENOEXEC;
    }
    let mut eh = [0u8; 64];
    let hn = sys::gate6(
        e::NR_PREAD64,
        fd as i64,
        eh.as_mut_ptr() as i64,
        e::SIZEOF_EHDR,
        0,
        0,
        0,
    );
    if hn < 0 {
        return hn as i32;
    }
    if hn != e::SIZEOF_EHDR {
        return -ENOEXEC;
    }
    let e_type = rd16(&eh, 16);
    let e_machine = rd16(&eh, 18);
    let e_entry = rd64(&eh, 24);
    let e_phoff = rd64(&eh, 32);
    let e_phentsize = rd16(&eh, 54);
    let e_phnum = rd16(&eh, 56);
    if eh[0] != 0x7f
        || eh[1] != b'E'
        || eh[2] != b'L'
        || eh[3] != b'F'
        || eh[e::EI_CLASS as usize] as i64 != e::ELFCLASS64
        || e_machine as i64 != e::ZD_ELF_MACHINE
        || (e_type as i64 != e::ET_EXEC && e_type as i64 != e::ET_DYN)
        || e_phentsize as i64 != e::SIZEOF_PHDR
        || e_phnum == 0
        || e_phnum as i64 > e::ZD_MAX_PHDR
    {
        return -ENOEXEC;
    }
    let phbytes = e_phnum as u64 * e::SIZEOF_PHDR as u64;
    if e_phoff > fsz as u64 || phbytes > fsz as u64 - e_phoff {
        return -ENOEXEC;
    }
    let mut phraw = [0u8; 32 * 56];
    let r = userptr::pread_exact(fd, phraw.as_mut_ptr() as usize, phbytes as usize, e_phoff);
    if r != 0 {
        return r;
    }
    let phsz = e::SIZEOF_PHDR as usize;
    for i in 0..e_phnum as usize {
        let b = &phraw[i * phsz..i * phsz + phsz];
        pl.ph[i] = Elf64Phdr {
            p_type: rd32(b, e::OFF_PHDR_TYPE as usize),
            p_flags: rd32(b, e::OFF_PHDR_FLAGS as usize),
            p_offset: rd64(b, e::OFF_PHDR_OFFSET as usize),
            p_vaddr: rd64(b, e::OFF_PHDR_VADDR as usize),
            p_paddr: rd64(b, e::OFF_PHDR_VADDR as usize + 8),
            p_filesz: rd64(b, e::OFF_PHDR_FILESZ as usize),
            p_memsz: rd64(b, e::OFF_PHDR_MEMSZ as usize),
            p_align: rd64(b, e::OFF_PHDR_ALIGN as usize),
        };
    }
    pl.e_type = e_type;
    pl.e_machine = e_machine;
    pl.e_entry = e_entry;
    pl.e_phoff = e_phoff;
    pl.e_phentsize = e_phentsize;
    pl.e_phnum = e_phnum;
    pl.is_exec = e_type as i64 == e::ET_EXEC;

    let pagesz = sys::pagesz();
    let mut min_v = u64::MAX;
    let mut max_v = 0u64;
    let mut loads = 0i32;
    let mut entry_ok = false;
    let mut have_phdr = false;
    let mut phdr_vaddr = 0u64;
    for i in 0..e_phnum as usize {
        let p = pl.ph[i];
        if p.p_type as i64 == e::PT_LOAD {
            if p.p_filesz > p.p_memsz {
                return -ENOEXEC;
            }
            if p.p_memsz == 0 {
                continue;
            }
            if p.p_offset > fsz as u64 || p.p_filesz > fsz as u64 - p.p_offset {
                return -ENOEXEC;
            }
            if p.p_vaddr > u64::MAX - p.p_memsz {
                return -ENOEXEC;
            }
            let vend = p.p_vaddr + p.p_memsz;
            if vend > u64::MAX - pagesz {
                return -ENOEXEC;
            }
            let a = align_down(p.p_vaddr, pagesz);
            let b = align_up(vend, pagesz);
            if b <= a || b < vend {
                return -ENOEXEC;
            }
            if p.p_align != 0 && (p.p_align & (p.p_align - 1)) != 0 {
                return -ENOEXEC;
            }
            if a < min_v {
                min_v = a;
            }
            if b > max_v {
                max_v = b;
            }
            loads += 1;
            if (p.p_flags as i64 & e::PF_X) != 0
                && e_entry >= p.p_vaddr
                && e_entry - p.p_vaddr < p.p_memsz
            {
                entry_ok = true;
            }
        } else if p.p_type as i64 == e::PT_INTERP {
            if pl.has_interp {
                return -ENOEXEC;
            }
            if p.p_filesz < 2 || p.p_filesz >= 64 {
                return -ENOEXEC;
            }
            if p.p_offset > fsz as u64 || p.p_filesz > fsz as u64 - p.p_offset {
                return -ENOEXEC;
            }
            let mut ibuf = [0u8; 64];
            let r = userptr::pread_exact(
                fd,
                ibuf.as_mut_ptr() as usize,
                p.p_filesz as usize,
                p.p_offset,
            );
            if r != 0 {
                return r;
            }
            if ibuf[0] != b'/' || ibuf[p.p_filesz as usize - 1] != 0 {
                return -ENOEXEC;
            }
            pl.interp[..p.p_filesz as usize].copy_from_slice(&ibuf[..p.p_filesz as usize]);
            pl.interp[p.p_filesz as usize - 1] = 0;
            pl.has_interp = true;
        } else if p.p_type as i64 == e::PT_PHDR {
            if have_phdr {
                return -ENOEXEC;
            }
            phdr_vaddr = p.p_vaddr;
            have_phdr = true;
        }
    }
    if loads == 0 || min_v >= max_v || !entry_ok {
        return -ENOEXEC;
    }
    if !have_phdr {
        for i in 0..e_phnum as usize {
            let p = pl.ph[i];
            if p.p_type as i64 == e::PT_LOAD
                && e_phoff >= p.p_offset
                && e_phoff - p.p_offset < p.p_filesz
            {
                phdr_vaddr = p.p_vaddr + (e_phoff - p.p_offset);
                have_phdr = true;
                break;
            }
        }
    }
    if !have_phdr {
        return -ENOEXEC;
    }
    let mut phdr_ok = false;
    for i in 0..e_phnum as usize {
        let p = pl.ph[i];
        if p.p_type as i64 != e::PT_LOAD || p.p_memsz == 0 {
            continue;
        }
        if phdr_vaddr >= p.p_vaddr
            && phdr_vaddr - p.p_vaddr < p.p_memsz
            && p.p_memsz - (phdr_vaddr - p.p_vaddr) >= phbytes
        {
            phdr_ok = true;
            break;
        }
    }
    if !phdr_ok {
        return -ENOEXEC;
    }
    let span = max_v - min_v;
    if span > ZD_ELF_SPAN_MAX {
        return -ENOMEM;
    }
    if pl.is_exec && min_v < pagesz {
        return -ENOEXEC;
    }
    pl.min_v = min_v;
    pl.max_v = max_v;
    pl.span = span;
    pl.phdr_vaddr = phdr_vaddr;
    0
}

/// C `map_parsed_elf`（zd_sv.c:5088）。
pub fn map_parsed_elf(
    fd: i32,
    pl: &ElfPlan,
    out: &mut MappedObj,
    reg: &mut abi::ExecRegion,
) -> i32 {
    let pagesz = sys::pagesz();
    let min_v = pl.min_v;
    let max_v = pl.max_v;
    let span = pl.span;
    let map_start: u64;
    let map_base: u64;
    let map_alloc: u64;
    if pl.is_exec {
        let m = sys::gate6(
            e::NR_MMAP,
            min_v as i64,
            span as i64,
            e::PROT_READ | e::PROT_WRITE,
            e::MAP_PRIVATE | e::MAP_ANONYMOUS | e::MAP_FIXED_NOREPLACE,
            -1,
            0,
        );
        let se = syscall_err(m);
        if se != 0 {
            return se;
        }
        if m as u64 != min_v {
            return -EEXIST;
        }
        map_base = min_v;
        map_start = min_v;
        map_alloc = span;
    } else {
        // Isolate ET_DYN images with PROT_NONE guard pages on both sides.
        map_alloc = span + 2 * pagesz;
        let m = sys::gate6(
            e::NR_MMAP,
            0,
            map_alloc as i64,
            e::PROT_READ | e::PROT_WRITE,
            e::MAP_PRIVATE | e::MAP_ANONYMOUS,
            -1,
            0,
        );
        let se = syscall_err(m);
        if se != 0 {
            return se;
        }
        map_base = m as u64;
        map_start = map_base + pagesz;
        let g1 = sys::gate6(
            e::NR_MPROTECT,
            map_base as i64,
            pagesz as i64,
            e::PROT_NONE,
            0,
            0,
            0,
        );
        let g2 = sys::gate6(
            e::NR_MPROTECT,
            (map_base + pagesz + span) as i64,
            pagesz as i64,
            e::PROT_NONE,
            0,
            0,
            0,
        );
        if syscall_err(g1) != 0 || syscall_err(g2) != 0 {
            let _ = sys::gate6(e::NR_MUNMAP, map_base as i64, map_alloc as i64, 0, 0, 0, 0);
            return -EACCES;
        }
    }

    for i in 0..pl.e_phnum as usize {
        let p = pl.ph[i];
        if p.p_type as i64 != e::PT_LOAD || p.p_memsz == 0 {
            continue;
        }
        let dst = map_start + (p.p_vaddr - min_v);
        if p.p_filesz > 0 {
            let r = userptr::pread_exact(fd, dst as usize, p.p_filesz as usize, p.p_offset);
            if r != 0 {
                let _ = sys::gate6(e::NR_MUNMAP, map_base as i64, map_alloc as i64, 0, 0, 0, 0);
                return r;
            }
        }
        if p.p_memsz > p.p_filesz {
            sys::zero_mem((dst + p.p_filesz) as usize, (p.p_memsz - p.p_filesz) as usize);
        }
    }

    let mut pg = min_v;
    while pg < max_v {
        let mut prot = 0i64;
        for i in 0..pl.e_phnum as usize {
            let p = pl.ph[i];
            if p.p_type as i64 != e::PT_LOAD || p.p_memsz == 0 {
                continue;
            }
            let a = align_down(p.p_vaddr, pagesz);
            let b = align_up(p.p_vaddr + p.p_memsz, pagesz);
            if pg < a || pg >= b {
                continue;
            }
            if (p.p_flags as i64 & e::PF_R) != 0 {
                prot |= e::PROT_READ;
            }
            if (p.p_flags as i64 & e::PF_W) != 0 {
                prot |= e::PROT_WRITE;
            }
            if (p.p_flags as i64 & e::PF_X) != 0 {
                prot |= e::PROT_EXEC;
            }
        }
        if prot == 0 {
            prot = e::PROT_READ;
        }
        let pm = sys::gate6(
            e::NR_MPROTECT,
            (map_start + (pg - min_v)) as i64,
            pagesz as i64,
            prot,
            0,
            0,
            0,
        );
        let se = syscall_err(pm);
        if se != 0 {
            let _ = sys::gate6(e::NR_MUNMAP, map_base as i64, map_alloc as i64, 0, 0, 0, 0);
            return se;
        }
        pg = pg.wrapping_add(pagesz);
    }

    let load_bias = map_start - min_v;
    out.base = load_bias;
    out.entry = load_bias + pl.e_entry;
    out.phdr = load_bias + pl.phdr_vaddr;
    out.phnum = pl.e_phnum;
    out.phent = pl.e_phentsize;
    out.interp = [0u8; 64];
    if pl.has_interp {
        out.interp = pl.interp;
    }
    reg.addr = map_base;
    reg.len = map_alloc;
    0
}

/// C `unmap_exec_regions`（zd_sv.c:5178）。
pub fn unmap_exec_regions() {
    let nr = sys::exec_nregions();
    let regs = sys::exec_regions();
    let n = nr.get();
    let n = if n < 0 { 0 } else { (n as usize).min(regs.cap()) };
    for i in 0..n {
        let r = regs.get(i);
        if r.addr != 0 && r.len != 0 {
            munmap(r.addr, r.len);
        }
    }
    nr.set(0);
}

// ===========================================================================
// /proc/self/maps 扫描与旧 guest 映射回收
// ===========================================================================

/// C `hex_val`（zd_sv.c:5189）。
fn hex_val(s: &[u8], pos: &mut usize) -> u64 {
    let mut v = 0u64;
    let mut n = 0usize;
    let mut p = *pos;
    while p < s.len() && s[p] != 0 {
        let c = s[p];
        let d: u64 = if c >= b'0' && c <= b'9' {
            (c - b'0') as u64
        } else if c >= b'a' && c <= b'f' {
            (c - b'a' + 10) as u64
        } else if c >= b'A' && c <= b'F' {
            (c - b'A' + 10) as u64
        } else {
            break;
        };
        v = (v.wrapping_shl(4)) | d;
        p += 1;
        n += 1;
        if n > 16 {
            break;
        }
    }
    *pos = p;
    v
}

/// C `maps_line_guest_target`（zd_sv.c:5207）。
fn maps_line_guest_target(line: &[u8]) -> Option<(u64, u64)> {
    let mut p = 0usize;
    let a = hex_val(line, &mut p);
    if p == 0 || at(line, p) != b'-' {
        return None;
    }
    p += 1;
    let p0 = p;
    let b = hex_val(line, &mut p);
    if p == p0 || b <= a {
        return None;
    }
    // Skip perms, offset, dev, inode; treat remaining text as pathname.
    for _ in 0..4 {
        while at(line, p) == b' ' {
            p += 1;
        }
        while at(line, p) != 0 && at(line, p) != b' ' {
            p += 1;
        }
    }
    while at(line, p) == b' ' {
        p += 1;
    }
    if p >= line.len() || at(line, p) == 0 {
        return None;
    }
    let rest = &line[p..];
    let root = sys::root_host();
    let rl = root.len();
    if rl == 0 || zsncmp(rest, root, rl) != 0 {
        return None;
    }
    let c = at(rest, rl);
    if c != 0 && c != b'/' {
        return None;
    }
    let gate_lo = sys::addr_gate_start();
    let gate_hi = sys::addr_gate_end();
    let handler = sys::addr_sigsys_handler();
    let tramp = sys::addr_exec_trampoline();
    let protected_lo = if gate_lo < handler { gate_lo } else { handler };
    let protected_hi = if gate_hi > handler { gate_hi } else { handler };
    if a <= protected_lo && protected_lo < b {
        return None;
    }
    if a <= protected_hi && protected_hi < b {
        return None;
    }
    if a <= tramp && tramp < b {
        return None;
    }
    Some((a, b))
}

/// C `find_first_guest_mapping`（zd_sv.c:5241）。
fn find_first_guest_mapping(out_a: &mut u64, out_b: &mut u64) -> bool {
    let fd = sys::gate6(
        e::NR_OPENAT,
        e::AT_FDCWD,
        b"/proc/self/maps\0".as_ptr() as i64,
        e::O_RDONLY | e::O_CLOEXEC,
        0,
        0,
        0,
    );
    if fd < 0 {
        return false;
    }
    let mut buf = [0u8; 4096];
    let mut line = [0u8; 1024];
    let mut ll = 0usize;
    let mut found = false;
    loop {
        let n = sys::gate6(
            e::NR_READ,
            fd,
            buf.as_mut_ptr() as i64,
            buf.len() as i64,
            0,
            0,
            0,
        );
        if n <= 0 {
            break;
        }
        let n = n as usize;
        let mut i = 0usize;
        while i < n && !found {
            let c = buf[i];
            if c == b'\n' {
                line[ll] = 0;
                if let Some((a, b)) = maps_line_guest_target(&line[..ll]) {
                    *out_a = a;
                    *out_b = b;
                    found = true;
                }
                ll = 0;
            } else if ll + 1 < line.len() {
                line[ll] = c;
                ll += 1;
            }
            i += 1;
        }
        if found {
            break;
        }
    }
    if !found && ll > 0 {
        line[ll] = 0;
        if let Some((a, b)) = maps_line_guest_target(&line[..ll]) {
            *out_a = a;
            *out_b = b;
            found = true;
        }
    }
    close_fd(fd as i32);
    found
}

/// C `unmap_guest_file_mappings`（zd_sv.c:5273）。
pub fn unmap_guest_file_mappings() {
    for _ in 0..512 {
        let mut a = 0u64;
        let mut b = 0u64;
        if !find_first_guest_mapping(&mut a, &mut b) {
            break;
        }
        let _ = sys::gate6(e::NR_MUNMAP, a as i64, (b - a) as i64, 0, 0, 0, 0);
    }
}

/// C `scan_self_maps`（zd_sv.c:5284）：逐行回调，cb 返回 true 停止。
fn scan_self_maps(mut cb: impl FnMut(&[u8]) -> bool) {
    let fd = sys::gate6(
        e::NR_OPENAT,
        e::AT_FDCWD,
        b"/proc/self/maps\0".as_ptr() as i64,
        e::O_RDONLY | e::O_CLOEXEC,
        0,
        0,
        0,
    );
    if fd < 0 {
        return;
    }
    let mut buf = [0u8; 4096];
    let mut line = [0u8; 1024];
    let mut ll = 0usize;
    let mut stop = false;
    while !stop {
        let n = sys::gate6(
            e::NR_READ,
            fd,
            buf.as_mut_ptr() as i64,
            buf.len() as i64,
            0,
            0,
            0,
        );
        if n <= 0 {
            break;
        }
        let n = n as usize;
        let mut i = 0usize;
        while i < n && !stop {
            let c = buf[i];
            if c == b'\n' {
                line[ll] = 0;
                if cb(&line[..ll]) {
                    stop = true;
                }
                ll = 0;
            } else if ll + 1 < line.len() {
                line[ll] = c;
                ll += 1;
            }
            i += 1;
        }
    }
    if !stop && ll > 0 {
        line[ll] = 0;
        let _ = cb(&line[..ll]);
    }
    close_fd(fd as i32);
}

/// C `maps_line_range`（zd_sv.c:5316）。
fn maps_line_range(
    line: &[u8],
    out_a: &mut u64,
    out_b: &mut u64,
    out_path: &mut usize,
) -> bool {
    let mut p = 0usize;
    let a = hex_val(line, &mut p);
    if p == 0 || at(line, p) != b'-' {
        return false;
    }
    p += 1;
    let p0 = p;
    let b = hex_val(line, &mut p);
    if p == p0 || b <= a {
        return false;
    }
    for _ in 0..4 {
        while at(line, p) == b' ' {
            p += 1;
        }
        while at(line, p) != 0 && at(line, p) != b' ' {
            p += 1;
        }
    }
    while at(line, p) == b' ' {
        p += 1;
    }
    *out_a = a;
    *out_b = b;
    *out_path = p;
    true
}

/// C `snapshot_base_maps`（zd_sv.c:5358）。
pub fn snapshot_base_maps() {
    let ready = sys::base_maps_ready();
    let overflow = sys::base_maps_overflow();
    let nb = sys::nbase_maps();
    ready.set(0);
    overflow.set(0);
    nb.set(0);
    let cur = sys::gate6(e::NR_BRK, 0, 0, 0, 0, 0, 0);
    if syscall_err(cur) == 0 {
        sys::base_brk().set(cur as u64);
        sys::base_brk_valid().set(1);
    } else {
        sys::base_brk_valid().set(0);
    }
    let maps = sys::base_maps();
    let max = ZD_MAX_BASE_MAPS.min(maps.cap());
    let mut n = 0usize;
    let mut ov = false;
    scan_self_maps(|line| {
        let mut a = 0u64;
        let mut b = 0u64;
        let mut dummy = 0usize;
        if !maps_line_range(line, &mut a, &mut b, &mut dummy) {
            return false;
        }
        if n >= max {
            ov = true;
            return true;
        }
        maps.set(
            n,
            abi::ExecRegion {
                addr: a,
                len: b - a,
            },
        );
        n += 1;
        false
    });
    if !ov && n > 0 {
        nb.set(n as i32);
        ready.set(1);
    } else {
        overflow.set(if ov { 1 } else { 0 });
    }
}

/// C `range_overlaps_list`（zd_sv.c:5382）。
fn range_overlaps_list(a: u64, b: u64, list: &sys::ExecRegionArr, n: usize) -> bool {
    let n = n.min(list.cap());
    for i in 0..n {
        let r = list.get(i);
        if r.addr == 0 || r.len == 0 {
            continue;
        }
        let x = r.addr;
        let y = x.wrapping_add(r.len);
        if a < y && x < b {
            return true;
        }
    }
    false
}

/// C `find_mapping_containing`（zd_sv.c:5421）。
fn find_mapping_containing(addr: u64) -> Option<(u64, u64)> {
    let mut found = None;
    let mut a = 0u64;
    let mut b = 0u64;
    scan_self_maps(|line| {
        let mut la = 0u64;
        let mut lb = 0u64;
        let mut dummy = 0usize;
        if !maps_line_range(line, &mut la, &mut lb, &mut dummy) {
            return false;
        }
        if la <= addr && addr < lb {
            a = la;
            b = lb;
            found = Some((la, lb));
            return true;
        }
        false
    });
    let _ = (a, b);
    found
}

/// C `map_path_has_prefix`（zd_sv.c:5450）。
fn map_path_has_prefix(path: &[u8], prefix: &[u8]) -> bool {
    let pl = prefix.len();
    if pl == 0 || zsncmp(path, prefix, pl) != 0 {
        return false;
    }
    let c = at(path, pl);
    c == 0 || c == b'/' || c == b' ' || c == b':'
}

/// C `guest_map_reclaimable_path`（zd_sv.c:5457）。
fn guest_map_reclaimable_path(path: &[u8]) -> bool {
    if path.is_empty() {
        return true; // unnamed anonymous mapping
    }
    if path[0] == b'[' && zsncmp(path, b"[anon:", 6) == 0 {
        return true;
    }
    if zsncmp(path, b"/memfd:", 7) == 0 {
        return true;
    }
    if map_path_has_prefix(path, b"/dev/zero") {
        return true;
    }
    let root = sys::root_host();
    if !root.is_empty() && map_path_has_prefix(path, root) {
        return true;
    }
    for i in 0..sys::bind_count() {
        let bh = sys::bind_host(i);
        if !bh.is_empty() && map_path_has_prefix(path, bh) {
            return true;
        }
    }
    false
}

/// C `reclaim_guest_anon_mappings`（zd_sv.c:5498）。
pub fn reclaim_guest_anon_mappings() {
    if sys::base_maps_ready().get() == 0
        || sys::base_maps_overflow().get() != 0
        || sys::nbase_maps().get() <= 0
    {
        return;
    }
    if sys::base_brk_valid().get() != 0 {
        let cur = sys::gate6(e::NR_BRK, 0, 0, 0, 0, 0, 0);
        if syscall_err(cur) == 0 && (cur as u64) > sys::base_brk().get() {
            let _ = sys::gate6(e::NR_BRK, sys::base_brk().get() as i64, 0, 0, 0, 0, 0);
        }
    }
    for _ in 0..2048 {
        let nbase = sys::nbase_maps().get().max(0) as usize;
        let nkeep = sys::reclaim_nkeep().get().max(0) as usize;
        let base_maps = sys::base_maps();
        let keep = sys::reclaim_keep();
        let mut found = false;
        let mut fa = 0u64;
        let mut fb = 0u64;
        scan_self_maps(|line| {
            let mut a = 0u64;
            let mut b = 0u64;
            let mut pp = 0usize;
            if !maps_line_range(line, &mut a, &mut b, &mut pp) {
                return false;
            }
            let path: &[u8] = if pp < line.len() { &line[pp..] } else { &[] };
            if !guest_map_reclaimable_path(path) {
                return false;
            }
            if range_overlaps_list(a, b, &base_maps, nbase) {
                return false;
            }
            if range_overlaps_list(a, b, &keep, nkeep) {
                return false;
            }
            fa = a;
            fb = b;
            found = true;
            true
        });
        if !found {
            break;
        }
        let r = sys::gate6(e::NR_MUNMAP, fa as i64, (fb - fa) as i64, 0, 0, 0, 0);
        if r != 0 {
            break;
        }
    }
}

// ===========================================================================
// exec 锁 / 线程清理
// ===========================================================================

fn parse_tid_name(name: &[u8]) -> i32 {
    let mut v: i32 = 0;
    let mut digits = 0i32;
    for &c in name {
        if c == 0 {
            break;
        }
        if c < b'0' || c > b'9' {
            return -1;
        }
        digits += 1;
        if digits > 9 {
            return -1;
        }
        v = v.wrapping_mul(10).wrapping_add((c - b'0') as i32);
    }
    if digits != 0 {
        v
    } else {
        -1
    }
}

/// C `task_is_zombie`（zd_sv.c:5597）。
fn task_is_zombie(tid: i32) -> bool {
    if tid <= 0 {
        return false;
    }
    let mut path = [0u8; 64];
    let pfx = b"/proc/self/task/";
    path[..pfx.len()].copy_from_slice(pfx);
    let mut o = pfx.len();
    o += append_dec(&mut path[o..], tid as u32);
    let sfx = b"/stat";
    path[o..o + sfx.len()].copy_from_slice(sfx);
    o += sfx.len();
    path[o] = 0;
    let fd = sys::gate6(
        e::NR_OPENAT,
        e::AT_FDCWD,
        path.as_ptr() as i64,
        e::O_RDONLY | e::O_CLOEXEC,
        0,
        0,
        0,
    );
    if fd == -(ENOENT as i64) || fd == -(ESRCH as i64) {
        return true;
    }
    if fd < 0 {
        return false;
    }
    let mut buf = [0u8; 256];
    let n = sys::gate6(
        e::NR_READ,
        fd,
        buf.as_mut_ptr() as i64,
        (buf.len() - 1) as i64,
        0,
        0,
        0,
    );
    close_fd(fd as i32);
    if n <= 0 {
        return false;
    }
    let n = n as usize;
    let mut rp: i32 = -1;
    for i in 0..n {
        if buf[i] == b')' {
            rp = i as i32;
        }
    }
    if rp < 0 || (rp as usize) + 2 >= n {
        return false;
    }
    let st = buf[rp as usize + 2];
    st == b'Z' || st == b'X' || st == b'x'
}

/// 遍历 getdents64 缓冲：(d_name 内容) 回调。
fn for_each_dirent(buf: &[u8], n: usize, mut f: impl FnMut(&[u8])) {
    let mut off = 0usize;
    while off < n {
        if off + 19 > n {
            break;
        }
        let reclen = rd16(buf, off + 16) as usize;
        if reclen == 0 || off + reclen > n {
            break;
        }
        let mut nl = 0usize;
        while off + 19 + nl < off + reclen && buf[off + 19 + nl] != 0 {
            nl += 1;
        }
        f(&buf[off + 19..off + 19 + nl]);
        off += reclen;
    }
}

#[repr(align(8))]
struct Align8([u8; 4096]);

/// C `scan_task_tids`（zd_sv.c:5631）：返回 C 语义返回值；rem/sent 经引用回传。
fn scan_task_tids(send_sig: bool, tgid: i64, out_rem: &mut i32, out_sent: &mut bool) -> i32 {
    let this_tid = zgettid();
    let fd = sys::gate6(
        e::NR_OPENAT,
        e::AT_FDCWD,
        b"/proc/self/task\0".as_ptr() as i64,
        e::O_RDONLY | e::O_DIRECTORY | e::O_CLOEXEC,
        0,
        0,
        0,
    );
    if fd < 0 {
        return fd as i32;
    }
    let mut buf = Align8([0u8; 4096]);
    let mut rem = 0i32;
    // 发给兄弟线程的 SIGSYS 带 SI_QUEUE + 魔数负载（与 guest 自己的 tgkill(SIGSYS) 可区分）。
    let kill_si = KillSiginfo::new(if tgid > 0 { tgid } else { 0 });
    loop {
        let n = sys::gate6(
            e::NR_GETDENTS64,
            fd,
            buf.0.as_mut_ptr() as i64,
            buf.0.len() as i64,
            0,
            0,
            0,
        );
        if n < 0 {
            if n == -(EINTR as i64) {
                continue;
            }
            close_fd(fd as i32);
            return n as i32;
        }
        if n == 0 {
            break;
        }
        let n = n as usize;
        for_each_dirent(&buf.0, n, |name| {
            let tid = parse_tid_name(name);
            if tid > 0 && tid != this_tid && !task_is_zombie(tid) {
                rem += 1;
                if send_sig && tgid > 0 {
                    let tr = sys::gate6(
                        NR_RT_TGSIGQUEUEINFO,
                        tgid,
                        tid as i64,
                        e::SIGSYS,
                        kill_si.0.as_ptr() as i64,
                        0,
                        0,
                    );
                    if tr >= 0 || tr == -(ESRCH as i64) {
                        *out_sent = true;
                    }
                }
            }
        });
    }
    close_fd(fd as i32);
    *out_rem = rem;
    0
}

/// C `terminate_other_threads`（zd_sv.c:5673）。
pub fn terminate_other_threads() -> i32 {
    let kill_owner = sys::exec_kill_owner();
    kill_owner.atomic_store(0);
    let this_tid = zgettid();
    if this_tid <= 0 {
        return -EAGAIN;
    }
    let mut rem = 0i32;
    let mut sent = false;
    let r = scan_task_tids(false, 0, &mut rem, &mut sent);
    if r < 0 {
        kill_owner.atomic_store(0);
        return r;
    }
    if rem == 0 {
        kill_owner.atomic_store(0);
        return 0;
    }
    let tgid = sys::gate6(e::NR_GETPID, 0, 0, 0, 0, 0, 0);
    if tgid <= 0 {
        kill_owner.atomic_store(0);
        return -EAGAIN;
    }
    let kill_owner_word = (((tgid as u32) as u64) << 32) | ((this_tid as u32) as u64);
    kill_owner.atomic_store(kill_owner_word);
    let mut sent = false;
    for _ in 0..EXEC_KILL_WAIT_ITERS {
        let r = scan_task_tids(true, tgid, &mut rem, &mut sent);
        if r == 0 && rem == 0 {
            kill_owner.atomic_store(0);
            return 0;
        }
        let ts = abi::Timespec {
            tv_sec: 0,
            tv_nsec: 2 * 1000 * 1000,
        };
        let _ = sys::gate6(
            e::NR_NANOSLEEP,
            &ts as *const abi::Timespec as i64,
            0,
            0,
            0,
            0,
            0,
        );
    }
    // 超时不返回 0：已发出的 SIGSYS 可能仍在投递途中。清零 kill_owner 后这些迟到信号
    // 不再走 kill_owner 分支，但 handler 会按 SI_QUEUE + ZD_EXEC_KILL_MAGIC 识别它们
    // 并终止目标线程，不会落入 guest 自己的 SIGSYS 处置。
    kill_owner.atomic_store(0);
    -EAGAIN
}

/// C `exec_lock_acquire`（zd_sv.c:5530）。
pub fn exec_lock_acquire() -> i32 {
    let this_tid = zgettid();
    if this_tid <= 0 {
        return -EAGAIN;
    }
    let lock = sys::exec_lock_owner();
    let kill_owner = sys::exec_kill_owner();
    let mut waited: u32 = 0;
    loop {
        match lock.compare_exchange(0, this_tid) {
            Ok(_) => return 0,
            Err(actual) => {
                if actual == this_tid {
                    return -EAGAIN;
                }
                if actual > 0 && task_is_zombie(actual) {
                    if lock.compare_exchange(actual, this_tid).is_ok() {
                        kill_owner.atomic_store(0);
                        return 0;
                    }
                }
            }
        }
        // 持锁线程非 zombie（D 状态/被停止）时不再无限等待：总预算耗尽返回 -EAGAIN，
        // 由调用方 fail-closed 回给 guest；本函数运行在 SIGSYS handler 内，永久睡眠会
        // 拖死当前线程的后续所有 syscall。
        if waited >= EXEC_LOCK_WAIT_ITERS {
            return -EAGAIN;
        }
        waited += 1;
        let ts = abi::Timespec {
            tv_sec: 0,
            tv_nsec: 2 * 1000 * 1000,
        };
        let _ = sys::gate6(
            e::NR_NANOSLEEP,
            &ts as *const abi::Timespec as i64,
            0,
            0,
            0,
            0,
            0,
        );
    }
}

/// C `exec_lock_release`（zd_sv.c:5570）。
pub fn exec_lock_release() {
    let lock = sys::exec_lock_owner();
    if lock.atomic_load() == zgettid() {
        lock.atomic_store(0);
    }
}

/// C `exec_lock_reset_after_exec`（zd_sv.c:5577）。
pub fn exec_lock_reset_after_exec() {
    sys::exec_lock_owner().atomic_store(0);
    sys::exec_kill_owner().atomic_store(0);
}

// ===========================================================================
// shebang / 通知父进程 / cloexec / 信号复位 / AT_RANDOM
// ===========================================================================

/// C `read_shebang`（zd_sv.c:5732）。
pub fn read_shebang(fd: i32, interp: &mut [u8], opt: &mut [u8]) -> i32 {
    let mut buf = [0u8; 256];
    let n = sys::gate6(
        e::NR_PREAD64,
        fd as i64,
        buf.as_mut_ptr() as i64,
        (buf.len() - 1) as i64,
        0,
        0,
        0,
    );
    if n < 3 || buf[0] != b'#' || buf[1] != b'!' {
        return 0;
    }
    let n = n as usize;
    buf[n] = 0;
    let mut p = 2usize;
    while p < buf.len() && (buf[p] == b' ' || buf[p] == b'\t') {
        p += 1;
    }
    let start = p;
    while p < buf.len()
        && buf[p] != 0
        && buf[p] != b' '
        && buf[p] != b'\t'
        && buf[p] != b'\n'
        && buf[p] != b'\r'
    {
        p += 1;
    }
    let ilen = p - start;
    if ilen == 0 || ilen >= interp.len() {
        return 0;
    }
    interp[..ilen].copy_from_slice(&buf[start..start + ilen]);
    interp[ilen] = 0;
    while p < buf.len() && (buf[p] == b' ' || buf[p] == b'\t') {
        p += 1;
    }
    let mut olen = 0usize;
    while p < buf.len() && buf[p] != 0 && buf[p] != b'\n' && buf[p] != b'\r' {
        if olen + 1 < opt.len() {
            opt[olen] = buf[p];
            olen += 1;
        }
        p += 1;
    }
    while olen > 0 && (opt[olen - 1] == b' ' || opt[olen - 1] == b'\t') {
        olen -= 1;
    }
    opt[olen] = 0;
    1
}

/// C `zd_notify_exec_parent`（zd_sv.c:5759）。
pub fn notify_exec_parent(er: i32) {
    if sys::exec_notify_active().get() == 0 {
        return;
    }
    let sh = sys::exec_notify_page().get();
    sys::exec_notify_active().set(0);
    sys::exec_notify_page().set(0);
    if sh != 0 {
        sys::write_vol_i32(sh, if er == 0 { 1 } else { er });
        let _ = sys::gate6(e::NR_FUTEX, sh as i64, e::FUTEX_WAKE, 1, 0, 0, 0);
        let _ = sys::gate6(e::NR_MUNMAP, sh as i64, 4096, 0, 0, 0, 0);
    }
}

/// C `zd_close_cloexec_fds`（zd_sv.c:5772）。
pub fn close_cloexec_fds() {
    let mut cap: i32 = 0;
    for pass in 0..2 {
        let dfd = sys::gate6(
            e::NR_OPENAT,
            e::AT_FDCWD,
            b"/proc/self/fd\0".as_ptr() as i64,
            e::O_RDONLY | e::O_DIRECTORY | e::O_CLOEXEC,
            0,
            0,
            0,
        );
        if dfd < 0 {
            return;
        }
        let mut closelist: usize = 0;
        let mut nclose: i32 = 0;
        if pass == 1 {
            let bytes = ((cap as usize) + 1) * core::mem::size_of::<i32>();
            let mem = sys::gate6(
                e::NR_MMAP,
                0,
                bytes as i64,
                e::PROT_READ | e::PROT_WRITE,
                e::MAP_PRIVATE | e::MAP_ANONYMOUS,
                -1,
                0,
            );
            if syscall_err(mem) != 0 {
                close_fd(dfd as i32);
                return;
            }
            closelist = mem as usize;
        }
        let mut buf = Align8([0u8; 4096]);
        loop {
            let n = sys::gate6(
                e::NR_GETDENTS64,
                dfd,
                buf.0.as_mut_ptr() as i64,
                buf.0.len() as i64,
                0,
                0,
                0,
            );
            if n < 0 {
                if n == -(EINTR as i64) {
                    continue;
                }
                break;
            }
            if n == 0 {
                break;
            }
            let n = n as usize;
            for_each_dirent(&buf.0, n, |name| {
                let fd = parse_tid_name(name);
                if fd >= 0 && fd != dfd as i32 && !sys::is_internal_fd(fd) {
                    if pass == 0 {
                        cap += 1;
                    } else if nclose < cap {
                        let fl = sys::gate6(e::NR_FCNTL, fd as i64, e::F_GETFD, 0, 0, 0, 0);
                        if fl >= 0 && (fl & e::FD_CLOEXEC) != 0 {
                            sys::write_i32_at(closelist + (nclose as usize) * 4, fd);
                            nclose += 1;
                        }
                    }
                }
            });
        }
        close_fd(dfd as i32);
        if pass == 1 {
            for i in 0..nclose {
                let fd = sys::read_i32_at(closelist + (i as usize) * 4);
                if !sys::is_internal_fd(fd) {
                    let _ = sys::gate6(e::NR_CLOSE, fd as i64, 0, 0, 0, 0, 0);
                }
            }
            if closelist != 0 {
                let bytes = ((cap as usize) + 1) * core::mem::size_of::<i32>();
                let _ = sys::gate6(e::NR_MUNMAP, closelist as i64, bytes as i64, 0, 0, 0, 0);
            }
        }
    }
}

/// C `zd_force_sigsys_unblocked`（zd_sv.c:5842）。
fn force_sigsys_unblocked() {
    let sigsys_bit: u64 = 1u64 << (e::SIGSYS - 1);
    let mut cur: u64 = 0;
    let qr = sys::gate6(
        e::NR_RT_SIGPROCMASK,
        0,
        0,
        &mut cur as *mut u64 as i64,
        core::mem::size_of::<u64>() as i64,
        0,
        0,
    );
    if qr == 0 && (cur & sigsys_bit) != 0 {
        let actual = cur & !sigsys_bit;
        let _ = sys::gate6(
            e::NR_RT_SIGPROCMASK,
            e::SIG_SETMASK,
            &actual as *const u64 as i64,
            0,
            core::mem::size_of::<u64>() as i64,
            0,
            0,
        );
    }
}

/// C `zd_reset_guest_signals`（zd_sv.c:5856）。
pub fn reset_guest_signals() {
    let acts = sys::guest_sigacts();
    let zero = abi::GuestSigaction::default();
    for sig in 1..=64usize {
        if sig as i64 == e::SIGKILL || sig as i64 == e::SIGSTOP {
            continue;
        }
        if sig as i64 == e::SIGSYS {
            // Kernel SIGSYS action is permanently ours; only the virtual
            // guest disposition is reset to SIG_DFL on exec. POSIX/Linux
            // preserves SIG_IGN across exec, so keep an ignored SIGSYS.
            if acts.get(sig).handler != e::SIG_IGN as usize {
                acts.set(sig, zero);
            }
            continue;
        }
        let h = acts.get(sig).handler;
        if h == 0 || h == e::SIG_IGN as usize {
            continue;
        }
        let ksa = abi::Ksigaction {
            handler: e::SIG_DFL as usize,
            flags: 0,
            restorer: 0,
            mask: 0,
        };
        let _ = sys::gate6(
            e::NR_RT_SIGACTION,
            sig as i64,
            &ksa as *const abi::Ksigaction as i64,
            0,
            core::mem::size_of::<usize>() as i64,
            0,
            0,
        );
        acts.set(sig, zero);
    }
    let ss = abi::StackT {
        ss_sp: core::ptr::null_mut(),
        ss_flags: e::SS_DISABLE as i32,
        ss_size: 0,
    };
    let _ = sys::gate6(
        e::NR_SIGALTSTACK,
        &ss as *const abi::StackT as i64,
        0,
        0,
        0,
        0,
        0,
    );
    let ntimers = sys::ntimers();
    let nt = ntimers.get();
    for i in 0..nt {
        if i >= 0 && (i as usize) < ZD_MAX_TIMERS {
            let id = sys::timer_id_get(i as usize);
            let _ = sys::gate6(e::NR_TIMER_DELETE, id as i64, 0, 0, 0, 0, 0);
        }
    }
    ntimers.set(0);
    force_sigsys_unblocked();
}

static EXEC_RANDOM_COUNTER: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(0);

fn mix64(x: u64) -> u64 {
    let mut x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

/// C `refresh_exec_random`（zd_sv.c:5908）。
pub fn refresh_exec_random() {
    let mut buf = [0u8; 16];
    let mut got = false;
    let gr = sys::gate6(
        e::NR_GETRANDOM,
        buf.as_mut_ptr() as i64,
        buf.len() as i64,
        0,
        0,
        0,
        0,
    );
    if gr == buf.len() as i64 {
        got = true;
    } else if gr > 0 {
        let mut off = gr as usize;
        while off < buf.len() {
            let n = sys::gate6(
                e::NR_GETRANDOM,
                buf[off..].as_mut_ptr() as i64,
                (buf.len() - off) as i64,
                0,
                0,
                0,
                0,
            );
            if n == -(EINTR as i64) {
                continue;
            }
            if n <= 0 {
                break;
            }
            off += n as usize;
        }
        if off == buf.len() {
            got = true;
        }
    }
    if !got {
        let fd = sys::gate6(
            e::NR_OPENAT,
            e::AT_FDCWD,
            b"/dev/urandom\0".as_ptr() as i64,
            e::O_RDONLY | e::O_CLOEXEC | e::O_NONBLOCK,
            0,
            0,
            0,
        );
        if fd >= 0 {
            let mut off = 0usize;
            while off < buf.len() {
                let n = sys::gate6(
                    e::NR_READ,
                    fd,
                    buf[off..].as_mut_ptr() as i64,
                    (buf.len() - off) as i64,
                    0,
                    0,
                    0,
                );
                if n == -(EINTR as i64) {
                    continue;
                }
                if n <= 0 {
                    break;
                }
                off += n as usize;
            }
            close_fd(fd as i32);
            if off == buf.len() {
                got = true;
            }
        }
    }
    if !got {
        let mut ts = abi::Timespec::default();
        let tr = sys::gate6(
            e::NR_CLOCK_GETTIME,
            e::CLOCK_MONOTONIC,
            &mut ts as *mut abi::Timespec as i64,
            0,
            0,
            0,
            0,
        );
        let tv: u64 = if tr == 0 {
            (ts.tv_sec as u64)
                .wrapping_mul(1_000_000_000)
                .wrapping_add(ts.tv_nsec as u64)
        } else {
            0
        };
        let ctr = EXEC_RANDOM_COUNTER.fetch_add(1, core::sync::atomic::Ordering::Relaxed) + 1;
        let pid = zgetpid() as u32 as u64;
        let tid = zgettid() as u32 as u64;
        let addr = &ts as *const abi::Timespec as u64;
        let ctr_addr = &EXEC_RANDOM_COUNTER as *const _ as u64;
        let mut a = mix64(tv ^ ctr.wrapping_mul(0x9e3779b97f4a7c15));
        a ^= mix64(
            pid.wrapping_shl(32)
                ^ tid
                ^ ctr
                ^ addr
                ^ ctr_addr,
        );
        let b = mix64(a ^ 0xd1b54a32d192ed03 ^ ctr ^ ((tr as u64) & 0xffff));
        for i in 0..8 {
            buf[i] = (a >> (8 * i)) as u8;
            buf[8 + i] = (b >> (8 * i)) as u8;
        }
    }
    sys::random_write(&buf);
}

// ===========================================================================
// 权限检查
// ===========================================================================

/// C `exec_mode_bits_ok`（zd_sv.c:5972）。
fn exec_mode_bits_ok(st: &abi::Stat) -> bool {
    let m = st.st_mode;
    let ix: u32 = (e::S_IXUSR | e::S_IXGRP | e::S_IXOTH) as u32;
    if sys::euid() == 0 {
        return (m & ix) != 0;
    }
    if st.st_uid as u64 == sys::euid() {
        return (m & e::S_IXUSR as u32) != 0;
    }
    if st.st_gid as u64 == sys::egid() {
        return (m & e::S_IXGRP as u32) != 0;
    }
    (m & e::S_IXOTH as u32) != 0
}

/// C `check_exec_permission_fd`（zd_sv.c:5981）。
pub fn check_exec_permission_fd(fd: i32) -> i32 {
    let ar = sys::gate6(
        e::NR_FACCESSAT2,
        fd as i64,
        b"\0".as_ptr() as i64,
        e::X_OK,
        e::AT_EMPTY_PATH | e::AT_EACCESS,
        0,
        0,
    );
    if ar == 0 {
        return 0;
    }
    let mut st = abi::Stat::zeroed();
    let fr = sys::gate6(
        e::NR_FSTAT,
        fd as i64,
        &mut st as *mut abi::Stat as i64,
        0,
        0,
        0,
        0,
    );
    if ar == -(ENOSYS as i64) {
        if fr < 0 {
            return fr as i32;
        }
        return if exec_mode_bits_ok(&st) { 0 } else { -EACCES };
    }
    if ar < 0 && fr == 0 && (st.st_mode & abi::S_IFMT) != (e::S_IFREG as u32) {
        // For FIFOs and other non-regular types the kernel may reject X_OK
        // from access(2) even when the execute mode bits are set; keep mode bits.
        return if exec_mode_bits_ok(&st) { 0 } else { -EACCES };
    }
    ar as i32
}

// ===========================================================================
// do_execve_fd / do_execve_path_depth
// ===========================================================================

/// 向新 exec 栈压入 NUL 结尾字符串（含终止符）。
fn push_cstr(sp: u64, s: &[u8]) -> u64 {
    let n = (s.len() + 1) as u64;
    let new_sp = sp - n;
    sys::write_mem(new_sp as usize, s);
    sys::write_u8_at((new_sp as usize) + s.len(), 0);
    new_sp
}

/// C `do_execve_fd`（zd_sv.c:6002-6410）。
#[allow(clippy::too_many_arguments)]
pub fn do_execve_fd(
    fd: i32,
    close_fd_flag: bool,
    guest_path_in: Option<&[u8]>,
    argv: Option<sys::PtrList>,
    envp: Option<sys::PtrList>,
    out_entry: &mut u64,
    out_sp: &mut u64,
    depth: i32,
) -> i32 {
    let default_gp: &[u8] = b"/dev/fd";
    let guest_path: &[u8] = match guest_path_in {
        Some(g) => g,
        None => default_gp,
    };
    if depth > 4 {
        if close_fd_flag {
            close_fd(fd);
        }
        return -ELOOP;
    }
    let xr = check_exec_permission_fd(fd);
    if xr != 0 {
        if close_fd_flag {
            close_fd(fd);
        }
        return xr;
    }
    let mut mplan = ElfPlan::zeroed();
    let mut r = parse_elf_fd(fd, &mut mplan);
    if r == -ENOEXEC {
        let mut interp = [0u8; 256];
        let mut opt = [0u8; 256];
        if read_shebang(fd, &mut interp, &mut opt) == 1 {
            if close_fd_flag {
                close_fd(fd);
            }
            if depth < 0 || depth >= ZD_MAX_SHEBANG_DEPTH {
                return -ELOOP;
            }
            let nargv = sys::exec_shebang_row(depth as usize);
            let mut n = 0usize;
            // ZD_MAX_EXEC_VEC < 4 is a compile-time false; kept for oracle parity.
            nargv.set(n, interp.as_ptr() as usize);
            n += 1;
            if opt[0] != 0 {
                nargv.set(n, opt.as_ptr() as usize);
                n += 1;
            }
            nargv.set(n, guest_path.as_ptr() as usize);
            n += 1;
            if let Some(a) = argv {
                let mut i = 1usize;
                while let Some(p) = a.get(i) {
                    if n >= ZD_MAX_EXEC_ITEMS {
                        return -E2BIG;
                    }
                    nargv.set(n, p.as_ptr());
                    n += 1;
                    i += 1;
                }
            }
            nargv.set(n, 0);
            let ilen = zlen(&interp);
            let new_argv = sys::PtrList::new(nargv.base() as *const usize, nargv.cap());
            return do_execve_path_depth(
                &interp[..ilen],
                true,
                Some(new_argv),
                envp,
                out_entry,
                out_sp,
                depth + 1,
            );
        }
    }
    if r != 0 {
        if close_fd_flag {
            close_fd(fd);
        }
        return r;
    }

    let mut iplan = ElfPlan::zeroed();
    let mut ifd: i32 = -1;
    let mut has_interp = false;
    if mplan.has_interp {
        let interp_len = zlen(&mplan.interp);
        let interp_new = &mplan.interp[..interp_len];
        // Copy interp into a local so mplan borrow ends before mutation of iplan.
        let mut interp_buf = [0u8; 64];
        interp_buf[..interp_len].copy_from_slice(interp_new);
        let ilen = interp_len;
        ifd = open_guest_file_follow(&interp_buf[..ilen], true);
        if ifd < 0 {
            if close_fd_flag {
                close_fd(fd);
            }
            return ifd;
        }
        r = parse_elf_fd(ifd, &mut iplan);
        if r != 0 {
            close_fd(ifd);
            if close_fd_flag {
                close_fd(fd);
            }
            return r;
        }
        has_interp = true;
    }

    // Count argc/envc (and E2BIG limits) exactly like the C oracle.
    let mut argc = 0usize;
    if let Some(a) = argv {
        let mut i = 0usize;
        while a.get(i).is_some() {
            if i >= ZD_MAX_EXEC_ITEMS {
                if has_interp {
                    close_fd(ifd);
                }
                if close_fd_flag {
                    close_fd(fd);
                }
                return -E2BIG;
            }
            i += 1;
        }
        argc = i;
    }
    let mut envc = 0usize;
    if let Some(ev) = envp {
        let mut i = 0usize;
        while let Some(p) = ev.get(i) {
            if i >= ZD_MAX_EXEC_ITEMS {
                if has_interp {
                    close_fd(ifd);
                }
                if close_fd_flag {
                    close_fd(fd);
                }
                return -E2BIG;
            }
            if !has_prefix(p.bytes(), b"LD_PRELOAD=") {
                envc += 1;
            }
            i += 1;
        }
    }
    let mut need = guest_path.len() + 1
        + PLATFORM.len()
        + 16
        + 64;
    if let Some(ev) = envp {
        let mut i = 0usize;
        while let Some(p) = ev.get(i) {
            if !has_prefix(p.bytes(), b"LD_PRELOAD=") {
                need += p.bytes().len() + 1;
            }
            i += 1;
        }
    }
    if let Some(a) = argv {
        let mut i = 0usize;
        while let Some(p) = a.get(i) {
            if i < argc {
                need += p.bytes().len() + 1;
            }
            i += 1;
        }
    }
    if need > ZD_EXEC_STR_CAP {
        if has_interp {
            close_fd(ifd);
        }
        if close_fd_flag {
            close_fd(fd);
        }
        return -E2BIG;
    }

    // Copy all guest pointers' contents before unmapping the old image.
    let arena = sys::exec_arg_buf();
    let argcap = arena.cap();
    let mut argused = 0usize;
    let gpath_off = argused;
    {
        let n = guest_path.len() + 1;
        if argused + n > argcap {
            if has_interp {
                close_fd(ifd);
            }
            if close_fd_flag {
                close_fd(fd);
            }
            return -E2BIG;
        }
        let _ = arena.write_cstr(argused, guest_path);
        argused += n;
    }
    let env_copy = sys::exec_env_copy();
    if let Some(ev) = envp {
        let mut i = 0usize;
        let mut ei = 0usize;
        while let Some(p) = ev.get(i) {
            let pb = p.bytes();
            if has_prefix(pb, b"LD_PRELOAD=") {
                i += 1;
                continue;
            }
            let n = pb.len() + 1;
            if argused + n > argcap {
                if has_interp {
                    close_fd(ifd);
                }
                if close_fd_flag {
                    close_fd(fd);
                }
                return -E2BIG;
            }
            let pb_copy_len = pb.len();
            let mut tmp_ok = true;
            // pb borrows argbuf/guest memory; copy via arena (write_cstr) then record pointer.
            if !arena.write_cstr(argused, pb) {
                tmp_ok = false;
            }
            if !tmp_ok || pb_copy_len + 1 != n {
                if has_interp {
                    close_fd(ifd);
                }
                if close_fd_flag {
                    close_fd(fd);
                }
                return -E2BIG;
            }
            env_copy.set(ei, arena.ptr_at(argused));
            ei += 1;
            argused += n;
            i += 1;
        }
    }
    let argv_copy = sys::exec_argv_copy();
    if let Some(a) = argv {
        for i in 0..argc {
            let p = match a.get(i) {
                Some(p) => p,
                None => break,
            };
            let pb = p.bytes();
            let n = pb.len() + 1;
            if argused + n > argcap {
                if has_interp {
                    close_fd(ifd);
                }
                if close_fd_flag {
                    close_fd(fd);
                }
                return -E2BIG;
            }
            let _ = arena.write_cstr(argused, pb);
            argv_copy.set(i, arena.ptr_at(argused));
            argused += n;
        }
    }

    // Linux execve terminates all other threads first.
    force_sigsys_unblocked();
    r = terminate_other_threads();
    if r != 0 {
        if has_interp {
            close_fd(ifd);
        }
        if close_fd_flag {
            close_fd(fd);
        }
        return r;
    }

    let mut main_obj = MappedObj::default();
    let mut interp_obj = MappedObj::default();
    let mut mreg = abi::ExecRegion::default();
    let mut ireg = abi::ExecRegion::default();
    let main_is_exec = mplan.is_exec;
    let interp_is_exec = has_interp && iplan.is_exec;
    let mut main_mapped = false;
    let mut interp_mapped = false;
    let old_was_mapped = sys::exec_nregions().get() > 0;
    if !old_was_mapped {
        snapshot_base_maps();
    }

    if !main_is_exec {
        r = map_parsed_elf(fd, &mplan, &mut main_obj, &mut mreg);
        if r != 0 {
            if has_interp {
                close_fd(ifd);
            }
            if close_fd_flag {
                close_fd(fd);
            }
            return r;
        }
        main_mapped = true;
    }
    if has_interp && !interp_is_exec {
        r = map_parsed_elf(ifd, &iplan, &mut interp_obj, &mut ireg);
        if r != 0 {
            munmap(mreg.addr, mreg.len);
            close_fd(ifd);
            if close_fd_flag {
                close_fd(fd);
            }
            return r;
        }
        interp_mapped = true;
    }

    let pagesz = sys::pagesz();
    let stk_total = 1024 * 1024 + 2 * pagesz;
    let stk = sys::gate6(
        e::NR_MMAP,
        0,
        stk_total as i64,
        e::PROT_READ | e::PROT_WRITE,
        e::MAP_PRIVATE | e::MAP_ANONYMOUS,
        -1,
        0,
    );
    let se = syscall_err(stk);
    if se != 0 {
        if main_mapped {
            munmap(mreg.addr, mreg.len);
        }
        if interp_mapped {
            munmap(ireg.addr, ireg.len);
        }
        if has_interp {
            close_fd(ifd);
        }
        if close_fd_flag {
            close_fd(fd);
        }
        return se;
    }
    let stk = stk as u64;
    let stk_usable = stk + pagesz;
    let gm1 = sys::gate6(
        e::NR_MPROTECT,
        stk as i64,
        pagesz as i64,
        e::PROT_NONE,
        0,
        0,
        0,
    );
    let gm2 = sys::gate6(
        e::NR_MPROTECT,
        (stk_usable + 1024 * 1024) as i64,
        pagesz as i64,
        e::PROT_NONE,
        0,
        0,
        0,
    );
    if syscall_err(gm1) != 0 || syscall_err(gm2) != 0 {
        let _ = sys::gate6(e::NR_MUNMAP, stk as i64, stk_total as i64, 0, 0, 0, 0);
        if main_mapped {
            munmap(mreg.addr, mreg.len);
        }
        if interp_mapped {
            munmap(ireg.addr, ireg.len);
        }
        if has_interp {
            close_fd(ifd);
        }
        if close_fd_flag {
            close_fd(fd);
        }
        return -EACCES;
    }

    // From here the old image may be gone. Any failure must not return into
    // unmapped old code; when an old image was present, terminate instead.
    if old_was_mapped {
        sys::vseat_seat_pre_exec();
    }
    unmap_exec_regions();
    if main_is_exec {
        r = map_parsed_elf(fd, &mplan, &mut main_obj, &mut mreg);
        if r != 0 {
            if has_interp {
                close_fd(ifd);
            }
            if close_fd_flag {
                close_fd(fd);
            }
            let _ = sys::gate6(e::NR_MUNMAP, stk as i64, stk_total as i64, 0, 0, 0, 0);
            if interp_mapped {
                munmap(ireg.addr, ireg.len);
            }
            if old_was_mapped {
                notify_exec_parent(r);
                let _ = sys::gate6(e::NR_EXIT_GROUP, 127, 0, 0, 0, 0, 0);
                loop {}
            }
            return r;
        }
        main_mapped = true;
    }
    if has_interp && interp_is_exec {
        r = map_parsed_elf(ifd, &iplan, &mut interp_obj, &mut ireg);
        if r != 0 {
            close_fd(ifd);
            if close_fd_flag {
                close_fd(fd);
            }
            let _ = sys::gate6(e::NR_MUNMAP, stk as i64, stk_total as i64, 0, 0, 0, 0);
            if main_mapped {
                munmap(mreg.addr, mreg.len);
            }
            if old_was_mapped {
                notify_exec_parent(r);
                let _ = sys::gate6(e::NR_EXIT_GROUP, 127, 0, 0, 0, 0, 0);
                loop {}
            }
            return r;
        }
        interp_mapped = true;
    }

    // Resolve the final executed guest file path while fd is still open.
    let have_final_exe = resolve::capture_exec_guest_path(fd, guest_path) != 0;
    if has_interp {
        close_fd(ifd);
        ifd = -1;
    }
    if close_fd_flag {
        close_fd(fd);
    }

    let is_static = !has_interp;
    if !has_interp {
        interp_obj.base = 0;
        interp_obj.entry = main_obj.entry;
    }

    // Drop file-backed mappings of the previous guest image (old ld.so/libc).
    unmap_guest_file_mappings();

    if old_was_mapped {
        let keep = sys::reclaim_keep();
        let nkeep = sys::reclaim_nkeep();
        nkeep.set(0);
        let mut kn = 0usize;
        let mut keep_region = |ra: u64, rl: u64| {
            if kn < ZD_MAX_RECLAIM_KEEP && kn < keep.cap() {
                keep.set(
                    kn,
                    abi::ExecRegion {
                        addr: ra,
                        len: rl,
                    },
                );
                kn += 1;
            }
        };
        if main_mapped {
            keep_region(mreg.addr, mreg.len);
        }
        if interp_mapped {
            keep_region(ireg.addr, ireg.len);
        }
        keep_region(stk, stk_total);
        let sr = sys::exec_stack_region().get(0);
        if sr.addr != 0 {
            keep_region(sr.addr, sr.len);
        }
        if sys::exec_notify_active().get() != 0 {
            let np = sys::exec_notify_page().get();
            if np != 0 {
                keep_region(np as u64, pagesz);
            }
        }
        // Protect the calling thread's current stack and TLS mapping.
        {
            let stack_probe: u8 = 0;
            let p_addr = &stack_probe as *const u8 as u64;
            let p_addr = core::hint::black_box(p_addr);
            if let Some((ka, kb)) = find_mapping_containing(p_addr) {
                keep_region(ka, kb - ka);
            }
            let tp = sys::current_thread_pointer();
            if tp != 0 {
                if let Some((ka, kb)) = find_mapping_containing(tp) {
                    keep_region(ka, kb - ka);
                }
            }
        }
        drop(keep_region);
        nkeep.set(kn as i32);
        reclaim_guest_anon_mappings();
    }

    refresh_exec_random();
    let mut sp = align_down(stk_usable + 1024 * 1024, 16);

    let new_argv_arr = sys::exec_new_argv();
    let new_env_arr = sys::exec_new_env();
    for i in (0..envc).rev() {
        let ptr = env_copy.get(i);
        let cp = sys::cstr_at_addr(ptr);
        let s = cp.bytes();
        sp = push_cstr(sp, s);
        new_env_arr.set(i, sp as usize);
    }
    for i in (0..argc).rev() {
        let ptr = argv_copy.get(i);
        let cp = sys::cstr_at_addr(ptr);
        let s = cp.bytes();
        sp = push_cstr(sp, s);
        new_argv_arr.set(i, sp as usize);
    }
    let gpath = arena.content_at(gpath_off);
    sp = push_cstr(sp, gpath);
    let execfn_ptr = sp;
    sp = push_bytes(sp, PLATFORM);
    let platform_ptr = sp;
    let random = sys::random_bytes();
    sp = push_bytes(sp, random);
    let random_ptr = sp;

    let mut at = [0u64; 24];
    let mut av = [0u64; 24];
    let mut na = 0usize;
    {
        let mut add_aux = |t: i64, v: u64| {
            at[na] = t as u64;
            av[na] = v;
            na += 1;
        };
        add_aux(e::AT_PHDR, main_obj.phdr);
        add_aux(e::AT_PHENT, main_obj.phent as u64);
        add_aux(e::AT_PHNUM, main_obj.phnum as u64);
        add_aux(e::AT_PAGESZ, pagesz);
        add_aux(e::AT_BASE, if is_static { 0 } else { interp_obj.base });
        add_aux(e::AT_FLAGS, 0);
        add_aux(e::AT_ENTRY, main_obj.entry);
        add_aux(e::AT_UID, sys::uid());
        add_aux(e::AT_EUID, sys::euid());
        add_aux(e::AT_GID, sys::gid());
        add_aux(e::AT_EGID, sys::egid());
        add_aux(e::AT_PLATFORM, platform_ptr);
        add_aux(e::AT_HWCAP, sys::hwcap());
        add_aux(e::AT_CLKTCK, sys::clktck());
        add_aux(e::AT_SECURE, 0);
        add_aux(e::AT_RANDOM, random_ptr);
        add_aux(e::AT_HWCAP2, sys::hwcap2());
        add_aux(e::AT_EXECFN, execfn_ptr);
        let si = sys::sysinfo_ehdr();
        if si != 0 {
            add_aux(e::AT_SYSINFO_EHDR, si);
        }
    }

    sp = align_down(sp, 16);
    let total_words = 2u64 * (na as u64 + 1) + (1 + envc as u64) + (1 + argc as u64) + 1;
    if (total_words & 1) != 0 {
        sp -= 8;
    }

    sp = push_u64(sp, 0);
    sp = push_u64(sp, 0); // AT_NULL pair
    for i in (0..na).rev() {
        sp = push_u64(sp, av[i]);
        sp = push_u64(sp, at[i]);
    }
    sp = push_u64(sp, 0);
    for i in (0..envc).rev() {
        sp = push_u64(sp, new_env_arr.get(i) as u64);
    }
    sp = push_u64(sp, 0);
    for i in (0..argc).rev() {
        sp = push_u64(sp, new_argv_arr.get(i) as u64);
    }
    sp = push_u64(sp, argc as u64);

    let nreg = sys::exec_nregions();
    let regs = sys::exec_regions();
    nreg.set(0);
    regs.set(0, mreg);
    let mut nr = 1usize;
    if has_interp && nr < e::ZD_MAX_EXEC_REGIONS as usize {
        regs.set(nr, ireg);
        nr += 1;
    }
    nreg.set(nr as i32);
    let sreg = sys::exec_stack_region();
    let old_sr = sreg.get(0);
    let old_stk_addr = old_sr.addr;
    let old_stk_len = old_sr.len;
    sreg.set(
        0,
        abi::ExecRegion {
            addr: stk,
            len: stk_total,
        },
    );
    sys::pending_stack_addr().set(old_stk_addr);
    sys::pending_stack_len().set(if old_stk_addr != 0 { old_stk_len } else { 0 });

    // Kernel exec semantics: close FD_CLOEXEC descriptors, reset caught signal
    // handlers to SIG_DFL (preserve SIG_IGN), drop alternate signal stack and
    // POSIX timers. Internal zd_sv directory fds are protected from the scan.
    close_cloexec_fds();
    sys::vseat_seat_remap_after_exec();
    reset_guest_signals();
    if have_final_exe {
        let ge = sys::exec_exe_guest();
        let g = ge.as_slice();
        if g.first().copied() == Some(b'/') {
            let mut dst = sys::guest_exe_mut();
            let _ = zscpy(dst.as_mut_slice(), g);
        }
    }

    *out_entry = interp_obj.entry;
    *out_sp = sp;
    0
}

/// C `do_execve_path_depth`（zd_sv.c:6412）。
#[allow(clippy::too_many_arguments)]
pub fn do_execve_path_depth(
    guest_path: &[u8],
    follow: bool,
    argv: Option<sys::PtrList>,
    envp: Option<sys::PtrList>,
    out_entry: &mut u64,
    out_sp: &mut u64,
    depth: i32,
) -> i32 {
    if guest_path.is_empty() || guest_path[0] != b'/' {
        return -ENOENT;
    }
    let fd = open_guest_file_follow(guest_path, follow);
    if fd < 0 {
        return fd;
    }
    do_execve_fd(fd, true, Some(guest_path), argv, envp, out_entry, out_sp, depth)
}

// ===========================================================================
// ucontext 切换（exec 成功 trampoline）与 vfork 模拟
// ===========================================================================

/// C `zd_exec_success`（zd_sv.c:6423）。
pub fn exec_success(uc: usize, r: usize, entry: u64, newsp: u64) {
    sys::regs_zero(r, 31);
    sys::uc_set_sp(uc, newsp);
    sys::uc_set_pc(uc, entry);
}

/// C `zd_exec_success_trampoline`（zd_sv.c:6442）。
pub fn exec_success_trampoline(
    uc: usize,
    r: usize,
    entry: u64,
    newsp: u64,
    unmap_addr: u64,
    unmap_len: u64,
) {
    sys::regs_zero(r, 31);
    sys::regs_set(r, 19, unmap_addr);
    sys::regs_set(r, 20, unmap_len);
    sys::regs_set(r, 21, entry);
    sys::uc_set_sp(uc, newsp);
    sys::uc_set_pc(uc, sys::addr_exec_trampoline());
}

/// C `set_saved_sp`（zd_sv.c:6468）。
fn set_saved_sp(uc: usize, sp: u64) {
    sys::uc_set_sp(uc, sp);
}

/// C `emulate_vfork_clone`（zd_sv.c:6481）。
pub fn emulate_vfork_clone(uc: usize, r: usize, set_sp: bool) {
    let shm = sys::gate6(
        e::NR_MMAP,
        0,
        4096,
        e::PROT_READ | e::PROT_WRITE,
        e::MAP_SHARED | e::MAP_ANONYMOUS,
        -1,
        0,
    );
    let se = syscall_err(shm);
    let sh: usize = if se == 0 { shm as usize } else { 0 };
    if sh != 0 {
        sys::write_vol_i32(sh, 0);
    }

    let pid = sys::gate6(e::NR_CLONE, e::SIGCHLD, 0, 0, 0, 0, 0);
    if pid < 0 {
        if sh != 0 {
            let _ = sys::gate6(e::NR_MUNMAP, sh as i64, 4096, 0, 0, 0, 0);
        }
        sys::regs_set(r, 0, pid as u64);
        return;
    }
    if pid == 0 {
        // A vfork emulation child must not inherit in-flight exec coordination
        // state from sibling threads in the parent.
        sys::exec_lock_owner().atomic_store(0);
        sys::exec_kill_owner().atomic_store(0);
        sys::exec_notify_page().set(sh);
        sys::exec_notify_active().set(if sh != 0 { 1 } else { 0 });
        sys::spawn_child().set(1);
        if set_sp {
            let r1 = sys::regs_get(r, 1);
            if r1 != 0 {
                set_saved_sp(uc, r1);
            }
        }
        sys::regs_set(r, 0, 0);
        return;
    }

    if sh == 0 {
        sys::regs_set(r, 0, pid as u64);
        return;
    }

    let mut child_gone = false;
    loop {
        if sys::read_vol_i32(sh) != 0 {
            break;
        }
        let ts = abi::Timespec {
            tv_sec: 0,
            tv_nsec: 10 * 1000 * 1000,
        };
        let _ = sys::gate6(
            e::NR_FUTEX,
            sh as i64,
            e::FUTEX_WAIT,
            0,
            &ts as *const abi::Timespec as i64,
            0,
            0,
        );
        if sys::read_vol_i32(sh) != 0 {
            break;
        }
        let mut si = abi::Siginfo {
            head: [0u8; 16],
            si_pid: 0,
            rest: [0u8; 108],
        };
        let wi = sys::gate6(
            e::NR_WAITID,
            e::P_PID,
            pid,
            &mut si as *mut abi::Siginfo as i64,
            e::WEXITED | e::WNOHANG | e::WNOWAIT,
            0,
            0,
        );
        if wi == -(ECHILD as i64) {
            child_gone = true;
            break;
        }
        if wi == 0 && si.si_pid == pid as i32 {
            child_gone = true;
            break;
        }
    }
    let v = sys::read_vol_i32(sh);
    let _ = sys::gate6(e::NR_MUNMAP, sh as i64, 4096, 0, 0, 0, 0);
    if v < 0 {
        let mut st: i32 = 0;
        let _ = sys::gate6(e::NR_WAIT4, pid, &mut st as *mut i32 as i64, 0, 0, 0, 0);
        sys::regs_set(r, 0, (v as i64) as u64);
    } else if v == 0 && child_gone {
        let mut st: i32 = 0;
        let _ = sys::gate6(e::NR_WAIT4, pid, &mut st as *mut i32 as i64, 0, 0, 0, 0);
        sys::regs_set(r, 0, (-(EIO as i64)) as u64);
    } else {
        sys::regs_set(r, 0, pid as u64);
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    #[test]
    fn kill_siginfo_layout_matches_si_queue() {
        // exec 杀兄弟线程的 SIGSYS 入参：si_signo=SIGSYS、si_code=SI_QUEUE(-1)、
        // si_sigval=MAGIC（偏移 24），与 signal.rs 的读取偏移逐字节对齐。
        let si = KillSiginfo::new(4242);
        assert_eq!(si.0.len(), 128);
        assert_eq!(i32::from_le_bytes(si.0[0..4].try_into().unwrap()), e::SIGSYS as i32);
        assert_eq!(i32::from_le_bytes(si.0[4..8].try_into().unwrap()), 0);
        assert_eq!(i32::from_le_bytes(si.0[8..12].try_into().unwrap()), SI_QUEUE);
        assert_eq!(SI_QUEUE, -1);
        assert_eq!(i32::from_le_bytes(si.0[16..20].try_into().unwrap()), 4242);
        assert_eq!(
            u64::from_le_bytes(si.0[24..32].try_into().unwrap()),
            ZD_EXEC_KILL_MAGIC
        );
    }

    #[test]
    fn hex_val_and_align_semantics() {
        let mut p = 0usize;
        assert_eq!(hex_val(b"7fff-1", &mut p), 0x7fff);
        assert_eq!(p, 4);
        let mut p = 0usize;
        assert_eq!(hex_val(b"AbCd", &mut p), 0xabcd);
        assert_eq!(p, 4);
        let mut p = 0usize;
        let v = hex_val(b"11111111111111111xyz", &mut p);
        assert_eq!(p, 17);
        assert_eq!(v, 0x1111111111111111);
        assert_eq!(align_down(0x1234, 0x1000), 0x1000);
        assert_eq!(align_up(0x1234, 0x1000), 0x2000);
        assert_eq!(align_up(0x1000, 0x1000), 0x1000);
    }

    #[test]
    fn parse_tid_name_and_prefix() {
        assert_eq!(parse_tid_name(b"123"), 123);
        assert_eq!(parse_tid_name(b"0"), 0);
        assert_eq!(parse_tid_name(b""), -1);
        assert_eq!(parse_tid_name(b"12x"), -1);
        assert_eq!(parse_tid_name(b"1234567890"), -1);
        assert_eq!(parse_tid_name(b"999999999"), 999999999);
        assert!(has_prefix(b"LD_PRELOAD=/x", b"LD_PRELOAD="));
        assert!(!has_prefix(b"LD_PRELOAD", b"LD_PRELOAD="));
        assert!(!has_prefix(b"xLD_PRELOAD=", b"LD_PRELOAD="));
        assert!(has_prefix(b"", b""));
    }

    #[test]
    fn maps_line_range_parses_fields() {
        let line = b"7f00-8000 rw-p 00001000 00:00 0 /foo/bar";
        let mut a = 0u64;
        let mut b = 0u64;
        let mut p = 0usize;
        assert!(maps_line_range(line, &mut a, &mut b, &mut p));
        assert_eq!(a, 0x7f00);
        assert_eq!(b, 0x8000);
        assert_eq!(&line[p..], b"/foo/bar");
        // 无路径名：path_pos 指到内容末尾（对应 C 指向 NUL）。
        let line2 = b"7f00-8000 r--p 00000000 00:00 0";
        let mut p2 = 0usize;
        assert!(maps_line_range(line2, &mut a, &mut b, &mut p2));
        assert!(p2 >= line2.len());
        // 非法行拒绝。
        let mut p3 = 0usize;
        assert!(!maps_line_range(b"zz-1 rw-p", &mut a, &mut b, &mut p3));
        assert!(!maps_line_range(b"8000-7f00 rw-p", &mut a, &mut b, &mut p3));
    }

    #[test]
    fn append_dec_and_mix64() {
        let mut buf = [0u8; 16];
        assert_eq!(append_dec(&mut buf, 0), 1);
        assert_eq!(&buf[..1], b"0");
        let n = append_dec(&mut buf, 123);
        assert_eq!(&buf[..n], b"123");
        // mix64 是确定性混淆函数：同输入同输出，且非恒等（仅寄存行为）。
        assert_eq!(mix64(1), mix64(1));
        assert_ne!(mix64(1), 1);
        assert_ne!(mix64(1), mix64(2));
    }
}
