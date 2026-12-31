// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! 证道终端第一方 · zd_sv_launch 启动器（C oracle：tools/zd-sv/zd_sv_launch.c）
//!
//! 用途（沿用 C 版头两行声明）：先以 Android bionic 进程启动并预加载
//! `libzd_sv.so`（经 `LD_PRELOAD` 由探针/宿主注入），让其 `execve` 被 SIGSYS
//! 拦截，再由进程内 ELF loader 装载 Debian/guest 的 ELF。
//!
//! 迁移口径（按"替换"写定，见 docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md）：
//! LD_PRELOAD 注入不是必然生产形态，仅是 C 原型通道；本启动器在迁移期作为
//! C 启动器的等价候选参与差分，最终随虚径生产链切换一起替换/淘汰 C 版。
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

fn main() {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    std::process::exit(imp::run(argv));
}
