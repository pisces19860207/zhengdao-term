// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! zd_sv_launch 启动决策纯逻辑（跨平台可测；FFI 薄层见 main.rs）。
//!
//! 契约对应 C oracle `tools/zd-sv/zd_sv_launch.c::main`：
//! - `argc < 2` → Usage（stderr usage + exit 2）；
//! - `argc >= 2` → Exec：新 argv = `&argv[1]`，即新程序 argv[0] = guest 路径，
//!   其余参数原样透传。

use std::ffi::OsString;

pub enum Action {
    /// `argc < 2`：打印 usage（prog = argv[0]）并以 2 退出。
    Usage,
    /// execv(guest_path, [guest_path, rest...])；`args[0]` 即新进程 argv[0]。
    Exec { path: OsString, args: Vec<OsString> },
}

/// 由 argv（含 argv[0]）决定启动动作；与 C 版逐字节同语义。
pub fn plan<'a, I>(argv: I) -> Action
where
    I: IntoIterator<Item = &'a OsString>,
{
    let items: Vec<&OsString> = argv.into_iter().collect();
    if items.len() < 2 {
        return Action::Usage;
    }
    Action::Exec {
        path: items[1].clone(),
        args: items[1..].iter().map(|s| (*s).clone()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> OsString {
        OsString::from(s)
    }

    #[test]
    fn no_args_is_usage() {
        assert!(matches!(plan(vec![]), Action::Usage));
        assert!(matches!(
            plan(vec![os("/x/libzd_sv_launch.so")].iter()),
            Action::Usage
        ));
    }

    #[test]
    fn single_arg_execs_with_path_as_argv0() {
        match plan(vec![os("l"), os("/bin/true")].iter()) {
            Action::Exec { path, args } => {
                assert_eq!(path, os("/bin/true"));
                assert_eq!(args, vec![os("/bin/true")]);
            }
            Action::Usage => panic!("expected exec"),
        }
    }

    #[test]
    fn extra_args_pass_through_unmodified() {
        match plan(vec![os("l"), os("/bin/sh"), os("-c"), os("echo $0")].iter()) {
            Action::Exec { path, args } => {
                assert_eq!(path, os("/bin/sh"));
                assert_eq!(args, vec![os("/bin/sh"), os("-c"), os("echo $0")]);
            }
            Action::Usage => panic!("expected exec"),
        }
    }

    #[test]
    fn empty_string_arg_is_a_valid_guest_path_position() {
        // C 版对空串路径照常 execv（返回 ENOENT → 127）；plan 不特殊化。
        match plan(vec![os("l"), os("")].iter()) {
            Action::Exec { path, args } => {
                assert_eq!(path, os(""));
                assert_eq!(args, vec![os("")]);
            }
            Action::Usage => panic!("expected exec"),
        }
    }
}
