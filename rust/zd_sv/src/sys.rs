// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::sys` —— M3 resolve 桥的**唯一 unsafe 边界**（FFI / 引擎宿主态薄封装）。
//!
//! 设计（见 docs/ZD-VSEAT-RUSTIFY-PHASE3-20261231.md §3）：
//! - 本文件只做两件事：
//!   1. 把 C 引擎（`zd_sv.c` 的 `zd_c_*` glue：`gate6`、宿主全局态只读/受限写、
//!      内部 fd/seat 判定、`zdsv_user_write`）封成**安全 Rust API**；
//!   2. 把 `resolve.rs` 的安全实现按 C oracle 签名导出为 `zd_rs_*`（`#[no_mangle]`）。
//! - `resolve.rs` 业务逻辑不含任何 `unsafe`；全部指针解引用/切片构造都收敛在本文件，
//!   每处带 `// SAFETY:` 不变式。本文件已登记在 `tools/check-unsafe.py` 与
//!   `docs/UNSAFE-AUDIT.md`。
//! - 所有 C 入口先做 ABI 自检（`abi_ok`）：C↔Rust 共享常量/布局任一失配即 fail-closed
//!   返回 `-EIO`，不带着错位布局继续解析路径。

use crate::abi;
use crate::abi::BindEnt;
use crate::resolve;

// ---------------------------------------------------------------------------
// C glue（实现见 tools/zd-sv/zd_sv.c 的 `#ifdef ZD_RESOLVE_RUST` 桥接段；
// 原型见 tools/zd-sv/zd_resolve_bridge.h）
// ---------------------------------------------------------------------------
extern "C" {
    fn zd_c_gate6(nr: i64, a0: i64, a1: i64, a2: i64, a3: i64, a4: i64, a5: i64) -> i64;
    fn zd_c_abort() -> !;
    fn zd_c_stat_inc(which: i32);
    fn zd_c_abi_const(idx: i32) -> i64;
    fn zd_c_nbinds() -> i32;
    fn zd_c_binds_ptr() -> *const BindEnt;
    fn zd_c_ensure_bindfd(idx: i32);
    fn zd_c_rootfd() -> i32;
    fn zd_c_ensure_rootfd();
    fn zd_c_root_host_ptr() -> *const u8;
    fn zd_c_guest_cwd_ptr() -> *const u8;
    fn zd_c_guest_exe_ptr() -> *const u8;
    fn zd_c_exec_exe_host_ptr() -> *mut u8;
    fn zd_c_exec_exe_guest_ptr() -> *mut u8;
    fn zd_c_is_internal_fd(fd: i32) -> i32;
    fn zd_c_zfd_alive(fd: i32) -> i32;
    fn zd_c_vseat_fd_is_seat(fd: i32) -> i32;
    fn zd_c_vseat_configured() -> i32;
    fn zd_c_vseat_active_ok() -> i32;
    fn zd_c_zgetpid() -> i32;
    fn zd_c_zgettid() -> i32;
    fn zd_c_user_write(udst: *mut u8, src: *const u8, len: usize) -> i32;
}

/// `zd_sv.c` `g_stats` 计数器编号（`zd_c_stat_inc`）。
pub const STAT_RESOLVE_CALLS: i32 = 0;
pub const STAT_RESOLVE_STEPS: i32 = 1;
pub const STAT_SYMLINKS: i32 = 2;
pub const STAT_FD_LOOKUPS: i32 = 3;
pub const STAT_POLICY_CHECKS: i32 = 4;

// ---------------------------------------------------------------------------
// 原始指针 -> 切片（仅本文件使用）
// ---------------------------------------------------------------------------

// SAFETY: 调用方保证 p 为 NULL 或指向一段以 NUL 结尾且本次调用期间有效可读的字节串；
// 只读扫描到首个 NUL，不越过终止符。
unsafe fn cstr_opt<'a>(p: *const u8) -> Option<&'a [u8]> {
    if p.is_null() {
        return None;
    }
    let mut n = 0usize;
    while *p.add(n) != 0 {
        n += 1;
    }
    Some(core::slice::from_raw_parts(p, n))
}

// SAFETY: 同 cstr_opt；NULL 视为空串（C 侧判空分支在调用方等价处理）。
unsafe fn cstr<'a>(p: *const u8) -> &'a [u8] {
    match cstr_opt(p) {
        Some(s) => s,
        None => &[],
    }
}

// SAFETY: p 为 NULL 视为 0 长缓冲；否则调用方保证 [p, p+cap) 在本次调用期间可写且不别名。
unsafe fn slice_mut<'a>(p: *mut u8, cap: usize) -> &'a mut [u8] {
    if p.is_null() || cap == 0 {
        &mut []
    } else {
        core::slice::from_raw_parts_mut(p, cap)
    }
}

// SAFETY: p 为 NULL 或指向本次调用期间有效可写的 i32（C 调用方栈上变量）。
unsafe fn opt_mut<'a>(p: *mut i32) -> Option<&'a mut i32> {
    if p.is_null() {
        None
    } else {
        Some(&mut *p)
    }
}

// ---------------------------------------------------------------------------
// 安全封装：引擎宿主态
// ---------------------------------------------------------------------------

/// C `gate6`（引擎私有 raw syscall 门；绕过 libc、不递归触发 trap）。
pub fn gate6(nr: i64, a0: i64, a1: i64, a2: i64, a3: i64, a4: i64, a5: i64) -> i64 {
    // SAFETY: 纯整数寄存器传参；syscall 号与参数由调用方按内核 ABI 构造（resolve.rs 内
    // 只对 fd/文件名缓冲/端点传参），与 C oracle 的 gate6 调用逐项一致。
    unsafe { zd_c_gate6(nr, a0, a1, a2, a3, a4, a5) }
}

/// M5 dispatch：C `gate5`（zd_sv.c:934）。
pub fn gate5(nr: i64, a0: i64, a1: i64, a2: i64, a3: i64) -> i64 {
    gate6(nr, a0, a1, a2, a3, 0, 0)
}

/// 统计计数自增（`g_stats_enabled` 关闭时为空操作，与 C 一致）。
pub fn stat_inc(which: i32) {
    // SAFETY: 无指针参数；which 取自本模块 STAT_* 常量。
    unsafe { zd_c_stat_inc(which) }
}

/// fail-closed 终止（no_std panic handler 用）。
pub fn abort() -> ! {
    // SAFETY: zd_c_abort 以 exit_group(127) 终止进程，不返回。
    unsafe { zd_c_abort() }
}

pub fn bind_count() -> usize {
    // SAFETY: 无参数查询引擎全局 g_nbinds。
    let n = unsafe { zd_c_nbinds() };
    if n <= 0 {
        0
    } else if (n as usize) > abi::ZD_MAX_BINDS {
        abi::ZD_MAX_BINDS
    } else {
        n as usize
    }
}

// SAFETY: idx < bind_count() <= ZD_MAX_BINDS；g_binds 为引擎静态数组，返回引用在
// 进程生命周期内有效；guest/host 字段在 bind 初始化后不再改写（fd 由 ensure_bindfd 更新）。
unsafe fn bind_ent(idx: usize) -> &'static BindEnt {
    &*zd_c_binds_ptr().add(idx)
}

pub fn bind_guest(idx: usize) -> &'static [u8] {
    if idx >= bind_count() {
        return b"";
    }
    // SAFETY: idx 已按 bind_count 界定。
    unsafe { bind_ent(idx).guest_str() }
}

pub fn bind_host(idx: usize) -> &'static [u8] {
    if idx >= bind_count() {
        return b"";
    }
    // SAFETY: idx 已按 bind_count 界定。
    unsafe { bind_ent(idx).host_str() }
}

pub fn bind_fd(idx: usize) -> i32 {
    if idx >= bind_count() {
        return -1;
    }
    // SAFETY: idx 已按 bind_count 界定；i32 读取无别名写。
    unsafe { bind_ent(idx).fd }
}

pub fn bind_kind(idx: usize) -> i32 {
    if idx >= bind_count() {
        return abi::ZD_BIND_NORMAL;
    }
    // SAFETY: idx 已按 bind_count 界定。
    unsafe { bind_ent(idx).kind }
}

/// C `ensure_bindfd(&g_binds[idx])`：fd 失效时重开内部目录 fd（必要时改动 fd）。
pub fn ensure_bindfd(idx: usize) {
    if idx < bind_count() {
        // SAFETY: idx < g_nbinds；C 侧在引擎锁/陷阱上下文中更新 g_binds[idx].fd，
        // 与 C oracle 的 ensure_bindfd 调用点一致。
        unsafe { zd_c_ensure_bindfd(idx as i32) }
    }
}

pub fn rootfd() -> i32 {
    // SAFETY: 读取引擎全局 g_rootfd。
    unsafe { zd_c_rootfd() }
}

pub fn ensure_rootfd() {
    // SAFETY: C ensure_rootfd() 仅在 g_rootfd 失效时经 gate6 重开并领取内部 fd。
    unsafe { zd_c_ensure_rootfd() }
}

// SAFETY: C 侧返回静态 `char[cap]` 首地址（cap 为该全局数组字节数），以 NUL 结尾，
// 写操作只发生在启动/配置期（单线程），resolve 期间只读。
unsafe fn static_cstr(p: *const u8, cap: usize) -> &'static [u8] {
    let mut n = 0usize;
    while n < cap && *p.add(n) != 0 {
        n += 1;
    }
    core::slice::from_raw_parts(p, n)
}

pub fn root_host() -> &'static [u8] {
    // SAFETY: g_root_host 为引擎静态 char[512]。
    unsafe { static_cstr(zd_c_root_host_ptr(), 512) }
}

pub fn guest_cwd() -> &'static [u8] {
    // SAFETY: g_guest_cwd 为引擎静态 char[2048]，NUL 结尾。
    unsafe { static_cstr(zd_c_guest_cwd_ptr(), abi::ZD_MAX_PATH) }
}

pub fn guest_exe() -> &'static [u8] {
    // SAFETY: g_guest_exe 为引擎静态 char[2048]，NUL 结尾。
    unsafe { static_cstr(zd_c_guest_exe_ptr(), abi::ZD_MAX_PATH) }
}

pub fn is_internal_fd(fd: i32) -> bool {
    // SAFETY: C is_internal_fd 只读内部 fd 集合（root/seat/binds）。
    unsafe { zd_c_is_internal_fd(fd) != 0 }
}

pub fn zfd_alive(fd: i32) -> bool {
    // SAFETY: C zfd_alive 经 gate6(fcntl F_GETFD) 探测 fd。
    unsafe { zd_c_zfd_alive(fd) != 0 }
}

pub fn vseat_fd_is_seat(fd: i32) -> bool {
    // SAFETY: C vseat_fd_is_seat 只读 g_vseat 状态并 fstat fd。
    unsafe { zd_c_vseat_fd_is_seat(fd) != 0 }
}

pub fn vseat_configured() -> bool {
    // SAFETY: 读取 g_vseat.configured。
    unsafe { zd_c_vseat_configured() != 0 }
}

pub fn vseat_active_ok() -> bool {
    // SAFETY: 读取 g_vseat.active && !g_vseat.failed。
    unsafe { zd_c_vseat_active_ok() != 0 }
}

pub fn zgetpid() -> i32 {
    // SAFETY: C zgetpid 经 gate6(getpid) 取号。
    unsafe { zd_c_zgetpid() }
}

pub fn zgettid() -> i32 {
    // SAFETY: C zgettid 经 gate6(gettid) 取号。
    unsafe { zd_c_zgettid() }
}

/// C `zdsv_user_write(ubuf, src, len) == 0`：经 `process_vm_writev` 向 guest 缓冲写入，
/// 避免在 SIGSYS 上下文直接解引用不可信 guest 指针。
pub fn user_write(guest_addr: usize, src: &[u8]) -> i32 {
    if src.is_empty() {
        return 0;
    }
    // SAFETY: guest_addr 为 guest 传入的用户态地址，本函数只把它作为 process_vm_writev
    // 的远端 iovec 基址交内核校验（不直接解引用）；src 为本进程有效切片。
    unsafe { zd_c_user_write(guest_addr as *mut u8, src.as_ptr(), src.len()) }
}

/// 引擎全局可写缓冲（`g_exec_exe_host` / `g_exec_exe_guest`）的安全句柄。
/// 仅 `capture_exec_guest_path` 在 exec 串行化路径上写入。
pub struct GlobalBuf {
    ptr: *mut u8,
    cap: usize,
}

impl GlobalBuf {
    pub fn capacity(&self) -> usize {
        self.cap
    }
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: 指针来自引擎静态 char[2048]，进程生命周期有效；只读到首个 NUL。
        unsafe { cstr(self.ptr) }
    }
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: 指针来自引擎静态 char[2048]；&mut self 保证本次可变借用独占。
        unsafe { core::slice::from_raw_parts_mut(self.ptr, self.cap) }
    }
}

impl core::ops::Deref for GlobalBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: 同 as_mut_slice；&self 下只读全容量缓冲。
        unsafe { core::slice::from_raw_parts(self.ptr, self.cap) }
    }
}
impl core::ops::DerefMut for GlobalBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.as_mut_slice()
    }
}

pub fn exec_exe_host() -> GlobalBuf {
    // SAFETY: 返回引擎静态 g_exec_exe_host（char[2048]）句柄。
    GlobalBuf {
        ptr: unsafe { zd_c_exec_exe_host_ptr() },
        cap: abi::ZD_MAX_PATH,
    }
}

pub fn exec_exe_guest() -> GlobalBuf {
    // SAFETY: 返回引擎静态 g_exec_exe_guest（char[2048]）句柄。
    GlobalBuf {
        ptr: unsafe { zd_c_exec_exe_guest_ptr() },
        cap: abi::ZD_MAX_PATH,
    }
}

// ---------------------------------------------------------------------------
// C↔Rust ABI 自检（常量 + 布局）
// ---------------------------------------------------------------------------
use core::sync::atomic::{AtomicI32, Ordering};

static ABI_STATE: AtomicI32 = AtomicI32::new(0);

pub fn abi_ok() -> bool {
    let s = ABI_STATE.load(Ordering::Relaxed);
    if s == 1 {
        return true;
    }
    if s == -1 {
        return false;
    }
    let mut ok = true;
    for (i, want) in abi::ABI_EXPECT.iter().enumerate() {
        // SAFETY: 无指针参数；i 在 [0, ABI_EXPECT.len()) 且 C 侧 switch 覆盖同范围。
        let got = unsafe { zd_c_abi_const(i as i32) };
        if got != *want {
            ok = false;
            break;
        }
    }
    ABI_STATE.store(if ok { 1 } else { -1 }, Ordering::Relaxed);
    ok
}

/// 构建/运行标识字符串（`strings libzd_sv.so | grep ZD_RESOLVE_IMPL` 可核验）。
#[no_mangle]
pub static zd_rs_resolve_impl_id: [u8; 32] = *b"ZD_RESOLVE_IMPL=rust-resolve-m3\0";

/// ABI 自检暴露给测试/探针：0 = 全部一致；1 = 存在失配（fail-closed）。
#[no_mangle]
pub extern "C" fn zd_rs_resolve_abi_selfcheck() -> i32 {
    if abi_ok() {
        0
    } else {
        1
    }
}

// ---------------------------------------------------------------------------
// C oracle 签名导出：zd_rs_*
// 每个入口先做 ABI 自检；指针参数按 C 调用方契约转为切片（NULL 按 C 分支语义处理）。
// ---------------------------------------------------------------------------

// SAFETY: 以下每个导出均为 `extern "C"` 薄跳板：指针参数由 C 侧按 zd_resolve_bridge.h
// 原型传入（有效缓冲/可空输出指针），本文件负责在跳板内完成全部裸指针解引用并转成
// 安全切片调用 resolve.rs；无跨调用保存的指针。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_resolve_abs_ex(
    path: *const u8,
    follow_final: i32,
    reject_symlinks: i32,
    no_magiclinks: i32,
    no_xdev: i32,
    out_dirfd: *mut i32,
    out_owned: *mut i32,
    out_name: *mut u8,
    out_cap: usize,
    out_ro: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_dirfd.is_null() {
        return -abi::EFAULT;
    }
    let mut dirfd = 0i32;
    let mut name = slice_mut(out_name, out_cap);
    let r = resolve::resolve_abs_ex(
        cstr(path),
        follow_final != 0,
        reject_symlinks != 0,
        no_magiclinks != 0,
        no_xdev != 0,
        &mut dirfd,
        opt_mut(out_owned),
        &mut name,
        opt_mut(out_ro),
    );
    if r == 0 {
        *out_dirfd = dirfd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_resolve_abs(
    path: *const u8,
    follow_final: i32,
    out_dirfd: *mut i32,
    out_owned: *mut i32,
    out_name: *mut u8,
    out_cap: usize,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_dirfd.is_null() {
        return -abi::EFAULT;
    }
    let mut dirfd = 0i32;
    let mut name = slice_mut(out_name, out_cap);
    let r = resolve::resolve_abs(
        cstr(path),
        follow_final != 0,
        &mut dirfd,
        opt_mut(out_owned),
        &mut name,
    );
    if r == 0 {
        *out_dirfd = dirfd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_fd_to_host_path(fd: i32, out: *mut u8, cap: usize) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::fd_to_host_path(fd, slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_fd_proc_path(fd: i32, out: *mut u8, cap: usize) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::fd_proc_path(fd, slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_resolution_proc_path(
    dfd: i32,
    name: *const u8,
    with_name: i32,
    out: *mut u8,
    cap: usize,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::resolution_proc_path(dfd, cstr_opt(name), with_name != 0, slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_open_pinned_final(
    dfd: i32,
    name: *const u8,
    out_fd: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_fd.is_null() {
        return -abi::EFAULT;
    }
    let mut fd = 0i32;
    let r = resolve::open_pinned_final(dfd, cstr(name), &mut fd);
    if r == 0 {
        *out_fd = fd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_open_final_atomic(
    dfd: i32,
    name: *const u8,
    flags: i32,
    mode: u64,
    follow: i32,
    retry: *mut i32,
) -> i64 {
    if !abi_ok() {
        return -abi::EIO as i64;
    }
    if retry.is_null() {
        return -abi::EFAULT as i64;
    }
    let mut r = 0i32;
    let v = resolve::open_final_atomic(dfd, cstr(name), flags, mode, follow != 0, &mut r);
    *retry = r;
    v
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_final_is_symlink_at(dfd: i32, name: *const u8) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::final_is_symlink_at(dfd, cstr(name))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_fd_is_memfd(fd: i32) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::fd_is_memfd(fd)
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_host_path_to_guest(
    host: *const u8,
    out: *mut u8,
    cap: usize,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::host_path_to_guest(cstr(host), slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_capture_exec_guest_path(
    fd: i32,
    guest_path: *const u8,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::capture_exec_guest_path(fd, cstr(guest_path))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_fd_to_guest_path(fd: i32, out: *mut u8, cap: usize) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::fd_to_guest_path(fd, slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_comp_is(p: *const u8, n: usize, lit: *const u8) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::proc_comp_is(cstr(p), n, cstr(lit))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_parse_fd_digits(
    s: *const u8,
    n: usize,
    out_fd: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if s.is_null() || out_fd.is_null() || n == 0 {
        return 0;
    }
    // C 侧只在 n <= 10 时读取 s[0..n]（超 10 位前返回 0）。
    if n > 10 {
        return 0;
    }
    let bytes = core::slice::from_raw_parts(s, n);
    let mut fd = 0i32;
    let ok = resolve::proc_parse_fd_digits(bytes, n, &mut fd);
    if ok != 0 {
        *out_fd = fd;
    }
    ok
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_fd_target_to_guest(
    raw: *const u8,
    out: *mut u8,
    cap: usize,
    out_is_path: *mut i32,
    out_deleted: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::proc_fd_target_to_guest(
        cstr(raw),
        slice_mut(out, cap),
        opt_mut(out_is_path),
        opt_mut(out_deleted),
    )
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_fd_guest_path_parse(abs: *const u8, out_fd: *mut i32) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_fd.is_null() {
        return 0;
    }
    let mut fd = 0i32;
    let r = resolve::proc_fd_guest_path_parse(cstr(abs), &mut fd);
    if r != 0 {
        *out_fd = fd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_lex_trim_dots(
    input: *const u8,
    out: *mut u8,
    outsz: usize,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if input.is_null() {
        return -1;
    }
    crate::util::proc_lex_trim_dots(cstr(input), slice_mut(out, outsz))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_fd_readlink_view(
    pvfd: i32,
    ubuf: *mut u8,
    ubufsz: usize,
) -> i64 {
    if !abi_ok() {
        return -abi::EIO as i64;
    }
    resolve::proc_fd_readlink_view(pvfd, ubuf as usize, ubufsz)
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_fd_dir_path_comp_is_magic(
    dirfd: i32,
    comp: *const u8,
    out_fd: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::proc_fd_dir_path_comp_is_magic(dirfd, cstr(comp), opt_mut(out_fd))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）；C 包装层把 bind 指针折算为下标（-1 = NULL）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_fd_dir_comp_is_magic(
    bind_idx: i32,
    dirfd: i32,
    comp: *const u8,
    out_fd: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    let cur_bind = if bind_idx >= 0 && (bind_idx as usize) < bind_count() {
        Some(bind_idx as usize)
    } else {
        None
    };
    resolve::proc_fd_dir_comp_is_magic(cur_bind, dirfd, cstr(comp), opt_mut(out_fd))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_virtual_link_target_at(
    dirfd: i32,
    comp: *const u8,
    out: *mut u8,
    cap: usize,
    out_err: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    let mut err = 0i32;
    let r = resolve::proc_virtual_link_target_at(dirfd, cstr(comp), slice_mut(out, cap), &mut err);
    if !out_err.is_null() {
        *out_err = err;
    }
    if r {
        1
    } else {
        0
    }
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_proc_virtual_readlink_try(
    dirfd: i32,
    comp: *const u8,
    ubuf: *mut u8,
    ubufsz: usize,
    out_ret: *mut i64,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_ret.is_null() {
        return 0;
    }
    let mut ret = 0i64;
    let r = resolve::proc_virtual_readlink_try(dirfd, cstr(comp), ubuf as usize, ubufsz, &mut ret);
    if r != 0 {
        *out_ret = ret;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_cwd_to_guest_base(out: *mut u8, cap: usize) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::cwd_to_guest_base(slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_guest_abs_for_at(
    dirfd: i32,
    path: *const u8,
    out: *mut u8,
    cap: usize,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::guest_abs_for_at(dirfd, cstr_opt(path), slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_resolve_at_ex_flags_xdev(
    dirfd: i32,
    path: *const u8,
    follow_final: i32,
    reject_symlinks: i32,
    no_magiclinks: i32,
    no_xdev: i32,
    out_dirfd: *mut i32,
    out_owned: *mut i32,
    out_name: *mut u8,
    out_cap: usize,
    out_ro: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_dirfd.is_null() {
        return -abi::EFAULT;
    }
    let mut dfd = 0i32;
    let mut name = slice_mut(out_name, out_cap);
    let r = resolve::resolve_at_ex_flags_xdev(
        dirfd,
        cstr_opt(path),
        follow_final != 0,
        reject_symlinks != 0,
        no_magiclinks != 0,
        no_xdev != 0,
        &mut dfd,
        opt_mut(out_owned),
        &mut name,
        opt_mut(out_ro),
    );
    if r == 0 {
        *out_dirfd = dfd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_resolve_at_ex_flags(
    dirfd: i32,
    path: *const u8,
    follow_final: i32,
    reject_symlinks: i32,
    no_magiclinks: i32,
    out_dirfd: *mut i32,
    out_owned: *mut i32,
    out_name: *mut u8,
    out_cap: usize,
    out_ro: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_dirfd.is_null() {
        return -abi::EFAULT;
    }
    let mut dfd = 0i32;
    let mut name = slice_mut(out_name, out_cap);
    let r = resolve::resolve_at_ex_flags(
        dirfd,
        cstr_opt(path),
        follow_final != 0,
        reject_symlinks != 0,
        no_magiclinks != 0,
        &mut dfd,
        opt_mut(out_owned),
        &mut name,
        opt_mut(out_ro),
    );
    if r == 0 {
        *out_dirfd = dfd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_resolve_at_ex(
    dirfd: i32,
    path: *const u8,
    follow_final: i32,
    reject_symlinks: i32,
    out_dirfd: *mut i32,
    out_owned: *mut i32,
    out_name: *mut u8,
    out_cap: usize,
    out_ro: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_dirfd.is_null() {
        return -abi::EFAULT;
    }
    let mut dfd = 0i32;
    let mut name = slice_mut(out_name, out_cap);
    let r = resolve::resolve_at_ex(
        dirfd,
        cstr_opt(path),
        follow_final != 0,
        reject_symlinks != 0,
        &mut dfd,
        opt_mut(out_owned),
        &mut name,
        opt_mut(out_ro),
    );
    if r == 0 {
        *out_dirfd = dfd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_resolve_at(
    dirfd: i32,
    path: *const u8,
    follow_final: i32,
    out_dirfd: *mut i32,
    out_owned: *mut i32,
    out_name: *mut u8,
    out_cap: usize,
    out_ro: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_dirfd.is_null() {
        return -abi::EFAULT;
    }
    let mut dfd = 0i32;
    let mut name = slice_mut(out_name, out_cap);
    let r = resolve::resolve_at(
        dirfd,
        cstr_opt(path),
        follow_final != 0,
        &mut dfd,
        opt_mut(out_owned),
        &mut name,
        opt_mut(out_ro),
    );
    if r == 0 {
        *out_dirfd = dfd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_guest_base_for_dirfd(
    dirfd: i32,
    out: *mut u8,
    cap: usize,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::guest_base_for_dirfd(dirfd, slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_guest_matches_bind(gp: *const u8, bguest: *const u8) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::guest_matches_bind(cstr(gp), cstr(bguest))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_guest_is_under_any_bind(gp: *const u8) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::guest_is_under_any_bind(cstr(gp))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_guest_mount_index(gp: *const u8) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::guest_mount_index(cstr(gp))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_guest_is_bind_root(gp: *const u8) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::guest_is_bind_root(cstr(gp))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_guest_path_from_resolution(
    dfd: i32,
    name: *const u8,
    out: *mut u8,
    cap: usize,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::guest_path_from_resolution(dfd, cstr(name), slice_mut(out, cap))
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_resolve_rooted_ex(
    dirfd: i32,
    in_root: i32,
    path: *const u8,
    follow_final: i32,
    reject_symlinks: i32,
    no_magiclinks: i32,
    out_dirfd: *mut i32,
    out_owned: *mut i32,
    out_name: *mut u8,
    out_cap: usize,
    out_ro: *mut i32,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    if out_dirfd.is_null() {
        return -abi::EFAULT;
    }
    let mut dfd = 0i32;
    let mut name = slice_mut(out_name, out_cap);
    let r = resolve::resolve_rooted_ex(
        dirfd,
        in_root != 0,
        cstr_opt(path),
        follow_final != 0,
        reject_symlinks != 0,
        no_magiclinks != 0,
        &mut dfd,
        opt_mut(out_owned),
        &mut name,
        opt_mut(out_ro),
    );
    if r == 0 {
        *out_dirfd = dfd;
    }
    r
}

// SAFETY: 同 zd_rs_resolve_abs_ex（C 签名跳板）。
// SAFETY: C 侧按 zd_resolve_bridge.h 原型传参；指针/切片与 ABI 自检只在本跳板内完成。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_make_guest_abs(
    base: *const u8,
    rel: *const u8,
    out: *mut u8,
    cap: usize,
) -> i32 {
    if !abi_ok() {
        return -abi::EIO;
    }
    resolve::make_guest_abs(cstr(base), cstr(rel), slice_mut(out, cap))
}


// ===========================================================================
// M4 exec 桥（ZD_EXEC_RUST）：引擎 exec 区宿主态访问 + 低层内存/寄存器薄封装
// ===========================================================================
// 说明：`exec.rs` / `userptr.rs` 不含任何 unsafe；全部 C 全局/裸地址/寄存器访问都
// 收敛在本节（唯一边界 `sys.rs`）。每个入口的 ABI 自检 `exec_abi_ok()` 在对应
// `zd_rs_*` 跳板内完成（44+162 项 C↔Rust 共享常量与布局逐项比对，失配即 -EIO）。

extern "C" {
    fn zd_c_exec_abi_const(idx: i32) -> i64;
    fn zd_c_addr_gate_start() -> u64;
    fn zd_c_addr_gate_end() -> u64;
    fn zd_c_addr_sigsys_handler() -> u64;
    fn zd_c_addr_exec_trampoline() -> u64;
    fn zd_c_exec_nregions_ptr() -> *mut i32;
    fn zd_c_exec_regions_ptr() -> *mut abi::ExecRegion;
    fn zd_c_exec_stack_region_ptr() -> *mut abi::ExecRegion;
    fn zd_c_pending_stack_addr_ptr() -> *mut u64;
    fn zd_c_pending_stack_len_ptr() -> *mut u64;
    fn zd_c_base_maps_ptr() -> *mut abi::ExecRegion;
    fn zd_c_nbase_maps_ptr() -> *mut i32;
    fn zd_c_base_maps_ready_ptr() -> *mut i32;
    fn zd_c_base_maps_overflow_ptr() -> *mut i32;
    fn zd_c_base_brk_ptr() -> *mut u64;
    fn zd_c_base_brk_valid_ptr() -> *mut i32;
    fn zd_c_reclaim_keep_ptr() -> *mut abi::ExecRegion;
    fn zd_c_reclaim_nkeep_ptr() -> *mut i32;
    fn zd_c_exec_kill_owner_ptr() -> *mut u64;
    fn zd_c_exec_lock_owner_ptr() -> *mut i32;
    fn zd_c_exec_notify_page_ptr() -> *mut usize;
    fn zd_c_exec_notify_active_ptr() -> *mut i32;
    fn zd_c_spawn_child_ptr() -> *mut i32;
    fn zd_c_exec_arg_buf_ptr() -> *mut u8;
    fn zd_c_exec_argv_copy_ptr() -> *mut usize;
    fn zd_c_exec_env_copy_ptr() -> *mut usize;
    fn zd_c_exec_new_argv_ptr() -> *mut usize;
    fn zd_c_exec_new_env_ptr() -> *mut usize;
    fn zd_c_exec_shebang_row_ptr(depth: i32) -> *mut usize;
    fn zd_c_random_ptr() -> *mut u8;
    fn zd_c_aux_pagesz() -> u64;
    fn zd_c_aux_hwcap() -> u64;
    fn zd_c_aux_hwcap2() -> u64;
    fn zd_c_aux_clktck() -> u64;
    fn zd_c_aux_sysinfo_ehdr() -> u64;
    fn zd_c_aux_uid() -> u64;
    fn zd_c_aux_euid() -> u64;
    fn zd_c_aux_gid() -> u64;
    fn zd_c_aux_egid() -> u64;
    fn zd_c_guest_sigacts_ptr() -> *mut abi::GuestSigaction;
    fn zd_c_ntimers_ptr() -> *mut i32;
    fn zd_c_timer_ids_ptr() -> *mut i32;
    fn zd_c_guest_exe_mut_ptr() -> *mut u8;
    // M5 dispatch 专用 glue：仅纯 Rust 构建提供（pure.rs）；混合构建不链接 dispatch 对象。
    fn zd_c_guest_cwd_mut_ptr() -> *mut u8;
    fn zd_c_vseat_seat_pre_exec();
    fn zd_c_vseat_seat_remap_after_exec();
    fn zd_c_uc_set_sp(uc: *mut u8, sp: u64);
    fn zd_c_uc_set_pc(uc: *mut u8, pc: u64);
}

// SAFETY: p 为 NULL 时返回 None；否则指向本次调用期间有效可写的 usize（C 栈变量）。
unsafe fn opt_mut_usize<'a>(p: *mut usize) -> Option<&'a mut usize> {
    if p.is_null() {
        None
    } else {
        Some(&mut *p)
    }
}

/// 把 Rust 值以字节视图暴露（用于把局部结构体交给 syscall/用户拷贝，不跨调用保存）。
pub fn bytes_of<T>(x: &T) -> &[u8] {
    // SAFETY: x 为有效引用，长度为 size_of::<T>()；只读且生命周期绑定 x。
    unsafe { core::slice::from_raw_parts(x as *const T as *const u8, core::mem::size_of::<T>()) }
}

/// 把 Rust 值以可写字节视图暴露（同上）。
pub fn bytes_mut_of<T>(x: &mut T) -> &mut [u8] {
    // SAFETY: x 为有效可变引用，长度为 size_of::<T>()；生命周期绑定 x。
    unsafe { core::slice::from_raw_parts_mut(x as *mut T as *mut u8, core::mem::size_of::<T>()) }
}

/// 把 Rust 切片以原始地址暴露（交给给 gate6 等 syscall 参数）。
pub fn bytes_ptr(s: &[u8]) -> usize {
    s.as_ptr() as usize
}

// --- ABI 自检（exec 常量，162 项） ---
static EXEC_ABI_STATE: AtomicI32 = AtomicI32::new(0);

pub fn exec_abi_ok() -> bool {
    let s = EXEC_ABI_STATE.load(Ordering::Relaxed);
    if s == 1 {
        return true;
    }
    if s == -1 {
        return false;
    }
    let mut ok = true;
    for (i, want) in crate::exec_abi::EXEC_ABI_EXPECT.iter().enumerate() {
        // SAFETY: 无指针参数；i 在 [0, EXEC_ABI_EXPECT.len()) 且 C 侧 switch 覆盖同范围。
        let got = unsafe { zd_c_exec_abi_const(i as i32) };
        if got != *want {
            ok = false;
            break;
        }
    }
    EXEC_ABI_STATE.store(if ok { 1 } else { -1 }, Ordering::Relaxed);
    ok
}

/// 构建/运行标识（`strings libzd_sv.so | grep ZD_EXEC_IMPL` 可核验）。
#[no_mangle]
pub static zd_rs_exec_impl_id: [u8; 26] = *b"ZD_EXEC_IMPL=rust-exec-m4\0";

/// ABI 自检暴露：0 = 一致；1 = 失配（fail-closed）。
#[no_mangle]
pub extern "C" fn zd_rs_exec_abi_selfcheck() -> i32 {
    if exec_abi_ok() {
        0
    } else {
        1
    }
}

// --- 地址/只读引擎态 ---
pub fn addr_gate_start() -> u64 {
    // SAFETY: 纯取函数地址（C 侧 zd_sv.c 的 zdsv_gate_start 符号）。
    unsafe { zd_c_addr_gate_start() }
}
pub fn addr_gate_end() -> u64 {
    // SAFETY: 纯取符号地址（zdsv_gate_end_sym）。
    unsafe { zd_c_addr_gate_end() }
}
pub fn addr_sigsys_handler() -> u64 {
    // SAFETY: 纯取函数地址（sigsys_handler）。
    unsafe { zd_c_addr_sigsys_handler() }
}
pub fn addr_exec_trampoline() -> u64 {
    // SAFETY: 纯取函数地址（zdsv_exec_trampoline）。
    unsafe { zd_c_addr_exec_trampoline() }
}
pub fn pagesz() -> u64 {
    // SAFETY: 读取初始化期写入的 g_pagesz（只读）。
    unsafe { zd_c_aux_pagesz() }
}
pub fn hwcap() -> u64 {
    // SAFETY: 只读 g_hwcap。
    unsafe { zd_c_aux_hwcap() }
}
pub fn hwcap2() -> u64 {
    // SAFETY: 只读 g_hwcap2。
    unsafe { zd_c_aux_hwcap2() }
}
pub fn clktck() -> u64 {
    // SAFETY: 只读 g_clktck。
    unsafe { zd_c_aux_clktck() }
}
pub fn sysinfo_ehdr() -> u64 {
    // SAFETY: 只读 g_sysinfo_ehdr。
    unsafe { zd_c_aux_sysinfo_ehdr() }
}
pub fn uid() -> u64 {
    // SAFETY: 只读 g_uid。
    unsafe { zd_c_aux_uid() }
}
pub fn euid() -> u64 {
    // SAFETY: 只读 g_euid。
    unsafe { zd_c_aux_euid() }
}
pub fn gid() -> u64 {
    // SAFETY: 只读 g_gid。
    unsafe { zd_c_aux_gid() }
}
pub fn egid() -> u64 {
    // SAFETY: 只读 g_egid。
    unsafe { zd_c_aux_egid() }
}

// --- 标量/指针型引擎态单元（均指向 C 静态全局） ---
#[derive(Clone, Copy)]
pub struct ExecCellI32 {
    ptr: *mut i32,
}
impl ExecCellI32 {
    pub fn get(&self) -> i32 {
        // SAFETY: ptr 指向 C 静态全局 i32；单线程 exec 锁/信号上下文内按 C 语义读写。
        unsafe { *self.ptr }
    }
    pub fn set(&self, v: i32) {
        // SAFETY: 同 get；写 C 静态全局。
        unsafe { *self.ptr = v }
    }
    pub fn atomic_load(&self) -> i32 {
        // SAFETY: ptr 为对齐的 C 静态全局 i32；按原子对象访问（无语言级别名冲突）。
        unsafe { (*(self.ptr as *const core::sync::atomic::AtomicI32)).load(Ordering::Acquire) }
    }
    pub fn atomic_store(&self, v: i32) {
        // SAFETY: 同上；Release 存储。
        unsafe { (*(self.ptr as *const core::sync::atomic::AtomicI32)).store(v, Ordering::Release) }
    }
    pub fn compare_exchange(&self, expected: i32, new: i32) -> Result<i32, i32> {
        // SAFETY: 同上；AcqRel 成功 / Acquire 失败（对齐 C __atomic_compare_exchange_n）。
        unsafe {
            (*(self.ptr as *const core::sync::atomic::AtomicI32))
                .compare_exchange(expected, new, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|e| e)
        }
    }
}

#[derive(Clone, Copy)]
pub struct ExecCellU64 {
    ptr: *mut u64,
}
impl ExecCellU64 {
    pub fn get(&self) -> u64 {
        // SAFETY: ptr 指向 C 静态全局 u64。
        unsafe { *self.ptr }
    }
    pub fn set(&self, v: u64) {
        // SAFETY: 同上。
        unsafe { *self.ptr = v }
    }
    pub fn atomic_load(&self) -> u64 {
        // SAFETY: ptr 指向引擎静态 u64（g_exec_kill_owner）；Release 原子读取。
        unsafe { (*(self.ptr as *const core::sync::atomic::AtomicU64)).load(Ordering::Acquire) }
    }
    pub fn atomic_store(&self, v: u64) {
        // SAFETY: ptr 为对齐的 C 静态全局 u64；Release 原子存储。
        unsafe { (*(self.ptr as *const core::sync::atomic::AtomicU64)).store(v, Ordering::Release) }
    }
}

/// `g_exec_notify_page`（`volatile int *` 变量）以 usize 值读写。
#[derive(Clone, Copy)]
pub struct ExecCellUsize {
    ptr: *mut usize,
}
impl ExecCellUsize {
    pub fn get(&self) -> usize {
        // SAFETY: ptr 指向 C 静态全局指针变量。
        unsafe { *self.ptr }
    }
    pub fn set(&self, v: usize) {
        // SAFETY: 同上。
        unsafe { *self.ptr = v }
    }
}

#[derive(Clone, Copy)]
pub struct ExecRegionArr {
    ptr: *mut abi::ExecRegion,
    cap: usize,
}
impl ExecRegionArr {
    pub fn cap(&self) -> usize {
        self.cap
    }
    pub fn get(&self, i: usize) -> abi::ExecRegion {
        if i >= self.cap {
            return abi::ExecRegion::default();
        }
        // SAFETY: i 已按容量界定；ptr 指向 C 静态 exec_region 数组。
        unsafe { *self.ptr.add(i) }
    }
    pub fn set(&self, i: usize, v: abi::ExecRegion) {
        if i < self.cap {
            // SAFETY: i 已按容量界定。
            unsafe { *self.ptr.add(i) = v }
        }
    }
}

/// usize 槽数组（指针数组 / u64 数组，C 侧均为静态大数组）。
#[derive(Clone, Copy)]
pub struct ExecPtrArr {
    ptr: *mut usize,
    cap: usize,
}
impl ExecPtrArr {
    pub fn cap(&self) -> usize {
        self.cap
    }
    pub fn get(&self, i: usize) -> usize {
        if i >= self.cap {
            return 0;
        }
        // SAFETY: i 已按容量界定；ptr 指向 C 静态 usize 槽数组。
        unsafe { *self.ptr.add(i) }
    }
    pub fn set(&self, i: usize, v: usize) {
        if i < self.cap {
            // SAFETY: i 已按容量界定。
            unsafe { *self.ptr.add(i) = v }
        }
    }
    pub fn zero_all(&self) {
        for i in 0..self.cap {
            // SAFETY: i < cap；零初始化槽（对应 C memset(out, 0, max_out*sizeof)）。
            unsafe { *self.ptr.add(i) = 0 }
        }
    }
}

#[derive(Clone, Copy)]
pub struct SigactArr {
    ptr: *mut abi::GuestSigaction,
    cap: usize,
}
impl SigactArr {
    pub fn get(&self, i: usize) -> abi::GuestSigaction {
        if i >= self.cap {
            return abi::GuestSigaction::default();
        }
        // SAFETY: i 已按容量界定；ptr 指向 C 静态 g_guest_sigacts[65]。
        unsafe { *self.ptr.add(i) }
    }
    pub fn set(&self, i: usize, v: abi::GuestSigaction) {
        if i < self.cap {
            // SAFETY: i 已按容量界定。
            unsafe { *self.ptr.add(i) = v }
        }
    }
}

/// `g_exec_arg_buf`（512 KiB C 静态缓冲）：按偏移写入/读取 C 字符串。
#[derive(Clone, Copy)]
pub struct ExecArena {
    ptr: *mut u8,
    cap: usize,
}
impl ExecArena {
    pub fn cap(&self) -> usize {
        self.cap
    }
    pub fn ptr_at(&self, off: usize) -> usize {
        // SAFETY: 仅做地址算术，不解引用；off 由调用方按 cap 界定。
        unsafe { self.ptr.add(off) as usize }
    }
    /// 在 off 写入 `s` + NUL；容量不足返回 false（对应 C 的 argused+n 检查）。
    pub fn write_cstr(&self, off: usize, s: &[u8]) -> bool {
        let n = s.len() + 1;
        if off > self.cap || n > self.cap - off {
            return false;
        }
        // SAFETY: off..off+n 在缓冲容量内；s 为有效源切片，末字节写 NUL。
        unsafe {
            core::ptr::copy_nonoverlapping(s.as_ptr(), self.ptr.add(off), s.len());
            *self.ptr.add(off + s.len()) = 0;
        }
        true
    }
    /// 读取 off 处 NUL 结尾内容（上界 cap）。
    pub fn content_at(&self, off: usize) -> &[u8] {
        if off >= self.cap {
            return &[];
        }
        // SAFETY: off < cap；从 off 扫描到首个 NUL 或缓冲末尾，范围不越界。
        unsafe {
            let base = self.ptr.add(off);
            let mut n = 0usize;
            while off + n < self.cap && *base.add(n) != 0 {
                n += 1;
            }
            core::slice::from_raw_parts(base, n)
        }
    }
}

/// C 字符串指针（不持有所有权）。
#[derive(Clone, Copy)]
pub struct CStrPtr {
    p: *const u8,
}
impl CStrPtr {
    pub fn from_raw(p: *const u8) -> CStrPtr {
        CStrPtr { p }
    }
    pub fn as_ptr(&self) -> usize {
        self.p as usize
    }
    pub fn is_null(&self) -> bool {
        self.p.is_null()
    }
    /// 内容（NUL 前字节）。
    pub fn bytes(&self) -> &[u8] {
        if self.p.is_null() {
            return &[];
        }
        // SAFETY: 指针来自引擎持有的 NUL 结尾 C 字符串（调用方/引擎缓冲），扫描到 NUL。
        unsafe {
            let mut n = 0usize;
            while *self.p.add(n) != 0 {
                n += 1;
            }
            core::slice::from_raw_parts(self.p, n)
        }
    }
}

/// C `char *const []` / `const char *[]` 只读视图（NULL 结尾，容量 cap）。
#[derive(Clone, Copy)]
pub struct PtrList {
    base: *const usize,
    cap: usize,
}
impl PtrList {
    pub fn new(base: *const usize, cap: usize) -> PtrList {
        PtrList { base, cap }
    }
    pub fn get(&self, i: usize) -> Option<CStrPtr> {
        if self.base.is_null() || i >= self.cap {
            return None;
        }
        // SAFETY: base 指向 C 侧零结尾指针数组（容量 cap，槽宽 usize）；i 已界。
        let p = unsafe { *self.base.add(i) } as *const u8;
        if p.is_null() {
            None
        } else {
            Some(CStrPtr::from_raw(p))
        }
    }
}

/// C `char *[]` 可写视图（用于 shebang argv 行写入）。
#[derive(Clone, Copy)]
pub struct PtrMutList {
    base: *mut usize,
    cap: usize,
}
impl PtrMutList {
    /// M5：以已知引擎态基址构造可写指针槽数组句柄（state.rs 的 Rust 静态缓冲）。
    pub fn new_raw(base: *mut usize, cap: usize) -> PtrMutList {
        PtrMutList { base, cap }
    }
    pub fn cap(&self) -> usize {
        self.cap
    }
    pub fn base(&self) -> *mut usize {
        self.base
    }
    pub fn set(&self, i: usize, p: usize) {
        if i < self.cap {
            // SAFETY: i 在数组容量内；写指针槽。
            unsafe { *self.base.add(i) = p }
        }
    }
    pub fn zero_all(&self) {
        for i in 0..self.cap {
            // SAFETY: i < cap；零初始化指针槽（对应 C memset(out, 0, max_out*sizeof)）。
            unsafe { *self.base.add(i) = 0 }
        }
    }
}

/// 以地址读取进程生命周期内有效的 NUL 结尾 C 串（environ / 引擎静态缓冲）。
pub fn cstr_bytes_static(addr: usize) -> &'static [u8] {
    if addr == 0 {
        return &[];
    }
    // SAFETY: addr 为进程生命周期有效的 NUL 结尾 C 串（getenv 结果/静态缓冲）；
    // 扫描语义与 C zslen 一致（无界，遇 NUL 停）。
    unsafe {
        let mut n = 0usize;
        while *(addr as *const u8).add(n) != 0 {
            n += 1;
        }
        core::slice::from_raw_parts(addr as *const u8, n)
    }
}

/// 以地址构造 C 字符串句柄（引擎/调用方持有的 NUL 结尾串）。
pub fn cstr_at_addr(addr: usize) -> CStrPtr {
    CStrPtr::from_raw(addr as *const u8)
}

// --- 引擎态单元构造器（均 SU 指向 C 静态全局） ---
pub fn exec_nregions() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: zd_c_exec_nregions_ptr 返回 &g_exec_nregions（静态 i32）。
        ptr: unsafe { zd_c_exec_nregions_ptr() },
    }
}
pub fn exec_regions() -> ExecRegionArr {
    ExecRegionArr {
        // SAFETY: 返回 g_exec_regions 基址（ZD_MAX_EXEC_REGIONS 个 exec_region）。
        ptr: unsafe { zd_c_exec_regions_ptr() },
        cap: crate::exec_abi::ZD_MAX_EXEC_REGIONS as usize,
    }
}
pub fn exec_stack_region() -> ExecRegionArr {
    ExecRegionArr {
        // SAFETY: 返回 &g_exec_stack_region（单个 exec_region）。
        ptr: unsafe { zd_c_exec_stack_region_ptr() },
        cap: 1,
    }
}
pub fn pending_stack_addr() -> ExecCellU64 {
    ExecCellU64 {
        // SAFETY: 返回 &g_pending_stack_addr。
        ptr: unsafe { zd_c_pending_stack_addr_ptr() },
    }
}
pub fn pending_stack_len() -> ExecCellU64 {
    ExecCellU64 {
        // SAFETY: 返回 &g_pending_stack_len。
        ptr: unsafe { zd_c_pending_stack_len_ptr() },
    }
}
pub fn base_maps() -> ExecRegionArr {
    ExecRegionArr {
        // SAFETY: 返回 g_base_maps 基址（ZD_MAX_BASE_MAPS）。
        ptr: unsafe { zd_c_base_maps_ptr() },
        cap: crate::exec_abi::ZD_MAX_BASE_MAPS as usize,
    }
}
pub fn nbase_maps() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_nbase_maps。
        ptr: unsafe { zd_c_nbase_maps_ptr() },
    }
}
pub fn base_maps_ready() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_base_maps_ready。
        ptr: unsafe { zd_c_base_maps_ready_ptr() },
    }
}
pub fn base_maps_overflow() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_base_maps_overflow。
        ptr: unsafe { zd_c_base_maps_overflow_ptr() },
    }
}
pub fn base_brk() -> ExecCellU64 {
    ExecCellU64 {
        // SAFETY: 返回 &g_base_brk。
        ptr: unsafe { zd_c_base_brk_ptr() },
    }
}
pub fn base_brk_valid() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_base_brk_valid。
        ptr: unsafe { zd_c_base_brk_valid_ptr() },
    }
}
pub fn reclaim_keep() -> ExecRegionArr {
    ExecRegionArr {
        // SAFETY: 返回 g_reclaim_keep 基址（ZD_MAX_RECLAIM_KEEP）。
        ptr: unsafe { zd_c_reclaim_keep_ptr() },
        cap: crate::exec_abi::ZD_MAX_RECLAIM_KEEP as usize,
    }
}
pub fn reclaim_nkeep() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_reclaim_nkeep。
        ptr: unsafe { zd_c_reclaim_nkeep_ptr() },
    }
}
pub fn exec_kill_owner() -> ExecCellU64 {
    ExecCellU64 {
        // SAFETY: 返回 &g_exec_kill_owner（volatile u64，原子访问）。
        ptr: unsafe { zd_c_exec_kill_owner_ptr() },
    }
}
pub fn exec_lock_owner() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_exec_lock_owner（volatile int，原子访问）。
        ptr: unsafe { zd_c_exec_lock_owner_ptr() },
    }
}
pub fn exec_notify_page() -> ExecCellUsize {
    ExecCellUsize {
        // SAFETY: 返回 &g_exec_notify_page（指针变量）。
        ptr: unsafe { zd_c_exec_notify_page_ptr() },
    }
}
pub fn exec_notify_active() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_exec_notify_active。
        ptr: unsafe { zd_c_exec_notify_active_ptr() },
    }
}
pub fn spawn_child() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_spawn_child。
        ptr: unsafe { zd_c_spawn_child_ptr() },
    }
}
pub fn exec_arg_buf() -> ExecArena {
    ExecArena {
        // SAFETY: 返回 g_exec_arg_buf（ZD_EXEC_STR_CAP 字节）。
        ptr: unsafe { zd_c_exec_arg_buf_ptr() },
        cap: crate::exec_abi::ZD_EXEC_STR_CAP as usize,
    }
}
pub fn exec_argv_copy() -> ExecPtrArr {
    ExecPtrArr {
        // SAFETY: 返回 g_exec_argv_copy 基址（ZD_MAX_EXEC_VEC 槽）。
        ptr: unsafe { zd_c_exec_argv_copy_ptr() },
        cap: crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
    }
}
pub fn exec_env_copy() -> ExecPtrArr {
    ExecPtrArr {
        // SAFETY: 返回 g_exec_env_copy 基址（ZD_MAX_EXEC_VEC 槽）。
        ptr: unsafe { zd_c_exec_env_copy_ptr() },
        cap: crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
    }
}
pub fn exec_new_argv() -> ExecPtrArr {
    ExecPtrArr {
        // SAFETY: 返回 g_exec_new_argv 基址（ZD_MAX_EXEC_VEC 槽）。
        ptr: unsafe { zd_c_exec_new_argv_ptr() },
        cap: crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
    }
}
pub fn exec_new_env() -> ExecPtrArr {
    ExecPtrArr {
        // SAFETY: 返回 g_exec_new_env 基址（ZD_MAX_EXEC_VEC 槽）。
        ptr: unsafe { zd_c_exec_new_env_ptr() },
        cap: crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
    }
}
pub fn exec_shebang_row(depth: usize) -> PtrMutList {
    PtrMutList {
        // SAFETY: depth 由调用方按 depth < ZD_MAX_SHEBANG_DEPTH(5) 检查后传入；C 侧
        // 数组有 ZD_MAX_SHEBANG_DEPTH+1 行、每行 ZD_MAX_EXEC_VEC 槽。
        base: unsafe { zd_c_exec_shebang_row_ptr(depth as i32) },
        cap: crate::exec_abi::ZD_MAX_EXEC_VEC as usize,
    }
}
pub fn random_bytes() -> &'static [u8] {
    // SAFETY: 返回 g_random（16 字节）只读切片。
    unsafe { core::slice::from_raw_parts(zd_c_random_ptr(), 16) }
}
pub fn random_write(src: &[u8]) {
    let n = if src.len() < 16 { src.len() } else { 16 };
    // SAFETY: g_random 为 16 字节静态缓冲。SAFETY: 见上。
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), zd_c_random_ptr(), n) }
}
pub fn guest_sigacts() -> SigactArr {
    SigactArr {
        // SAFETY: 返回 g_guest_sigacts 基址（65 项）。
        ptr: unsafe { zd_c_guest_sigacts_ptr() },
        cap: 65,
    }
}
pub fn ntimers() -> ExecCellI32 {
    ExecCellI32 {
        // SAFETY: 返回 &g_ntimers。
        ptr: unsafe { zd_c_ntimers_ptr() },
    }
}
/// g_timer_ids 的 i32 访问（int 数组 4 字节槽，不能用 usize 槽读写）。
pub fn timer_id_get(i: usize) -> i32 {
    if i >= crate::exec_abi::ZD_MAX_TIMERS as usize {
        return 0;
    }
    // SAFETY: i < ZD_MAX_TIMERS；g_timer_ids 为静态 int 数组。
    unsafe { *(zd_c_timer_ids_ptr().add(i)) }
}

/// M5 dispatch：写 g_timer_ids 槽（timer_create 登记）。
pub fn timer_id_set(i: usize, v: i32) {
    if i >= crate::exec_abi::ZD_MAX_TIMERS as usize {
        return;
    }
    // SAFETY: i < ZD_MAX_TIMERS；g_timer_ids 为静态 int 数组，exec 锁/单线程下写。
    unsafe { zd_c_timer_ids_ptr().add(i).write(v) }
}

/// M5 dispatch（fchdir/chdir）：g_guest_cwd 可写句柄（2048 字节静态缓冲）。
pub fn guest_cwd_mut() -> GlobalBuf {
    GlobalBuf {
        // SAFETY: 纯 Rust 构建返回 state.rs 的 g_guest_cwd 静态缓冲基址；
        // 混合构建不链接本调用点（仅 dispatch.rs 使用）。
        ptr: unsafe { zd_c_guest_cwd_mut_ptr() },
        cap: abi::ZD_MAX_PATH,
    }
}
pub fn guest_exe_mut() -> GlobalBuf {
    GlobalBuf {
        // SAFETY: 返回 g_guest_exe（ZD_MAX_PATH 字节静态缓冲）。
        ptr: unsafe { zd_c_guest_exe_mut_ptr() },
        cap: abi::ZD_MAX_PATH,
    }
}

pub fn vseat_seat_pre_exec() {
    // SAFETY: 调用 C vseat guest 桥的 exec 前钩子（M4.5 前保持 C；内部仅访问 g_vseat 共享页）。
    unsafe { zd_c_vseat_seat_pre_exec() }
}
pub fn vseat_seat_remap_after_exec() {
    // SAFETY: 调用 C vseat guest 桥的 exec 后重映射钩子。
    unsafe { zd_c_vseat_seat_remap_after_exec() }
}

pub fn uc_set_sp(uc: usize, sp: u64) {
    if uc != 0 {
        // SAFETY: uc 来自 SIGSYS 上下文（调用期间有效）；C glue 写 uc_mcontext.sp。
        unsafe { zd_c_uc_set_sp(uc as *mut u8, sp) }
    }
}
pub fn uc_set_pc(uc: usize, pc: u64) {
    if uc != 0 {
        // SAFETY: 同上；C glue 写 uc_mcontext.pc。
        unsafe { zd_c_uc_set_pc(uc as *mut u8, pc) }
    }
}

/// 当前线程指针（aarch64 `tpidr_el0`；对应 C `current_thread_pointer`）。
pub fn current_thread_pointer() -> u64 {
    #[cfg(target_arch = "aarch64")]
    {
        let tp: u64;
        // SAFETY: 只读系统寄存器 tpidr_el0，无内存副作用。
        unsafe {
            core::arch::asm!("mrs {}, tpidr_el0", out(reg) tp);
        }
        tp
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        0
    }
}

// --- 任意地址内存/寄存器薄封装（C 侧 exec/ELF 语义需要的裸内存写） ---
/// 向地址 addr 写入 src 字节（对应 C `zmemcpy((void*)addr, src, n)` / push_bytes）。
pub fn write_mem(addr: usize, src: &[u8]) {
    if addr == 0 || src.is_empty() {
        return;
    }
    // SAFETY: 调用方保证 [addr, addr+len) 为进程内已映射可写内存（新 exec 栈或刚
    // mmap 的 ELF 段/栈区）；src 为本进程有效切片且不重叠。
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), addr as *mut u8, src.len()) }
}
pub fn write_u64_at(addr: usize, v: u64) {
    if addr == 0 {
        return;
    }
    // SAFETY: 调用方保证 addr 为已映射可写 8 字节（新 exec 栈/ELF 栈帧）。
    unsafe { *(addr as *mut u64) = v }
}
pub fn write_u8_at(addr: usize, v: u8) {
    if addr == 0 {
        return;
    }
    // SAFETY: 调用方保证 addr 为已映射可写字节。
    unsafe { *(addr as *mut u8) = v }
}
pub fn write_i32_at(addr: usize, v: i32) {
    if addr == 0 {
        return;
    }
    // SAFETY: 调用方保证 addr 为已映射可写 4 字节（mmap 的 closelist 槽）。
    unsafe { *(addr as *mut i32) = v }
}
pub fn read_i32_at(addr: usize) -> i32 {
    if addr == 0 {
        return 0;
    }
    // SAFETY: 调用方保证 addr 为已映射可读 4 字节。
    unsafe { *(addr as *const i32) }
}
/// M5 dispatch（recvmmsg 本地结构）：4 字节小端写。
pub fn write_u32_at(addr: usize, v: u32) {
    if addr == 0 {
        return;
    }
    // SAFETY: 调用方保证 addr 为已映射可写 4 字节（本模块 mmap 的 recvmmsg 缓冲）。
    unsafe { (addr as *mut u32).write(v) }
}
/// M5 dispatch（recvmmsg 本地结构）：4 字节小端读。
pub fn read_u32_at(addr: usize) -> u32 {
    if addr == 0 {
        return 0;
    }
    // SAFETY: 调用方保证 addr 为已映射可读 4 字节。
    unsafe { (addr as *const u32).read() }
}
/// M5 dispatch（recvmmsg 本地结构）：8 字节读。
pub fn read_u64_at(addr: usize) -> u64 {
    if addr == 0 {
        return 0;
    }
    // SAFETY: 调用方保证 addr 为已映射可读 8 字节。
    unsafe { (addr as *const u64).read() }
}
/// M5 dispatch（recvmmsg）：从引擎 mmap 缓冲拷 nbuf.len() 字节（ names[i] 快照）。
pub fn seat_copy_names(src: usize, nbuf: &mut [u8]) {
    if src == 0 || nbuf.is_empty() {
        return;
    }
    // SAFETY: src 指向本模块 mmap 缓冲内 [names + i*110, +110) 区段，长度即 nbuf.len()。
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, nbuf.as_mut_ptr(), nbuf.len()) }
}

/// M5 signal（dispatch_guest_sigsys）：拷贝 ucontext 到本地栈缓冲（与 C zmemcpy 等价）。
pub fn copy_mem(dst: &mut [u8], src: usize, len: usize) {
    if src == 0 || len == 0 || len > dst.len() {
        return;
    }
    // SAFETY: src 指向 SIGSYS handler 传入的 ucontext（调用期间有效）；len ≤ dst.len()。
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, dst.as_mut_ptr(), len) }
}

/// M5 signal：以地址调用 guest 注册的 SA_SIGINFO 信号处理函数。
pub fn call_guest_handler3(h: usize, sig: i32, info: usize, uc: usize) {
    if h == 0 {
        return;
    }
    // SAFETY: h 为 guest 经 rt_sigaction 登记、且 exec 重置前有效的 handler 地址；
    // 调用契约与 C dispatch_guest_sigsys 的函数指针调用逐项一致。
    let f: extern "C" fn(i32, usize, usize) = unsafe { core::mem::transmute(h) };
    f(sig, info, uc)
}

/// M5 signal：以地址调用 guest 注册的无 siginfo 信号处理函数。
pub fn call_guest_handler1(h: usize, sig: i32) {
    if h == 0 {
        return;
    }
    // SAFETY: 同 call_guest_handler3。
    let f: extern "C" fn(i32) = unsafe { core::mem::transmute(h) };
    f(sig)
}
pub fn zero_mem(addr: usize, len: usize) {
    if addr == 0 || len == 0 {
        return;
    }
    // SAFETY: 调用方保证 [addr, addr+len) 已映射可写（ELF 段 BSS/栈区）。
    unsafe { core::ptr::write_bytes(addr as *mut u8, 0, len) }
}
/// 共享页 32 位值读写（vfork 通知页 `*sh` 的 volatile 访问）。
pub fn read_vol_i32(addr: usize) -> i32 {
    if addr == 0 {
        return 0;
    }
    // SAFETY: addr 为 MAP_SHARED 匿名页（4096 字节，对齐）；volatile 读保持跨进程可见。
    unsafe { core::ptr::read_volatile(addr as *const i32) }
}
pub fn write_vol_i32(addr: usize, v: i32) {
    if addr == 0 {
        return;
    }
    // SAFETY: 同上；volatile 写。
    unsafe { core::ptr::write_volatile(addr as *mut i32, v) }
}
pub fn regs_zero(r_addr: usize, n: usize) {
    for i in 0..n {
        // SAFETY: r 指向 SIGSYS ucontext 的寄存器数组（31×u64）；i < n <= 31。
        unsafe { *(r_addr as *mut u64).add(i) = 0 }
    }
}
pub fn regs_get(r_addr: usize, i: usize) -> u64 {
    if r_addr == 0 || i >= 32 {
        return 0;
    }
    // SAFETY: 同上；i < 32 界内。
    unsafe { *(r_addr as *const u64).add(i) }
}
pub fn regs_set(r_addr: usize, i: usize, v: u64) {
    if r_addr == 0 || i >= 32 {
        return;
    }
    // SAFETY: 同上；写 SIGSYS ucontext 寄存器槽。
    unsafe { *(r_addr as *mut u64).add(i) = v }
}


// ---------------------------------------------------------------------------
// C oracle 签名导出：exec 区 zd_rs_*（每个入口先 exec_abi_ok 自检，失配 -EIO）
// ---------------------------------------------------------------------------

// SAFETY: C 侧按 zd_exec_bridge.h 原型传参；指针/切片转换为本次调用内有效。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_zgettid() -> i32 {
    if !exec_abi_ok() {
        return -abi::EIO;
    }
    crate::exec::zgettid()
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_zdsv_user_read(dst: *mut u8, usrc: *const u8, len: usize) -> i32 {
    if !exec_abi_ok() {
        return -abi::EIO;
    }
    if len == 0 {
        return 0;
    }
    if dst.is_null() || usrc.is_null() {
        return -abi::EFAULT;
    }
    crate::userptr::user_read(slice_mut(dst, len), usrc as usize, len)
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_zdsv_user_write(udst: *mut u8, src: *const u8, len: usize) -> i32 {
    if !exec_abi_ok() {
        return -abi::EIO;
    }
    if len == 0 {
        return 0;
    }
    if udst.is_null() || src.is_null() {
        return -abi::EFAULT;
    }
    // SAFETY: src 非空且 C 侧保证 len 字节可读（引擎/guest 缓冲）；生命周期限于本次调用。
    let s = core::slice::from_raw_parts(src, len);
    crate::userptr::user_write(udst as usize, s)
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_zdsv_user_strcpy(dst: *mut u8, cap: usize, usrc: *const u8) -> i32 {
    if !exec_abi_ok() {
        return -abi::EIO;
    }
    crate::userptr::user_strcpy(slice_mut(dst, cap), usrc as usize)
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_zdsv_copy_user_vec(
    uvec: *const *const u8,
    out: *mut *mut u8,
    max_out: usize,
    buf: *mut u8,
    cap: usize,
    used: *mut usize,
) -> i32 {
    if !exec_abi_ok() {
        return -abi::EIO;
    }
    let out_arr = PtrMutList {
        base: out as *mut usize,
        cap: max_out,
    };
    let buf_sl = slice_mut(buf, cap);
    let u = if uvec.is_null() { 0 } else { uvec as usize };
    match opt_mut_usize(used) {
        Some(u_ref) => crate::userptr::copy_user_vec(u, out_arr, buf_sl, u_ref),
        None => -abi::EFAULT,
    }
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_open_guest_file_follow(
    guest_path: *const u8,
    follow: i32,
) -> i32 {
    if !exec_abi_ok() {
        return -abi::EIO;
    }
    crate::exec::open_guest_file_follow(cstr(guest_path), follow != 0)
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_snapshot_base_maps() {
    if !exec_abi_ok() {
        return;
    }
    crate::exec::snapshot_base_maps()
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_exec_lock_acquire() -> i32 {
    if !exec_abi_ok() {
        return -abi::EIO;
    }
    crate::exec::exec_lock_acquire()
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_exec_lock_release() {
    if !exec_abi_ok() {
        return;
    }
    crate::exec::exec_lock_release()
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_exec_lock_reset_after_exec() {
    if !exec_abi_ok() {
        return;
    }
    crate::exec::exec_lock_reset_after_exec()
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_zd_notify_exec_parent(er: i32) {
    if !exec_abi_ok() {
        return;
    }
    crate::exec::notify_exec_parent(er)
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_do_execve_fd(
    fd: i32,
    close_fd: i32,
    guest_path: *const u8,
    argv: *const *const u8,
    envp: *const *const u8,
    out_entry: *mut u64,
    out_sp: *mut u64,
    depth: i32,
) -> i32 {
    if !exec_abi_ok() {
        return -abi::EIO;
    }
    if out_entry.is_null() || out_sp.is_null() {
        return -abi::EFAULT;
    }
    let gp = if guest_path.is_null() {
        None
    } else {
        Some(cstr(guest_path))
    };
    let cap = crate::exec_abi::ZD_MAX_EXEC_VEC as usize;
    let av = if argv.is_null() {
        None
    } else {
        Some(PtrList::new(argv as *const usize, cap))
    };
    let ev = if envp.is_null() {
        None
    } else {
        Some(PtrList::new(envp as *const usize, cap))
    };
    let mut entry = 0u64;
    let mut sp = 0u64;
    let r = crate::exec::do_execve_fd(
        fd,
        close_fd != 0,
        gp,
        av,
        ev,
        &mut entry,
        &mut sp,
        depth,
    );
    if r == 0 {
        *out_entry = entry;
        *out_sp = sp;
    }
    r
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_zd_exec_success(
    uc: *mut u8,
    r: *mut usize,
    entry: u64,
    newsp: u64,
) {
    if !exec_abi_ok() {
        return;
    }
    crate::exec::exec_success(uc as usize, r as usize, entry, newsp)
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_zd_exec_success_trampoline(
    uc: *mut u8,
    r: *mut usize,
    entry: u64,
    newsp: u64,
    unmap_addr: u64,
    unmap_len: u64,
) {
    if !exec_abi_ok() {
        return;
    }
    crate::exec::exec_success_trampoline(uc as usize, r as usize, entry, newsp, unmap_addr, unmap_len)
}

// SAFETY: 同 zd_rs_zgettid（C 签名跳板）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_emulate_vfork_clone(uc: *mut u8, r: *mut usize, set_sp: i32) {
    if !exec_abi_ok() {
        return;
    }
    crate::exec::emulate_vfork_clone(uc as usize, r as usize, set_sp != 0)
}

// ===========================================================================
// M4.5 vseat 桥（ZD_VSEAT_RUST）：虚席 guest 桥宿主态/共享页/环境薄封装
// ===========================================================================
// 说明：`vseat.rs` 不含任何 unsafe；`g_vseat` 共享态读写、共享页 volatile/原子
// 访问、ucontext 信号掩码、`getenv/unsetenv`、匿名 mmap 缓冲均收敛在本节
// （唯一 unsafe 边界 `sys.rs`）。每个 `zd_rs_vseat_*` 跳板先做 `vseat_abi_ok()`
// 自检（212 项 C↔Rust 常量/布局逐项回比），失配即 fail-closed。

extern "C" {
    fn zd_c_vabi_const(idx: i32) -> i64;
    fn zd_c_vseat_field(idx: i32) -> i64;
    fn zd_c_vseat_set_field(idx: i32, v: i64);
    fn zd_c_vseat_getenv(name: *const u8) -> *const u8;
    fn zd_c_vseat_unsetenv(name: *const u8) -> i32;
    fn zd_c_uc_sigmask_get(ucp: *const u8) -> u64;
}

/// 8 字节对齐的 4096 字节栈缓冲（`/proc` getdents64 / fdinfo 读取；对齐同 C 的
/// `__attribute__((aligned(8)))`）。
#[repr(C, align(8))]
pub struct Aligned4096([u8; 4096]);
impl Aligned4096 {
    pub fn new() -> Aligned4096 {
        Aligned4096([0u8; 4096])
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.0
    }
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr()
    }
    pub fn len(&self) -> usize {
        4096
    }
}
impl Default for Aligned4096 {
    fn default() -> Self {
        Self::new()
    }
}

// --- ABI 自检（vseat 常量/布局，212 项） ---
static VSEAT_ABI_STATE: AtomicI32 = AtomicI32::new(0);

pub fn vseat_abi_ok() -> bool {
    let s = VSEAT_ABI_STATE.load(Ordering::Relaxed);
    if s == 1 {
        return true;
    }
    if s == -1 {
        return false;
    }
    let mut ok = true;
    for (i, want) in crate::vseat_abi::VSEAT_ABI_EXPECT.iter().enumerate() {
        // SAFETY: 无指针参数；i 在 [0, VSEAT_ABI_EXPECT.len()) 且 C 侧 switch 覆盖同范围。
        let got = unsafe { zd_c_vabi_const(i as i32) };
        if got != *want {
            ok = false;
            break;
        }
    }
    VSEAT_ABI_STATE.store(if ok { 1 } else { -1 }, Ordering::Relaxed);
    ok
}

/// 构建/运行标识（`strings libzd_sv.so | grep ZD_VSEAT_IMPL` 可核验）。
#[no_mangle]
pub static zd_rs_vseat_impl_id: [u8; 29] = *b"ZD_VSEAT_IMPL=rust-vseat-m45\0";

/// ABI 自检暴露：0 = 一致；1 = 失配（fail-closed）。
#[no_mangle]
pub extern "C" fn zd_rs_vseat_abi_selfcheck() -> i32 {
    if vseat_abi_ok() {
        0
    } else {
        1
    }
}

// --- g_vseat 宿主态访问器（index 与 zd_sv.c zd_c_vseat_field/set_field 同序） ---
// 0 configured / 1 active / 2 failed / 3 have_stream_id / 4 seat_fd /
// 5 stream_dev / 6 stream_ino / 7 map
fn vseat_field(idx: i32) -> i64 {
    // SAFETY: 无指针参数；C 侧只读 g_vseat 字段。
    unsafe { zd_c_vseat_field(idx) }
}
fn vseat_set_field(idx: i32, v: i64) {
    // SAFETY: 无指针参数；C 侧写 g_vseat 字段（信号上下文单线程写入语义同 C oracle）。
    unsafe { zd_c_vseat_set_field(idx, v) }
}
pub fn vseat_cfg() -> bool {
    vseat_field(0) != 0
}
pub fn vseat_set_cfg(on: bool) {
    vseat_set_field(0, on as i64)
}
pub fn vseat_active() -> bool {
    vseat_field(1) != 0
}
pub fn vseat_set_active(on: bool) {
    vseat_set_field(1, on as i64)
}
pub fn vseat_failed() -> bool {
    vseat_field(2) != 0
}
pub fn vseat_set_failed(on: bool) {
    vseat_set_field(2, on as i64)
}
pub fn vseat_have_stream_id() -> bool {
    vseat_field(3) != 0
}
pub fn vseat_set_have_stream_id(on: bool) {
    vseat_set_field(3, on as i64)
}
pub fn vseat_seat_fd() -> i32 {
    vseat_field(4) as i32
}
pub fn vseat_set_seat_fd(fd: i32) {
    vseat_set_field(4, fd as i64)
}
pub fn vseat_stream_dev() -> u64 {
    vseat_field(5) as u64
}
pub fn vseat_set_stream_dev(v: u64) {
    vseat_set_field(5, v as i64)
}
pub fn vseat_stream_ino() -> u64 {
    vseat_field(6) as u64
}
pub fn vseat_set_stream_ino(v: u64) {
    vseat_set_field(6, v as i64)
}
pub fn vseat_map() -> usize {
    vseat_field(7) as usize
}
pub fn vseat_set_map(p: usize) {
    vseat_set_field(7, p as i64)
}

// --- seat 共享页原子/volatile 访问（映射有效期内使用；调用方已检查 configured/active/map） ---

pub fn seat_map_read_bytes(map: usize, off: usize, out: &mut [u8]) {
    if map == 0
        || off + out.len() > crate::vseat_abi::ZD_VSEAT_PAGE_SIZE as usize
    {
        return;
    }
    // SAFETY: map 为 vseat_try_map_fd 经 gate6 mmap(MAP_SHARED) 映射的共享页基址
    // （PAGE_SIZE 字节），在 vseat_seat_pre_exec/remap 解除映射前有效；off+len 已界于
    // 页内；逐字节 volatile 读与 C oracle 的 `volatile uint8_t *src` 复制逐序一致。
    unsafe {
        let base = map as *const u8;
        for (i, b) in out.iter_mut().enumerate() {
            *b = core::ptr::read_volatile(base.add(off + i));
        }
    }
}

pub fn seat_map_write_bytes(map: usize, off: usize, src: &[u8]) {
    if map == 0
        || off + src.len() > crate::vseat_abi::ZD_VSEAT_PAGE_SIZE as usize
    {
        return;
    }
    // SAFETY: 同 seat_map_read_bytes；写目标为共享页内 [off, off+len) 且调用方持
    // seqlock 写锁（OFF_LOCK CAS 持有期间），逐字节 volatile 写对齐 C oracle。
    unsafe {
        let base = map as *mut u8;
        for (i, &b) in src.iter().enumerate() {
            core::ptr::write_volatile(base.add(off + i), b);
        }
    }
}

pub fn seat_map_load_u32(map: usize, off: usize, ord: Ordering) -> u32 {
    if map == 0 || off + 4 > crate::vseat_abi::ZD_VSEAT_PAGE_SIZE as usize {
        return 0;
    }
    // SAFETY: map+off 为共享页内 4 字节对齐的 u32 槽（OFF_SEQ=16 / OFF_LOCK=20，
    // 页对齐 + 4 字节对齐）；按原子对象访问（等价 C `__atomic_load_n`）。
    unsafe {
        let p = (map as *const u8).add(off) as *const core::sync::atomic::AtomicU32;
        (*p).load(ord)
    }
}

pub fn seat_map_store_u32(map: usize, off: usize, val: u32, ord: Ordering) {
    if map == 0 || off + 4 > crate::vseat_abi::ZD_VSEAT_PAGE_SIZE as usize {
        return;
    }
    // SAFETY: 同 seat_map_load_u32；对齐原子写（等价 C `__atomic_store_n`）。
    unsafe {
        let p = (map as *const u8).add(off) as *const core::sync::atomic::AtomicU32;
        (*p).store(val, ord)
    }
}

pub fn seat_map_cas_u32(
    map: usize,
    off: usize,
    expected: u32,
    desired: u32,
    success: Ordering,
    failure: Ordering,
) -> bool {
    if map == 0 || off + 4 > crate::vseat_abi::ZD_VSEAT_PAGE_SIZE as usize {
        return false;
    }
    // SAFETY: 同 seat_map_load_u32；对齐 compare_exchange（等价 C
    // `__atomic_compare_exchange_n(..., 0, ACQ_REL, RELAXED)` 的强 CAS）。
    unsafe {
        let p = (map as *const u8).add(off) as *const core::sync::atomic::AtomicU32;
        (*p).compare_exchange(expected, desired, success, failure)
            .is_ok()
    }
}

pub fn fence(ord: Ordering) {
    core::sync::atomic::fence(ord);
}

pub fn cpu_relax() {
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: 仅执行 aarch64 `yield` 提示指令（无内存/寄存器副作用，不访问指针）。
        unsafe {
            core::arch::asm!("yield", options(nomem, nostack, preserves_flags));
        }
    }
}

/// C `vseat_sig_ignored_or_blocked` 读取的 `uc->uc_sigmask` 首个 unsigned long。
pub fn uc_sigmask_get(uc: usize) -> u64 {
    if uc == 0 {
        return 0;
    }
    // SAFETY: uc 为 SIGSYS 处理器传入的 ucontext_t*（调用期间有效）；C glue 按
    // offsetof(ucontext_t, uc_sigmask) 读取首个 unsigned long（ABI 自检覆盖偏移）。
    unsafe { zd_c_uc_sigmask_get(uc as *const u8) }
}

/// C `getenv(name)`：返回值语义同 C（NULL 或进程环境内 NUL 结尾串）。
pub fn vseat_getenv(name_z: &[u8]) -> Option<&'static [u8]> {
    // SAFETY: name_z 为 NUL 结尾字面量（调用方仅传 "ZD_VSEAT_FD\0"）。
    let p = unsafe { zd_c_vseat_getenv(name_z.as_ptr()) };
    if p.is_null() {
        return None;
    }
    // SAFETY: p 指向进程环境字符串（进程生命周期有效、NUL 结尾）；只读到首个 NUL。
    Some(unsafe { cstr(p) })
}

/// C `unsetenv(name)`。
pub fn vseat_unsetenv(name_z: &[u8]) -> i32 {
    // SAFETY: name_z 为 NUL 结尾字面量。
    unsafe { zd_c_vseat_unsetenv(name_z.as_ptr()) }
}

// --- 匿名字节映射（对应 C vseat 区的 gate6 mmap/munmap 临时缓冲） ---

/// `gate6` 匿名 mmap 映射（Drop 时 munmap）。地址在对象存续期间有效且独占。
pub struct AnonMap {
    addr: usize,
    len: usize,
}

impl AnonMap {
    pub fn addr(&self) -> usize {
        self.addr
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn as_slice(&self) -> &[u8] {
        if self.addr == 0 || self.len == 0 {
            return &[];
        }
        // SAFETY: addr/len 来自本对象在 anon_map 中的匿名映射（本进程私有、未被释放），
        // 只读切片生命周期绑定 &self。
        unsafe { core::slice::from_raw_parts(self.addr as *const u8, self.len) }
    }
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        if self.addr == 0 || self.len == 0 {
            return &mut [];
        }
        // SAFETY: 同 as_slice；&mut self 保证本次可变借用独占。
        unsafe { core::slice::from_raw_parts_mut(self.addr as *mut u8, self.len) }
    }
}

impl Drop for AnonMap {
    fn drop(&mut self) {
        if self.addr != 0 && self.len != 0 {
            let _ = gate6(
                crate::vseat_abi::NR_MUNMAP,
                self.addr as i64,
                self.len as i64,
                0,
                0,
                0,
                0,
            );
        }
    }
}

/// C `gate6(__NR_mmap, 0, len, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0)`。
/// 失败返回 `Err(负 errno)`（对应 C `mp < 0 && mp > -4096`）。
pub fn anon_map(len: usize) -> Result<AnonMap, i64> {
    let r = gate6(
        crate::vseat_abi::NR_MMAP,
        0,
        len as i64,
        crate::vseat_abi::PROT_READ | crate::vseat_abi::PROT_WRITE,
        crate::vseat_abi::MAP_PRIVATE | crate::vseat_abi::MAP_ANONYMOUS,
        -1,
        0,
    );
    if r < 0 && r > -4096 {
        Err(r)
    } else {
        Ok(AnonMap {
            addr: r as usize,
            len,
        })
    }
}

// --- vseat C 签名导出（13 个入口；逐入口 ABI 自检 fail-closed） ---

// SAFETY: C 侧按 zd_vseat_bridge.h 原型传参；仅标量/有效指针；指针参数在本跳板内转为切片。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_fd_is_seat(fd: i32) -> i32 {
    if !vseat_abi_ok() {
        return 0;
    }
    crate::vseat::fd_is_seat(fd)
}

// SAFETY: 无参数；ABI 失配时不配置（fail-closed 由调用方既有未配置语义承担）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_init() {
    if !vseat_abi_ok() {
        return;
    }
    crate::vseat::init();
}

// SAFETY: 无参数。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_seat_pre_exec() {
    if !vseat_abi_ok() {
        return;
    }
    crate::vseat::seat_pre_exec();
}

// SAFETY: 无参数。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_seat_remap_after_exec() {
    if !vseat_abi_ok() {
        return;
    }
    crate::vseat::seat_remap_after_exec();
}

// SAFETY: st 为 C 栈上 struct stat 指针（128 字节可写）；ABI 失配时写全零保证不泄漏未初始化栈。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_fill_fake_stat(st: *mut abi::Stat) {
    if st.is_null() {
        return;
    }
    if !vseat_abi_ok() {
        *st = abi::Stat::zeroed();
        return;
    }
    crate::vseat::fill_fake_stat(&mut *st);
}

// SAFETY: sx 为 C 栈上 struct zd_vseat_statx 指针（256 字节可写；布局已 ABI 自检）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_fill_fake_statx(sx: *mut abi::VseatStatx) {
    if sx.is_null() {
        return;
    }
    if !vseat_abi_ok() {
        *sx = abi::VseatStatx::zeroed();
        return;
    }
    crate::vseat::fill_fake_statx(&mut *sx);
}

// SAFETY: path 为 C 侧 NUL 结尾 guest 路径；out/cap 为 C 栈缓冲（ZD_MAX_PATH）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_guest_norm(
    dirfd: i32,
    path: *const u8,
    out: *mut u8,
    cap: usize,
) -> i32 {
    if !vseat_abi_ok() {
        return -abi::EIO;
    }
    if path.is_null() || out.is_null() {
        return -abi::EIO;
    }
    crate::vseat::guest_norm(dirfd, cstr(path), slice_mut(out, cap))
}

// SAFETY: 纯标量参数。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_open_seat_stream(oflags: i32) -> i64 {
    if !vseat_abi_ok() {
        return -(abi::EIO as i64);
    }
    crate::vseat::open_seat_stream(oflags)
}

// SAFETY: arg 为 guest 地址（内核/process_vm 校验，不解引用）；uc 为 SIGSYS 上下文指针。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_handle_ioctl(
    fd: i32,
    request: u64,
    arg: *mut u8,
    uc: *const u8,
) -> i64 {
    if !vseat_abi_ok() {
        return -(abi::EIO as i64);
    }
    crate::vseat::handle_ioctl(fd, request, arg as usize, uc as usize)
}

// SAFETY: buf 为 guest 地址（经 gate6/userptr 访问，不解引用）；uc 为 SIGSYS 上下文指针。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_handle_read(
    fd: i32,
    buf: *mut u8,
    count: usize,
    uc: *const u8,
    is_readv: i32,
    a3: i64,
) -> i64 {
    if !vseat_abi_ok() {
        return -(abi::EIO as i64);
    }
    crate::vseat::handle_read(fd, buf as usize, count, uc as usize, is_readv != 0, a3)
}

// SAFETY: buf 为 guest 地址（同 zd_rs_vseat_handle_read）。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_handle_write(
    fd: i32,
    buf: *const u8,
    count: usize,
    uc: *const u8,
    is_writev: i32,
    a3: i64,
) -> i64 {
    if !vseat_abi_ok() {
        return -(abi::EIO as i64);
    }
    crate::vseat::handle_write(fd, buf as usize, count, uc as usize, is_writev != 0, a3)
}

// SAFETY: handled 为 C 栈上 int 输出（可空则用本地哑元）；fds_u 等为 guest 地址整数。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_handle_ppoll_syscall(
    fds_u: i64,
    nfds_l: i64,
    tmo_u: i64,
    sig_u: i64,
    sigsize: i64,
    handled: *mut i32,
) -> i64 {
    let mut dummy = 0i32;
    let h: &mut i32 = if handled.is_null() {
        &mut dummy
    } else {
        &mut *handled
    };
    if !vseat_abi_ok() {
        *h = 0;
        return -(abi::EIO as i64);
    }
    crate::vseat::handle_ppoll_syscall(fds_u, nfds_l, tmo_u, sig_u, sigsize, h)
}

// SAFETY: 同 zd_rs_vseat_handle_ppoll_syscall。
#[no_mangle]
pub unsafe extern "C" fn zd_rs_vseat_handle_epoll_syscall(
    epfd_l: i64,
    events_u: i64,
    maxevents_l: i64,
    timeout_arg: i64,
    sig_u: i64,
    sigsize: i64,
    is_pwait2: i32,
    handled: *mut i32,
) -> i64 {
    let mut dummy = 0i32;
    let h: &mut i32 = if handled.is_null() {
        &mut dummy
    } else {
        &mut *handled
    };
    if !vseat_abi_ok() {
        *h = 0;
        return -(abi::EIO as i64);
    }
    crate::vseat::handle_epoll_syscall(
        epfd_l,
        events_u,
        maxevents_l,
        timeout_arg,
        sig_u,
        sigsize,
        is_pwait2 != 0,
        h,
    )
}

// ---------------------------------------------------------------------------
// 宿主机链接桩（非 Android 的 std 构建：cargo test / 差分驱动）
// ---------------------------------------------------------------------------
// host 测试不进入 C 引擎：任何误触引擎态的调用 fail-closed（gate6 返回 -ENOSYS，
// ABI 自检失配 → 所有 zd_rs_* 入口返回 -EIO）。Android 目标（aarch64-linux-android）
// 不编这些桩，由 zd_sv.c 的 `#ifdef ZD_RESOLVE_RUST` glue 提供真实实现。
#[cfg(all(feature = "std", not(target_os = "android")))]
mod host_stubs {
    use crate::abi;

    #[export_name = "zd_c_gate6"]
    pub extern "C" fn stub_gate6(
        _nr: i64,
        _a0: i64,
        _a1: i64,
        _a2: i64,
        _a3: i64,
        _a4: i64,
        _a5: i64,
    ) -> i64 {
        -(abi::ENOSYS as i64)
    }
    #[export_name = "zd_c_abort"]
    pub extern "C" fn stub_abort() -> ! {
        loop {}
    }
    #[export_name = "zd_c_stat_inc"]
    pub extern "C" fn stub_stat_inc(_which: i32) {}
    #[export_name = "zd_c_abi_const"]
    pub extern "C" fn stub_abi_const(_idx: i32) -> i64 {
        -1
    }
    #[export_name = "zd_c_nbinds"]
    pub extern "C" fn stub_nbinds() -> i32 {
        0
    }
    #[export_name = "zd_c_binds_ptr"]
    pub extern "C" fn stub_binds_ptr() -> *const abi::BindEnt {
        core::ptr::null()
    }
    #[export_name = "zd_c_ensure_bindfd"]
    pub extern "C" fn stub_ensure_bindfd(_idx: i32) {}
    #[export_name = "zd_c_rootfd"]
    pub extern "C" fn stub_rootfd() -> i32 {
        -1
    }
    #[export_name = "zd_c_ensure_rootfd"]
    pub extern "C" fn stub_ensure_rootfd() {}
    #[export_name = "zd_c_root_host_ptr"]
    pub extern "C" fn stub_root_host_ptr() -> *const u8 {
        b"\0".as_ptr()
    }
    #[export_name = "zd_c_guest_cwd_ptr"]
    pub extern "C" fn stub_guest_cwd_ptr() -> *const u8 {
        b"/\0".as_ptr()
    }
    #[export_name = "zd_c_guest_exe_ptr"]
    pub extern "C" fn stub_guest_exe_ptr() -> *const u8 {
        b"\0".as_ptr()
    }
    #[export_name = "zd_c_exec_exe_host_ptr"]
    pub extern "C" fn stub_exec_exe_host_ptr() -> *mut u8 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_exe_guest_ptr"]
    pub extern "C" fn stub_exec_exe_guest_ptr() -> *mut u8 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_is_internal_fd"]
    pub extern "C" fn stub_is_internal_fd(_fd: i32) -> i32 {
        0
    }
    #[export_name = "zd_c_zfd_alive"]
    pub extern "C" fn stub_zfd_alive(_fd: i32) -> i32 {
        0
    }
    #[export_name = "zd_c_vseat_fd_is_seat"]
    pub extern "C" fn stub_vseat_fd_is_seat(_fd: i32) -> i32 {
        0
    }
    #[export_name = "zd_c_vseat_configured"]
    pub extern "C" fn stub_vseat_configured() -> i32 {
        0
    }
    #[export_name = "zd_c_vseat_active_ok"]
    pub extern "C" fn stub_vseat_active_ok() -> i32 {
        0
    }
    #[export_name = "zd_c_zgetpid"]
    pub extern "C" fn stub_zgetpid() -> i32 {
        0
    }
    #[export_name = "zd_c_zgettid"]
    pub extern "C" fn stub_zgettid() -> i32 {
        0
    }
    #[export_name = "zd_c_user_write"]
    pub extern "C" fn stub_user_write(_udst: *mut u8, _src: *const u8, _len: usize) -> i32 {
        -abi::EFAULT
    }

    #[export_name = "zd_c_exec_abi_const"]
    pub extern "C" fn stub_exec_abi_const(_idx: i32) -> i64 {
        -1
    }
    #[export_name = "zd_c_addr_gate_start"]
    pub extern "C" fn stub_addr_gate_start() -> u64 {
        0
    }
    #[export_name = "zd_c_addr_gate_end"]
    pub extern "C" fn stub_addr_gate_end() -> u64 {
        0
    }
    #[export_name = "zd_c_addr_sigsys_handler"]
    pub extern "C" fn stub_addr_sigsys_handler() -> u64 {
        0
    }
    #[export_name = "zd_c_addr_exec_trampoline"]
    pub extern "C" fn stub_addr_exec_trampoline() -> u64 {
        0
    }
    #[export_name = "zd_c_exec_nregions_ptr"]
    pub extern "C" fn stub_exec_nregions_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_regions_ptr"]
    pub extern "C" fn stub_exec_regions_ptr() -> *mut abi::ExecRegion {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_stack_region_ptr"]
    pub extern "C" fn stub_exec_stack_region_ptr() -> *mut abi::ExecRegion {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_pending_stack_addr_ptr"]
    pub extern "C" fn stub_pending_stack_addr_ptr() -> *mut u64 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_pending_stack_len_ptr"]
    pub extern "C" fn stub_pending_stack_len_ptr() -> *mut u64 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_base_maps_ptr"]
    pub extern "C" fn stub_base_maps_ptr() -> *mut abi::ExecRegion {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_nbase_maps_ptr"]
    pub extern "C" fn stub_nbase_maps_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_base_maps_ready_ptr"]
    pub extern "C" fn stub_base_maps_ready_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_base_maps_overflow_ptr"]
    pub extern "C" fn stub_base_maps_overflow_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_base_brk_ptr"]
    pub extern "C" fn stub_base_brk_ptr() -> *mut u64 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_base_brk_valid_ptr"]
    pub extern "C" fn stub_base_brk_valid_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_reclaim_keep_ptr"]
    pub extern "C" fn stub_reclaim_keep_ptr() -> *mut abi::ExecRegion {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_reclaim_nkeep_ptr"]
    pub extern "C" fn stub_reclaim_nkeep_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_kill_owner_ptr"]
    pub extern "C" fn stub_exec_kill_owner_ptr() -> *mut u64 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_lock_owner_ptr"]
    pub extern "C" fn stub_exec_lock_owner_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_notify_page_ptr"]
    pub extern "C" fn stub_exec_notify_page_ptr() -> *mut usize {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_notify_active_ptr"]
    pub extern "C" fn stub_exec_notify_active_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_spawn_child_ptr"]
    pub extern "C" fn stub_spawn_child_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_arg_buf_ptr"]
    pub extern "C" fn stub_exec_arg_buf_ptr() -> *mut u8 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_argv_copy_ptr"]
    pub extern "C" fn stub_exec_argv_copy_ptr() -> *mut usize {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_env_copy_ptr"]
    pub extern "C" fn stub_exec_env_copy_ptr() -> *mut usize {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_new_argv_ptr"]
    pub extern "C" fn stub_exec_new_argv_ptr() -> *mut usize {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_new_env_ptr"]
    pub extern "C" fn stub_exec_new_env_ptr() -> *mut usize {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_exec_shebang_row_ptr"]
    pub extern "C" fn stub_exec_shebang_row_ptr(_depth: i32) -> *mut usize {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_random_ptr"]
    pub extern "C" fn stub_random_ptr() -> *mut u8 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_aux_pagesz"]
    pub extern "C" fn stub_aux_pagesz() -> u64 {
        0
    }
    #[export_name = "zd_c_aux_hwcap"]
    pub extern "C" fn stub_aux_hwcap() -> u64 {
        0
    }
    #[export_name = "zd_c_aux_hwcap2"]
    pub extern "C" fn stub_aux_hwcap2() -> u64 {
        0
    }
    #[export_name = "zd_c_aux_clktck"]
    pub extern "C" fn stub_aux_clktck() -> u64 {
        0
    }
    #[export_name = "zd_c_aux_sysinfo_ehdr"]
    pub extern "C" fn stub_aux_sysinfo_ehdr() -> u64 {
        0
    }
    #[export_name = "zd_c_aux_uid"]
    pub extern "C" fn stub_aux_uid() -> u64 {
        0
    }
    #[export_name = "zd_c_aux_euid"]
    pub extern "C" fn stub_aux_euid() -> u64 {
        0
    }
    #[export_name = "zd_c_aux_gid"]
    pub extern "C" fn stub_aux_gid() -> u64 {
        0
    }
    #[export_name = "zd_c_aux_egid"]
    pub extern "C" fn stub_aux_egid() -> u64 {
        0
    }
    #[export_name = "zd_c_guest_sigacts_ptr"]
    pub extern "C" fn stub_guest_sigacts_ptr() -> *mut abi::GuestSigaction {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_ntimers_ptr"]
    pub extern "C" fn stub_ntimers_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_timer_ids_ptr"]
    pub extern "C" fn stub_timer_ids_ptr() -> *mut i32 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_guest_exe_mut_ptr"]
    pub extern "C" fn stub_guest_exe_mut_ptr() -> *mut u8 {
        core::ptr::null_mut()
    }
    #[export_name = "zd_c_guest_cwd_mut_ptr"]
    pub extern "C" fn stub_guest_cwd_mut_ptr() -> *mut u8 {
        // SAFETY: 返回宿主桩 b"/ " 静态缓冲（非 Android 构建的 fail-closed 语义）。
        b"/ ".as_ptr() as *mut u8
    }
    #[export_name = "zd_c_vseat_seat_pre_exec"]
    pub extern "C" fn stub_vseat_seat_pre_exec() {
        ()
    }
    #[export_name = "zd_c_vseat_seat_remap_after_exec"]
    pub extern "C" fn stub_vseat_seat_remap_after_exec() {
        ()
    }
    #[export_name = "zd_c_uc_set_sp"]
    pub extern "C" fn stub_uc_set_sp(_uc: *mut u8, _sp: u64) {
        ()
    }
    #[export_name = "zd_c_uc_set_pc"]
    pub extern "C" fn stub_uc_set_pc(_uc: *mut u8, _pc: u64) {
        ()
    }

    #[export_name = "zd_c_vabi_const"]
    pub extern "C" fn stub_vabi_const(_idx: i32) -> i64 {
        -1
    }
    #[export_name = "zd_c_vseat_field"]
    pub extern "C" fn stub_vseat_field(_idx: i32) -> i64 {
        0
    }
    #[export_name = "zd_c_vseat_set_field"]
    pub extern "C" fn stub_vseat_set_field(_idx: i32, _v: i64) {
        ()
    }
    #[export_name = "zd_c_vseat_getenv"]
    pub extern "C" fn stub_vseat_getenv(_name: *const u8) -> *const u8 {
        core::ptr::null()
    }
    #[export_name = "zd_c_vseat_unsetenv"]
    pub extern "C" fn stub_vseat_unsetenv(_name: *const u8) -> i32 {
        0
    }
    #[export_name = "zd_c_uc_sigmask_get"]
    pub extern "C" fn stub_uc_sigmask_get(_uc: *const u8) -> u64 {
        0
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    #[test]
    fn host_stub_exec_abi_selfcheck_fails_closed() {
        // 宿主机桩的 zd_c_exec_abi_const 恒返回 -1 → exec ABI 自检失配 → 入口 fail-closed。
        assert!(!exec_abi_ok());
        assert_eq!(zd_rs_exec_abi_selfcheck(), 1);
        // SAFETY: 无参数纯函数；ABI 失配时应返回 -EIO。
        assert_eq!(unsafe { zd_rs_zgettid() }, -abi::EIO);
        assert_eq!(zd_rs_exec_impl_id.len(), 26);
        assert_eq!(&zd_rs_exec_impl_id[..25], b"ZD_EXEC_IMPL=rust-exec-m4");
    }

    #[test]
    fn host_stub_vseat_abi_selfcheck_fails_closed() {
        // 宿主机桩的 zd_c_vabi_const 恒返回 -1 → vseat ABI 自检失配 → 入口 fail-closed。
        assert!(!vseat_abi_ok());
        assert_eq!(zd_rs_vseat_abi_selfcheck(), 1);
        // SAFETY: 无指针参数；ABI 失配 → 0（非 seat，fail-closed）。
        assert_eq!(unsafe { zd_rs_vseat_fd_is_seat(0) }, 0);
        // SAFETY: 同上；ABI 失配 → -EIO。
        assert_eq!(unsafe { zd_rs_vseat_open_seat_stream(0) }, -(abi::EIO as i64));
        let mut h = 7i32;
        // SAFETY: handled 指向有效局部 i32；ABI 失配 → -EIO 且 *handled 归零。
        assert_eq!(
            unsafe { zd_rs_vseat_handle_ppoll_syscall(0, 1, 0, 0, 0, &mut h) },
            -(abi::EIO as i64)
        );
        assert_eq!(h, 0);
        assert_eq!(zd_rs_vseat_impl_id.len(), 29);
        assert_eq!(&zd_rs_vseat_impl_id[..28], b"ZD_VSEAT_IMPL=rust-vseat-m45");
    }

    #[test]
    fn host_stub_abi_selfcheck_fails_closed() {
        // 宿主机桩的 zd_c_abi_const 恒返回 -1 → 自检失配 → 全部 zd_rs_* 入口 fail-closed。
        assert!(!abi_ok());
        assert_eq!(zd_rs_resolve_abi_selfcheck(), 1);
        let mut out = [0u8; 8];
        // SAFETY: 测试缓冲 out 有效且长度 8；ABI 失配的入口应直接返回 -EIO 且不写缓冲。
        let r = unsafe { zd_rs_fd_to_host_path(0, out.as_mut_ptr(), out.len()) };
        assert_eq!(r, -abi::EIO);
        assert_eq!(zd_rs_resolve_impl_id.len(), 32);
        assert_eq!(&zd_rs_resolve_impl_id[..31], b"ZD_RESOLVE_IMPL=rust-resolve-m3");
    }
}
