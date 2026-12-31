// 证道终端第一方原型 · zd_vseat seat 共享页布局（Rust 与 C 同契约）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 仅用于 T35 A vseat 原型候选验证，不进入生产 APK／jniLibs。

pub const MAGIC: &[u8; 8] = b"ZDVSEAT1";
pub const VERSION: u32 = 1;
pub const PAGE_SIZE: usize = 4096;
pub const FD_ENV: &str = "ZD_VSEAT_FD";
/// Launch-bridge fd number. zdsv moves this fd into its internal protection
/// domain (>= 2048) and closes 198 before guest code starts.
pub const BOOTSTRAP_FD: i32 = 198;
pub const TTY_PATH: &str = "/dev/pts/0";
pub const TTY_NAME: &str = "pts/0";
pub const TTY_MAJOR: u32 = 136;
pub const TTY_MINOR: u32 = 0;
pub const ST_DEV: u64 = 0x5a;
pub const ST_INO: u64 = 1;

pub const OFF_MAGIC: usize = 0;
pub const OFF_VERSION: usize = 8;
pub const OFF_PAGE_SIZE: usize = 12;
pub const OFF_SEQ: usize = 16;
pub const OFF_LOCK: usize = 20;
pub const OFF_TERMIOS: usize = 64;
pub const OFF_WINSIZE: usize = 104;
pub const OFF_FG_PGID: usize = 112;
pub const OFF_FLUSH_SEQ: usize = 116;
pub const OFF_HOST_PID: usize = 120;
pub const OFF_GUEST_PID: usize = 124;
pub const OFF_EOF_SEQ: usize = 128;
pub const OFF_EOF_ACK: usize = 132;
pub const OFF_OUTPUT_FLUSH_SEQ: usize = 136;
pub const OFF_OUTPUT_FLUSH_ACK: usize = 140;
pub const OFF_DRAIN_SEQ: usize = 144;
pub const OFF_DRAIN_ACK: usize = 148;
pub const OFF_OUTPUT_FLOW: usize = 152;
pub const OFF_PENDING_LEN: usize = 156;
pub const CONTROL_END: usize = 160;
pub const EOF_FIELDS_SIZE: usize = 8;
pub const TERMIOS_SIZE: usize = 36;
pub const WINSIZE_SIZE: usize = 8;

pub const NCCS: usize = 19;
pub const VINTR: usize = 0;
pub const VQUIT: usize = 1;
pub const VERASE: usize = 2;
pub const VKILL: usize = 3;
pub const VEOF: usize = 4;
pub const VTIME: usize = 5;
pub const VMIN: usize = 6;
pub const VSWTC: usize = 7;
pub const VSTART: usize = 8;
pub const VSTOP: usize = 9;
pub const VSUSP: usize = 10;
pub const VEOL: usize = 11;
pub const VREPRINT: usize = 12;
pub const VDISCARD: usize = 13;
pub const VWERASE: usize = 14;
pub const VLNEXT: usize = 15;
pub const VEOL2: usize = 16;

pub const ICRNL: u32 = 0x100;
pub const IXON: u32 = 0x400;
pub const IXOFF: u32 = 0x1000;
pub const IUTF8: u32 = 0x4000;
pub const OPOST: u32 = 0x1;
pub const ONLCR: u32 = 0x4;
pub const ISIG: u32 = 0x1;
pub const ICANON: u32 = 0x2;
pub const ECHO: u32 = 0x8;
pub const ECHOE: u32 = 0x10;
pub const ECHOK: u32 = 0x20;
pub const ECHONL: u32 = 0x40;
pub const NOFLSH: u32 = 0x80;
pub const TOSTOP: u32 = 0x100;
pub const ECHOCTL: u32 = 0x200;
pub const ECHOKE: u32 = 0x800;
pub const IEXTEN: u32 = 0x8000;

pub const CS8: u32 = 0x30;
pub const CREAD: u32 = 0x80;
pub const B38400: u32 = 0x0f;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Termios {
    pub iflag: u32,
    pub oflag: u32,
    pub cflag: u32,
    pub lflag: u32,
    pub line: u8,
    pub cc: [u8; NCCS],
}

impl Termios {
    pub fn from_bytes(bytes: &[u8; TERMIOS_SIZE]) -> Self {
        let rd = |o: usize| -> u32 {
            u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]])
        };
        let mut cc = [0u8; NCCS];
        cc.copy_from_slice(&bytes[17..36]);
        Termios {
            iflag: rd(0),
            oflag: rd(4),
            cflag: rd(8),
            lflag: rd(12),
            line: bytes[16],
            cc,
        }
    }

    pub fn to_bytes(&self) -> [u8; TERMIOS_SIZE] {
        let mut b = [0u8; TERMIOS_SIZE];
        b[0..4].copy_from_slice(&self.iflag.to_le_bytes());
        b[4..8].copy_from_slice(&self.oflag.to_le_bytes());
        b[8..12].copy_from_slice(&self.cflag.to_le_bytes());
        b[12..16].copy_from_slice(&self.lflag.to_le_bytes());
        b[16] = self.line;
        b[17..36].copy_from_slice(&self.cc);
        b
    }

    pub fn default_linux_tty() -> Self {
        let mut cc = [0u8; NCCS];
        cc[VINTR] = 3;
        cc[VQUIT] = 28;
        cc[VERASE] = 127;
        cc[VKILL] = 21;
        cc[VEOF] = 4;
        cc[VTIME] = 0;
        cc[VMIN] = 1;
        cc[VSTART] = 17;
        cc[VSTOP] = 19;
        cc[VSUSP] = 26;
        cc[VREPRINT] = 18;
        cc[VDISCARD] = 15;
        cc[VWERASE] = 23;
        cc[VLNEXT] = 22;
        Termios {
            // Align with production rust/pty/src/pty.rs: IUTF8 on, IXON/IXOFF off.
            iflag: ICRNL | IUTF8,
            oflag: OPOST | ONLCR,
            cflag: B38400 | CS8 | CREAD,
            lflag: ISIG | ICANON | ECHO | ECHOE | ECHOK | ECHOCTL | ECHOKE | IEXTEN,
            line: 0,
            cc,
        }
    }

    pub fn is_canon(&self) -> bool {
        self.lflag & ICANON != 0
    }
    pub fn is_echo(&self) -> bool {
        self.lflag & ECHO != 0
    }
    pub fn is_isig(&self) -> bool {
        self.lflag & ISIG != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Winsize {
    pub rows: u16,
    pub cols: u16,
    pub xpixel: u16,
    pub ypixel: u16,
}

impl Winsize {
    pub fn from_bytes(b: &[u8; WINSIZE_SIZE]) -> Self {
        Winsize {
            rows: u16::from_le_bytes([b[0], b[1]]),
            cols: u16::from_le_bytes([b[2], b[3]]),
            xpixel: u16::from_le_bytes([b[4], b[5]]),
            ypixel: u16::from_le_bytes([b[6], b[7]]),
        }
    }
    pub fn to_bytes(&self) -> [u8; WINSIZE_SIZE] {
        let mut b = [0u8; WINSIZE_SIZE];
        b[0..2].copy_from_slice(&self.rows.to_le_bytes());
        b[2..4].copy_from_slice(&self.cols.to_le_bytes());
        b[4..6].copy_from_slice(&self.xpixel.to_le_bytes());
        b[6..8].copy_from_slice(&self.ypixel.to_le_bytes());
        b
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatState {
    pub termios: Termios,
    pub winsize: Winsize,
    pub fg_pgid: i32,
    pub flush_seq: u32,
    pub host_pid: i32,
    pub guest_pid: i32,
    pub eof_seq: u32,
    pub eof_ack: u32,
    pub output_flush_seq: u32,
    pub output_flush_ack: u32,
    pub drain_seq: u32,
    pub drain_ack: u32,
    pub output_flow: u32,
    pub pending_len: u32,
}

impl SeatState {
    pub fn initial(host_pid: i32, guest_pid: i32) -> Self {
        SeatState {
            termios: Termios::default_linux_tty(),
            winsize: Winsize {
                rows: 24,
                cols: 80,
                xpixel: 0,
                ypixel: 0,
            },
            fg_pgid: guest_pid,
            flush_seq: 0,
            host_pid,
            guest_pid,
            eof_seq: 0,
            eof_ack: 0,
            output_flush_seq: 0,
            output_flush_ack: 0,
            drain_seq: 0,
            drain_ack: 0,
            output_flow: 0,
            pending_len: 0,
        }
    }
}

/// Encode a complete page image (used by unit tests and as the layout oracle).
pub fn encode_page(state: &SeatState) -> [u8; PAGE_SIZE] {
    let mut page = [0u8; PAGE_SIZE];
    page[OFF_MAGIC..OFF_MAGIC + 8].copy_from_slice(MAGIC);
    page[OFF_VERSION..OFF_VERSION + 4].copy_from_slice(&VERSION.to_le_bytes());
    page[OFF_PAGE_SIZE..OFF_PAGE_SIZE + 4].copy_from_slice(&(PAGE_SIZE as u32).to_le_bytes());
    page[OFF_TERMIOS..OFF_TERMIOS + TERMIOS_SIZE].copy_from_slice(&state.termios.to_bytes());
    page[OFF_WINSIZE..OFF_WINSIZE + WINSIZE_SIZE].copy_from_slice(&state.winsize.to_bytes());
    page[OFF_FG_PGID..OFF_FG_PGID + 4].copy_from_slice(&state.fg_pgid.to_le_bytes());
    page[OFF_FLUSH_SEQ..OFF_FLUSH_SEQ + 4].copy_from_slice(&state.flush_seq.to_le_bytes());
    page[OFF_HOST_PID..OFF_HOST_PID + 4].copy_from_slice(&state.host_pid.to_le_bytes());
    page[OFF_GUEST_PID..OFF_GUEST_PID + 4].copy_from_slice(&state.guest_pid.to_le_bytes());
    page[OFF_EOF_SEQ..OFF_EOF_SEQ + 4].copy_from_slice(&state.eof_seq.to_le_bytes());
    page[OFF_EOF_ACK..OFF_EOF_ACK + 4].copy_from_slice(&state.eof_ack.to_le_bytes());
    page[OFF_OUTPUT_FLUSH_SEQ..OFF_OUTPUT_FLUSH_SEQ + 4]
        .copy_from_slice(&state.output_flush_seq.to_le_bytes());
    page[OFF_OUTPUT_FLUSH_ACK..OFF_OUTPUT_FLUSH_ACK + 4]
        .copy_from_slice(&state.output_flush_ack.to_le_bytes());
    page[OFF_DRAIN_SEQ..OFF_DRAIN_SEQ + 4].copy_from_slice(&state.drain_seq.to_le_bytes());
    page[OFF_DRAIN_ACK..OFF_DRAIN_ACK + 4].copy_from_slice(&state.drain_ack.to_le_bytes());
    page[OFF_OUTPUT_FLOW..OFF_OUTPUT_FLOW + 4].copy_from_slice(&state.output_flow.to_le_bytes());
    page[OFF_PENDING_LEN..OFF_PENDING_LEN + 4].copy_from_slice(&state.pending_len.to_le_bytes());
    page
}

pub fn decode_page(page: &[u8; PAGE_SIZE]) -> Option<SeatState> {
    if &page[OFF_MAGIC..OFF_MAGIC + 8] != MAGIC {
        return None;
    }
    if u32::from_le_bytes(page[OFF_VERSION..OFF_VERSION + 4].try_into().ok()?) != VERSION {
        return None;
    }
    if u32::from_le_bytes(page[OFF_PAGE_SIZE..OFF_PAGE_SIZE + 4].try_into().ok()?) as usize
        != PAGE_SIZE
    {
        return None;
    }
    let mut tb = [0u8; TERMIOS_SIZE];
    tb.copy_from_slice(&page[OFF_TERMIOS..OFF_TERMIOS + TERMIOS_SIZE]);
    let mut wb = [0u8; WINSIZE_SIZE];
    wb.copy_from_slice(&page[OFF_WINSIZE..OFF_WINSIZE + WINSIZE_SIZE]);
    let rd_i32 = |o: usize| i32::from_le_bytes(page[o..o + 4].try_into().unwrap());
    Some(SeatState {
        termios: Termios::from_bytes(&tb),
        winsize: Winsize::from_bytes(&wb),
        fg_pgid: rd_i32(OFF_FG_PGID),
        flush_seq: u32::from_le_bytes(page[OFF_FLUSH_SEQ..OFF_FLUSH_SEQ + 4].try_into().ok()?),
        host_pid: rd_i32(OFF_HOST_PID),
        guest_pid: rd_i32(OFF_GUEST_PID),
        eof_seq: u32::from_le_bytes(page[OFF_EOF_SEQ..OFF_EOF_SEQ + 4].try_into().ok()?),
        eof_ack: u32::from_le_bytes(page[OFF_EOF_ACK..OFF_EOF_ACK + 4].try_into().ok()?),
        output_flush_seq: u32::from_le_bytes(
            page[OFF_OUTPUT_FLUSH_SEQ..OFF_OUTPUT_FLUSH_SEQ + 4]
                .try_into()
                .ok()?,
        ),
        output_flush_ack: u32::from_le_bytes(
            page[OFF_OUTPUT_FLUSH_ACK..OFF_OUTPUT_FLUSH_ACK + 4]
                .try_into()
                .ok()?,
        ),
        drain_seq: u32::from_le_bytes(page[OFF_DRAIN_SEQ..OFF_DRAIN_SEQ + 4].try_into().ok()?),
        drain_ack: u32::from_le_bytes(page[OFF_DRAIN_ACK..OFF_DRAIN_ACK + 4].try_into().ok()?),
        output_flow: u32::from_le_bytes(
            page[OFF_OUTPUT_FLOW..OFF_OUTPUT_FLOW + 4].try_into().ok()?,
        ),
        pending_len: u32::from_le_bytes(
            page[OFF_PENDING_LEN..OFF_PENDING_LEN + 4].try_into().ok()?,
        ),
    })
}

// 编译期布局断言（与 tools/zd-sv/zd_vseat_seat.h 的 _Static_assert 逐条镜像）。
const _: () = assert!(OFF_TERMIOS + TERMIOS_SIZE <= OFF_WINSIZE);
const _: () = assert!(OFF_WINSIZE + WINSIZE_SIZE <= OFF_FG_PGID);
const _: () = assert!(OFF_HOST_PID + 4 <= OFF_EOF_SEQ);
const _: () = assert!(OFF_EOF_ACK + 4 <= PAGE_SIZE);
const _: () = assert!(OFF_PENDING_LEN + 4 <= CONTROL_END);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_offsets_match_c_header() {
        assert_eq!(OFF_MAGIC, 0);
        assert_eq!(OFF_VERSION, 8);
        assert_eq!(OFF_PAGE_SIZE, 12);
        assert_eq!(OFF_SEQ, 16);
        assert_eq!(OFF_LOCK, 20);
        assert_eq!(OFF_TERMIOS, 64);
        assert_eq!(OFF_WINSIZE, 104);
        assert_eq!(OFF_FG_PGID, 112);
        assert_eq!(OFF_FLUSH_SEQ, 116);
        assert_eq!(OFF_HOST_PID, 120);
        assert_eq!(OFF_GUEST_PID, 124);
        assert_eq!(OFF_EOF_SEQ, 128);
        assert_eq!(OFF_EOF_ACK, 132);
        assert_eq!(OFF_OUTPUT_FLUSH_SEQ, 136);
        assert_eq!(OFF_OUTPUT_FLUSH_ACK, 140);
        assert_eq!(OFF_DRAIN_SEQ, 144);
        assert_eq!(OFF_DRAIN_ACK, 148);
        assert_eq!(OFF_OUTPUT_FLOW, 152);
        assert_eq!(OFF_PENDING_LEN, 156);
        assert_eq!(CONTROL_END, 160);
        assert_eq!(TERMIOS_SIZE, 36);
        assert_eq!(WINSIZE_SIZE, 8);
        const { assert!(OFF_PENDING_LEN + 4 <= PAGE_SIZE) };
    }

    #[test]
    fn termios_roundtrip_has_kernel_abi_shape() {
        let mut t = Termios::default_linux_tty();
        t.cc[VERASE] = 8;
        t.lflag &= !ECHO;
        let b = t.to_bytes();
        assert_eq!(b.len(), 36);
        assert_eq!(b[16], 0);
        assert_eq!(b[17 + VERASE], 8);
        assert_eq!(Termios::from_bytes(&b), t);
    }

    #[test]
    fn page_roundtrip_preserves_state() {
        let st = SeatState {
            termios: Termios::default_linux_tty(),
            winsize: Winsize {
                rows: 37,
                cols: 111,
                xpixel: 3,
                ypixel: 4,
            },
            fg_pgid: 4242,
            flush_seq: 7,
            host_pid: 100,
            guest_pid: 101,
            eof_seq: 2,
            eof_ack: 1,
            output_flush_seq: 3,
            output_flush_ack: 2,
            drain_seq: 5,
            drain_ack: 4,
            output_flow: 1,
            pending_len: 9,
        };
        let page = encode_page(&st);
        assert_eq!(decode_page(&page), Some(st));
    }

    #[test]
    fn page_rejects_bad_magic_or_version() {
        let st = SeatState::initial(1, 2);
        let mut page = encode_page(&st);
        page[0] = b'X';
        assert!(decode_page(&page).is_none());
        let mut page = encode_page(&st);
        page[OFF_VERSION] = 9;
        assert!(decode_page(&page).is_none());
    }

    #[test]
    fn bootstrap_fd_and_env_contract() {
        assert_eq!(FD_ENV, "ZD_VSEAT_FD");
        assert_eq!(BOOTSTRAP_FD, 198);
        const {
            assert!(BOOTSTRAP_FD < 900);
        }
    }

    #[test]
    fn default_termios_matches_production_iutf8_and_flow_flags() {
        let t = Termios::default_linux_tty();
        assert_ne!(t.iflag & IUTF8, 0);
        assert_eq!(t.iflag & IXON, 0);
        assert_eq!(t.iflag & IXOFF, 0);
        assert_ne!(t.iflag & ICRNL, 0);
        let b = t.to_bytes();
        let rd = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        assert_eq!(rd & IUTF8, IUTF8);
        assert_eq!(rd & (IXON | IXOFF), 0);
    }

    /// C↔Rust parity：与 tools/zd-sv/zd_vseat_seat.h 逐项核对的 oracle 测试。
    /// 任何一侧改动魔数/版本/布局/偏移/大小都必须同提交同步两侧并更新本测试。
    #[test]
    fn zd_vseat_seat_h_parity() {
        // 身份与全局常量（zd_vseat_seat.h:11-22）
        assert_eq!(MAGIC, b"ZDVSEAT1");
        assert_eq!(MAGIC.len(), 8);
        assert_eq!(VERSION, 1);
        assert_eq!(PAGE_SIZE, 4096);
        assert_eq!(BOOTSTRAP_FD, 198);
        assert_eq!(TTY_PATH, "/dev/pts/0");
        assert_eq!(TTY_NAME, "pts/0");
        assert_eq!(TTY_MAJOR, 136);
        assert_eq!(TTY_MINOR, 0);
        assert_eq!(ST_DEV, 0x5a);
        assert_eq!(ST_INO, 1);
        // offset 表（zd_vseat_seat.h:24-43）
        assert_eq!(OFF_MAGIC, 0);
        assert_eq!(OFF_VERSION, 8);
        assert_eq!(OFF_PAGE_SIZE, 12);
        assert_eq!(OFF_SEQ, 16);
        assert_eq!(OFF_LOCK, 20);
        assert_eq!(OFF_TERMIOS, 64);
        assert_eq!(OFF_WINSIZE, 104);
        assert_eq!(OFF_FG_PGID, 112);
        assert_eq!(OFF_FLUSH_SEQ, 116);
        assert_eq!(OFF_HOST_PID, 120);
        assert_eq!(OFF_GUEST_PID, 124);
        assert_eq!(OFF_EOF_SEQ, 128);
        assert_eq!(OFF_EOF_ACK, 132);
        assert_eq!(OFF_OUTPUT_FLUSH_SEQ, 136);
        assert_eq!(OFF_OUTPUT_FLUSH_ACK, 140);
        assert_eq!(OFF_DRAIN_SEQ, 144);
        assert_eq!(OFF_DRAIN_ACK, 148);
        assert_eq!(OFF_OUTPUT_FLOW, 152);
        assert_eq!(OFF_PENDING_LEN, 156);
        assert_eq!(CONTROL_END, 160);
        // 尺寸（zd_vseat_seat.h:44-46）
        assert_eq!(EOF_FIELDS_SIZE, 8);
        assert_eq!(TERMIOS_SIZE, 36);
        assert_eq!(WINSIZE_SIZE, 8);
        // Linux/arm64 asm-generic c_cc 索引（zd_vseat_seat.h:48-61）
        assert_eq!(VINTR, 0);
        assert_eq!(VQUIT, 1);
        assert_eq!(VERASE, 2);
        assert_eq!(VKILL, 3);
        assert_eq!(VEOF, 4);
        assert_eq!(VTIME, 5);
        assert_eq!(VMIN, 6);
        assert_eq!(VSUSP, 10);
        assert_eq!(VEOL, 11);
        assert_eq!(VREPRINT, 12);
        assert_eq!(VWERASE, 14);
        assert_eq!(VLNEXT, 15);
        assert_eq!(VEOL2, 16);
        // termios flag 位（zd_vseat_seat.h:63-80）
        assert_eq!(ICRNL, 0x100);
        assert_eq!(IXON, 0x400);
        assert_eq!(IXOFF, 0x1000);
        assert_eq!(IUTF8, 0x4000);
        assert_eq!(OPOST, 0x1);
        assert_eq!(ONLCR, 0x4);
        assert_eq!(ISIG, 0x1);
        assert_eq!(ICANON, 0x2);
        assert_eq!(ECHO, 0x8);
        assert_eq!(ECHOE, 0x10);
        assert_eq!(ECHOK, 0x20);
        assert_eq!(ECHONL, 0x40);
        assert_eq!(NOFLSH, 0x80);
        assert_eq!(TOSTOP, 0x100);
        assert_eq!(ECHOCTL, 0x200);
        assert_eq!(ECHOKE, 0x800);
        assert_eq!(IEXTEN, 0x8000);
    }
}
