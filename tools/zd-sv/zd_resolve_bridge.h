// 证道终端第一方原型 · zd_sv M3 resolve Rust 桥共享契约头（C↔Rust FFI）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//
// 用途：`zd_sv.c` 在 `ZD_RESOLVE_RUST` 下把 resolve 区（zd_sv.c:1395-2631）的调用
// 分发到 Rust 实现（`rust/zd_sv/src/resolve.rs`，经 `rust/zd_sv/src/sys.rs` 导出
// `zd_rs_*`）。本头文件是两侧共享布局/常量/原型的单一事实源：
// - `struct zd_rs_bind_ent` 逐布局镜像 zd_sv.c 的 `struct bind_ent`（648 字节）；
// - `struct zd_rs_stat` 镜像 arm64 `struct stat`（128 字节，`st_mode` 偏移 16）；
// - `enum zd_rs_abi_const_id` 列出运行时自检（Rust `sys::abi_ok()` 调
//   `zd_c_abi_const()` 逐项比对）的常量顺序，Rust 侧 `abi::ABI_EXPECT` 同序；
// - `zd_rs_*` 为 Rust 导出（`#[no_mangle] extern "C"`），签名与 C oracle 逐项一致
//   （`zd_rs_proc_fd_dir_comp_is_magic` 例外：C 包装层把 bind 指针折算为下标，-1=NULL）。
#ifndef ZD_RESOLVE_BRIDGE_H
#define ZD_RESOLVE_BRIDGE_H

#include <stddef.h>
#include <stdint.h>

/* C↔Rust 共享布局：镜像 zd_sv.c `struct bind_ent`（char[128]+char[512]+int+int）。 */
struct zd_rs_bind_ent {
    char guest[128];
    char host[512];
    int fd;
    int kind;
};

/* C↔Rust 共享布局：arm64 `struct stat`（内核/Android bionic ABI，128 字节）。 */
struct zd_rs_stat {
    unsigned long st_dev;
    unsigned long st_ino;
    unsigned int st_mode;
    unsigned int st_nlink;
    unsigned int st_uid;
    unsigned int st_gid;
    unsigned long st_rdev;
    unsigned long __pad1;
    long st_size;
    int st_blksize;
    int __pad2;
    long st_blocks;
    /* 时间字段不加 st_ 前缀：bionic <sys/stat.h> 把 st_atime/st_mtime/st_ctime 宏展开为
     * st_atim.tv_sec 等，会与结构成员名冲突；布局与 Rust abi::Stat 逐字节一致。 */
    long rs_atime;
    unsigned long rs_atime_nsec;
    long rs_mtime;
    unsigned long rs_mtime_nsec;
    long rs_ctime;
    unsigned long rs_ctime_nsec;
    unsigned int __unused4;
    unsigned int __unused5;
};

_Static_assert(sizeof(struct zd_rs_bind_ent) == 648, "zd_rs_bind_ent size");
_Static_assert(offsetof(struct zd_rs_bind_ent, host) == 128, "zd_rs_bind_ent host off");
_Static_assert(offsetof(struct zd_rs_bind_ent, fd) == 640, "zd_rs_bind_ent fd off");
_Static_assert(sizeof(struct zd_rs_stat) == 128, "zd_rs_stat size");
_Static_assert(offsetof(struct zd_rs_stat, st_mode) == 16, "zd_rs_stat st_mode off");

/* 运行时 ABI 自检常量顺序：Rust `abi::ABI_EXPECT[idx]` 必须逐项相等。 */
enum zd_rs_abi_const_id {
    ZD_RS_ABI_ZD_MAX_PATH = 0,
    ZD_RS_ABI_ZD_MAX_BINDS,
    ZD_RS_ABI_ZD_MAX_LINKS,
    ZD_RS_ABI_ZD_INTERNAL_FD_MIN,
    ZD_RS_ABI_ZD_BIND_NORMAL,
    ZD_RS_ABI_ZD_BIND_PROC,
    ZD_RS_ABI_ZD_BIND_SYS,
    ZD_RS_ABI_O_PATH,
    ZD_RS_ABI_O_DIRECTORY,
    ZD_RS_ABI_O_NOFOLLOW,
    ZD_RS_ABI_O_CLOEXEC,
    ZD_RS_ABI_O_ACCMODE,
    ZD_RS_ABI_O_CREAT,
    ZD_RS_ABI_O_TRUNC,
    ZD_RS_ABI_O_APPEND,
    ZD_RS_ABI_O_TMPFILE,
    ZD_RS_ABI_AT_FDCWD,
    ZD_RS_ABI_AT_SYMLINK_NOFOLLOW,
    ZD_RS_ABI_NR_OPENAT,
    ZD_RS_ABI_NR_CLOSE,
    ZD_RS_ABI_NR_FSTAT,
    ZD_RS_ABI_NR_READLINKAT,
    ZD_RS_ABI_NR_NEWFSTATAT,
    ZD_RS_ABI_NR_GETCWD,
    ZD_RS_ABI_NR_GETPID,
    ZD_RS_ABI_NR_GETTID,
    ZD_RS_ABI_ENOENT,
    ZD_RS_ABI_EBADF,
    ZD_RS_ABI_EACCES,
    ZD_RS_ABI_ENXIO,
    ZD_RS_ABI_ENAMETOOLONG,
    ZD_RS_ABI_ELOOP,
    ZD_RS_ABI_EXDEV,
    ZD_RS_ABI_EINVAL,
    ZD_RS_ABI_EFAULT,
    ZD_RS_ABI_EIO,
    ZD_RS_ABI_EAGAIN,
    ZD_RS_ABI_SIZEOF_BIND_ENT,
    ZD_RS_ABI_OFF_BIND_ENT_FD,
    ZD_RS_ABI_SIZEOF_STAT,
    ZD_RS_ABI_OFF_STAT_MODE,
    ZD_RS_ABI_LEN_VSEAT_TTY_PATH,
    ZD_RS_ABI_S_IFMT,
    ZD_RS_ABI_S_IFLNK,
    ZD_RS_ABI_COUNT
};

#ifdef ZD_RESOLVE_RUST

/* Rust 导出：resolve 区逐函数（实现与安全边界见 rust/zd_sv/src/{resolve,sys}.rs）。 */
int zd_rs_resolve_abs_ex(const char *path, int follow_final, int reject_symlinks,
                         int no_magiclinks, int no_xdev, int *out_dirfd, int *out_owned,
                         char *out_name, size_t out_cap, int *out_ro);
int zd_rs_resolve_abs(const char *path, int follow_final, int *out_dirfd, int *out_owned,
                      char *out_name, size_t out_cap);
int zd_rs_fd_to_host_path(int fd, char *out, size_t cap);
int zd_rs_fd_proc_path(int fd, char *out, size_t cap);
int zd_rs_resolution_proc_path(int dfd, const char *name, int with_name, char *out, size_t cap);
int zd_rs_open_pinned_final(int dfd, const char *name, int *out_fd);
long zd_rs_open_final_atomic(int dfd, const char *name, int flags, unsigned long mode,
                             int follow, int *retry);
int zd_rs_final_is_symlink_at(int dfd, const char *name);
int zd_rs_fd_is_memfd(int fd);
int zd_rs_host_path_to_guest(const char *host, char *out, size_t cap);
int zd_rs_capture_exec_guest_path(int fd, const char *guest_path);
int zd_rs_fd_to_guest_path(int fd, char *out, size_t cap);
int zd_rs_proc_comp_is(const char *p, size_t n, const char *lit);
int zd_rs_proc_parse_fd_digits(const char *s, size_t n, int *out_fd);
int zd_rs_proc_fd_target_to_guest(const char *raw, char *out, size_t cap,
                                  int *out_is_path, int *out_deleted);
int zd_rs_proc_fd_guest_path_parse(const char *abs, int *out_fd);
int zd_rs_proc_lex_trim_dots(const char *in, char *out, size_t outsz);
long zd_rs_proc_fd_readlink_view(int pvfd, void *ubuf, size_t ubufsz);
int zd_rs_proc_fd_dir_path_comp_is_magic(int dirfd, const char *comp, int *out_fd);
int zd_rs_proc_fd_dir_comp_is_magic(int bind_idx, int dirfd, const char *comp, int *out_fd);
int zd_rs_proc_virtual_link_target_at(int dirfd, const char *comp, char *out, size_t cap,
                                      int *out_err);
int zd_rs_proc_virtual_readlink_try(int dirfd, const char *comp, void *ubuf, size_t ubufsz,
                                    long *out_ret);
int zd_rs_cwd_to_guest_base(char *out, size_t cap);
int zd_rs_guest_abs_for_at(int dirfd, const char *path, char *out, size_t cap);
int zd_rs_resolve_at_ex_flags_xdev(int dirfd, const char *path, int follow_final,
                                   int reject_symlinks, int no_magiclinks, int no_xdev,
                                   int *out_dirfd, int *out_owned, char *out_name,
                                   size_t out_cap, int *out_ro);
int zd_rs_resolve_at_ex_flags(int dirfd, const char *path, int follow_final,
                              int reject_symlinks, int no_magiclinks, int *out_dirfd,
                              int *out_owned, char *out_name, size_t out_cap, int *out_ro);
int zd_rs_resolve_at_ex(int dirfd, const char *path, int follow_final, int reject_symlinks,
                        int *out_dirfd, int *out_owned, char *out_name, size_t out_cap,
                        int *out_ro);
int zd_rs_resolve_at(int dirfd, const char *path, int follow_final, int *out_dirfd,
                     int *out_owned, char *out_name, size_t out_cap, int *out_ro);
int zd_rs_guest_base_for_dirfd(int dirfd, char *out, size_t cap);
int zd_rs_guest_matches_bind(const char *gp, const char *bguest);
int zd_rs_guest_is_under_any_bind(const char *gp);
int zd_rs_guest_mount_index(const char *gp);
int zd_rs_guest_is_bind_root(const char *gp);
int zd_rs_guest_path_from_resolution(int dfd, const char *name, char *out, size_t cap);
int zd_rs_resolve_rooted_ex(int dirfd, int in_root, const char *path, int follow_final,
                            int reject_symlinks, int no_magiclinks, int *out_dirfd,
                            int *out_owned, char *out_name, size_t out_cap, int *out_ro);
int zd_rs_make_guest_abs(const char *base, const char *rel, char *out, size_t cap);
int zd_rs_resolve_abi_selfcheck(void);

#endif /* ZD_RESOLVE_RUST */

#endif /* ZD_RESOLVE_BRIDGE_H */
