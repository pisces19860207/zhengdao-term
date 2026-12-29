/* 证道终端第一方原型 · zd_vseat seat 跨进程共享页布局（C/Rust 共用契约）
 * 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
 * 仅用于 T35 A vseat 原型候选验证，不进入生产 APK／jniLibs。
 */
#ifndef ZD_VSEAT_SEAT_H
#define ZD_VSEAT_SEAT_H

#include <stdint.h>
#include <stddef.h>

#define ZD_VSEAT_MAGIC "ZDVSEAT1"
#define ZD_VSEAT_MAGIC_SIZE 8u
#define ZD_VSEAT_VERSION 1u
#define ZD_VSEAT_PAGE_SIZE 4096u
#define ZD_VSEAT_FD 198
#define ZD_VSEAT_TTY_PATH "/dev/pts/0"
#define ZD_VSEAT_TTY_NAME "pts/0"
#define ZD_VSEAT_TTY_MAJOR 136u
#define ZD_VSEAT_TTY_MINOR 0u
/* Synthetic device identity shared by fstat(seat)/stat(/dev/pts/0). */
#define ZD_VSEAT_ST_DEV ((dev_t)0x5a)
#define ZD_VSEAT_ST_INO ((ino_t)1)

#define ZD_VSEAT_OFF_MAGIC 0u
#define ZD_VSEAT_OFF_VERSION 8u
#define ZD_VSEAT_OFF_PAGE_SIZE 12u
#define ZD_VSEAT_OFF_SEQ 16u
#define ZD_VSEAT_OFF_LOCK 20u
#define ZD_VSEAT_OFF_TERMIOS 64u
#define ZD_VSEAT_OFF_WINSIZE 104u
#define ZD_VSEAT_OFF_FG_PGID 112u
#define ZD_VSEAT_OFF_FLUSH_SEQ 116u
#define ZD_VSEAT_OFF_HOST_PID 120u
#define ZD_VSEAT_OFF_GUEST_PID 124u
#define ZD_VSEAT_TERMIOS_SIZE 36u
#define ZD_VSEAT_WINSIZE_SIZE 8u

/* Linux/arm64 asm-generic struct termios ABI (4*u32 + u8 + u8[19]). */
_Static_assert(sizeof(uint32_t) == 4, "u32 ABI");
_Static_assert(ZD_VSEAT_OFF_TERMIOS + ZD_VSEAT_TERMIOS_SIZE <= ZD_VSEAT_OFF_WINSIZE,
               "termios layout");
_Static_assert(ZD_VSEAT_OFF_WINSIZE + ZD_VSEAT_WINSIZE_SIZE <= ZD_VSEAT_OFF_FG_PGID,
               "winsize layout");
_Static_assert(ZD_VSEAT_OFF_HOST_PID + 4 <= ZD_VSEAT_PAGE_SIZE, "page layout");

#endif /* ZD_VSEAT_SEAT_H */