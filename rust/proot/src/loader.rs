// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 用户态 ELF 加载器（仅 aarch64 Unix/Android 编译）。
//!
//! 背景：Android 10+ W^X 禁止 exec 应用数据目录里的文件；guest rootfs 里的可执行文件不能直接
//! `execve`。tracer 拦截 guest 的 `execve` 后，把它重写成 `execve(当前 zd_proot 自身, --zd-loader ...)`，
//! 本模块在这个可执行（nativeLibraryDir，允许 exec）进程里把 guest 主 ELF + 动态链接器映射进内存、
//! 搭好内核 execve 等价初始栈/auxv，然后跳进 guest 入口。之后 guest 的每个系统调用都由 tracer 翻译。
//!
//! 与 guest 通信的约定：
//! - 本模块 mmap 一块 scratch（槽位数与槽大小见 `scratch.rs`），用于写入翻译后的路径与
//!   重写后的 argv；地址通过 `prctl(ZD_LOADER_MAGIC, scratch_addr)` 交给 tracer 保存在
//!   内部 TaskState 里，不依赖 `/proc/<pid>/maps` 文本或 VMA 匿名命名；
//! - 匿名命名（PR_SET_VMA_ANON_NAME）与 `/proc/self/maps` 校验仅作为可选诊断：内核不支持
//!   或无权限读 /proc 时只记录警告并降级，不再阻断启动；
//! - 跳进 guest 前调用 `prctl(ZD_LOADER_MAGIC, scratch_addr)`，tracer 据此交付 scratch
//!   并把该 tid 从「loader 直通」切到「guest 翻译」。

#![allow(clippy::missing_safety_doc)]

use crate::elf::{self, ElfInfo, PF_R, PF_W, PF_X};
use std::ffi::{CStr, OsStr};
use std::os::raw::c_void;
use std::os::unix::ffi::OsStrExt;

/// 与 tracer 约定的 magic prctl option（loader 直通 → guest 翻译）。
pub const ZD_LOADER_MAGIC: u64 = 0x5a44_5072; // "ZDPr"

/// 每个进程一份 named scratch：256 个 tid 槽，槽大小按实际系统页大小动态计算
/// （见 `scratch.rs`，需容纳 Linux 32 页的 MAX_ARG_STRLEN）。
pub use crate::scratch::SCRATCH_SLOTS;
pub const SCRATCH_NAME: &[u8] = b"zd-proot-scratch\0";

const PR_SET_VMA: libc::c_int = 0x53564d41;
const PR_SET_VMA_ANON_NAME: libc::c_ulong = 0;

/// Linux 4.17+ / Android 10+：地址区间已被占用时 mmap 返回 EEXIST，而不是静默替换。
/// libc crate 在部分目标上未导出该常量，这里直接按内核 UAPI 定义。
const MAP_FIXED_NOREPLACE: libc::c_int = 0x10_0000;

// auxv 键（Linux UAPI elf.h），不用裸数字
const AT_PHDR: u64 = 3;
const AT_PHENT: u64 = 4;
const AT_PHNUM: u64 = 5;
const AT_PAGESZ: u64 = 6;
const AT_BASE: u64 = 7;
const AT_FLAGS: u64 = 8;
const AT_ENTRY: u64 = 9;
const AT_UID: u64 = 11;
const AT_EUID: u64 = 12;
const AT_GID: u64 = 13;
const AT_EGID: u64 = 14;
const AT_PLATFORM: u64 = 15;
const AT_HWCAP: u64 = 16;
const AT_CLKTCK: u64 = 17;
const AT_SECURE: u64 = 23;
const AT_RANDOM: u64 = 25;
const AT_HWCAP2: u64 = 26;
const AT_EXECFN: u64 = 31;
const AT_SYSINFO_EHDR: u64 = 33;

fn dbg(msg: &str) {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("ZD_PROOT_DEBUG").is_some()) {
        return;
    }
    let mut v = msg.as_bytes().to_vec();
    v.push(b'\n');
    unsafe {
        libc::write(2, v.as_ptr() as *const c_void, v.len());
    }
}

fn page_size() -> u64 {
    let p = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if p > 0 {
        p as u64
    } else {
        4096
    }
}

fn align_down(v: u64, a: u64) -> u64 {
    v & !(a - 1)
}

/// 向上对齐；`v + a - 1` 溢出返回 None（畸形 ELF 的 vaddr+memsz 可以接近 u64::MAX）。
fn checked_align_up(v: u64, a: u64) -> Option<u64> {
    v.checked_add(a - 1).map(|x| x & !(a - 1))
}

fn mmap_anon(len: usize, prot: i32) -> Result<*mut c_void, String> {
    let p = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            prot,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    if p == libc::MAP_FAILED {
        Err(format!("mmap({len}) failed: {}", std::io::Error::last_os_error()))
    } else {
        Ok(p)
    }
}

/// 降级诊断：只在真的降级时写一行到 stderr（不依赖 ZD_PROOT_DEBUG，方便真机 logcat/终端排查）。
fn warn(msg: &str) {
    let mut v = msg.as_bytes().to_vec();
    v.push(b'\n');
    unsafe {
        libc::write(2, v.as_ptr() as *const c_void, v.len());
    }
}

/// 分配 scratch 并尽量命名/校验；核心分配失败必须明确报错退出，命名与 /proc 诊断失败只降级。
///
/// 所有权与地址由 loader → tracer 的内部握手（`ZD_LOADER_MAGIC` + scratch_addr）维护。
fn create_scratch() -> Result<u64, String> {
    let scratch_size = crate::scratch::scratch_size();
    // 核心分配：失败必须明确失败，不能降低内存隔离要求继续启动。
    let p = mmap_anon(scratch_size, libc::PROT_READ | libc::PROT_WRITE)
        .map_err(|e| format!("create scratch: {e}"))?;
    let addr = p as u64;
    let r = unsafe {
        libc::prctl(
            PR_SET_VMA,
            PR_SET_VMA_ANON_NAME as libc::c_ulong,
            p as libc::c_ulong,
            scratch_size as libc::c_ulong,
            SCRATCH_NAME.as_ptr() as libc::c_ulong,
        )
    };
    let named = r == 0;
    if !named {
        let err = std::io::Error::last_os_error();
        warn(&format!(
            "zd_proot loader: 警告: scratch 区域命名不可用（继续使用匿名映射，地址由内部握手传递）: {err}"
        ));
    }
    // /proc 映射诊断：只用于日志；查询失败不能判内存损坏，更不能因此卸载已分配好的 scratch。
    match std::fs::read_to_string("/proc/self/maps") {
        Ok(maps) => {
            if named {
                let visible = maps.lines().any(|line| {
                    let Some((range, rest)) = line.split_once(' ') else {
                        return false;
                    };
                    let Some((start, end)) = range.split_once('-') else {
                        return false;
                    };
                    let start_ok = u64::from_str_radix(start, 16).ok() == Some(addr);
                    let end_ok = u64::from_str_radix(end, 16)
                        .ok()
                        .map(|v| v.saturating_sub(addr) >= scratch_size as u64)
                        .unwrap_or(false);
                    start_ok && end_ok && rest.contains("zd-proot-scratch")
                });
                if !visible {
                    warn(&format!(
                        "zd_proot loader: 警告: 命名 scratch 未在 /proc/self/maps 中看到（仅诊断，继续使用 {addr:#x}）"
                    ));
                }
            }
        }
        Err(e) => {
            warn(&format!(
                "zd_proot loader: 警告: 读取 /proc/self/maps 失败（仅诊断跳过，继续使用 {addr:#x}）: {e}"
            ));
        }
    }
    Ok(addr)
}

struct Loaded {
    base_bias: u64,
    entry: u64,
    phdr: u64,
    info: ElfInfo,
}

/// 把一份 ELF 镜像映射进当前进程（匿名可执行内存 + 逐段拷贝，规避 app_data 文件不可 exec）。
/// 返回 load_bias 等；`reserve_null=true` 时让内核挑基址（ET_DYN）。
///
/// 安全边界：
/// - 段地址算术全程 checked，畸形 `p_vaddr + p_memsz` 溢出直接报错，不 panic 不回绕；
/// - ET_DYN 先整段 `PROT_NONE` 预约，随后只在自己预约的区间内 `MAP_FIXED`；
/// - ET_EXEC 用 `MAP_FIXED_NOREPLACE` 映射：目标地址已被占用（scratch/栈/宿主 libc/主 ELF）
///   时内核返回 EEXIST，不再像 `MAP_FIXED` 那样静默替换别人的映射；老内核把该标志当提示地址时
///   通过「返回地址 == 预期地址」复核拦下。
fn load_elf(image: &[u8], info: &ElfInfo, page: u64, reserve_null: bool) -> Result<Loaded, String> {
    if page < 4096 || !page.is_power_of_two() {
        return Err(format!("invalid page size {page}"));
    }
    let mut min_vaddr = u64::MAX;
    let mut max_vaddr = 0u64;
    for seg in &info.loads {
        let start = align_down(seg.vaddr, page);
        let seg_end_vaddr = seg
            .vaddr
            .checked_add(seg.memsz)
            .ok_or_else(|| "ELF segment vaddr+memsz overflow".to_string())?;
        let end = checked_align_up(seg_end_vaddr, page)
            .ok_or_else(|| "ELF segment end alignment overflow".to_string())?;
        if end < start {
            return Err("ELF segment address wrap-around".to_string());
        }
        min_vaddr = min_vaddr.min(start);
        max_vaddr = max_vaddr.max(end);
    }
    if min_vaddr == u64::MAX {
        return Err("ELF has no loadable segment".to_string());
    }
    let span = max_vaddr
        .checked_sub(min_vaddr)
        .ok_or_else(|| "ELF address range underflow".to_string())?
        .max(page);

    let reserve = if info.is_dyn && reserve_null {
        if span > usize::MAX as u64 {
            return Err(format!("ELF span {span:#x} exceeds address space"));
        }
        let p = mmap_anon(span as usize, libc::PROT_NONE)?;
        let start = p as u64;
        let end = start
            .checked_add(span)
            .ok_or_else(|| "ELF reservation overflow".to_string())?;
        Some((start, end))
    } else {
        None
    };
    let base_bias: u64 = match reserve {
        Some((start, _)) => start.wrapping_sub(min_vaddr),
        None => 0,
    };

    // 先统一以 RW 映射并拷入文件内容，再按段 mprotect（PT_LOAD 通常页对齐、互不重叠）。
    let mut perms: Vec<(u64, usize, i32)> = Vec::new();
    for seg in &info.loads {
        if seg.memsz == 0 {
            continue;
        }
        let seg_start = align_down(base_bias.wrapping_add(seg.vaddr), page);
        let seg_end_vaddr = seg
            .vaddr
            .checked_add(seg.memsz)
            .ok_or_else(|| "ELF segment vaddr+memsz overflow".to_string())?;
        let seg_end = checked_align_up(base_bias.wrapping_add(seg_end_vaddr), page)
            .ok_or_else(|| "ELF segment end overflow".to_string())?;
        if seg_end <= seg_start {
            return Err("ELF segment has empty address range".to_string());
        }
        if let Some((res_start, res_end)) = reserve {
            if seg_start < res_start || seg_end > res_end {
                return Err(format!(
                    "ELF segment {seg_start:#x}..{seg_end:#x} escapes reservation {res_start:#x}..{res_end:#x}"
                ));
            }
        }
        let len = usize::try_from(seg_end - seg_start)
            .map_err(|_| "ELF segment too large".to_string())?;
        let mut flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS;
        if reserve.is_some() {
            // 目标区间是本函数刚预约的 PROT_NONE 区域，MAP_FIXED 只覆盖自己的预约
            flags |= libc::MAP_FIXED;
        } else {
            flags |= MAP_FIXED_NOREPLACE;
        }
        let p = unsafe {
            libc::mmap(
                seg_start as *mut c_void,
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                flags,
                -1,
                0,
            )
        };
        if p == libc::MAP_FAILED {
            return Err(format!(
                "mmap segment {seg_start:#x}+{len:#x} failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        if p as u64 != seg_start {
            // 老内核不认识 MAP_FIXED_NOREPLACE 时当作提示地址：落到别处 → 撤销并报错
            unsafe {
                libc::munmap(p, len);
            }
            return Err(format!(
                "mmap segment {seg_start:#x}+{len:#x} landed at {:#x} (address unavailable)",
                p as u64
            ));
        }
        if seg.filesz > 0 {
            let src_start = usize::try_from(seg.offset)
                .map_err(|_| "ELF segment offset overflow".to_string())?;
            let src_end = usize::try_from(
                seg.offset
                    .checked_add(seg.filesz)
                    .ok_or_else(|| "ELF segment file range overflow".to_string())?,
            )
            .map_err(|_| "ELF segment file range overflow".to_string())?;
            if src_end > image.len() {
                return Err("ELF segment out of file".to_string());
            }
            let dst = base_bias.wrapping_add(seg.vaddr);
            let dst_end = dst
                .checked_add(seg.filesz)
                .ok_or_else(|| "ELF copy destination overflow".to_string())?;
            if dst < seg_start || dst_end > seg_end {
                return Err("ELF segment file bytes escape mapped range".to_string());
            }
            unsafe {
                std::ptr::copy_nonoverlapping(
                    image.as_ptr().add(src_start),
                    dst as *mut u8,
                    src_end - src_start,
                );
            }
        }
        let mut prot = 0;
        if seg.flags & PF_R != 0 {
            prot |= libc::PROT_READ;
        }
        if seg.flags & PF_W != 0 {
            prot |= libc::PROT_WRITE;
        }
        if seg.flags & PF_X != 0 {
            prot |= libc::PROT_EXEC;
        }
        perms.push((seg_start, len, prot));
    }
    for (start, len, prot) in perms {
        let r = unsafe {
            libc::mprotect(start as *mut c_void, len, prot)
        };
        if r != 0 {
            return Err(format!(
                "mprotect({start:#x},{len:#x},{prot:#x}) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
    }

    let phdr = base_bias.wrapping_add(info.phdr_vaddr_in_file.unwrap_or(0));
    Ok(Loaded {
        base_bias,
        entry: base_bias.wrapping_add(info.entry),
        phdr,
        info: info.clone(),
    })
}

fn read_host_auxv() -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    if let Ok(bytes) = std::fs::read("/proc/self/auxv") {
        let mut i = 0;
        while i + 16 <= bytes.len() {
            let k = u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
            let v = u64::from_le_bytes(bytes[i + 8..i + 16].try_into().unwrap());
            i += 16;
            if k == 0 {
                break;
            }
            out.push((k, v));
        }
    }
    out
}

fn host_auxv_get(auxv: &[(u64, u64)], key: u64, default: u64) -> u64 {
    auxv.iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or(default)
}

fn copy_environ() -> Vec<Vec<u8>> {
    extern "C" {
        static environ: *const *const libc::c_char;
    }
    let mut env = Vec::new();
    unsafe {
        if environ.is_null() {
            return env;
        }
        let mut p = environ;
        while !(*p).is_null() {
            let bytes = CStr::from_ptr(*p).to_bytes();
            if !bytes.is_empty()
                && !bytes.starts_with(b"ZD_PROOT_NOTIFY_FD=")
                && !bytes.starts_with(b"ZD_PROOT_SECCOMP_ACTIVE=")
            {
                let mut v = bytes.to_vec();
                v.push(0);
                env.push(v);
            }
            p = p.add(1);
        }
    }
    env
}

/// 取 16 字节随机数给 AT_RANDOM（glibc 的 stack canary / 指针保护的熵源）。
/// 失败时宁可报错退出，也不用时间戳之类可预测的兜底充数。
fn random_bytes() -> Result<[u8; 16], String> {
    let mut buf = [0u8; 16];
    let mut filled = 0usize;
    while filled < buf.len() {
        let n = unsafe {
            libc::getrandom(
                buf.as_mut_ptr().add(filled) as *mut c_void,
                buf.len() - filled,
                0,
            )
        };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return Err(format!("getrandom failed: {e}"));
        }
        if n == 0 {
            return Err("getrandom returned 0 bytes".to_string());
        }
        filled += n as usize;
    }
    Ok(buf)
}

/// 内核栈构造器：`floor` 是本次 mmap 的栈区最低地址，任何分配都不得越过它，
/// 否则返回 Err（loader 以 127 退出），不会写穿到相邻映射。
struct StackBuilder {
    cursor: u64,
    floor: u64,
}

impl StackBuilder {
    fn new(top: u64, floor: u64) -> Self {
        Self { cursor: top, floor }
    }

    fn alloc_bytes(&mut self, data: &[u8], align: u64) -> Result<u64, String> {
        let len = data.len() as u64;
        let align = align.max(1);
        let lowered = self
            .cursor
            .checked_sub(len)
            .ok_or_else(|| "guest stack underflow".to_string())?;
        let new_cursor = align_down(lowered, align);
        let block_end = new_cursor
            .checked_add(len)
            .ok_or_else(|| "guest stack address overflow".to_string())?;
        if new_cursor < self.floor || block_end > self.cursor {
            return Err(format!(
                "guest stack overflow (need {len} bytes, cursor={:#x}, floor={:#x})",
                self.cursor, self.floor
            ));
        }
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), new_cursor as *mut u8, data.len());
        }
        self.cursor = new_cursor;
        Ok(new_cursor)
    }

    fn alloc_cstr(&mut self, s: &[u8]) -> Result<u64, String> {
        let mut v = Vec::with_capacity(s.len() + 1);
        v.extend_from_slice(s);
        v.push(0);
        self.alloc_bytes(&v, 1)
    }

    /// 分配一块 16 字节对齐的 u64 数组（argc/argv/envp/auxv 主栈块）。
    fn alloc_words(&mut self, words: &[u64]) -> Result<u64, String> {
        let mut bytes = Vec::with_capacity(words.len() * 8);
        for w in words {
            bytes.extend_from_slice(&w.to_ne_bytes());
        }
        self.alloc_bytes(&bytes, 16)
    }
}

core::arch::global_asm!(
    ".global zd_jump_to_guest",
    "zd_jump_to_guest:",
    "  mov x16, x0",          // sp
    "  mov x17, x1",          // entry
    "  mov x0, xzr",
    "  mov x1, xzr",
    "  mov x2, xzr",
    "  mov x3, xzr",
    "  mov x4, xzr",
    "  mov x5, xzr",
    "  mov x6, xzr",
    "  mov x7, xzr",
    "  mov x8, xzr",
    "  mov x9, xzr",
    "  mov x10, xzr",
    "  mov x11, xzr",
    "  mov x12, xzr",
    "  mov x13, xzr",
    "  mov x14, xzr",
    "  mov x15, xzr",
    "  mov x18, xzr",
    "  mov x19, xzr",
    "  mov x20, xzr",
    "  mov x21, xzr",
    "  mov x22, xzr",
    "  mov x23, xzr",
    "  mov x24, xzr",
    "  mov x25, xzr",
    "  mov x26, xzr",
    "  mov x27, xzr",
    "  mov x28, xzr",
    "  mov x29, xzr",
    "  mov x30, xzr",
    "  mov sp, x16",
    "  br x17",
);

extern "C" {
    fn zd_jump_to_guest(sp: u64, entry: u64) -> !;
}

/// 进入 loader 模式（由 `main` 在 argv[1] == "--zd-loader" 时调用）。
///
/// argv 布局：
/// `[loader_path, "--zd-loader", host_exe, host_interp_or_"-", fake_root("1"/"0"), guest_exe_path, guest_argv0, ...]`
pub fn run_loader(args: &[Vec<u8>]) -> ! {
    if args.len() < 7 {
        eprintln!("zd_proot loader: bad argv");
        unsafe { libc::_exit(127) }
    }
    let host_exe: &[u8] = &args[2];
    let host_interp: Option<&[u8]> = if args[3] == b"-" {
        None
    } else {
        Some(&args[3])
    };
    let fake_root = args[4] == b"1";
    let guest_exe_path: &[u8] = &args[5];
    let guest_argv: &[Vec<u8>] = &args[6..];

    if let Err(e) = loader_main(
        host_exe,
        host_interp,
        fake_root,
        guest_exe_path,
        guest_argv,
    ) {
        let msg = format!("zd_proot loader: {e}\n");
        unsafe {
            libc::write(2, msg.as_ptr() as *const c_void, msg.len());
            libc::_exit(127);
        }
    }
    unreachable!()
}

fn loader_main(
    host_exe: &[u8],
    host_interp: Option<&[u8]>,
    fake_root: bool,
    guest_exe_path: &[u8],
    guest_argv: &[Vec<u8>],
) -> Result<(), String> {
    let page = page_size();
    if std::env::var_os("ZD_PROOT_DEBUG").is_some() {
        if let Ok(maps) = std::fs::read_to_string("/proc/self/maps") {
            dbg("--- maps before ---");
            for l in maps.lines().take(12) { dbg(l); }
        }
    }
    let scratch_addr = create_scratch()?;

    let exe_display = String::from_utf8_lossy(host_exe);
    let main_bytes = std::fs::read(OsStr::from_bytes(host_exe))
        .map_err(|e| format!("read {exe_display}: {e}"))?;
    let main_info = elf::parse(&main_bytes)
        .map_err(|e| format!("parse {exe_display}: {e}"))?;
    dbg(&format!("main: type={} entry={:#x} phoff={:#x} dyn={} interp={:?}", main_info.e_type, main_info.entry, main_info.phoff, main_info.is_dyn, main_info.interp));
    let main_loaded = load_elf(&main_bytes, &main_info, page, true)?;
    dbg(&format!("main loaded base_bias={:#x} entry={:#x} phdr={:#x}", main_loaded.base_bias, main_loaded.entry, main_loaded.phdr));

    let (interp_base, interp_loaded) = match host_interp {
        Some(path) => {
            let interp_display = String::from_utf8_lossy(path);
            let bytes = std::fs::read(OsStr::from_bytes(path))
                .map_err(|e| format!("read interp {interp_display}: {e}"))?;
            let info = elf::parse(&bytes)
                .map_err(|e| format!("parse interp {interp_display}: {e}"))?;
            let loaded = load_elf(&bytes, &info, page, true)?;
            dbg(&format!("interp loaded base={:#x} entry={:#x} phdr={:#x}", loaded.base_bias, loaded.entry, loaded.phdr));
            (loaded.base_bias, Some(loaded))
        }
        None => (0, None),
    };

    let stack_size = 8 * 1024 * 1024usize;
    let stack_ptr = mmap_anon(stack_size, libc::PROT_READ | libc::PROT_WRITE)?;
    let stack_top = (stack_ptr as u64)
        .checked_add(stack_size as u64)
        .ok_or_else(|| "stack top overflow".to_string())?;
    let mut sb = StackBuilder::new(stack_top, stack_ptr as u64);

    // 字符串区（全部经过 floor 检查；宿主 environ 异常大时这里返回 Err → loader 退 127）
    //
    // 关键：Linux 内核 execve 后，初始栈上的字符串按「argv[0], argv[1], ..., argv[argc-1],
    // env[0], ..., env[k-1]」地址递增且连续排列。StackBuilder 向低地址分配，所以必须按
    // 逻辑顺序的逆序分配，才能得到内核顺序：
    //   - libuv 的 uv_setup_args() 用 last_argv_end - argv[0] 计算 process.title 可覆盖
    //     容量；若 argv[0] 在最高地址（旧实现），cap 会下溢成极大值，Node 设置
    //     process.title 时 memset 一路写穿映射直接 SIGSEGV（npm/npx 启动即崩的根因）。
    //   - 这里同时让 env 紧跟在最后一个 argv 之后，保持与内核一致的连续布局。
    let random_ptr = sb.alloc_bytes(&random_bytes()?, 16)?;
    let platform_ptr = sb.alloc_cstr(b"aarch64")?;
    let execfn_ptr = sb.alloc_cstr(guest_exe_path)?;
    let envs = copy_environ();
    let mut envp_ptrs = vec![0u64; envs.len()];
    for i in (0..envs.len()).rev() {
        envp_ptrs[i] = sb.alloc_bytes(&envs[i], 1)?;
    }
    let mut argv_ptrs = vec![0u64; guest_argv.len()];
    for i in (0..guest_argv.len()).rev() {
        argv_ptrs[i] = sb.alloc_cstr(&guest_argv[i])?;
    }


    let host_auxv = read_host_auxv();
    let hwcap = host_auxv_get(&host_auxv, AT_HWCAP, 0);
    let hwcap2 = host_auxv_get(&host_auxv, AT_HWCAP2, 0);
    let clktck = host_auxv_get(&host_auxv, AT_CLKTCK, 100);
    // vDSO 映射在 loader 进程里仍然有效，把宿主 auxv 的 AT_SYSINFO_EHDR 透传给 guest，
    // 否则 glibc 取不到 vDSO，clock_gettime 等会全部退回 syscall。
    let vdso = host_auxv_get(&host_auxv, AT_SYSINFO_EHDR, 0);

    let (uid, euid, gid, egid) = unsafe {
        if fake_root {
            (0u64, 0u64, 0u64, 0u64)
        } else {
            (
                libc::getuid() as u64,
                libc::geteuid() as u64,
                libc::getgid() as u64,
                libc::getegid() as u64,
            )
        }
    };

    let auxv: Vec<(u64, u64)> = vec![
        (AT_PHDR, main_loaded.phdr),
        (AT_PHENT, main_info.phentsize as u64),
        (AT_PHNUM, main_info.phnum as u64),
        (AT_PAGESZ, page),
        (AT_BASE, interp_base),
        (AT_FLAGS, 0),
        (AT_ENTRY, main_loaded.entry),
        (AT_UID, uid),
        (AT_EUID, euid),
        (AT_GID, gid),
        (AT_EGID, egid),
        (AT_PLATFORM, platform_ptr),
        (AT_HWCAP, hwcap),
        (AT_CLKTCK, clktck),
        (AT_SECURE, 0),
        (AT_RANDOM, random_ptr),
        (AT_HWCAP2, hwcap2),
        (AT_EXECFN, execfn_ptr),
        (AT_SYSINFO_EHDR, vdso),
        (0, 0),
    ];

    // 主栈块：argc, argv[], NULL, envp[], NULL, auxv[]
    let mut words: Vec<u64> = Vec::with_capacity(1 + argv_ptrs.len() + 1 + envp_ptrs.len() + 1 + auxv.len() * 2);
    words.push(argv_ptrs.len() as u64);
    words.extend_from_slice(&argv_ptrs);
    words.push(0);
    words.extend_from_slice(&envp_ptrs);
    words.push(0);
    for &(k, v) in &auxv {
        words.push(k);
        words.push(v);
    }
    let block_addr = sb.alloc_words(&words)?;

    let jump_entry = match &interp_loaded {
        Some(l) => l.entry,
        None => main_loaded.entry,
    };

    dbg(&format!("stack sp={:#x} entry={:#x} argc={} argv0_ptr={:#x}", block_addr, match &interp_loaded { Some(l) => l.entry, None => main_loaded.entry }, argv_ptrs.len(), argv_ptrs.first().copied().unwrap_or(0)));

    // execve 语义：清空信号掩码 + 把所有可捕获信号的处置复位为默认
    // （宿主 bionic linker 在可调试进程里装了 debuggerd 信号处理器；跳到 glibc 后 TPIDR_EL0
    //  指向 glibc TLS，处理器再访问 bionic TLS 会二次崩溃、掩盖真实信号）。
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigprocmask(libc::SIG_SETMASK, &set, std::ptr::null_mut());
        for sig in 1..=64i32 {
            if sig == libc::SIGKILL || sig == libc::SIGSTOP {
                continue;
            }
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = libc::SIG_DFL;
            libc::sigemptyset(&mut sa.sa_mask);
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
        let ss = libc::stack_t {
            ss_sp: std::ptr::null_mut(),
            ss_flags: libc::SS_DISABLE,
            ss_size: 0,
        };
        libc::sigaltstack(&ss, std::ptr::null_mut());
    }

    // 安装 seccomp 过滤：首次 exec 由 loader 安装并向 tracer 交付 listener；
    // 后续 exec 继承已有过滤器（环境标记 ZD_PROOT_SECCOMP_ACTIVE），不能重复叠第二层。
    let already_active = std::env::var_os("ZD_PROOT_SECCOMP_ACTIVE").is_some();
    let notify_sock = crate::tracer::seccomp::notify_sock_fd();
    if !already_active {
        crate::tracer::seccomp::install(fake_root, notify_sock);
    } else if let Some(sock) = notify_sock {
        unsafe {
            libc::close(sock);
        }
    }

    // 通知 tracer：loader 结束，把 scratch 地址交给 tracer 内部状态，后续系统调用按 guest 翻译。
    // SAFETY: loader 在当前线程发起 prctl 握手时无指针参数，scratch_addr 是已映射的普通数值，随后跳转 guest。
    unsafe {
        libc::syscall(libc::SYS_prctl, ZD_LOADER_MAGIC, scratch_addr, 0u64, 0u64, 0u64);
        zd_jump_to_guest(block_addr, jump_entry);
    }
}
