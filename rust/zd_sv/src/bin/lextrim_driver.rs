// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! lex-trim 真机差分驱动（Rust 侧）。与 `tools/zd-sv/diff/run-lextrim-diff.sh`
//! 生成的 C 驱动（直接编译 `zd_sv.c` 提取的 oracle 函数文本）同 stdin 语料逐行
//! 对比 `RET OUT`，任何一行不一致即差分失败。
//!
//! 行格式：每行一个输入路径（空行 = 空输入）；输出 `RET<TAB>OUT`（RET=-1 时
//! OUT 为 `-`，与 C 驱动一致）。

use std::io::{BufRead, Write};

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut w = std::io::BufWriter::new(stdout.lock());
    let mut idx: usize = 0;
    for line in stdin.lock().split(b'\n') {
        let mut line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        idx += 1;
        let mut out = [0u8; zd_sv::util::ZD_MAX_PATH];
        let ret = zd_sv::proc_lex_trim_dots(&line, &mut out);
        if ret == 0 {
            let len = out.iter().position(|&b| b == 0).unwrap_or(out.len());
            let _ = writeln!(w, "{}\t{}\t{}", idx, ret, String::from_utf8_lossy(&out[..len]));
        } else {
            let _ = writeln!(w, "{}\t{}\t-", idx, ret);
        }
    }
}
