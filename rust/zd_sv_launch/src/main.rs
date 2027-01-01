// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! 证道终端第一方 · zd_sv_launch 启动器（M6a：静态内嵌 M5 纯 Rust 引擎）
//!
//! 用途：先以 Android bionic 进程启动并初始化静态内嵌的 `zd_sv` 引擎
//! （`libzd_sv.a`，feature `ffi,pure,embed`）：引擎 `.init_array` 构造器 `zdsv_init`
//! 在 `main` 之前安装 seccomp filter（进程内 `SECCOMP_RET_TRAP + SIGSYS`，
//! 无 `LD_PRELOAD`、无独立 `libzd_sv.so`），随后令 `execve` 被 SIGSYS 拦截，
//! 由进程内 ELF loader 装载 Debian/guest 的 ELF。
//!
//! M6a 收口（2026-01-01）：Android 目标的启动器改为 `#![no_std]` + 直接导出
//! bionic crate 入口 `main`，不再引入 Rust std 运行时。原 Rust std 版在 `main`
//! 之前执行 `sanitize_standard_fds()`，对 fd 0/1/2 调 `poll()`（bionic 落 `ppoll(73)`）：
//! 静态链下此刻 0/1/2 是虚席流，`seat_lost` / `b4_seat_lost_rw` 的坏 seat 页故障注入
//! 使 vseat 处于 failed 状态，引擎 `handle_ppoll_syscall` 按既有 fail-closed 语义
//! 返回 `-EIO`；Rust std 对 poll 的非 `EINTR/EINVAL/EAGAIN/ENOMEM` 错误直接
//! `libc::abort()`，bionic abort 经 `rt_tgsigqueueinfo(240, tid, SIGABRT)` 发 SIGABRT，
//! 该 SIGABRT 进入 Android linker 的 `debuggerd_signal_handler`（其 sa_mask 屏蔽
//! 除 KILL/STOP 外全部信号，含 SIGSYS），该 handler 第一条 `rt_sigaction(134)` 被
//! 引擎 filter trap 后，内核 `force_sig_info(SIGSYS)` 因 SIGSYS 被阻塞而把引擎
//! 安装的 SIGSYS 处置重置为 `SIG_DFL` 并解除阻塞，进程最终以 SIGSYS(31) 默认动作
//! 被杀——guest 从未启动。C oracle 启动器（`tools/zd-sv/zd_sv_launch.c`，crt+libc，
//! 无 Rust std）无此启动期 poll。本实现使启动器与 C 版运行时画像一致：除静态内嵌
//! 引擎构造器外不执行 std 启动逻辑（无 poll/sigaction 依赖），不改变引擎 filter、
//! 不改变 vseat 的 fail-closed ppoll 语义、不改变任何测试断言。
//!
//! 冻结契约（与 C 版逐条对应，oracle 见 `docs/ZD-SV-CONTRACT.md` §2.1）：
//! 1. `argc < 2`：向 stderr 打印 `usage: <argv0> <guest-path> [args...]` 并返回 `2`；
//! 2. 否则调用 `execv(argv[1], &argv[1])`（新程序 argv[0] = guest 路径本身，
//!    其余参数原样透传，argv/envp 不做改写）；
//! 3. `execv` 失败：`perror("zd_sv_launch: execv")` 后返回 `127`。
//!
//! 决策纯逻辑（`plan`）保留在 `src/lib.rs`（宿主可测）；本文件为 Android 目标的
//! no_std 入口实现（宿主构建保留兼容入口，不参与 Android 链接）。

#![cfg_attr(target_os = "android", no_std)]
#![cfg_attr(target_os = "android", no_main)]

#[cfg(target_os = "android")]
mod imp {
    use core::ffi::{c_char, c_int};

    extern "C" {
        /// <unistd.h> execv：成功不返回，失败返回 -1 并设置 errno。
        fn execv(path: *const c_char, argv: *const *const c_char) -> c_int;
        /// <stdio.h> perror：把 `errno` 语义化错误串写到 stderr。
        fn perror(s: *const c_char);
        /// <unistd.h> write：仅用于 usage 路径的 stderr 输出（不经 std）。
        fn write(fd: c_int, buf: *const u8, count: usize) -> isize;
        /// <unistd.h> _exit：panic 兜底 fail-closed 终止。
        fn _exit(code: c_int) -> !;
    }

    // M5 纯 Rust zd_sv 引擎静态内嵌锚点（`rust/zd_sv/src/init.rs`，与 `.init_array`
    // 构造器条目同目标文件）。引用它把引擎目标文件从 `libzd_sv.a` 拉入启动器；构造器
    // 在 `main` 之前由动态链接器运行并安装 seccomp filter（fail-closed）。
    extern "C" {
        fn zd_rs_embed_init_anchor() -> usize;
        /// 引擎标识串地址锚点（`ZD_ENGINE_IMPL=rust-m5`），阻止链接器 GC 丢弃标识。
        fn zd_rs_embed_impl_id() -> *const u8;
    }

    fn force_embed_engine_link() {
        // 只取锚点函数地址（不调用）：强制链接器把含 `.init_array` 条目的引擎目标文件
        // 从静态归档拉入本二进制。
        let p = core::hint::black_box(zd_rs_embed_init_anchor as *const () as usize);
        core::hint::black_box(p);
        // SAFETY: 仅取引擎标识静态串地址（进程生命周期有效），不解引用。
        let idp = unsafe { zd_rs_embed_impl_id() };
        core::hint::black_box(idp);
    }

    fn write_all(fd: c_int, mut buf: &[u8]) {
        while !buf.is_empty() {
            // SAFETY: buf 指针/长度为本栈内切片，调用期间有效；write 对 stderr 失败
            // 只返回 -1，usage 路径按 C 版语义仍返回 2。
            let n = unsafe { write(fd, buf.as_ptr(), buf.len()) };
            if n <= 0 {
                break;
            }
            buf = &buf[n as usize..];
        }
    }

    /// `usage: <argv0> <guest-path> [args...]\n`，与 C 版 `fprintf(stderr, ...)` 同字节。
    fn usage(prog: *const c_char) -> c_int {
        write_all(2, b"usage: ");
        if !prog.is_null() {
            let mut len = 0usize;
            // SAFETY: argv[0] 为 NUL 结尾 C 串（crt 契约）；逐字节找终止符。
            unsafe {
                while *prog.add(len) != 0 {
                    len += 1;
                }
                if len != 0 {
                    write_all(2, core::slice::from_raw_parts(prog as *const u8, len));
                }
            }
        }
        write_all(2, b" <guest-path> [args...]\n");
        2
    }

    /// bionic crt 入口（`crtbegin_dynamic.o::_start` → `__libc_init` → `main`）。
    /// 新程序 argv = `&argv[1]`（argv[0] = guest 路径，其余透传）。
    #[no_mangle]
    pub extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
        force_embed_engine_link();
        if argc < 2 || argv.is_null() {
            let prog = if argv.is_null() {
                core::ptr::null()
            } else {
                // SAFETY: argc < 2 时 crt 传入的 argv 表首项为 argv[0]（或 NULL）。
                unsafe { *argv }
            };
            return usage(prog);
        }
        // SAFETY: argv/argv+1 为 crt 传入的 argv 数组（argv[argc] 为 NULL），
        // execv 只读取该数组直到 NULL；成功即替换进程映像不返回。
        unsafe {
            let _ = execv(*argv.add(1), argv.add(1));
            perror(c"zd_sv_launch: execv".as_ptr());
        }
        127
    }

    /// no_std 链接桩：core 目标文件带 `DW.ref.rust_eh_personality` 引用（原由 Rust std
    /// 提供）；ZD 引擎 release profile 为 panic=abort，不会实际展开，桩只需解析符号链。
    #[no_mangle]
    pub extern "C" fn rust_eh_personality() {}

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! {
        // fail-closed：引擎无 std；异常路径以 127 终止（不引入 std 展开/abort 链）。
        // SAFETY: _exit 不返回，仅传退出码。
        unsafe { _exit(127) }
    }
}

#[cfg(not(target_os = "android"))]
fn main() {
    // 非 Android 宿主仅保留可编译入口（真实运行在 Android bionic 进程）。
    eprintln!("zd_sv_launch is an Android-only launcher");
    std::process::exit(2);
}
