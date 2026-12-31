// 证道终端第一方原型 · zd_sv M5 tramp（raw syscall 门与 exec 跳板）。
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
//
// C oracle：zd_sv.c:599-650（gate 汇编）、777-928（zdsv_jump_raw / zdsv_exec_trampoline）。
// 纯 Rust 构建（feature = "pure"）下汇编经 `core::arch::global_asm!` 提供（与 C 的
// __asm__ 逐指令一致）；混合构建下这些符号由 zd_sv.c 提供，此处仅 extern 声明。
// 非 aarch64 目标在 init 阶段 fail-closed，本文件汇编仅覆盖 aarch64。

// 引擎私有 raw syscall 门与 exec 跳板符号（C 或本 crate 汇编提供）。
extern "C" {
    pub fn zdsv_gate_start(nr: i64, a0: i64, a1: i64, a2: i64, a3: i64, a4: i64, a5: i64) -> i64;
    pub fn zdsv_gate_sigreturn(frame_sp: usize) -> !;
    pub fn zdsv_jump_raw(entry: u64, sp: u64);
    pub fn zdsv_exec_trampoline();
}

/// C `gate6`（zd_sv.c:929）。
pub fn gate6(nr: i64, a0: i64, a1: i64, a2: i64, a3: i64, a4: i64, a5: i64) -> i64 {
    // SAFETY: 汇编门按内核 syscall ABI 直传寄存器（x8=nr, x0..x5=args），不返回用户态。
    unsafe { zdsv_gate_start(nr, a0, a1, a2, a3, a4, a5) }
}

/// C `gate5`（zd_sv.c:934）。
pub fn gate5(nr: i64, a0: i64, a1: i64, a2: i64, a3: i64) -> i64 {
    gate6(nr, a0, a1, a2, a3, 0, 0)
}

/// 纯 Rust 构建：门/跳板汇编（与 zd_sv.c aarch64 __asm__ 块逐指令一致）。
#[cfg(all(feature = "pure", target_arch = "aarch64"))]
core::arch::global_asm! {
    ".text",
    ".hidden zdsv_gate_start",
    ".global zdsv_gate_start",
    ".type zdsv_gate_start, %function",
    "zdsv_gate_start:",
    "mov x8, x0",
    "mov x0, x1",
    "mov x1, x2",
    "mov x2, x3",
    "mov x3, x4",
    "mov x4, x5",
    "mov x5, x6",
    "svc #0",
    "ret",
    ".hidden zdsv_gate_sigreturn",
    ".global zdsv_gate_sigreturn",
    ".type zdsv_gate_sigreturn, %function",
    "zdsv_gate_sigreturn:",
    "mov sp, x0",
    "mov x0, #139",
    "b zdsv_gate_start",
    ".global zdsv_gate_end_sym",
    "zdsv_gate_end_sym:",
    ".size zdsv_gate_start, .-zdsv_gate_start",
    ".hidden zdsv_jump_raw",
    ".global zdsv_jump_raw",
    ".type zdsv_jump_raw, %function",
    "zdsv_jump_raw:",
    "mov x16, x0",
    "mov sp, x1",
    "mov x0, xzr",
    "mov x1, xzr",
    "mov x2, xzr",
    "mov x3, xzr",
    "mov x4, xzr",
    "mov x5, xzr",
    "mov x6, xzr",
    "mov x7, xzr",
    "mov x8, xzr",
    "mov x9, xzr",
    "mov x10, xzr",
    "mov x11, xzr",
    "mov x12, xzr",
    "mov x13, xzr",
    "mov x14, xzr",
    "mov x15, xzr",
    "mov x17, xzr",
    "mov x18, xzr",
    "mov x19, xzr",
    "mov x20, xzr",
    "mov x21, xzr",
    "mov x22, xzr",
    "mov x23, xzr",
    "mov x24, xzr",
    "mov x25, xzr",
    "mov x26, xzr",
    "mov x27, xzr",
    "mov x28, xzr",
    "mov x29, xzr",
    "mov x30, xzr",
    "br x16",
    ".size zdsv_jump_raw, .-zdsv_jump_raw",
    ".hidden zdsv_exec_trampoline",
    ".global zdsv_exec_trampoline",
    ".type zdsv_exec_trampoline, %function",
    "zdsv_exec_trampoline:",
    "cbz x19, 1f",
    "mov x0, x19",
    "mov x1, x20",
    "mov x8, #215",
    "svc #0",
    "1:",
    "mov x16, x21",
    "mov x0, xzr",
    "mov x1, xzr",
    "mov x2, xzr",
    "mov x3, xzr",
    "mov x4, xzr",
    "mov x5, xzr",
    "mov x6, xzr",
    "mov x7, xzr",
    "mov x8, xzr",
    "mov x9, xzr",
    "mov x10, xzr",
    "mov x11, xzr",
    "mov x12, xzr",
    "mov x13, xzr",
    "mov x14, xzr",
    "mov x15, xzr",
    "mov x17, xzr",
    "mov x18, xzr",
    "mov x19, xzr",
    "mov x20, xzr",
    "mov x21, xzr",
    "mov x22, xzr",
    "mov x23, xzr",
    "mov x24, xzr",
    "mov x25, xzr",
    "mov x26, xzr",
    "mov x27, xzr",
    "mov x28, xzr",
    "mov x29, xzr",
    "mov x30, xzr",
    "br x16",
    ".size zdsv_exec_trampoline, .-zdsv_exec_trampoline",
}

/// 纯 Rust 构建导出的门尾符号（与 C 版 nm -D 输出一致：T zdsv_gate_end_sym）。
#[cfg(all(feature = "pure", target_arch = "aarch64"))]
extern "C" {
    pub static zdsv_gate_end_sym: u8;
}
