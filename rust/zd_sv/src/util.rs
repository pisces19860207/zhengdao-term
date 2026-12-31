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

#[cfg(test)]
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
