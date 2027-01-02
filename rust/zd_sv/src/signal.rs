// 证道终端第一方原型 · zd_sv M5 signal（SIGSYS handler 与 guest 虚拟信号处置）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:9797-9980（dispatch_guest_sigsys / zdsv_sigreturn_fail_closed /
// zdsv_sanitize_rt_sigreturn / sigsys_handler）。aarch64 专用路径按 cfg 收敛；
// 非 aarch64 目标在 init 阶段 fail-closed（与 C _exit(127) 语义一致）。

use crate::abi;
use crate::exec;
use crate::m5abi as m;
use crate::state;
use crate::sys;
use crate::userptr;
use core::sync::atomic::Ordering;

fn sigsys_bit() -> u64 {
    1u64 << ((m::SIGSYS - 1) as u32)
}

/// siginfo 布局（arm64）：si_signo@0、si_errno@4、si_code@8、
/// _sifields._sigsys.{_call_addr@16, _syscall@24, _arch@28}（128 字节总长）。
const OFF_SIGINFO_CODE: usize = 8;
/// `_sifields` 起始偏移（`_kill._pid` / `_rt._pid` / `_sigsys._call_addr` 均由此起）。
const OFF_SIGINFO_PID: usize = 16;
const OFF_SIGINFO_SYSCALL: usize = 24;
/// `_sifields._rt.si_sigval`：`SI_QUEUE` 负载（8 字节，仅 si_code == SI_QUEUE 时有效）。
const OFF_SIGINFO_SIGVAL: usize = 24;
const SI_USER: i32 = 0;
const SI_TKILL: i32 = -6;
const SYS_SECCOMP: i32 = 1;

/// C `dispatch_guest_sigsys`（zd_sv.c:9801）：guest 可见虚拟处置分发非 seccomp SIGSYS。
pub fn dispatch_guest_sigsys(info: usize, uc: usize) {
    let sigsys_bit = sigsys_bit();
    let acts = sys::guest_sigacts();
    let ga = acts.get(m::SIGSYS as usize);
    if ga.handler == m::SIG_IGN as usize {
        return;
    }
    if ga.handler == 0 {
        // Default action: terminate with SIGSYS, like the kernel.
        let ksa = abi::Ksigaction { handler: m::SIG_DFL as usize, flags: 0, restorer: 0, mask: 0 };
        let _ = sys::gate6(
            m::NR_RT_SIGACTION,
            m::SIGSYS as i64,
            &ksa as *const abi::Ksigaction as i64,
            0,
            m::SIZEOF_ULONG as i64,
            0,
            0,
        );
        let mut cur: u64 = 0;
        if sys::gate6(
            m::NR_RT_SIGPROCMASK,
            0,
            0,
            &mut cur as *mut u64 as i64,
            m::SIZEOF_ULONG as i64,
            0,
            0,
        ) == 0
        {
            cur &= !sigsys_bit;
            let _ = sys::gate6(
                m::NR_RT_SIGPROCMASK,
                m::SIG_SETMASK as i64,
                &cur as *const u64 as i64,
                0,
                m::SIZEOF_ULONG as i64,
                0,
                0,
            );
        }
        let tgid = sys::gate6(m::NR_GETPID, 0, 0, 0, 0, 0, 0);
        let tid = exec::zgettid() as i64;
        if tgid > 0 && tid > 0 {
            let _ = sys::gate6(m::NR_TGKILL, tgid, tid, m::SIGSYS as i64, 0, 0, 0);
        }
        let _ = sys::gate6(m::NR_EXIT_GROUP, 128 + m::SIGSYS as i64, 0, 0, 0, 0, 0);
        let _ = sys::gate6(m::NR_EXIT, 128 + m::SIGSYS as i64, 0, 0, 0, 0, 0);
        return;
    }
    if ga.flags & m::SA_RESETHAND as usize != 0 {
        acts.set(m::SIGSYS as usize, abi::GuestSigaction::default());
    }
    let mut oldmask: u64 = 0;
    if sys::gate6(
        m::NR_RT_SIGPROCMASK,
        0,
        0,
        &mut oldmask as *mut u64 as i64,
        m::SIZEOF_ULONG as i64,
        0,
        0,
    ) != 0
    {
        oldmask = 0;
    }
    let newmask = (oldmask | ga.mask as u64) & !sigsys_bit;
    let _ = sys::gate6(
        m::NR_RT_SIGPROCMASK,
        m::SIG_SETMASK as i64,
        &newmask as *const u64 as i64,
        0,
        m::SIZEOF_ULONG as i64,
        0,
        0,
    );
    // ucontext_t guc = *uc（拷贝），guc.uc_sigmask = newmask。
    let mut guc = [0u8; m::SIZEOF_UCONTEXT as usize];
    let guc_len = guc.len();
    sys::copy_mem(&mut guc, uc, guc_len);
    sys::write_mem(guc.as_ptr() as usize + m::OFF_UC_SIGMASK as usize, &newmask.to_le_bytes());
    let h = ga.handler;
    if ga.flags & m::SA_SIGINFO as usize != 0 {
        sys::call_guest_handler3(h, m::SIGSYS as i32, info, guc.as_ptr() as usize);
    } else {
        sys::call_guest_handler1(h, m::SIGSYS as i32);
    }
    let _ = sys::gate6(
        m::NR_RT_SIGPROCMASK,
        m::SIG_SETMASK as i64,
        &oldmask as *const u64 as i64,
        0,
        m::SIZEOF_ULONG as i64,
        0,
        0,
    );
}

/// C `zdsv_sigreturn_fail_closed`（zd_sv.c:9866）。
fn sigreturn_fail_closed() -> ! {
    let _ = sys::gate6(m::NR_EXIT_GROUP, 128 + m::SIGSEGV as i64, 0, 0, 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

/// C `zdsv_sanitize_rt_sigreturn`（zd_sv.c:9872，仅 aarch64）。
#[cfg(target_arch = "aarch64")]
pub fn sanitize_rt_sigreturn(uc: usize) {
    let sigsys_bit = sigsys_bit();
    // arm64 kernel rt_sigframe: siginfo (128) + ucontext;
    // ucontext uc_sigmask sits at offset 40 (after flags/link/stack).
    let off = (128u64 + 40) as usize;
    let sp = sys::read_u64_at(uc + m::OFF_MCONTEXT_SP as usize) as usize;
    let mut sm: u64 = 0;
    if sp == 0 || userptr::user_read(bytes_u64(&mut sm), sp + off, 8) != 0 {
        sigreturn_fail_closed();
    }
    if sm & sigsys_bit != 0 {
        sm &= !sigsys_bit;
        // Write-back must cover all 8 bytes; a read-only page is not acceptable.
        if userptr::user_write(sp + off, &sm.to_le_bytes()) != 0 {
            sigreturn_fail_closed();
        }
    }
    // SAFETY: zdsv_gate_sigreturn 由引擎 gate 汇编提供（跳转后不返回；
    // rt_sigreturn 在 gate 放行范围内执行一次）。
    unsafe extern "C" {
        fn zdsv_gate_sigreturn(frame_sp: usize) -> !;
    }
    // SAFETY: 汇编入口按 x0 = 信号帧指针跳转执行 rt_sigreturn（gate 内放行一次），
    // 调用后不返回；sp 来自刚完成清洗的 arm64 rt_sigframe。
    unsafe { zdsv_gate_sigreturn(sp) }
}

#[cfg(not(target_arch = "aarch64"))]
pub fn sanitize_rt_sigreturn(_uc: usize) {
    // 非 aarch64 目标不支持 in-process 信号帧清洗：fail-closed。
    sigreturn_fail_closed();
}

/// u64 的可写字节视图（栈上变量）。
fn bytes_u64(v: &mut u64) -> &mut [u8] {
    // SAFETY: u64 与 [u8;8] 等尺寸互转，栈上独占借用。
    unsafe { core::slice::from_raw_parts_mut(v as *mut u64 as *mut u8, 8) }
}

/// C `sigsys_handler`（zd_sv.c:9895）。SIGSYS 信号处理入口（SA_SIGINFO）。
#[no_mangle]
pub extern "C" fn sigsys_handler(_sig: i32, info: usize, uctx: usize) {
    let uc = uctx;
    let sigsys_bit = sigsys_bit();
    {
        let mut sm = sys::uc_sigmask_get(uc);
        sm &= !sigsys_bit;
        sys::write_mem(uc + m::OFF_UC_SIGMASK as usize, &sm.to_le_bytes());
    }
    // A sibling thread being terminated for in-process exec gets a
    // thread-directed SIGSYS (SI_TKILL); exit only that thread via SYS_exit.
    let kill_owner = sys::exec_kill_owner().atomic_load();
    let si_code = if info != 0 { sys::read_i32_at(info + OFF_SIGINFO_CODE) } else { 0 };
    let si_signo = if info != 0 { sys::read_i32_at(info) } else { 0 };
    // in-process exec 清理兄弟线程：rt_tgsigqueueinfo(SIGSYS, SI_QUEUE, ZD_EXEC_KILL_MAGIC)。
    // 用 si_code + 负载识别（不依赖 kill_owner 是否已被超时路径清零），这样超时返回后
    // 迟到的信号也能直接终止目标线程，不会被当作 guest 自己的 SIGSYS 交给虚拟处置。
    if info != 0
        && si_signo == m::SIGSYS as i32
        && si_code == crate::exec::SI_QUEUE
        && sys::read_u64_at(info + OFF_SIGINFO_SIGVAL) == crate::exec::ZD_EXEC_KILL_MAGIC
        && sys::read_i32_at(info + OFF_SIGINFO_PID) as i64
            == sys::gate6(m::NR_GETPID, 0, 0, 0, 0, 0, 0)
    {
        // 只终止接收线程本身（发起 exec 的线程不会收到该信号，核验 si_pid 防外部伪造）。
        let _ = sys::gate6(m::NR_EXIT, 0, 0, 0, 0, 0, 0);
        loop {
            core::hint::spin_loop();
        }
    }
    if kill_owner != 0
        && info != 0
        && si_signo == m::SIGSYS as i32
        && si_code != SYS_SECCOMP
        && (si_code == SI_TKILL || si_code == SI_USER)
    {
        let kill_tgid = (kill_owner >> 32) as u32 as i32;
        let kill_tid = (kill_owner & 0xffff_ffff) as u32 as i32;
        let my_tid = exec::zgettid();
        let my_tgid = sys::gate6(m::NR_GETPID, 0, 0, 0, 0, 0, 0);
        if kill_tid != my_tid && my_tgid > 0 && kill_tgid as i64 == my_tgid {
            let _ = sys::gate6(m::NR_EXIT, 0, 0, 0, 0, 0, 0);
            loop {
                core::hint::spin_loop();
            }
        }
    }
    // Only SECCOMP_RET_TRAP carries a syscall to translate. Guest-generated
    // SIGSYS (kill/tgkill/raise) follows the virtual guest disposition.
    if info == 0 || si_code != SYS_SECCOMP {
        dispatch_guest_sigsys(info, uc);
        return;
    }
    #[cfg(target_arch = "aarch64")]
    {
        let si_syscall = sys::read_i32_at(info + OFF_SIGINFO_SYSCALL) as i64;
        if si_syscall == m::NR_RT_SIGRETURN {
            sanitize_rt_sigreturn(uc);
            return;
        }
        // SA_NODEFER lets a trap raised while gate6 is forwarding a syscall
        // re-enter this handler; a trap inside the gate comes from an outer
        // filter — never re-translate it, fail it.
        let gate_lo = sys::addr_gate_start() as usize;
        let gate_hi = sys::addr_gate_end() as usize;
        let gate_ip = sys::read_u64_at(uc + m::OFF_MCONTEXT_PC as usize) as usize;
        if gate_ip >= gate_lo && gate_ip < gate_hi {
            sys::regs_set(uc + m::OFF_MCONTEXT_REGS as usize, 0, -(abi::ENOSYS as i64) as u64);
            return;
        }
        let r = uc + m::OFF_MCONTEXT_REGS as usize;
        let nr = si_syscall;
        if state::STATS_ENABLED.load(Ordering::Relaxed) != 0 {
            state::stats_inc_traps();
            state::stats_inc_nr(nr);
        }
        let mut jumped = 0i32;
        crate::dispatch::handle_syscall(uc, r, nr, &mut jumped);
        let _ = jumped; // aarch64 结果直接写回 mcontext regs（含 exec 切换）
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        // 非 aarch64：与 C 一致地在 init 阶段拒绝初始化；handler 内 fail-closed。
        let _ = sys::gate6(m::NR_EXIT_GROUP, 127, 0, 0, 0, 0, 0);
        loop {
            core::hint::spin_loop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn siginfo_offsets_are_kernel_layout() {
        // arm64 siginfo_t：si_signo@0 / si_code@8 / _sifields@16（_sigsys._syscall@24）。
        assert_eq!(core::mem::size_of::<abi::Siginfo>(), 128);
        assert_eq!(core::mem::offset_of!(abi::Siginfo, si_pid), 16);
        assert_eq!(OFF_SIGINFO_CODE, 8);
        assert_eq!(OFF_SIGINFO_SYSCALL, 24);
    }

    #[test]
    fn sigsys_bit_layout() {
        assert_eq!(sigsys_bit(), 1u64 << 30);
    }
}
