// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! PRoot scratch 布局与 Linux `MAX_ARG_STRLEN` 换算（纯逻辑，跨平台可单测）。
//!
//! Linux 内核把单条 execve argv 字符串上限定为 `MAX_ARG_STRLEN = 32 * PAGE_SIZE`：
//! 4KB 页是 128KB，16KB 页是 512KB，64KB 页是 2MB。scratch 槽位必须跟着实际页大小扩容，
//! 否则 16KB 页设备上内核允许的长参数会被 tracer 自己的固定 64KB 槽位误判成 E2BIG。

use std::sync::OnceLock;

pub const SCRATCH_SLOTS: usize = 256;
/// 槽位前部固定给路径/字符串的头部，前 8KB 是两个 PATH_MAX 路径区。
pub const SCRATCH_HEADER_SIZE: usize = 8192;
/// argv 指针数组保留区（16KB = 2048 个指针）。
pub const SCRATCH_ARGV_RESERVE: usize = 16 * 1024;
pub const MAX_ARG_STRLEN_PAGES: usize = 32;

pub fn page_size() -> usize {
    static PAGE: OnceLock<usize> = OnceLock::new();
    *PAGE.get_or_init(|| {
        #[cfg(unix)]
        {
            let p = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
            if p > 0 { p as usize } else { 4096 }
        }
        #[cfg(not(unix))]
        {
            4096
        }
    })
}

pub fn max_arg_strlen_for_page(page: usize) -> usize {
    page.max(1).saturating_mul(MAX_ARG_STRLEN_PAGES)
}

/// 单条 argv/env 字符串上限（Linux `MAX_ARG_STRLEN`）。
pub fn max_arg_strlen() -> usize {
    max_arg_strlen_for_page(page_size())
}

fn align_up(v: usize, a: usize) -> usize {
    let a = a.max(1);
    (v + a - 1) / a * a
}

/// 单个 tid 槽位大小：头部 + 最大单参数 + argv 指针保留区，再按页大小对齐。
pub fn scratch_slot_size_for_page(page: usize) -> usize {
    let need = SCRATCH_HEADER_SIZE
        .saturating_add(max_arg_strlen_for_page(page))
        .saturating_add(SCRATCH_ARGV_RESERVE);
    align_up(need, page)
}

pub fn scratch_slot_size() -> usize {
    scratch_slot_size_for_page(page_size())
}

pub fn scratch_size_for_page(page: usize) -> usize {
    SCRATCH_SLOTS.saturating_mul(scratch_slot_size_for_page(page))
}

pub fn scratch_size() -> usize {
    SCRATCH_SLOTS.saturating_mul(scratch_slot_size())
}

pub fn off_str() -> usize {
    SCRATCH_HEADER_SIZE
}

pub fn off_argv() -> usize {
    scratch_slot_size().saturating_sub(SCRATCH_ARGV_RESERVE)
}

pub fn off_str_end() -> usize {
    off_argv()
}

pub fn off_slot_end() -> usize {
    scratch_slot_size()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_arg_strlen_follows_page_size() {
        assert_eq!(max_arg_strlen_for_page(4096), 128 * 1024);
        assert_eq!(max_arg_strlen_for_page(16384), 512 * 1024);
        assert_eq!(max_arg_strlen_for_page(65536), 2 * 1024 * 1024);
    }

    #[test]
    fn slot_can_hold_one_max_arg_plus_paths_and_argv_table() {
        for page in [4096usize, 16384, 65536] {
            let slot = scratch_slot_size_for_page(page);
            let argv_off = slot - SCRATCH_ARGV_RESERVE;
            assert!(slot % page == 0);
            assert!(
                argv_off >= SCRATCH_HEADER_SIZE + max_arg_strlen_for_page(page),
                "page={page} slot={slot} argv_off={argv_off}"
            );
            // 至少还能放下 6 个 loader 固定参数和 2000 个以上 argv 指针
            assert!(SCRATCH_ARGV_RESERVE >= 2048 * 8);
        }
    }

    #[test]
    fn slot_size_matches_actual_page_at_least_old_64k() {
        let slot = scratch_slot_size();
        assert!(slot >= 64 * 1024);
        assert!(slot >= SCRATCH_HEADER_SIZE + max_arg_strlen() + SCRATCH_ARGV_RESERVE);
        assert_eq!(off_str(), 8192);
        assert_eq!(off_str_end(), off_argv());
        assert_eq!(off_slot_end(), slot);
    }
}