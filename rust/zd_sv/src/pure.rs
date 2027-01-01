// 证道终端第一方原型 · zd_sv M5 pure glue（纯 Rust 构建的 zd_c_* 引擎态实现）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// 仅 feature = "pure" 且 Android 目标编译：把 sys.rs / 各模块引用的 zd_c_* 引擎态
// glue 全部落到 crate::state 的 Rust 静态与 tramp.rs 汇编，替代 zd_sv.c 的 glue 段。
// 语义与 zd_sv.c:10321-11245 的 glue 逐项一致：
// - zd_c_*_const：与 abi::ABI_EXPECT / exec_abi::EXEC_ABI_EXPECT / vseat_abi::VSEAT_ABI_EXPECT
//   同表（表值在 M3/M4/M4.5 混合构建中经真实 C 头文件核验；纯构建为接线自检）；
// - 指针访问器返回 state.rs 静态基址（布局由 _Static_assert/const assert 锁定）。

#![allow(clippy::missing_safety_doc)]

use crate::abi;
use crate::exec_abi as ee;
use crate::m5abi as m;
use crate::state;
use crate::tramp;

// ---------------------------------------------------------------------------
// gate / abort / panic 兼容
// ---------------------------------------------------------------------------

/// C `zd_c_gate6`（zd_sv.c:10334）：引擎私有 raw syscall 门。
#[no_mangle]
pub extern "C" fn zd_c_gate6(nr: i64, a0: i64, a1: i64, a2: i64, a3: i64, a4: i64, a5: i64) -> i64 {
    tramp::gate6(nr, a0, a1, a2, a3, a4, a5)
}

/// C `zd_c_abort`（zd_sv.c:10345）。
#[no_mangle]
pub extern "C" fn zd_c_abort() {
    let _ = tramp::gate6(m::NR_EXIT_GROUP, 127, 0, 0, 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

/// Rust no_std 静态库的 .eh_frame 引用该符号（panic=abort，从不展开）；空桩满足
/// BIND_NOW 加载期解析，与 C glue 的同名桩一致（zd_sv.c:10341）。
/// `embed`（M6a 静态内嵌启动器）：启动器 std 二进制自带 `rust_eh_personality`，
/// 本桩不再导出，避免静态库目标文件与 std 同名符号重复。
#[cfg(not(feature = "embed"))]
#[no_mangle]
pub extern "C" fn rust_eh_personality() {}

/// C `zd_c_stat_inc`（zd_sv.c:10352）。
#[no_mangle]
pub extern "C" fn zd_c_stat_inc(which: i32) {
    if state::STATS_ENABLED.load(core::sync::atomic::Ordering::Relaxed) == 0 {
        return;
    }
    state::stats_inc(which as usize);
}

// ---------------------------------------------------------------------------
// resolve ABI 常量表（44 项；与 zd_resolve_bridge.h / abi::ABI_EXPECT 同序）
// ---------------------------------------------------------------------------

/// C `zd_c_abi_const`（zd_sv.c:10365）。
#[no_mangle]
pub extern "C" fn zd_c_abi_const(idx: i32) -> i64 {
    let t = crate::abi::ABI_EXPECT;
    if (idx as usize) < t.len() {
        t[idx as usize]
    } else {
        -1
    }
}

#[no_mangle]
pub extern "C" fn zd_c_nbinds() -> i32 {
    // SAFETY: 读 g_nbinds（初始化后只读，bind 解析期单线程）。
    unsafe { *state::G_NBINDS.get() }
}

/// C `zd_c_binds_ptr`（zd_sv.c:10421）。
#[no_mangle]
pub extern "C" fn zd_c_binds_ptr() -> *const abi::BindEnt {
    // SAFETY: 返回 g_binds 基址（静态数组）。
    unsafe { state::G_BINDS.get() as *const abi::BindEnt }
}

#[no_mangle]
pub extern "C" fn zd_c_ensure_bindfd(idx: i32) {
    // SAFETY: idx 由调用方按 0..g_nbinds 界定（C 同语义）。
    unsafe {
        let n = *state::G_NBINDS.get();
        if idx < 0 || idx >= n {
            return;
        }
        let arr = state::G_BINDS.get();
        let b = &mut (*arr)[idx as usize];
        if b.fd >= 0 && crate::sys::zfd_alive(b.fd) {
            return;
        }
        let host = crate::util::zslen_slice(&b.host);
        let nf = tramp::gate6(
            m::NR_OPENAT,
            abi::AT_FDCWD as i64,
            host.as_ptr() as i64,
            (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC) as i64,
            0,
            0,
            0,
        ) as i32;
        if nf >= 0 {
            b.fd = state::zclaim_internal_fd_raw(nf);
        }
    }
}

#[no_mangle]
pub extern "C" fn zd_c_rootfd() -> i32 {
    // SAFETY: 读 g_rootfd。
    unsafe { *state::G_ROOTFD.get() }
}

#[no_mangle]
pub extern "C" fn zd_c_ensure_rootfd() {
    // SAFETY: 与 C ensure_rootfd（zd_sv.c:1092）同语义。
    unsafe {
        let fd = *state::G_ROOTFD.get();
        if fd >= 0 && crate::sys::zfd_alive(fd) {
            return;
        }
        let rhb = *state::G_ROOT_HOST.get();
        let host = crate::util::zslen_slice(&rhb);
        let nf = tramp::gate6(
            m::NR_OPENAT,
            abi::AT_FDCWD as i64,
            host.as_ptr() as i64,
            (abi::O_PATH | abi::O_DIRECTORY | abi::O_CLOEXEC) as i64,
            0,
            0,
            0,
        ) as i32;
        if nf >= 0 {
            *state::G_ROOTFD.get() = state::zclaim_internal_fd_raw(nf);
        }
    }
}

/// C `zd_c_root_host_ptr`（zd_sv.c:10441）。
#[no_mangle]
pub extern "C" fn zd_c_root_host_ptr() -> *const u8 {
    // SAFETY: 返回 g_root_host 基址（512 字节静态）。
    unsafe { state::G_ROOT_HOST.get() as *const u8 }
}

/// C `zd_c_guest_cwd_ptr`（zd_sv.c:10446）。
#[no_mangle]
pub extern "C" fn zd_c_guest_cwd_ptr() -> *const u8 {
    // SAFETY: 返回 g_guest_cwd 基址（2048 字节静态）。
    unsafe { state::G_GUEST_CWD.get() as *const u8 }
}

/// M5 dispatch 专用：g_guest_cwd 可写基址（fchdir/chdir 更新逻辑 cwd）。
#[no_mangle]
pub extern "C" fn zd_c_guest_cwd_mut_ptr() -> *mut u8 {
    // SAFETY: 写方为 dispatch（exec 锁 / handler 单线程上下文）。
    unsafe { state::G_GUEST_CWD.get() as *mut u8 }
}

#[no_mangle]
pub extern "C" fn zd_c_guest_exe_ptr() -> *const u8 {
    // SAFETY: 返回 g_guest_exe 基址。
    unsafe { state::G_GUEST_EXE.get() as *const u8 }
}

#[no_mangle]
pub extern "C" fn zd_c_exec_exe_host_ptr() -> *mut u8 {
    // SAFETY: 返回 g_exec_exe_host 基址。
    unsafe { state::G_EXEC_EXE_HOST.get() as *mut u8 }
}

#[no_mangle]
pub extern "C" fn zd_c_exec_exe_guest_ptr() -> *mut u8 {
    // SAFETY: 返回 g_exec_exe_guest 基址。
    unsafe { state::G_EXEC_EXE_GUEST.get() as *mut u8 }
}

#[no_mangle]
pub extern "C" fn zd_c_is_internal_fd(fd: i32) -> i32 {
    if fd < 0 {
        return 0;
    }
    // SAFETY: 读 rootfd/nbinds/binds/vseat 静态。
    unsafe {
        if fd == *state::G_ROOTFD.get() {
            return 1;
        }
        let v = &*state::G_VSEAT.get();
        if v.seat_fd >= 0 && fd == v.seat_fd {
            return 1;
        }
        let n = *state::G_NBINDS.get();
        for i in 0..n as usize {
            if fd == (*state::G_BINDS.get())[i].fd {
                return 1;
            }
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn zd_c_zfd_alive(fd: i32) -> i32 {
    // 不能直接调 crate::sys::zfd_alive（它会回调本 glue 造成无限递归）；
    // 与 C zfd_alive（zd_sv.c:1024）一致，经 gate6(fcntl F_GETFD) 探测。
    if fd < 0 {
        return 0;
    }
    let r = tramp::gate6(m::NR_FCNTL, fd as i64, m::F_GETFD, 0, 0, 0, 0);
    (r >= 0) as i32
}

#[no_mangle]
pub extern "C" fn zd_c_vseat_fd_is_seat(fd: i32) -> i32 {
    crate::vseat::fd_is_seat(fd)
}

#[no_mangle]
pub extern "C" fn zd_c_vseat_configured() -> i32 {
    // SAFETY: 读 g_vseat.configured。
    unsafe { (*state::G_VSEAT.get()).configured }
}

#[no_mangle]
pub extern "C" fn zd_c_vseat_active_ok() -> i32 {
    // SAFETY: 读 g_vseat.active/failed。
    unsafe {
        let v = &*state::G_VSEAT.get();
        (v.active != 0 && v.failed == 0) as i32
    }
}

#[no_mangle]
pub extern "C" fn zd_c_zgetpid() -> i32 {
    tramp::gate6(m::NR_GETPID, 0, 0, 0, 0, 0, 0) as i32
}

#[no_mangle]
pub extern "C" fn zd_c_zgettid() -> i32 {
    tramp::gate6(m::NR_GETTID, 0, 0, 0, 0, 0, 0) as i32
}

#[no_mangle]
pub extern "C" fn zd_c_user_write(udst: *mut u8, src: *const u8, len: usize) -> i32 {
    // SAFETY: 透传给 userptr::user_write（process_vm_writev 语义，与 C glue 一致）；
    // 指针由 C/Rust dispatch 以 guest 地址构造。
    unsafe {
        let src = core::slice::from_raw_parts(src, len);
        crate::userptr::user_write(udst as usize, src)
    }
}

// ---------------------------------------------------------------------------
// exec ABI 常量表（162 项）与 exec 态访问器
// ---------------------------------------------------------------------------

/// C `zd_c_exec_abi_const`（zd_sv.c:10562）。
#[no_mangle]
pub extern "C" fn zd_c_exec_abi_const(idx: i32) -> i64 {
    let t = crate::exec_abi::EXEC_ABI_EXPECT;
    if (idx as usize) < t.len() {
        t[idx as usize]
    } else {
        -1
    }
}

#[no_mangle]
pub extern "C" fn zd_c_exec_nregions_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_exec_nregions。
    unsafe { state::G_EXEC_NREGIONS.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_regions_ptr() -> *mut abi::ExecRegion {
    // SAFETY: 返回 g_exec_regions 基址（4 项）。
    unsafe { state::G_EXEC_REGIONS.get() as *mut abi::ExecRegion }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_stack_region_ptr() -> *mut abi::ExecRegion {
    // SAFETY: 返回 &g_exec_stack_region。
    unsafe { state::G_EXEC_STACK_REGION.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_pending_stack_addr_ptr() -> *mut u64 {
    // SAFETY: 返回 &g_pending_stack_addr。
    unsafe { state::G_PENDING_STACK_ADDR.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_pending_stack_len_ptr() -> *mut u64 {
    // SAFETY: 返回 &g_pending_stack_len。
    unsafe { state::G_PENDING_STACK_LEN.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_base_maps_ptr() -> *mut abi::ExecRegion {
    // SAFETY: 返回 g_base_maps 基址（512 项）。
    unsafe { state::G_BASE_MAPS.get() as *mut abi::ExecRegion }
}
#[no_mangle]
pub extern "C" fn zd_c_nbase_maps_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_nbase_maps。
    unsafe { state::G_NBASE_MAPS.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_base_maps_ready_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_base_maps_ready。
    unsafe { state::G_BASE_MAPS_READY.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_base_maps_overflow_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_base_maps_overflow。
    unsafe { state::G_BASE_MAPS_OVERFLOW.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_base_brk_ptr() -> *mut u64 {
    // SAFETY: 返回 &g_base_brk。
    unsafe { state::G_BASE_BRK.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_base_brk_valid_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_base_brk_valid。
    unsafe { state::G_BASE_BRK_VALID.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_reclaim_keep_ptr() -> *mut abi::ExecRegion {
    // SAFETY: 返回 g_reclaim_keep 基址（8 项）。
    unsafe { state::G_RECLAIM_KEEP.get() as *mut abi::ExecRegion }
}
#[no_mangle]
pub extern "C" fn zd_c_reclaim_nkeep_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_reclaim_nkeep。
    unsafe { state::G_RECLAIM_NKEEP.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_kill_owner_ptr() -> *mut u64 {
    // SAFETY: 返回 &g_exec_kill_owner（volatile u64 语义，经句柄原子/序贯访问）。
    unsafe { state::G_EXEC_KILL_OWNER.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_lock_owner_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_exec_lock_owner。
    unsafe { state::G_EXEC_LOCK_OWNER.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_notify_page_ptr() -> *mut usize {
    // SAFETY: 返回 &g_exec_notify_page。
    unsafe { state::G_EXEC_NOTIFY_PAGE.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_notify_active_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_exec_notify_active。
    unsafe { state::G_EXEC_NOTIFY_ACTIVE.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_spawn_child_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_spawn_child。
    unsafe { state::G_SPAWN_CHILD.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_arg_buf_ptr() -> *mut u8 {
    // SAFETY: 返回 g_exec_arg_buf 基址（512KiB 静态）。
    unsafe { state::G_EXEC_ARG_BUF.get() as *mut u8 }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_argv_copy_ptr() -> *const *const u8 {
    // SAFETY: 返回 g_exec_argv_copy 基址（16384 槽）。
    unsafe { state::G_EXEC_ARGV_COPY.get() as *const *const u8 }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_env_copy_ptr() -> *const *const u8 {
    // SAFETY: 返回 g_exec_env_copy 基址。
    unsafe { state::G_EXEC_ENV_COPY.get() as *const *const u8 }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_new_argv_ptr() -> *mut u64 {
    // SAFETY: 返回 g_exec_new_argv 基址。
    unsafe { state::G_EXEC_NEW_ARGV.get() as *mut u64 }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_new_env_ptr() -> *mut u64 {
    // SAFETY: 返回 g_exec_new_env 基址。
    unsafe { state::G_EXEC_NEW_ENV.get() as *mut u64 }
}
#[no_mangle]
pub extern "C" fn zd_c_exec_shebang_row_ptr(depth: i32) -> *mut *mut u8 {
    if depth < 0 || depth > ee::ZD_MAX_SHEBANG_DEPTH as i32 {
        return core::ptr::null_mut();
    }
    // SAFETY: depth ∈ [0,5]；g_exec_shebang_argv 为 6 行 × 16384 槽静态数组。
    unsafe {
        let arr = state::G_EXEC_SHEBANG.get();
        (*arr)[depth as usize].as_mut_ptr() as *mut *mut u8
    }
}
#[no_mangle]
pub extern "C" fn zd_c_random_ptr() -> *mut u8 {
    // SAFETY: 返回 g_random 基址（16 字节）。
    unsafe { state::G_RANDOM.get() as *mut u8 }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_pagesz() -> u64 {
    // SAFETY: 读 g_pagesz。
    unsafe { *state::G_PAGESZ.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_hwcap() -> u64 {
    // SAFETY: 读 g_hwcap。
    unsafe { *state::G_HWCAP.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_hwcap2() -> u64 {
    // SAFETY: 读 g_hwcap2。
    unsafe { *state::G_HWCAP2.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_clktck() -> u64 {
    // SAFETY: 读 g_clktck。
    unsafe { *state::G_CLKTCK.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_sysinfo_ehdr() -> u64 {
    // SAFETY: 读 g_sysinfo_ehdr。
    unsafe { *state::G_SYSINFO_EHDR.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_uid() -> u64 {
    // SAFETY: 读 g_uid。
    unsafe { *state::G_UID.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_euid() -> u64 {
    // SAFETY: 读 g_euid。
    unsafe { *state::G_EUID.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_gid() -> u64 {
    // SAFETY: 读 g_gid。
    unsafe { *state::G_GID.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_aux_egid() -> u64 {
    // SAFETY: 读 g_egid。
    unsafe { *state::G_EGID.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_guest_sigacts_ptr() -> *mut abi::GuestSigaction {
    // SAFETY: 返回 g_guest_sigacts 基址（65 项）。
    unsafe { state::G_GUEST_SIGACTS.get() as *mut abi::GuestSigaction }
}
#[no_mangle]
pub extern "C" fn zd_c_ntimers_ptr() -> *mut i32 {
    // SAFETY: 返回 &g_ntimers。
    unsafe { state::G_NTIMERS.get() }
}
#[no_mangle]
pub extern "C" fn zd_c_timer_ids_ptr() -> *mut i32 {
    // SAFETY: 返回 g_timer_ids 基址（64 项）。
    unsafe { state::G_TIMER_IDS.get() as *mut i32 }
}
#[no_mangle]
pub extern "C" fn zd_c_guest_exe_mut_ptr() -> *mut u8 {
    // SAFETY: 返回 g_guest_exe 可写基址。
    unsafe { state::G_GUEST_EXE.get() as *mut u8 }
}

#[no_mangle]
pub extern "C" fn zd_c_addr_gate_start() -> u64 {
    // 函数项直接转裸指针取代码地址（不能用 `&fn_item`：那是 ZST 函数项地址，不是符号地址）。
    tramp::zdsv_gate_start as *const () as u64
}
#[no_mangle]
pub extern "C" fn zd_c_addr_gate_end() -> u64 {
    // SAFETY: addr_of! 取 extern 静态符号地址而不解引用（同 4GB 段内由 install_filter 校验）。
    unsafe { core::ptr::addr_of!(tramp::zdsv_gate_end_sym) as u64 }
}
#[no_mangle]
pub extern "C" fn zd_c_addr_sigsys_handler() -> u64 {
    crate::signal::sigsys_handler as *const () as u64
}
#[no_mangle]
pub extern "C" fn zd_c_addr_exec_trampoline() -> u64 {
    tramp::zdsv_exec_trampoline as *const () as u64
}

#[no_mangle]
pub extern "C" fn zd_c_vseat_seat_pre_exec() {
    crate::vseat::seat_pre_exec();
}
#[no_mangle]
pub extern "C" fn zd_c_vseat_seat_remap_after_exec() {
    crate::vseat::seat_remap_after_exec();
}

/// C `zd_c_uc_set_sp`（zd_sv.c:10782，aarch64 路径）。
#[no_mangle]
pub extern "C" fn zd_c_uc_set_sp(ucp: *mut u8, sp: u64) {
    if ucp.is_null() {
        return;
    }
    // SAFETY: uc 来自 SIGSYS 上下文（调用期间有效）；偏移经探针核验。
    unsafe { (ucp.add(m::OFF_MCONTEXT_SP as usize) as *mut u64).write(sp) }
}

/// C `zd_c_uc_set_pc`（zd_sv.c:10792，aarch64 路径）。
#[no_mangle]
pub extern "C" fn zd_c_uc_set_pc(ucp: *mut u8, pc: u64) {
    if ucp.is_null() {
        return;
    }
    // SAFETY: 同上。
    unsafe { (ucp.add(m::OFF_MCONTEXT_PC as usize) as *mut u64).write(pc) }
}

// ---------------------------------------------------------------------------
// vseat ABI 常量表（212 项）与 g_vseat 访问器
// ---------------------------------------------------------------------------

/// C `zd_c_vabi_const`（zd_sv.c:10912）。
#[no_mangle]
pub extern "C" fn zd_c_vabi_const(idx: i32) -> i64 {
    let t = crate::vseat_abi::VSEAT_ABI_EXPECT;
    if (idx as usize) < t.len() {
        t[idx as usize]
    } else {
        -1
    }
}

/// C `zd_c_vseat_field`（zd_sv.c:11132）。
#[no_mangle]
pub extern "C" fn zd_c_vseat_field(idx: i32) -> i64 {
    // SAFETY: 读 g_vseat 字段（index 0-7 与 sys.rs 注释一致）。
    unsafe {
        let v = &*state::G_VSEAT.get();
        match idx {
            0 => v.configured as i64,
            1 => v.active as i64,
            2 => v.failed as i64,
            3 => v.have_stream_id as i64,
            4 => v.seat_fd as i64,
            5 => v.stream_dev as i64,
            6 => v.stream_ino as i64,
            7 => v.map as i64,
            _ => 0,
        }
    }
}

/// C `zd_c_vseat_set_field`（zd_sv.c:11147）。
#[no_mangle]
pub extern "C" fn zd_c_vseat_set_field(idx: i32, v: i64) {
    // SAFETY: 写 g_vseat 字段（vseat_init / exec 重映射期单线程）。
    unsafe {
        let p = state::G_VSEAT.get();
        match idx {
            0 => (*p).configured = v as i32,
            1 => (*p).active = v as i32,
            2 => (*p).failed = v as i32,
            3 => (*p).have_stream_id = v as i32,
            4 => (*p).seat_fd = v as i32,
            5 => (*p).stream_dev = v as u64,
            6 => (*p).stream_ino = v as u64,
            7 => (*p).map = v as usize,
            _ => {}
        }
    }
}

/// C `zd_c_vseat_getenv`（zd_sv.c:11162）。
#[no_mangle]
pub extern "C" fn zd_c_vseat_getenv(name: *const u8) -> *const u8 {
    // SAFETY: name 为调用方 NUL 结尾 C 串；返回 libc environ 内指针。
    unsafe { crate::init::init_libc_getenv(name) }
}

/// C `zd_c_vseat_unsetenv`（zd_sv.c:11167）。
#[no_mangle]
pub extern "C" fn zd_c_vseat_unsetenv(name: *const u8) -> i32 {
    // SAFETY: 同上。
    unsafe { crate::init::init_libc_unsetenv(name) }
}

/// C `zd_c_uc_sigmask_get`（zd_sv.c:11172）。
#[no_mangle]
pub extern "C" fn zd_c_uc_sigmask_get(ucp: *const u8) -> u64 {
    if ucp.is_null() {
        return 0;
    }
    // SAFETY: uc 来自 SIGSYS 上下文（调用期间有效）。
    unsafe { (ucp.add(m::OFF_UC_SIGMASK as usize) as *const u64).read() }
}

// ---------------------------------------------------------------------------
// 构建标识串（纯 Rust 臂）
// ---------------------------------------------------------------------------

/// 纯 Rust 引擎标识（run-probe / nm -ao 可见）。
#[no_mangle]
pub static zd_rs_engine_impl_id: [u8; 23] = *b"ZD_ENGINE_IMPL=rust-m5\0";

/// 静态内嵌启动器锚点（M6a，仅 `embed` 静态库）：返回引擎标识串地址，让启动器持有
/// 引用以阻止链接器 `--gc-sections` 丢弃 `ZD_ENGINE_IMPL=rust-m5` 标识（二进制取证用）。
/// 纯 `pure` cdylib（`ffi,pure`）不编译本函数，导出面与 M5 逐字节口径不变。
#[cfg(feature = "embed")]
#[no_mangle]
pub extern "C" fn zd_rs_embed_impl_id() -> *const u8 {
    zd_rs_engine_impl_id.as_ptr()
}

/// 纯 Rust 引擎自检入口（探针/验证脚本读取；非零=异常）。
#[no_mangle]
pub extern "C" fn zd_rs_engine_selfcheck() -> i32 {
    let mut fails = 0i32;
    if !crate::sys::abi_ok() {
        fails += 1;
    }
    if !crate::sys::exec_abi_ok() {
        fails += 1;
    }
    if !crate::sys::vseat_abi_ok() {
        fails += 1;
    }
    fails
}
