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
#define ZD_VSEAT_OFF_EOF_SEQ 128u
#define ZD_VSEAT_OFF_EOF_ACK 132u
#define ZD_VSEAT_OFF_OUTPUT_FLUSH_SEQ 136u
#define ZD_VSEAT_OFF_OUTPUT_FLUSH_ACK 140u
#define ZD_VSEAT_OFF_DRAIN_SEQ 144u
#define ZD_VSEAT_OFF_DRAIN_ACK 148u
#define ZD_VSEAT_OFF_OUTPUT_FLOW 152u
#define ZD_VSEAT_OFF_PENDING_LEN 156u
#define ZD_VSEAT_CONTROL_END 160u
#define ZD_VSEAT_EOF_FIELDS_SIZE 8u
#define ZD_VSEAT_TERMIOS_SIZE 36u
#define ZD_VSEAT_WINSIZE_SIZE 8u

/* Linux/arm64 asm-generic c_cc indices used by the line discipline. */
#define ZD_VSEAT_VINTR 0u
#define ZD_VSEAT_VQUIT 1u
#define ZD_VSEAT_VERASE 2u
#define ZD_VSEAT_VKILL 3u
#define ZD_VSEAT_VEOF 4u
#define ZD_VSEAT_VTIME 5u
#define ZD_VSEAT_VMIN 6u
#define ZD_VSEAT_VSUSP 10u
#define ZD_VSEAT_VEOL 11u
#define ZD_VSEAT_VREPRINT 12u
#define ZD_VSEAT_VWERASE 14u
#define ZD_VSEAT_VLNEXT 15u
#define ZD_VSEAT_VEOL2 16u

/* Linux/arm64 asm-generic termios flag bits (C/Rust shared). */
#define ZD_VSEAT_ICRNL 0x100u
#define ZD_VSEAT_IXON 0x400u
#define ZD_VSEAT_IXOFF 0x1000u
#define ZD_VSEAT_IUTF8 0x4000u
#define ZD_VSEAT_OPOST 0x1u
#define ZD_VSEAT_ONLCR 0x4u
#define ZD_VSEAT_ISIG 0x1u
#define ZD_VSEAT_ICANON 0x2u
#define ZD_VSEAT_ECHO 0x8u
#define ZD_VSEAT_ECHOE 0x10u
#define ZD_VSEAT_ECHOK 0x20u
#define ZD_VSEAT_ECHONL 0x40u
#define ZD_VSEAT_NOFLSH 0x80u
#define ZD_VSEAT_TOSTOP 0x100u
#define ZD_VSEAT_ECHOCTL 0x200u
#define ZD_VSEAT_ECHOKE 0x800u
#define ZD_VSEAT_IEXTEN 0x8000u

/* Linux/arm64 asm-generic struct termios ABI (4*u32 + u8 + u8[19]). */
_Static_assert(sizeof(uint32_t) == 4, "u32 ABI");
_Static_assert(ZD_VSEAT_OFF_TERMIOS + ZD_VSEAT_TERMIOS_SIZE <= ZD_VSEAT_OFF_WINSIZE,
               "termios layout");
_Static_assert(ZD_VSEAT_OFF_WINSIZE + ZD_VSEAT_WINSIZE_SIZE <= ZD_VSEAT_OFF_FG_PGID,
               "winsize layout");
_Static_assert(ZD_VSEAT_OFF_HOST_PID + 4 <= ZD_VSEAT_OFF_EOF_SEQ,
               "host pid layout");
_Static_assert(ZD_VSEAT_OFF_EOF_ACK + 4 <= ZD_VSEAT_PAGE_SIZE,
               "page layout");

#endif /* ZD_VSEAT_SEAT_H */