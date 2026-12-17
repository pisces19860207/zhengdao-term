// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 用户态 ELF 加载器（仅 aarch64 Unix/Android 编译）。
//!
//! 背景：Android 10+ W^X 禁止 exec 应用数据目录里的文件；guest rootfs 里的可执行文件不能直接
//! `execve`。tracer 拦截 guest 的 `execve` 后，把它重写成 `execve(当前 zd_proot 自身, --zd-loader ...)`，
//! 本模块在这个可执行（nativeLibraryDir，允许 exec）进程里把 guest 主 ELF + 动态链接器映射进内存、
//! 搭好内核 execve 等价初始栈/auxv，然后跳进 guest 入口。之后 guest 的每个系统调用都由 tracer 翻译。
//!
//! 与 guest 通信的约定：
//! - 本模块 mmap 一块带名字的 scratch（`[anon:zd-proot-scratch]`），tracer 通过 `/proc/<pid>/maps`
//!   找到它，用于写入翻译后的路径与重写后的 argv（每个 tid 一个 64KB 槽位）；
//! - 跳进 guest 前调用 `prctl(ZD_LOADER_MAGIC)`，tracer 据此把该 tid 从「loader 直通」切到「guest 翻译」。

#![allow(clippy::missing_safety_doc)]

use crate::elf::{self, ElfInfo, PF_R, PF_W, PF_X};
use std::ffi::{CStr, OsStr};
use std::os::raw::c_void;
use std::os::unix::ffi::OsStrExt;

/// 与 tracer 约定的 magic prctl option（loader 直通 → guest 翻译）。
pub const ZD_LOADER_MAGIC: u64 = 0x5a44_5072; // "ZDPr"

/// 每个进程一份 named scratch：256 个 tid 槽 × 64KB。
pub const SCRATCH_SLOTS: usize = 256;
pub const SCRATCH_SLOT_SIZE: usize = 64 * 1024;
pub const SCRATCH_SIZE: usize = SCRATCH_SLOTS * SCRATCH_SLOT_SIZE;
pub const SCRATCH_NAME: &[u8] = b"zd-proot-scratch\0";

const PR_SET_VMA: libc::c_int = 0x53564d41;
const PR_SET_VMA_ANON_NAME: libc::c_ulong = 0;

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

fn align_up(v: u64, a: u64) -> u64 {
    (v + a - 1) & !(a - 1)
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

/// 分配、命名并校验 scratch。tracer 依赖 `/proc/self/maps` 里的名字定位这块内存；
/// 若 mmap / prctl / maps 校验任一失败，直接返回错误由 loader 明确退出，避免带着
/// “看似启动成功但所有路径翻译失效”的半初始化状态继续跑。
fn create_scratch() -> Result<u64, String> {
    let p = mmap_anon(SCRATCH_SIZE, libc::PROT_READ | libc::PROT_WRITE)
        .map_err(|e| format!("create scratch: {e}"))?;
    let r = unsafe {
        libc::prctl(
            PR_SET_VMA,
            PR_SET_VMA_ANON_NAME as libc::c_ulong,
            p as libc::c_ulong,
            SCRATCH_SIZE as libc::c_ulong,
            SCRATCH_NAME.as_ptr() as libc::c_ulong,
        )
    };
    if r != 0 {
        let err = std::io::Error::last_os_error();
        unsafe {
            libc::munmap(p, SCRATCH_SIZE);
        }
        return Err(format!(
            "create scratch: prctl(PR_SET_VMA_ANON_NAME) failed: {err}"
        ));
    }
    let addr = p as u64;
    let maps = std::fs::read_to_string("/proc/self/maps")
        .map_err(|e| format!("create scratch: read /proc/self/maps failed: {e}"))?;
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
            .map(|v| v.saturating_sub(addr) >= SCRATCH_SIZE as u64)
            .unwrap_or(false);
        start_ok && end_ok && rest.contains("zd-proot-scratch")
    });
    if !visible {
        unsafe {
            libc::munmap(p, SCRATCH_SIZE);
        }
        return Err(format!(
            "create scratch: named mapping not visible in /proc/self/maps at {addr:#x}"
        ));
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
fn load_elf(image: &[u8], info: &ElfInfo, page: u64, reserve_null: bool) -> Result<Loaded, String> {
    let min_vaddr = info
        .loads
        .iter()
        .map(|s| align_down(s.vaddr, page))
        .min()
        .unwrap_or(0);
    let max_vaddr = info
        .loads
        .iter()
        .map(|s| align_up(s.vaddr.saturating_add(s.memsz), page))
        .max()
        .unwrap_or(page);
    let span = (max_vaddr - min_vaddr).max(page);

    let base_bias: u64 = if info.is_dyn {
        if reserve_null {
            let p = mmap_anon(span as usize, libc::PROT_NONE)?;
            (p as u64).wrapping_sub(min_vaddr)
        } else {
            0
        }
    } else {
        0
    };

    // 先统一以 RW 映射并拷入文件内容，再按段 mprotect（PT_LOAD 通常页对齐、互不重叠）。
    let mut perms: Vec<(u64, usize, i32)> = Vec::new();
    for seg in &info.loads {
        if seg.memsz == 0 {
            continue;
        }
        let seg_start = align_down(base_bias + seg.vaddr, page);
        let seg_end = align_up(base_bias + seg.vaddr + seg.memsz, page);
        let len = (seg_end - seg_start) as usize;
        let p = unsafe {
            libc::mmap(
                seg_start as *mut c_void,
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED,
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
        if seg.filesz > 0 {
            let src_start = seg.offset as usize;
            let src_end = src_start
                .checked_add(seg.filesz as usize)
                .filter(|e| *e <= image.len())
                .ok_or_else(|| "ELF segment out of file".to_string())?;
            unsafe {
                std::ptr::copy_nonoverlapping(
                    image.as_ptr().add(src_start),
                    (base_bias + seg.vaddr) as *mut u8,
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

    let phdr = base_bias + info.phdr_vaddr_in_file.unwrap_or(0);
    Ok(Loaded {
        base_bias,
        entry: base_bias + info.entry,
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
            if !bytes.is_empty() {
                let mut v = bytes.to_vec();
                v.push(0);
                env.push(v);
            }
            p = p.add(1);
        }
    }
    env
}

fn random_bytes() -> [u8; 16] {
    let mut buf = [0u8; 16];
    let n = unsafe { libc::getrandom(buf.as_mut_ptr() as *mut c_void, buf.len(), 0) };
    if n != 16 {
        // 兜底：至少别全 0
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678_9abc_def0);
        buf[..8].copy_from_slice(&t.to_le_bytes());
        buf[8..].copy_from_slice(&(t.rotate_left(29)).to_le_bytes());
    }
    buf
}

struct StackBuilder {
    cursor: u64,
}

impl StackBuilder {
    fn alloc_bytes(&mut self, data: &[u8], align: u64) -> u64 {
        let len = data.len() as u64;
        self.cursor = align_down(self.cursor.saturating_sub(len), align.max(1));
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), self.cursor as *mut u8, data.len());
        }
        self.cursor
    }

    fn alloc_cstr(&mut self, s: &[u8]) -> u64 {
        let mut v = s.to_vec();
        v.push(0);
        self.alloc_bytes(&v, 1)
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
    dbg(&format!(
        "loader guest_exe={} guest_argv={:?}",
        String::from_utf8_lossy(guest_exe_path),
        guest_argv
            .iter()
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect::<Vec<_>>()
    ));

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
    let _scratch_addr = create_scratch()?;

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
    let mut sb = StackBuilder {
        cursor: stack_ptr as u64 + stack_size as u64,
    };

    // 字符串区
    let mut argv_ptrs = Vec::with_capacity(guest_argv.len());
    for a in guest_argv {
        argv_ptrs.push(sb.alloc_cstr(a));
    }
    let envs = copy_environ();
    let mut envp_ptrs = Vec::with_capacity(envs.len());
    for e in &envs {
        let p = sb.alloc_bytes(e, 1);
        envp_ptrs.push(p);
    }
    let execfn_ptr = sb.alloc_cstr(guest_exe_path);
    let platform_ptr = sb.alloc_cstr(b"aarch64");
    let random_ptr = sb.alloc_bytes(&random_bytes(), 16);

    let host_auxv = read_host_auxv();
    let hwcap = host_auxv_get(&host_auxv, 16, 0);
    let hwcap2 = host_auxv_get(&host_auxv, 26, 0);
    let clktck = host_auxv_get(&host_auxv, 17, 100);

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

    let mut auxv: Vec<(u64, u64)> = vec![
        (3, main_loaded.phdr),                            // AT_PHDR
        (4, main_info.phentsize as u64),                  // AT_PHENT
        (5, main_info.phnum as u64),                      // AT_PHNUM
        (6, page),                                        // AT_PAGESZ
        (7, interp_base),                                 // AT_BASE
        (8, 0),                                           // AT_FLAGS
        (9, main_loaded.entry),                           // AT_ENTRY
        (11, uid),                                        // AT_UID
        (12, euid),                                       // AT_EUID
        (13, gid),                                        // AT_GID
        (14, egid),                                       // AT_EGID
        (15, platform_ptr),                               // AT_PLATFORM
        (16, hwcap),                                      // AT_HWCAP
        (17, clktck),                                     // AT_CLKTCK
        (23, 0),                                          // AT_SECURE
        (25, random_ptr),                                 // AT_RANDOM
        (26, hwcap2),                                     // AT_HWCAP2
        (31, execfn_ptr),                                 // AT_EXECFN
    ];
    auxv.push((0, 0));

    // 主栈块：argc, argv[], NULL, envp[], NULL, auxv[]
    let total_u64 = 1 + argv_ptrs.len() + 1 + envp_ptrs.len() + 1 + auxv.len() * 2;
    let block_addr = align_down(sb.cursor - (total_u64 as u64) * 8, 16);
    let mut p = block_addr as *mut u64;
    unsafe {
        *p = argv_ptrs.len() as u64;
        p = p.add(1);
        for &a in &argv_ptrs {
            *p = a;
            p = p.add(1);
        }
        *p = 0;
        p = p.add(1);
        for &e in &envp_ptrs {
            *p = e;
            p = p.add(1);
        }
        *p = 0;
        p = p.add(1);
        for &(k, v) in &auxv {
            *p = k;
            p = p.add(1);
            *p = v;
            p = p.add(1);
        }
    }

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

    // 通知 tracer：loader 结束，后续系统调用按 guest 翻译
    unsafe {
        libc::syscall(libc::SYS_prctl, ZD_LOADER_MAGIC, 0u64, 0u64, 0u64, 0u64);
        zd_jump_to_guest(block_addr, jump_entry);
    }
}
