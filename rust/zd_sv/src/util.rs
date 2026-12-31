// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::util` —— 从 `tools/zd-sv/zd_sv.c` 逐条对齐搬迁的纯工具函数。
//!
//! 迁移口径：C 版为 oracle；本模块函数与 C 语义逐字节等价（含错误码与
//! 截断行为），由 `tools/zd-sv/diff/run-lextrim-diff.sh` 在真机上做同语料差分。

/// C oracle：`zd_sv.c:2103` `proc_lex_trim_dots`。
///
/// 语义（逐条对应 C 实现）：
/// - 仅做词法折叠：`.` 组件、重复斜杠、尾随斜杠；**不**折叠 `..`、不解析 symlink；
///   含 `..` 交回完整解析器处理（返回 -1 即调用方 fallback）；
/// - 输入必须以 `/` 开头（空串/相对路径 -1）；输出缓冲至少 2 字节（-1）；
/// - 容量检查与 C 完全一致：分隔符写入要求 `o + 1 < outsz`，组件写入要求
///   `o + len < outsz`，超限 -1（不写半截结果后置 NUL 的行为由调用方重试）；
/// - 返回 0 时 `out` 以 NUL 结尾；返回 -1 时 `out` 内容不可信（与 C 相同，调用方
///   在返回 -1 时不应消费输出）。
///
/// 与 C 的差异仅两点（均为 Rust 语言层，不影响行为）：
/// - C 的 `!in` 判空在 Rust 中不存在空指针，空 slice 与空串同走 `input[0] != '/'`；
/// - `zmemcpy` 即逐字节拷贝，Rust 直接用 `copy_from_slice`（输入输出不重叠，
///   与 C 调用点约束一致）。
pub fn proc_lex_trim_dots(input: &[u8], out: &mut [u8]) -> i32 {
    if input.is_empty() || input[0] != b'/' || out.len() < 2 {
        return -1;
    }
    let mut o: usize = 1;
    out[0] = b'/';
    let n = input.len();
    let mut p: usize = 0;
    while p < n {
        while p < n && input[p] == b'/' {
            p += 1;
        }
        if p >= n {
            break;
        }
        let s = p;
        while p < n && input[p] != b'/' {
            p += 1;
        }
        let comp = &input[s..p];
        // len == 1 && s[0] == '.'（C: continue）
        if comp.len() == 1 && comp[0] == b'.' {
            continue;
        }
        // len == 2 && ".."（C: return -1）
        if comp.len() == 2 && comp[0] == b'.' && comp[1] == b'.' {
            return -1;
        }
        if o > 1 {
            if o + 1 >= out.len() {
                return -1;
            }
            out[o] = b'/';
            o += 1;
        }
        if o + comp.len() >= out.len() {
            return -1;
        }
        out[o..o + comp.len()].copy_from_slice(comp);
        o += comp.len();
    }
    out[o] = 0;
    0
}

/// `ZD_MAX_PATH`（zd_sv.c 契约上限）：2048 字节缓冲，即最多 2047 字节加 NUL。
pub const ZD_MAX_PATH: usize = 2048;


// ---------------------------------------------------------------------------
// M2 迁入：zd_sv.c:935-1123 词法/字符串工具 + 内部 fd 表模型
// ---------------------------------------------------------------------------

/// C `ZD_INTERNAL_FD_MIN`（zd_sv.c:439）：内部 fd 下限，guest 不可见。
pub const ZD_INTERNAL_FD_MIN: i32 = 2048;
/// C `ZD_MAX_BINDS`（zd_sv.c:432）。
pub const ZD_MAX_BINDS: usize = 16;
/// C `ZD_BIND_*`（zd_sv.c:649-651）。
pub const ZD_BIND_NORMAL: i32 = 0;
pub const ZD_BIND_PROC: i32 = 1;
pub const ZD_BIND_SYS: i32 = 2;

/// Linux arm64 syscall 号（zd_sv.c:395-402 及内核 ABI）。
pub const ZD_NR_GETDENTS64: i64 = 61;
pub const ZD_NR_GETTID: i64 = 178;
pub const ZD_NR_GETPID: i64 = 172;
pub const ZD_NR_OPENAT: i64 = 56;
pub const ZD_NR_CLOSE: i64 = 57;
pub const ZD_NR_FCNTL: i64 = 25;
pub const ZD_NR_CLOSE_RANGE: i64 = 436;
/// <fcntl.h> F_GETFD=1 / F_DUPFD_CLOEXEC=1030。
pub const F_GETFD: i64 = 1;
pub const F_DUPFD_CLOEXEC: i64 = 1030;
/// <linux/close_range.h>。
pub const CLOSE_RANGE_UNSHARE: u32 = 1 << 1;
pub const CLOSE_RANGE_CLOEXEC: u32 = 1 << 2;
/// arm64 open(2) flags（与 C 契约一致的字面值）。
pub const O_ACCMODE: i32 = 3;
pub const O_RDONLY: i32 = 0;
pub const O_CREAT: i32 = 0x40;
pub const O_TRUNC: i32 = 0x200;
pub const O_APPEND: i32 = 0x400;
pub const O_TMPFILE: i32 = 0x410000;

/// C `gate6` 的一次调用记录（差分比较用；nr 与前 3 个参数已足够刻画本域调用）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gate6Call {
    pub nr: i64,
    pub a0: i64,
    pub a1: i64,
    pub a2: i64,
}

impl Gate6Call {
    pub fn new(nr: i64, a0: i64, a1: i64, a2: i64) -> Self {
        Gate6Call { nr, a0, a1, a2 }
    }
}

/// C `zslen`：NUL 前长度。Rust 侧输入为无 NUL 内容字节串，长度即语义等价。
/// NUL 结尾缓冲的内容视图（首个 NUL 前字节；无 NUL 时取全缓冲）。
pub fn content(s: &[u8]) -> &[u8] {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    &s[..n]
}

pub fn zslen(s: &[u8]) -> usize {
    s.len()
}

/// 取 NUL 结尾缓冲的 C 字符串内容（不含终止符）；无 NUL 时返回整段。
pub fn zslen_slice(s: &[u8]) -> &[u8] {
    match s.iter().position(|&b| b == 0) {
        Some(n) => &s[..n],
        None => s,
    }
}

/// C `zscmp`：逐字节比较，返回差值（u8 视角，与 C 的 unsigned char 相减一致）。
pub fn zscmp(a: &[u8], b: &[u8]) -> i32 {
    let mut i = 0;
    loop {
        let ca = a.get(i).copied().unwrap_or(0);
        let cb = b.get(i).copied().unwrap_or(0);
        if ca == 0 && cb == 0 {
            return 0;
        }
        if ca != cb {
            return ca as i32 - cb as i32;
        }
        if ca == 0 {
            return 0;
        }
        i += 1;
    }
}

/// C `zsncmp`：前 n 字节比较；遇 NUL 提前判等。
pub fn zsncmp(a: &[u8], b: &[u8], n: usize) -> i32 {
    for i in 0..n {
        let ca = a.get(i).copied().unwrap_or(0);
        let cb = b.get(i).copied().unwrap_or(0);
        if ca != cb {
            return ca as i32 - cb as i32;
        }
        if ca == 0 {
            return 0;
        }
    }
    0
}

/// C `zscpy`：拷贝 src 到 dst（cap = dst.len()），NUL 结尾；截断返回 -1。
pub fn zscpy(dst: &mut [u8], src: &[u8]) -> i32 {
    if dst.is_empty() {
        return -1;
    }
    let mut i = 0usize;
    while i < src.len() && i + 1 < dst.len() {
        dst[i] = src[i];
        i += 1;
    }
    dst[i] = 0;
    if i < src.len() {
        -1
    } else {
        0
    }
}

/// C `zscat`：dst 内容须已 NUL 结尾；在其后拼接 src。
pub fn zscat(dst: &mut [u8], src: &[u8]) -> i32 {
    let n = dst.iter().position(|&b| b == 0).unwrap_or(dst.len());
    if n >= dst.len() {
        return -1;
    }
    zscpy(&mut dst[n..], src)
}

/// C `zlex_norm`（zd_sv.c:981）：词法折叠 `.` 与 `..`（真实折叠上级），
/// 不解析 symlink；仅绝对路径。与 `proc_lex_trim_dots` 的区别是 `..` 会
/// 回退一级而不是拒绝。
pub fn zlex_norm(input: &[u8], out: &mut [u8]) -> i32 {
    if input.is_empty() || input[0] != b'/' || out.len() < 2 {
        return -1;
    }
    let mut o: usize = 1;
    out[0] = b'/';
    let n = input.len();
    let mut p: usize = 0;
    while p < n {
        while p < n && input[p] == b'/' {
            p += 1;
        }
        if p >= n {
            break;
        }
        let s = p;
        while p < n && input[p] != b'/' {
            p += 1;
        }
        let comp = &input[s..p];
        if comp.len() == 1 && comp[0] == b'.' {
            continue;
        }
        if comp.len() == 2 && comp[0] == b'.' && comp[1] == b'.' {
            if o > 1 {
                o -= 1;
                while o > 1 && out[o - 1] != b'/' {
                    o -= 1;
                }
                if o > 1 {
                    o -= 1;
                }
            }
            continue;
        }
        if o > 1 {
            if o + 1 >= out.len() {
                return -1;
            }
            out[o] = b'/';
            o += 1;
        }
        if o + comp.len() >= out.len() {
            return -1;
        }
        out[o..o + comp.len()].copy_from_slice(comp);
        o += comp.len();
    }
    out[o] = 0;
    0
}

/// C `proc_parse_fd_digits`（zd_sv.c:2009）：纯数字串 → fd；0 长度/超 10 位/
/// 溢出 i32 返回 None（C 返回 0）。
pub fn proc_parse_fd_digits(s: &[u8]) -> Option<i32> {
    let n = s.len();
    if n == 0 || n > 10 {
        return None;
    }
    let mut v: i64 = 0;
    for &c in s {
        if !c.is_ascii_digit() {
            return None;
        }
        v = v * 10 + (c - b'0') as i64;
        if v > 0x7fffffff {
            return None;
        }
    }
    Some(v as i32)
}

/// C `bind_ent`（zd_sv.c:653）：guest/host 路径、目录 fd、bind 类别。
/// std-only：引擎内嵌路径（M3 resolve 桥）直接经 `sys::bind_*` 读取 C 侧 `g_binds`。
#[cfg(feature = "std")]
#[derive(Clone, Debug)]
pub struct BindEntry {
    pub guest: Vec<u8>,
    pub host: Vec<u8>,
    pub fd: i32,
    pub kind: i32,
}

/// C 侧 `g_rootfd`/`g_vseat.seat_fd`/`g_binds` 的 M2 静态模型：guest 引擎
/// 完整接入（M3+）前由差分驱动注入与 C harness 相同的状态。
#[cfg(feature = "std")]
#[derive(Clone, Debug, Default)]
pub struct BindTable {
    pub root_fd: i32,
    pub seat_fd: i32,
    pub binds: Vec<BindEntry>,
}

#[cfg(feature = "std")]
impl BindTable {
    /// C `is_internal_fd`（zd_sv.c:1041）。
    pub fn is_internal_fd(&self, fd: i32) -> bool {
        if fd < 0 {
            return false;
        }
        if fd == self.root_fd {
            return true;
        }
        if self.seat_fd >= 0 && fd == self.seat_fd {
            return true;
        }
        self.binds.iter().any(|b| fd == b.fd)
    }

    /// C `match_bind`（zd_sv.c:1095）：最长 guest 前缀胜；返回 (bind 序号,
    /// 前缀字节长)。C 的 `ensure_bindfd` 重开 glue 属引擎接入项（M3+）：
    /// fd < 0 视为重开失败（C harness 中以 gate6 openat 失败模拟），返回 None。
    pub fn match_bind(&self, path: &[u8]) -> Option<(usize, usize)> {
        let mut best: Option<usize> = None;
        let mut best_len: usize = 0;
        for (i, b) in self.binds.iter().enumerate() {
            let n = b.guest.len();
            if n == 0 || n <= best_len {
                continue;
            }
            if path.len() >= n
                && path[..n] == b.guest[..]
                && (path.len() == n || path[n] == b'/')
            {
                best = Some(i);
                best_len = n;
            }
        }
        let idx = best?;
        if self.binds[idx].fd < 0 {
            return None;
        }
        Some((idx, best_len))
    }
}

/// C `zclaim_internal_fd_raw`（zd_sv.c:1065）的纯决策模型：
/// fd<0 或 fd>=ZD_INTERNAL_FD_MIN 原样返回（无 syscall）；
/// 否则先 fcntl(F_DUPFD_CLOEXEC, min) 再 close(fd)，dup 结果由调用方注入
/// （C harness 的 gate6 记录器提供）。返回 (最终 fd, gate6 调用序列)。
#[cfg(feature = "std")]
pub fn claim_internal_fd_raw(fd: i32, dup_result: Option<i32>) -> (i32, Vec<Gate6Call>) {
    if fd < 0 || fd >= ZD_INTERNAL_FD_MIN {
        return (fd, Vec::new());
    }
    let mut calls = vec![Gate6Call::new(
        ZD_NR_FCNTL,
        fd as i64,
        F_DUPFD_CLOEXEC,
        ZD_INTERNAL_FD_MIN as i64,
    )];
    calls.push(Gate6Call::new(ZD_NR_CLOSE, fd as i64, 0, 0));
    match dup_result {
        Some(nf) => (nf, calls),
        None => (-1, calls),
    }
}

/// C `close_range_skip_internal`（zd_sv.c:6465）的计划模型：不真正执行
/// close_range，而是产出与 C 完全相同的 gate6 调用序列（内核执行由
/// M3+ 引擎接入时下沉）。
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(feature = "std")]
pub enum CloseRangePlan {
    /// flags 含未识别位 → -EINVAL（C 在 gate6 之前返回，无调用记录）。
    ErrEinval,
    /// CLOSE_RANGE_UNSHARE 且 root fd 不可用 → -EBADF（重开 glue 为 M3+，
    /// 接入时将补 openat/fcntl/close 记录）。
    ErrEbadf,
    /// close_range 调用序列（透传 = 单次全区间调用）；附 C 最终返回值
    /// （gate6 记录器恒返回 0 → rr 恒 0）。
    Sequence(Vec<Gate6Call>, i64),
}

/// C `close_range_skip_internal` 的逐分支等价实现（未含 ensure_rootfd 的
/// 重开 glue；root_fd < 0 且需 UNSHARE 时按重开失败处理 → -EBADF）。
#[cfg(feature = "std")]
pub fn close_range_skip_internal(
    table: &BindTable,
    first: u32,
    last: u32,
    flags: u32,
) -> CloseRangePlan {
    if first > last {
        return CloseRangePlan::Sequence(
            vec![Gate6Call::new(
                ZD_NR_CLOSE_RANGE,
                first as i64,
                last as i64,
                flags as i64,
            )],
            0,
        );
    }
    if flags & !(CLOSE_RANGE_CLOEXEC | CLOSE_RANGE_UNSHARE) != 0 {
        return CloseRangePlan::ErrEinval;
    }
    let mut internal: Vec<u32> = Vec::new();
    if table.root_fd >= 0
        && (table.root_fd as u32) >= first
        && (table.root_fd as u32) <= last
    {
        internal.push(table.root_fd as u32);
    }
    if table.seat_fd >= 0
        && (table.seat_fd as u32) >= first
        && (table.seat_fd as u32) <= last
    {
        internal.push(table.seat_fd as u32);
    }
    for b in &table.binds {
        if b.fd >= 0 && (b.fd as u32) >= first && (b.fd as u32) <= last {
            internal.push(b.fd as u32);
        }
    }
    if internal.is_empty() {
        return CloseRangePlan::Sequence(
            vec![Gate6Call::new(
                ZD_NR_CLOSE_RANGE,
                first as i64,
                last as i64,
                flags as i64,
            )],
            0,
        );
    }
    if flags & CLOSE_RANGE_UNSHARE != 0 {
        // C: ensure_rootfd() 后对 rootfd 做一次 UNSHARE|CLOEXEC 的 close_range，
        // 再清掉 UNSHARE。重开 glue 不在本模型内；root_fd < 0 → -EBADF。
        if table.root_fd < 0 {
            return CloseRangePlan::ErrEbadf;
        }
        let rf = table.root_fd as i64;
        let mut calls = vec![Gate6Call::new(
            ZD_NR_CLOSE_RANGE,
            rf,
            rf,
            (CLOSE_RANGE_UNSHARE | CLOSE_RANGE_CLOEXEC) as i64,
        )];
        let rest_flags = flags & !CLOSE_RANGE_UNSHARE;
        let (rest_calls, ret) = subrange_calls(first, last, rest_flags, &internal);
        calls.extend(rest_calls);
        return CloseRangePlan::Sequence(calls, ret);
    }
    let (calls, ret) = subrange_calls(first, last, flags, &internal);
    CloseRangePlan::Sequence(calls, ret)
}

#[cfg(feature = "std")]
fn subrange_calls(first: u32, last: u32, flags: u32, internal: &[u32]) -> (Vec<Gate6Call>, i64) {
    let mut sorted = internal.to_vec();
    sorted.sort_unstable();
    let mut calls = Vec::new();
    let mut cur = first;
    let mut rr: i64 = 0;
    for &fd in &sorted {
        if fd < cur {
            continue;
        }
        if fd > last {
            break;
        }
        if cur < fd {
            calls.push(Gate6Call::new(
                ZD_NR_CLOSE_RANGE,
                cur as i64,
                (fd - 1) as i64,
                flags as i64,
            ));
            rr = 0;
        }
        if fd == last {
            return (calls, rr);
        }
        cur = fd + 1;
    }
    if cur <= last {
        calls.push(Gate6Call::new(
            ZD_NR_CLOSE_RANGE,
            cur as i64,
            last as i64,
            flags as i64,
        ));
        rr = 0;
    }
    (calls, rr)
}

/// C `getdents64_filter`（zd_sv.c:6531）的过滤核：getd 由调用方注入
/// （差分驱动以预制 dirent 缓冲重放；M3+ 引擎接入时为真实 syscall）。
/// `host_path` 为 fd_to_host_path 的注入结果（None = 失败 → filter=0）。
#[cfg(feature = "std")]
pub fn getdents64_filter(
    host_path: Option<&[u8]>,
    buf: &mut [u8],
    table: &BindTable,
    mut getd: impl FnMut(&mut [u8]) -> isize,
) -> isize {
    let filter = match host_path {
        Some(hp) => {
            let hl = hp.len();
            hl >= 9 && hp.starts_with(b"/proc/") && zscmp(&hp[hl - 3..], b"/fd") == 0
        }
        None => false,
    };
    loop {
        let n = getd(buf);
        if n <= 0 || !filter {
            return n;
        }
        let nn = n as usize;
        let mut pos = 0usize;
        let mut out = 0usize;
        while pos + 19 <= nn {
            let reclen = u16::from_le_bytes([buf[pos + 16], buf[pos + 17]]) as usize;
            if reclen < 20 || pos + reclen > nn {
                break;
            }
            let mut val: i32 = 0;
            let mut digits = 0;
            let mut alldig = true;
            let mut j = pos + 19;
            let end = pos + reclen;
            while j < end && buf[j] != 0 {
                let c = buf[j];
                if c.is_ascii_digit() {
                    digits += 1;
                    if digits <= 9 {
                        val = val * 10 + (c - b'0') as i32;
                    }
                } else {
                    alldig = false;
                    break;
                }
                j += 1;
            }
            let keep = !(alldig && digits > 0 && digits <= 9 && table.is_internal_fd(val));
            if keep {
                if out != pos {
                    buf.copy_within(pos..pos + reclen, out);
                }
                out += reclen;
            }
            pos += reclen;
        }
        if out > 0 {
            return out as isize;
        }
    }
}


#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    fn run(input: &str) -> (i32, String) {
        let mut out = [0u8; ZD_MAX_PATH];
        let ret = proc_lex_trim_dots(input.as_bytes(), &mut out);
        let len = out.iter().position(|&b| b == 0).unwrap_or(out.len());
        (ret, String::from_utf8_lossy(&out[..len]).into_owned())
    }

    #[test]
    fn basic_shapes_match_c_oracle() {
        assert_eq!(run("/"), (0, "/".to_string()));
        assert_eq!(run("//"), (0, "/".to_string()));
        assert_eq!(run("///"), (0, "/".to_string()));
        assert_eq!(run("/a"), (0, "/a".to_string()));
        assert_eq!(run("/a/"), (0, "/a".to_string()));
        assert_eq!(run("/a//b"), (0, "/a/b".to_string()));
        assert_eq!(run("/./a"), (0, "/a".to_string()));
        assert_eq!(run("/a/./b/./c"), (0, "/a/b/c".to_string()));
        assert_eq!(run("/a/."), (0, "/a".to_string()));
        assert_eq!(run("/."), (0, "/".to_string()));
        assert_eq!(run("/a/b/"), (0, "/a/b".to_string()));
    }

    #[test]
    fn rejects_dotdot_and_relative_and_empty() {
        assert_eq!(run("/..").0, -1);
        assert_eq!(run("/a/../b").0, -1);
        assert_eq!(run("/../a").0, -1);
        // 不折叠 ..：整串交回完整解析器，词法层直接拒绝。
        assert_eq!(run("/a/..").0, -1);
        assert_eq!(run("").0, -1);
        assert_eq!(run("a/b").0, -1);
        assert_eq!(run("./a").0, -1);
        assert_eq!(run("relative").0, -1);
    }

    #[test]
    fn capacity_checks_match_c_bounds() {
        // outsz < 2 直接拒绝。
        let mut tiny = [0u8; 1];
        assert_eq!(proc_lex_trim_dots(b"/a", &mut tiny), -1);
        let mut two = [0u8; 2];
        assert_eq!(proc_lex_trim_dots(b"/a", &mut two), -1);
        // "/" 恰好放下（o=1，写 NUL 于 out[1]）。
        assert_eq!(proc_lex_trim_dots(b"/", &mut two), 0);
        // 精确容量："/ab" 需要 outsz >= 4（'/','a','b',NUL）。
        let mut three = [0u8; 3];
        assert_eq!(proc_lex_trim_dots(b"/ab", &mut three), -1);
        let mut four = [0u8; 4];
        assert_eq!(proc_lex_trim_dots(b"/ab", &mut four), 0);
        // 分隔符容量："/a/b" 恰好需要 outsz >= 5（'/' 'a' '/' 'b' NUL）。
        let mut four = [0u8; 4];
        assert_eq!(proc_lex_trim_dots(b"/a/b", &mut four), -1);
        let mut five = [0u8; 5];
        assert_eq!(proc_lex_trim_dots(b"/a/b", &mut five), 0);
    }

    #[test]
    fn dot_components_do_not_confuse_byte_prefixes() {
        // ".x" 不是 "."；"..x" 不是 ".."。
        assert_eq!(run("/.x"), (0, "/.x".to_string()));
        assert_eq!(run("/..x"), (0, "/..x".to_string()));
        assert_eq!(run("/.x/..y"), (0, "/.x/..y".to_string()));
        // 连续点组件混合。
        assert_eq!(run("/./a/././b//."), (0, "/a/b".to_string()));
    }

    #[test]
    fn long_input_within_zd_max_path() {
        let seg = "a".repeat(500);
        let input = format!("/{s}/{s}/{s}/{s}", s = seg);
        let (ret, outp) = run(&input);
        assert_eq!(ret, 0);
        assert_eq!(outp, input);
        // 超出 2047 字节 → -1（与 C 缓冲上限一致）。
        let big = format!("/{}", "b".repeat(2100));
        assert_eq!(run(&big).0, -1);
    }
}
