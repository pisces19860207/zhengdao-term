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
//! 迁移口径（按"替换"写定，见 docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md §7）：
//! 迁移期 C 启动器（`tools/zd-sv/zd_sv_launch.c`）仅保留为 oracle/档案，不再被
//! 生产/QA 构建编译；本二进制是 M6a 生产候选的正式启动器。
//!
//! 冻结契约（与 C 版逐条对应，oracle 见 `docs/ZD-SV-CONTRACT.md` §2.1）：
//! 1. `argc < 2`：向 stderr 打印 `usage: <argv0> <guest-path> [args...]` 并返回 `2`；
//! 2. 否则调用 `execv(argv[1], &argv[1])`（新程序 argv[0] = guest 路径本身，
//!    其余参数原样透传，argv/envp 不做改写）；
//! 3. `execv` 失败：`perror("zd_sv_launch: execv")` 后返回 `127`。
//!
//! 差分基线：`tools/zd-sv/diff/run-launch-diff.sh`（真机同输入逐例对比 exit/stderr）。

#[cfg(unix)]
mod imp {
    use std::ffi::{CString, OsString};
    use std::os::unix::ffi::OsStrExt;
    use std::os::raw::{c_char, c_int};

    extern "C" {
        /// <unistd.h> execv：成功不返回，失败返回 -1 并设置 errno。
        fn execv(path: *const c_char, argv: *const *const c_char) -> c_int;
        /// <stdio.h> perror：把 `errno` 语义化错误串写到 stderr。
        fn perror(s: *const c_char);
    }

    const EXECV_PERROR_PREFIX: &std::ffi::CStr = c"zd_sv_launch: execv";

    /// 把 OsString 转为 NUL 结尾 CString；含内部 NUL 的参数在 C 里无法表示，
    /// 等价处理为 execv 会失败（返回 127 路径）。
    fn to_cstring(s: &OsString) -> Option<CString> {
        CString::new(s.as_bytes()).ok()
    }

    fn perror_execv() {
        // SAFETY: EXECV_PERROR_PREFIX 是 NUL 结尾的静态 C 字符串，perror 只读它。
        unsafe { perror(EXECV_PERROR_PREFIX.as_ptr()) };
    }

    /// 执行冻结契约（`plan` 纯逻辑见 lib.rs，本函数只做薄 FFI）。
    /// 返回仅发生在 usage / execv 失败两条路径；exec 成功不返回。
    pub fn run(argv: Vec<OsString>) -> i32 {
        let (path, args) = match zd_sv_launch::plan(argv.iter()) {
            zd_sv_launch::Action::Usage => {
                let prog = argv
                    .first()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                eprintln!("usage: {prog} <guest-path> [args...]");
                return 2;
            }
            zd_sv_launch::Action::Exec { path, args } => (path, args),
        };
        let Some(cpath) = to_cstring(&path) else {
            perror_execv();
            return 127;
        };
        let cargs: Vec<Option<CString>> = args.iter().map(to_cstring).collect();
        if cargs.iter().any(Option::is_none) {
            perror_execv();
            return 127;
        }
        let mut ptrs: Vec<*const c_char> = cargs
            .iter()
            .map(|c| c.as_ref().unwrap().as_ptr())
            .collect();
        ptrs.push(std::ptr::null());
        // SAFETY: cpath 与 ptrs 在调用期间存活；execv 成功即替换进程映像不返回。
        let rc = unsafe { execv(cpath.as_ptr(), ptrs.as_ptr()) };
        debug_assert_eq!(rc, -1);
        perror_execv();
        127
    }
}

#[cfg(not(unix))]
mod imp {
    use std::ffi::OsString;

    pub fn run(_argv: Vec<OsString>) -> i32 {
        eprintln!("zd_sv_launch is a Unix/Android-only launcher");
        2
    }
}

#[cfg(target_os = "android")]
extern "C" {
    /// M5 纯 Rust zd_sv 引擎静态内嵌锚点（`rust/zd_sv/src/init.rs`，与 `.init_array`
    /// 构造器条目同目标文件）。引用它把引擎目标文件从 `libzd_sv.a` 拉入启动器；构造器
    /// 在 `main` 之前由动态链接器运行并安装 seccomp filter（fail-closed）。
    fn zd_rs_embed_init_anchor() -> usize;
    /// 引擎标识串地址锚点（`ZD_ENGINE_IMPL=rust-m5`），阻止链接器 GC 丢弃标识。
    fn zd_rs_embed_impl_id() -> *const u8;
}

#[cfg(target_os = "android")]
fn force_embed_engine_link() {
    // 只取锚点函数地址（不调用）：强制链接器把含 `.init_array` 条目的引擎目标文件
    // 从静态归档拉入本二进制。
    let p = core::hint::black_box(zd_rs_embed_init_anchor as *const () as usize);
    core::hint::black_box(p);
    // SAFETY: 仅取引擎标识静态串地址（进程生命周期有效），不解引用。
    let idp = unsafe { zd_rs_embed_impl_id() };
    core::hint::black_box(idp);
}

fn main() {
    #[cfg(target_os = "android")]
    force_embed_engine_link();
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    std::process::exit(imp::run(argv));
}
