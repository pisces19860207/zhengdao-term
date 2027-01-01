// 证道终端第一方原型 · zd_sv M5 引擎全局态（zd_sv::state）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:663-776（g_rootfd/g_binds/g_exec_*/g_vseat/g_stats 等全部静态态）。
// 纯 Rust 构建（feature = "pure"）下本文件的静态即引擎唯一真身（pure.rs 的 zd_c_* glue
// 全部指向这里）；混合构建下引擎态仍由 zd_sv.c 静态承载，本文件仅承载 M5 新增开关
// （fake_root/stats/filter_ready）与 dispatch 的用户 argv 预拷贝缓冲，且本文件的对象
// 在混合构建不被链接（无引用）。
//
// unsafe 边界说明：本文件提供裸指针访问器（与 C 版直接读写 static 等价），逐处 SAFETY；
// 调用方约束与 C 引擎一致（exec 锁串行化 / SIGSYS handler 单线程 / 初始化期单线程）。

use crate::abi;
use crate::sys;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicI32, Ordering};

/// 单写者 + 读取方的裸指针共享包装（语义与 C static 等价）。
pub struct Raw<T>(UnsafeCell<T>);

// SAFETY: Raw<T> 的 get() 仅在引擎态独占语义下调用（与 C static 裸读写等价）；
// 不通过 &Raw<T> 提供并发可变访问，Sync 仅为静态共享可达性所需。
unsafe impl<T> Sync for Raw<T> {}

impl<T> Raw<T> {
    pub const fn new(v: T) -> Self {
        Raw(UnsafeCell::new(v))
    }
    /// SAFETY: 调用方持有引擎态独占语义（与 C 版直接读写 static 相同）。
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn get(&self) -> *mut T {
        self.0.get()
    }
}

// ---------------------------------------------------------------------------
// root / binds
// ---------------------------------------------------------------------------
pub static G_ROOTFD: Raw<i32> = Raw::new(-1);
pub static G_ROOT_HOST: Raw<[u8; 512]> = Raw::new([0; 512]);
pub static G_BINDS: Raw<[abi::BindEnt; 16]> = Raw::new([abi::BindEnt::zeroed(); 16]);
pub static G_NBINDS: Raw<i32> = Raw::new(0);

// ---------------------------------------------------------------------------
// exec 协调态
// ---------------------------------------------------------------------------
pub static G_EXEC_NOTIFY_PAGE: Raw<usize> = Raw::new(0);
pub static G_EXEC_NOTIFY_ACTIVE: Raw<i32> = Raw::new(0);
pub static G_SPAWN_CHILD: Raw<i32> = Raw::new(0);
pub static G_EXEC_REGIONS: Raw<[abi::ExecRegion; 4]> = Raw::new([abi::ExecRegion::zeroed(); 4]);
pub static G_EXEC_NREGIONS: Raw<i32> = Raw::new(0);
pub static G_EXEC_STACK_REGION: Raw<abi::ExecRegion> = Raw::new(abi::ExecRegion::zeroed());
pub static G_PENDING_STACK_ADDR: Raw<u64> = Raw::new(0);
pub static G_PENDING_STACK_LEN: Raw<u64> = Raw::new(0);
pub static G_BASE_MAPS: Raw<[abi::ExecRegion; 512]> = Raw::new([abi::ExecRegion::zeroed(); 512]);
pub static G_NBASE_MAPS: Raw<i32> = Raw::new(0);
pub static G_BASE_MAPS_READY: Raw<i32> = Raw::new(0);
pub static G_BASE_MAPS_OVERFLOW: Raw<i32> = Raw::new(0);
pub static G_BASE_BRK: Raw<u64> = Raw::new(0);
pub static G_BASE_BRK_VALID: Raw<i32> = Raw::new(0);
pub static G_RECLAIM_KEEP: Raw<[abi::ExecRegion; 8]> = Raw::new([abi::ExecRegion::zeroed(); 8]);
pub static G_RECLAIM_NKEEP: Raw<i32> = Raw::new(0);
/// Packed (tgid << 32) | owner_tid；C 用 volatile u64 + __atomic 访问。
pub static G_EXEC_KILL_OWNER: Raw<u64> = Raw::new(0);
pub static G_EXEC_LOCK_OWNER: Raw<i32> = Raw::new(0);
pub static G_EXEC_ARG_BUF: Raw<[u8; 512 * 1024]> = Raw::new([0; 512 * 1024]);
pub static G_EXEC_ARGV_COPY: Raw<[u64; 16384]> = Raw::new([0; 16384]);
pub static G_EXEC_ENV_COPY: Raw<[u64; 16384]> = Raw::new([0; 16384]);
pub static G_EXEC_NEW_ARGV: Raw<[u64; 16384]> = Raw::new([0; 16384]);
pub static G_EXEC_NEW_ENV: Raw<[u64; 16384]> = Raw::new([0; 16384]);
pub static G_EXEC_SHEBANG: Raw<[[u64; 16384]; 6]> = Raw::new([[0; 16384]; 6]);

// ---------------------------------------------------------------------------
// 路径 / exec 捕获缓冲
// ---------------------------------------------------------------------------
pub static G_GUEST_CWD: Raw<[u8; 2048]> = Raw::new({
    let mut b = [0u8; 2048];
    b[0] = b'/';
    b
});
pub static G_GUEST_EXE: Raw<[u8; 2048]> = Raw::new([0; 2048]);
pub static G_EXEC_EXE_HOST: Raw<[u8; 2048]> = Raw::new([0; 2048]);
pub static G_EXEC_EXE_GUEST: Raw<[u8; 2048]> = Raw::new([0; 2048]);

// ---------------------------------------------------------------------------
// stats / auxv / random
// ---------------------------------------------------------------------------
pub static FAKE_ROOT: AtomicI32 = AtomicI32::new(0);
pub static STATS_ENABLED: AtomicI32 = AtomicI32::new(0);
pub static STATS_PID: AtomicI32 = AtomicI32::new(0);
pub static FILTER_READY: AtomicI32 = AtomicI32::new(0);

/// C `struct zd_stats`（zd_sv.c:751）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Stats {
    pub traps: u64,
    pub resolve_calls: u64,
    pub resolve_steps: u64,
    pub symlinks: u64,
    pub fd_lookups: u64,
    pub policy_checks: u64,
    pub exec_calls: u64,
    pub vfork_emul: u64,
    pub clone3_enosys: u64,
    pub nr_counts: [u64; 512],
}

impl Stats {
    pub const fn zeroed() -> Self {
        Stats {
            traps: 0,
            resolve_calls: 0,
            resolve_steps: 0,
            symlinks: 0,
            fd_lookups: 0,
            policy_checks: 0,
            exec_calls: 0,
            vfork_emul: 0,
            clone3_enosys: 0,
            nr_counts: [0; 512],
        }
    }
}

pub static STATS: Raw<Stats> = Raw::new(Stats::zeroed());

pub static G_PAGESZ: Raw<u64> = Raw::new(4096);
pub static G_HWCAP: Raw<u64> = Raw::new(0);
pub static G_HWCAP2: Raw<u64> = Raw::new(0);
pub static G_CLKTCK: Raw<u64> = Raw::new(0);
pub static G_SYSINFO_EHDR: Raw<u64> = Raw::new(0);
pub static G_UID: Raw<u64> = Raw::new(0);
pub static G_EUID: Raw<u64> = Raw::new(0);
pub static G_GID: Raw<u64> = Raw::new(0);
pub static G_EGID: Raw<u64> = Raw::new(0);
pub static G_RANDOM: Raw<[u8; 16]> = Raw::new([0; 16]);

/// guest UTS nodename（fake-root 下 `uname(2)` 改写用，65 字节 NUL 填充）。
/// 由 `zdsv_init` 从 `ZD_GUEST_HOSTNAME` 规范化写入；初始化后只读。
pub static G_GUEST_HOSTNAME: Raw<[u8; 65]> = Raw::new([0; 65]);

/// 写入 guest hostname（仅 `zdsv_init` 装载期单线程调用）。
pub fn set_guest_hostname(v: &[u8; 65]) {
    // SAFETY: 仅初始化期单线程写入（filter 安装前），之后该静态只读。
    unsafe {
        *G_GUEST_HOSTNAME.get() = *v;
    }
}

/// 读取 guest hostname 副本（65 字节 NUL 填充；不暴露内部裸指针）。
pub fn guest_hostname() -> [u8; 65] {
    // SAFETY: 初始化后只读；按值复制，调用期间无并发写。
    unsafe { *G_GUEST_HOSTNAME.get() }
}

// ---------------------------------------------------------------------------
// timers / guest sigactions / vseat
// ---------------------------------------------------------------------------
pub static G_TIMER_IDS: Raw<[i32; 64]> = Raw::new([0; 64]);
pub static G_NTIMERS: Raw<i32> = Raw::new(0);
pub static G_GUEST_SIGACTS: Raw<[abi::GuestSigaction; 65]> =
    Raw::new([abi::GuestSigaction::zeroed(); 65]);

/// C `struct zd_vseat_state`（zd_sv.c:572）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VseatState {
    pub configured: i32,
    pub active: i32,
    pub failed: i32,
    pub have_stream_id: i32,
    pub seat_fd: i32,
    pub stream_dev: u64,
    pub stream_ino: u64,
    pub map: usize,
}

impl VseatState {
    pub const fn zeroed() -> Self {
        VseatState {
            configured: 0,
            active: 0,
            failed: 0,
            have_stream_id: 0,
            seat_fd: -1,
            stream_dev: 0,
            stream_ino: 0,
            map: 0,
        }
    }
}

pub static G_VSEAT: Raw<VseatState> = Raw::new(VseatState::zeroed());

// ---------------------------------------------------------------------------
// dispatch 用户 argv 预拷贝缓冲（C g_exec_user_argv/envp/buf）
// ---------------------------------------------------------------------------
pub static EXEC_USER_ARGV: Raw<[u64; 16384]> = Raw::new([0; 16384]);
pub static EXEC_USER_ENVP: Raw<[u64; 16384]> = Raw::new([0; 16384]);
pub static EXEC_USER_BUF: Raw<[u8; 512 * 1024]> = Raw::new([0; 512 * 1024]);

/// g_exec_user_argv 基址（dispatch execve 分支构造 PtrList 只读视图）。
pub fn exec_user_argv_base() -> *const usize {
    // SAFETY: 返回本模块静态数组基址。
    unsafe { EXEC_USER_ARGV.get() as *const usize }
}

/// g_exec_user_envp 基址。
pub fn exec_user_envp_base() -> *const usize {
    // SAFETY: 同 exec_user_argv_base。
    unsafe { EXEC_USER_ENVP.get() as *const usize }
}

/// g_exec_user_argv 的可写指针槽数组句柄。
pub fn exec_user_argv_list() -> sys::PtrMutList {
    // SAFETY: 指向本模块静态数组；exec 全程由进程级 exec 锁串行化。
    unsafe { sys::PtrMutList::new_raw(EXEC_USER_ARGV.get() as *mut usize, 16384) }
}

/// g_exec_user_envp 的可写指针槽数组句柄。
pub fn exec_user_envp_list() -> sys::PtrMutList {
    // SAFETY: 同 exec_user_argv_list。
    unsafe { sys::PtrMutList::new_raw(EXEC_USER_ENVP.get() as *mut usize, 16384) }
}

/// g_exec_user_buf 的可写字节视图（每次 exec 分支独占使用）。
#[allow(clippy::mut_from_ref)]
pub fn exec_user_buf_mut() -> &'static mut [u8] {
    // SAFETY: exec 锁串行化；单次借用由调用方（dispatch exec 分支）保证独占，
    // 与 C 版直接使用 g_exec_user_buf 的共享方式一致。
    unsafe { core::slice::from_raw_parts_mut(EXEC_USER_BUF.get() as *mut u8, 512 * 1024) }
}

// ---------------------------------------------------------------------------
// 计数器（与 C g_stats.X++ 等价；best-effort 非原子）
// ---------------------------------------------------------------------------
/// 计数器增量（对应 C `g_stats.X++`）。field: 0..8 同 C zd_c_stat_inc 及扩展。
pub fn stats_inc(field: usize) {
    if STATS_ENABLED.load(Ordering::Relaxed) == 0 {
        return;
    }
    // SAFETY: 单字段 u64 自增；与 C 版同样的 best-effort 语义（非原子）。
    unsafe {
        let p = STATS.get();
        match field {
            0 => (*p).resolve_calls += 1,
            1 => (*p).resolve_steps += 1,
            2 => (*p).symlinks += 1,
            3 => (*p).fd_lookups += 1,
            4 => (*p).policy_checks += 1,
            5 => (*p).exec_calls += 1,
            6 => (*p).vfork_emul += 1,
            7 => (*p).clone3_enosys += 1,
            8 => (*p).traps += 1,
            _ => {}
        }
    }
}

/// C `g_stats.nr_counts[nr]++`（dispatch 入口按 nr 计数）。
pub fn stats_inc_nr(nr: i64) {
    if STATS_ENABLED.load(Ordering::Relaxed) == 0 {
        return;
    }
    if nr >= 0 && nr < 512 {
        // SAFETY: 单槽 u64 自增；best-effort 语义与 C 版一致。
        unsafe {
            (*STATS.get()).nr_counts[nr as usize] += 1;
        }
    }
}

/// g_stats 快照（stats_emit 用；与 C 版同样允许与并发计数竞争）。
pub fn stats_snapshot() -> Stats {
    // SAFETY: 快照允许与并发计数竞争（C 版同样非原子），不引入额外同步。
    unsafe { *STATS.get() }
}

/// g_stats.traps++（dispatch sigsys 入口）。
pub fn stats_inc_traps() {
    stats_inc(8);
}

/// C `zclaim_internal_fd_raw`（zd_sv.c:1079）真实执行版（M5 init/glue 用；
/// util.rs 的同名函数为 M2 差分决策模型，两者语义一致但本版直接发 gate6）。
pub fn zclaim_internal_fd_raw(fd: i32) -> i32 {
    if fd < 0 {
        return fd;
    }
    if fd >= abi::ZD_INTERNAL_FD_MIN {
        return fd;
    }
    let nf = sys::gate6(
        crate::m5abi::NR_FCNTL,
        fd as i64,
        1030, // F_DUPFD_CLOEXEC（探针核验值）
        abi::ZD_INTERNAL_FD_MIN as i64,
        0,
        0,
        0,
    );
    if nf < 0 {
        let _ = sys::gate6(crate::m5abi::NR_CLOSE, fd as i64, 0, 0, 0, 0, 0);
        return -1;
    }
    let _ = sys::gate6(crate::m5abi::NR_CLOSE, fd as i64, 0, 0, 0, 0, 0);
    nf as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_inc_gated_by_enabled() {
        STATS_ENABLED.store(0, Ordering::Relaxed);
        stats_inc(0);
        assert_eq!(stats_snapshot().resolve_calls, 0);
        STATS_ENABLED.store(1, Ordering::Relaxed);
        stats_inc(0);
        stats_inc_nr(59);
        stats_inc_traps();
        let s = stats_snapshot();
        assert_eq!(s.resolve_calls, 1);
        assert_eq!(s.nr_counts[59], 1);
        assert_eq!(s.traps, 1);
        STATS_ENABLED.store(0, Ordering::Relaxed);
        // SAFETY: 测试环境单线程。
        unsafe {
            *STATS.get() = Stats::zeroed();
        }
    }

    #[test]
    fn vseat_state_default_seat_fd_negative() {
        let v = VseatState::zeroed();
        assert_eq!(v.seat_fd, -1);
        assert_eq!(v.configured, 0);
    }

    #[test]
    fn guest_cwd_defaults_to_root() {
        // SAFETY: 测试环境单线程。
        let cwd = unsafe { *G_GUEST_CWD.get() };
        assert_eq!(&cwd[..2], b"/\0");
    }
}
