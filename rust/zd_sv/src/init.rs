// 证道终端第一方原型 · zd_sv M5 init（构造器：env 解析、binds、信号、filter 安装）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:10134-10310（zdsv_init，__attribute__((constructor))）。
// 逐分支等价迁移；初始化失败一律 exit_group(127)（fail-closed，与 C _exit(127) 一致）。
// 纯 Rust 构建经 .init_array 静态登记构造器；libc 函数（getenv/realpath/getauxval）
// 由动态链接器在装载期从平台 libc 解析（不编译任何 C 对象）。

use crate::abi;
use crate::exec;
use crate::exec_abi as e;
use crate::filter;
use crate::identity;
use crate::m5abi as m;
use crate::state;
use crate::sys;
use crate::util;
use crate::vseat;
use core::sync::atomic::Ordering;

// 平台 libc FFI（仅环境查询/路径规范化；进程生命周期内由动态链接器解析）。
extern "C" {
    fn getenv(name: *const u8) -> *mut u8;
    fn unsetenv(name: *const u8) -> i32;
    fn realpath(path: *const u8, resolved: *mut u8) -> *mut u8;
    fn getauxval(t: u64) -> u64;
}

/// libc getenv（pure.rs 的 vseat glue 用；与 C glue zd_c_vseat_getenv 同语义）。
// SAFETY: name 必须为 NUL 结尾 C 串（调用方契约与 C glue 一致）；返回值为
// libc environ 内指针，进程生命周期有效。
#[cfg(all(feature = "pure", target_os = "android"))]
pub unsafe extern "C" fn init_libc_getenv(name: *const u8) -> *const u8 {
    getenv(name)
}

/// libc unsetenv（pure.rs 的 vseat glue 用）。
// SAFETY: name 必须为 NUL 结尾 C 串；unsetenv 只修改本进程 environ 副本。
#[cfg(all(feature = "pure", target_os = "android"))]
pub unsafe extern "C" fn init_libc_unsetenv(name: *const u8) -> i32 {
    unsetenv(name)
}

/// 返回 libc environ 内 C 串指针（进程生命周期有效；调用方经 cstr_bytes_static 读取）。
fn env_z_ptr(name: &[u8]) -> Option<usize> {
    // SAFETY: name 为 NUL 结尾字面量；getenv 为线程安全只读查询。
    unsafe {
        let p = getenv(name.as_ptr());
        if p.is_null() {
            None
        } else {
            Some(p as usize)
        }
    }
}

fn env_is_one(v: Option<&[u8]>) -> bool {
    match v {
        Some(s) => s.len() == 1 && s[0] == b'1',
        None => false,
    }
}

/// realpath 到 2048 输出缓冲（无堆分配；成功返回 true）。
fn canon(path: &[u8], out: &mut [u8; 2048]) -> bool {
    // SAFETY: 输入为 NUL 结尾缓冲；realpath 写入调用方提供的缓冲。
    if path.len() >= 2048 {
        return false;
    }
    let mut zpath = [0u8; 2048];
    zpath[..path.len()].copy_from_slice(path);
    // SAFETY: zpath 为 NUL 结尾栈缓冲；out 为调用方 2048 字节缓冲（realpath 契约）。
    unsafe {
        let r = realpath(zpath.as_ptr(), out.as_mut_ptr());
        !r.is_null()
    }
}

/// C `zdsv_init`（zd_sv.c:10135）。
// SAFETY: 由动态链接器 .init_array 调用（装载期单线程）；裸指针目标均为本 crate
// 静态或内核 ABI 契约（auxv），与 C __attribute__((constructor)) 等价。
pub unsafe extern "C" fn zdsv_init() {
    let root_ptr = match env_z_ptr(b"ZD_SV_ROOT\0") {
        Some(p) => p,
        None => return,
    };
    let root = sys::cstr_bytes_static(root_ptr);
    if root.is_empty() {
        return;
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        // The seccomp trap table and syscall translation are only validated on
        // aarch64; refuse to initialize on other architectures.
        sys::abort();
    }
    #[cfg(target_arch = "aarch64")]
    {
        {
            let st = env_z_ptr(b"ZD_SV_STATS\0").map(|p| sys::cstr_bytes_static(p));
            if env_is_one(st) {
                state::STATS_ENABLED.store(1, Ordering::Relaxed);
                state::STATS_PID.store(sys::zgetpid(), Ordering::Relaxed);
            }
        }
        {
            let fr = env_z_ptr(b"ZD_SV_FAKE_ROOT\0").map(|p| sys::cstr_bytes_static(p));
            if env_is_one(fr) {
                state::FAKE_ROOT.store(1, Ordering::Relaxed);
            }
        }
        {
            // Guest UTS nodename：与 proot 路径同一份规范化口径；缺失/非法时回落
            // "zhengdao"（生产 launch plan 恒设 ZD_GUEST_HOSTNAME=zhengdao）。
            let raw = env_z_ptr(b"ZD_GUEST_HOSTNAME\0").map(|p| sys::cstr_bytes_static(p));
            let host = identity::normalize_guest_hostname(raw);
            state::set_guest_hostname(&host);
        }

        {
            let g = state::G_PAGESZ.get();
            let mut pagesz = getauxval(e::AT_PAGESZ as u64);
            if pagesz == 0 {
                pagesz = 4096;
            }
            (*g) = pagesz;
            (*state::G_HWCAP.get()) = getauxval(e::AT_HWCAP as u64);
            (*state::G_HWCAP2.get()) = getauxval(e::AT_HWCAP2 as u64);
            let mut clktck = getauxval(e::AT_CLKTCK as u64);
            if clktck == 0 {
                clktck = 100;
            }
            (*state::G_CLKTCK.get()) = clktck;
            (*state::G_SYSINFO_EHDR.get()) = getauxval(e::AT_SYSINFO_EHDR as u64);
            (*state::G_UID.get()) = sys::gate6(m::NR_GETUID, 0, 0, 0, 0, 0, 0) as u64;
            (*state::G_EUID.get()) = sys::gate6(m::NR_GETEUID, 0, 0, 0, 0, 0, 0) as u64;
            (*state::G_GID.get()) = sys::gate6(m::NR_GETGID, 0, 0, 0, 0, 0, 0) as u64;
            (*state::G_EGID.get()) = sys::gate6(m::NR_GETEGID, 0, 0, 0, 0, 0, 0) as u64;
            let rnd = getauxval(e::AT_RANDOM as u64) as usize;
            if rnd != 0 {
                // SAFETY: AT_RANDOM 指向内核提供的 16 字节随机数（auxv 契约）。
                let src = core::slice::from_raw_parts(rnd as *const u8, 16);
                sys::random_write(src);
            } else {
                // AT_RANDOM 缺失不得回落固定常量（guest stack canary 熵源会变成可预测值）：
                // 用 getrandom 取 16 字节；失败则 fail-closed abort。
                let mut buf = [0u8; 16];
                let n = sys::gate6(
                    e::NR_GETRANDOM,
                    buf.as_mut_ptr() as i64,
                    buf.len() as i64,
                    0,
                    0,
                    0,
                    0,
                );
                if n != buf.len() as i64 {
                    sys::abort();
                }
                sys::random_write(&buf);
            }
        }

        {
            // SAFETY: g_root_host 为 512 字节静态缓冲；初始化期单线程独占写。
            let rh = core::slice::from_raw_parts_mut(state::G_ROOT_HOST.get() as *mut u8, 512);
            if util::zscpy(rh, root) != 0 {
                sys::abort();
            }
            // Canonicalize the root path so host getcwd() output can be stripped
            // back to a guest-relative cwd.
            let mut real = [0u8; 2048];
            if !canon(root, &mut real) {
                sys::abort();
            }
            let real_v = sys::cstr_bytes_static(real.as_ptr() as usize);
            // SAFETY: 同上。
            let rh = core::slice::from_raw_parts_mut(state::G_ROOT_HOST.get() as *mut u8, 512);
            if real_v.len() >= 512 || util::zscpy(rh, real_v) != 0 {
                sys::abort();
            }
        }
        {
            let rh = (*state::G_ROOT_HOST.get());
            let host = util::zslen_slice(&rh);
            let rfd = sys::gate6(
                m::NR_OPENAT,
                abi::AT_FDCWD as i64,
                host.as_ptr() as i64,
                (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC) as i64,
                0,
                0,
                0,
            ) as i32;
            if rfd < 0 {
                sys::abort();
            }
            let claimed = state::zclaim_internal_fd_raw(rfd);
            if claimed < 0 {
                sys::abort();
            }
            (*state::G_ROOTFD.get()) = claimed;
        }
        {
            // getcwd / fchdir 锚定与逻辑 guest cwd 初始化。
            let mut hc = [0u8; 2048];
            let gr = sys::gate6(
                m::NR_GETCWD,
                hc.as_mut_ptr() as i64,
                hc.len() as i64,
                0,
                0,
                0,
                0,
            );
            let mut in_root = false;
            if gr >= 0 {
                let h = util::content(&hc);
                let rhb = (*state::G_ROOT_HOST.get());
                let rl = util::content(&rhb).len();
                let cl = h.len();
                in_root = rl > 0
                    && cl >= rl
                    && (cl == rl || h[rl] == b'/')
                    && h[..rl] == rhb[..rl];
                if in_root && cl > rl {
                    // SAFETY: g_guest_cwd 为 2048 字节静态缓冲；初始化期单线程写。
                    let cwd = core::slice::from_raw_parts_mut(state::G_GUEST_CWD.get() as *mut u8, 2048);
                    let _ = util::zscpy(cwd, &h[rl..]);
                }
            }
            if !in_root {
                let rootfd = *state::G_ROOTFD.get();
                let _ = sys::gate6(m::NR_FCHDIR, rootfd as i64, 0, 0, 0, 0, 0);
                // SAFETY: 同上。
                let cwd = core::slice::from_raw_parts_mut(state::G_GUEST_CWD.get() as *mut u8, 2048);
                let _ = util::zscpy(cwd, b"/");
            }
        }

        {
            let binds_ptr = env_z_ptr(b"ZD_SV_BINDS\0");
            if let Some(bp) = binds_ptr {
                let b = sys::cstr_bytes_static(bp);
                if !b.is_empty() {
                    if init_binds(b) != 0 {
                        sys::abort();
                    }
                }
            }
        }

        {
            // If the guest ELF was launched directly with LD_PRELOAD, seed
            // /proc/self/exe from the host ELF path only when it maps inside
            // the guest rootfs/binds (fail closed otherwise).
            let mut hx = [0u8; 2048];
            let xn = sys::gate6(
                m::NR_READLINKAT,
                abi::AT_FDCWD as i64,
                b"/proc/self/exe\0".as_ptr() as i64,
                hx.as_mut_ptr() as i64,
                (hx.len() - 1) as i64,
                0,
                0,
            );
            if xn > 0 && xn < (hx.len() - 1) as i64 {
                let mut gx = [0u8; 2048];
                if resolve_seed_exe(&hx[..xn as usize], &mut gx) {
                    // SAFETY: g_guest_exe 为 2048 字节静态缓冲；初始化期单线程写。
                    let exe = core::slice::from_raw_parts_mut(state::G_GUEST_EXE.get() as *mut u8, 2048);
                    let _ = util::zscpy(exe, util::content(&gx));
                }
            }
        }

        {
            // Clear SIGSYS from the initial mask so the trap is deliverable.
            let mut initmask: u64 = 0;
            let mr = sys::gate6(
                m::NR_RT_SIGPROCMASK,
                0,
                0,
                &mut initmask as *mut u64 as i64,
                m::SIZEOF_ULONG as i64,
                0,
                0,
            );
            if mr == 0 {
                let actual = initmask & !(1u64 << ((m::SIGSYS - 1) as u32));
                let _ = sys::gate6(
                    m::NR_RT_SIGPROCMASK,
                    m::SIG_SETMASK as i64,
                    &actual as *const u64 as i64,
                    0,
                    m::SIZEOF_ULONG as i64,
                    0,
                    0,
                );
            }
        }

        // Capture the initial host mapping baseline; refreshed before the
        // first guest exec.
        exec::snapshot_base_maps();

        vseat::init();

        {
            // struct sigaction 等价物：kernel rt_sigaction（aarch64 无需 restorer）。
            let ksa = abi::Ksigaction {
                handler: sys::addr_sigsys_handler() as usize,
                flags: (m::SA_SIGINFO | m::SA_RESTART | m::SA_NODEFER) as usize,
                restorer: 0,
                mask: 0, // sigemptyset
            };
            if sys::gate6(
                m::NR_RT_SIGACTION,
                m::SIGSYS as i64,
                &ksa as *const abi::Ksigaction as i64,
                0,
                m::SIZEOF_ULONG as i64,
                0,
                0,
            ) != 0
            {
                sys::abort();
            }
        }
        if filter::install_filter() != 0 {
            sys::abort();
        }
    }
}

/// ZD_SV_BINDS 解析（zd_sv.c:10215-10265）。返回 0 成功；非 0 → exit(127)。
// SAFETY: 仅在 zdsv_init（装载期单线程）内调用；裸指针目标均为本 crate 静态。
unsafe fn init_binds(binds: &[u8]) -> i32 {
    let mut buf = [0u8; 1024];
    if binds.len() >= 1024 || util::zscpy(&mut buf, binds) != 0 {
        return -1;
    }
    let mut pos = 0usize;
    loop {
        let nb = *state::G_NBINDS.get() as usize;
        if nb >= 16 {
            return -1;
        }
        // 以 buf[pos..] 找逗号分段（C 指针写法等价）。
        let mut comma = pos;
        while comma < buf.len() && buf[comma] != 0 && buf[comma] != b',' {
            comma += 1;
        }
        let has_comma = comma < buf.len() && buf[comma] == b',';
        let seg_end = comma;
        if has_comma {
            buf[comma] = 0;
        }
        // 找 '=' 分 guest/host（先拷贝分段，避免与 NUL 改写互相借用）。
        let mut eq = pos;
        while eq < seg_end && buf[eq] != 0 && buf[eq] != b'=' {
            eq += 1;
        }
        let mut guest_buf = [0u8; 1024];
        let seg_len = eq.min(seg_end) - pos;
        if seg_len >= 1024 {
            return -1;
        }
        guest_buf[..seg_len].copy_from_slice(&buf[pos..pos + seg_len]);
        let guest = &guest_buf[..seg_len];
        let mut host_buf = [0u8; 2048];
        let mut host: &[u8] = &[];
        if eq < seg_end && buf[eq] == b'=' {
            let hs = eq + 1;
            // host 以段内 NUL 或段尾为界（has_comma 时段尾已置 0）。
            let mut e = hs;
            while e < buf.len() && buf[e] != 0 {
                e += 1;
            }
            let hl = e - hs;
            if hl >= 2048 {
                return -1;
            }
            host_buf[..hl].copy_from_slice(&buf[hs..e]);
            host = &host_buf[..hl];
        }
        if guest.is_empty() || host.is_empty() || guest[0] != b'/' {
            return -1;
        }
        // 去掉 guest 尾部斜杠（保留根 "/"）。
        let mut gl = guest.len();
        while gl > 1 && guest[gl - 1] == b'/' {
            gl -= 1;
        }
        let guest_v = &guest[..gl];
        // realpath(host)。长度上限在打开 fd 之前校验，避免失败分支泄漏内部 fd。
        if host.len() >= 2048 || guest_v.len() >= 128 {
            return -1;
        }
        let mut real = [0u8; 2048];
        // SAFETY: realpath 输入为 NUL 结尾缓冲。
        if !canon(host, &mut real) {
            return -1;
        }
        let real = sys::cstr_bytes_static(real.as_ptr() as usize);
        if real.len() >= 512 {
            return -1;
        }
        // Reject ambiguous bind configurations.
        let rhb = (*state::G_ROOT_HOST.get());
        let root_host_v = util::zslen_slice(&rhb);
        if real == root_host_v {
            return -1;
        }
        for bi in 0..nb {
            // SAFETY: bi < g_nbinds <= 16；bind 数组静态。
            let ent = &(*state::G_BINDS.get())[bi];
            if guest_v == util::zslen_slice(&ent.guest) || real == util::zslen_slice(&ent.host) {
                return -1;
            }
        }
        let fd = sys::gate6(
            m::NR_OPENAT,
            abi::AT_FDCWD as i64,
            real.as_ptr() as i64,
            (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC) as i64,
            0,
            0,
            0,
        ) as i32;
        if fd < 0 {
            return -1;
        }
        let fd = state::zclaim_internal_fd_raw(fd);
        if fd < 0 {
            return -1;
        }
        {
            // SAFETY: 写第 nb 个 bind 槽（nb < 16）；guest_v/real 长度已在上方校验。
            let arr = state::G_BINDS.get();
            let ent = &mut (*arr)[nb];
            ent.guest[..guest_v.len()].copy_from_slice(guest_v);
            ent.guest[guest_v.len()] = 0;
            ent.host[..real.len()].copy_from_slice(&real);
            ent.host[real.len()] = 0;
            ent.fd = fd;
            ent.kind = if guest_v == b"/proc" {
                abi::ZD_BIND_PROC
            } else if guest_v == b"/sys" {
                abi::ZD_BIND_SYS
            } else {
                abi::ZD_BIND_NORMAL
            };
        }
        *state::G_NBINDS.get() = nb as i32 + 1;
        if !has_comma {
            break;
        }
        pos = comma + 1;
        if buf.get(pos).copied().unwrap_or(0) == 0 {
            break;
        }
    }
    0
}

/// /proc/self/exe seeding：host_path_to_guest 成功且以 / 开头才写入。
fn resolve_seed_exe(hx: &[u8], gx: &mut [u8; 2048]) -> bool {
    if crate::resolve::host_path_to_guest(hx, gx) == 0 && gx.first() == Some(&b'/') {
        true
    } else {
        false
    }
}

/// 静态内嵌启动器锚点（M6a）：`rust/zd_sv_launch` 静态链接 `libzd_sv.a` 时引用该符号，
/// 把含 `zdsv_init` 与 `.init_array` 条目的目标文件从归档拉入启动器（构造器在 `main`
/// 之前由动态链接器运行）。返回构造器地址（不调用）。
#[cfg(feature = "embed")]
#[no_mangle]
pub extern "C" fn zd_rs_embed_init_anchor() -> usize {
    zdsv_init as *const () as usize
}

/// 纯 Rust 构建的 .init_array 构造器登记（与 C `__attribute__((constructor))` 等价）。
#[cfg(feature = "pure")]
#[used]
#[link_section = ".init_array"]
// SAFETY: .init_array 条目签名必须为 `fn()`；zdsv_init 为 unsafe extern "C" fn()，
// 动态链接器按 C 构造器契约调用（装载期单线程，无参数）。
static ZDSV_INIT_ENTRY: unsafe extern "C" fn() = zdsv_init;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_is_one_strict() {
        assert!(env_is_one(Some(b"1")));
        assert!(!env_is_one(Some(b"12")));
        assert!(!env_is_one(Some(b"")));
        assert!(!env_is_one(None));
    }
}
