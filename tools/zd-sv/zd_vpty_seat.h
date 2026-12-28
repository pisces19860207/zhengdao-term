/* 证道终端第一方原型 · zd_vpty seat 跨进程共享页布局（C/Rust 共用契约）
 * 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
 * 仅用于 T35 A vPTY 原型候选验证，不进入生产 APK／jniLibs。
 */
#ifndef ZD_VPTY_SEAT_H
#define ZD_VPTY_SEAT_H

#include <stdint.h>
#include <stddef.h>

#define ZD_VPTY_MAGIC "ZDVPTY01"
#define ZD_VPTY_MAGIC_SIZE 8u
#define ZD_VPTY_VERSION 1u
#define ZD_VPTY_PAGE_SIZE 4096u
#define ZD_VPTY_SEAT_FD_NUM 198
#define ZD_VPTY_TTY_PATH "/dev/pts/0"
#define ZD_VPTY_TTY_NAME "pts/0"
#define ZD_VPTY_TTY_MAJOR 136u
#define ZD_VPTY_TTY_MINOR 0u
/* Synthetic device identity shared by fstat(seat)/stat(/dev/pts/0). */
#define ZD_VPTY_ST_DEV ((dev_t)0x5a)
#define ZD_VPTY_ST_INO ((ino_t)1)

#define ZD_VPTY_OFF_MAGIC 0u
#define ZD_VPTY_OFF_VERSION 8u
#define ZD_VPTY_OFF_PAGE_SIZE 12u
#define ZD_VPTY_OFF_SEQ 16u
#define ZD_VPTY_OFF_LOCK 20u
#define ZD_VPTY_OFF_TERMIOS 64u
#define ZD_VPTY_OFF_WINSIZE 104u
#define ZD_VPTY_OFF_FG_PGID 112u
#define ZD_VPTY_OFF_FLUSH_SEQ 116u
#define ZD_VPTY_OFF_HOST_PID 120u
#define ZD_VPTY_OFF_GUEST_PID 124u
#define ZD_VPTY_TERMIOS_SIZE 36u
#define ZD_VPTY_WINSIZE_SIZE 8u

/* Linux/arm64 asm-generic struct termios ABI (4*u32 + u8 + u8[19]). */
_Static_assert(sizeof(uint32_t) == 4, "u32 ABI");
_Static_assert(ZD_VPTY_OFF_TERMIOS + ZD_VPTY_TERMIOS_SIZE <= ZD_VPTY_OFF_WINSIZE,
               "termios layout");
_Static_assert(ZD_VPTY_OFF_WINSIZE + ZD_VPTY_WINSIZE_SIZE <= ZD_VPTY_OFF_FG_PGID,
               "winsize layout");
_Static_assert(ZD_VPTY_OFF_HOST_PID + 4 <= ZD_VPTY_PAGE_SIZE, "page layout");

#endif /* ZD_VPTY_SEAT_H */