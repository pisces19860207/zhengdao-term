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
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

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
