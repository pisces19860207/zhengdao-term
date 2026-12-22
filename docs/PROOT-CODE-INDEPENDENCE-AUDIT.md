# 第一方 Rust proot 源码独立性审计（2026-12-22）

## 目的

配合第一方代码专有许可收紧（提交 `18e191d`），核对 `rust/proot/src` 与 GitHub 上同类
Rust proot 开源项目之间是否存在源码复制或移植痕迹，为「第一方独立实现、可收紧为
保留所有权利」留下技术尽调底稿。

本审计只做源码比对与仓内登记核对，不引入、不复制任何外部项目源码；不构成法律意见。

## 审计对象

- 本仓：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`（`main` `b0fe004`）
- 范围：`rust/proot/src/` 全部 8 个 `.rs` 文件
  （`elf.rs`、`lib.rs`、`loader.rs`、`main.rs`、`path.rs`、`policy.rs`、`scratch.rs`、`tracer.rs`），
  去注释后共 34,139 个 Rust token。
- 对照项目（2026-12-22 浅克隆，仅用于本地只读比对）：

| 项目 | 提交 | 许可证 |
|---|---|---|
| `proot-me/proot-rs` | `cd918286fa600f395c30c2d8a5c12274912c35c6` | GPL-3.0 |
| `selkies-project/proot-next` | `005cd829f0a1ed2188d88606a84459a3954ab493` | MPL-2.0 |
| `BoxOSLab/BoxKernel` | `189dbe9eefad614881c0f6ce77babba4a1e969c2` | GPL-2.0-or-later |
| `codecloud-dev/moxsh-proot` | `288185c46ee01c2e941b4a4a58eaa77cb6b6250c` | GPL-3.0 |
| `markzyu/pocker` | `3ffe037514773ac442da028001dbf264bc9e1399` | GPL-3.0 |

## 比对方法

1. **10-token 滑窗重合度**：去除行/块注释后按 Rust 标识符、数字、字面量与标点切分 token；
   每条文件取连续 10 个 token 的集合，计算 `shared / min(ours_shingles, ext_shingles)`。
   该指标对「大段复制但文件名不同」敏感，同时避免被文件长度稀释。
2. **最长连续相同 token 串**：对每个本仓文件与全部候选文件用
   `difflib.SequenceMatcher.find_longest_match` 求最长公共连续 token 串。
3. **长行完全匹配**：把空白归一后，检查长度 ≥ 40 字符的完全相同代码/注释行。
4. **仓内登记核对**：检查 `PROVENANCE.md`、`THIRD-PARTY-LICENSES.md` 是否登记了同类
   proot 项目的在仓源码或衍生代码。

## 结果

### 1. 10-token 滑窗重合度（最高项）

| 本仓文件 | 对照文件 | 重合度 | 共享 10-token 滑窗 |
|---|---|---:|---:|
| `path.rs` | `proot-next/src/cli/host.rs` | 5.65% | 33 |
| `tracer.rs` | `proot-next/src/tracer.rs` | 5.31% | 108 |
| `tracer.rs` | `proot-next/src/tracee/mem.rs` | 4.75% | 69 |
| `tracer.rs` | `moxsh-proot/tests/download_resume.rs` | 4.53% | 41 |
| `scratch.rs` / `policy.rs` / `elf.rs` | `proot-rs/proot-rs/src/kernel/execve/loader.rs` | 4.44% | 12 |

全部文件对均低于 6%，没有出现整文件或大段逻辑块级重合。

### 2. 最长连续相同 token 串

每个本仓文件对全部对照项目取最长匹配：

| 本仓文件 | 最长连续 token | 对照文件 | 内容性质 |
|---|---:|---|---|
| `tracer.rs` | 39 | `moxsh-proot/src/proot/net.rs` | 测试中创建/清理临时目录的通用写法 |
| `path.rs` | 35 | `proot-next/src/fs/canon.rs` | 通用函数签名与 `Vec::with_capacity` 初始化 |
| `elf.rs` | 25 | `proot-rs/.../binfmt/elf.rs` | `PF_X` / `PF_W` / `PF_R` 三个 ELF 常量声明 |
| `scratch.rs` | 22 | `proot-next/src/procs.rs` | `#[cfg(test)] mod tests` 测试骨架 |
| `policy.rs` | 21 | `proot-rs/src/filesystem/validation.rs` | `#[cfg(test)] mod tests` 测试骨架 |
| `loader.rs` | 19 | `BoxKernel/src/testutil.rs` | `unsafe { libc::mmap(std::ptr::null_mut(), len, ...` 通用映射调用 |
| `main.rs` | 16 | `proot-next/src/launch.rs` | 通用 `Vec<(Vec<u8>, Vec<u8>)>` 类型片段 |
| `lib.rs` | 8 | `proot-rs/loader-shim/src/script.rs` | `cfg` 属性碎片 |

最长仅 39 个 token，且全部是 Rust/libc/测试骨架的通用惯用写法，没有项目特有的
业务逻辑、常量表、错误文案或注释块。

### 3. ≥40 字符完全相同行

命中的全部是通用惯用句，例如：

- `use std::os::unix::ffi::{OsStrExt, OsStringExt};`
- `static ENABLED: OnceLock<bool> = OnceLock::new();`
- `static environ: *const *const libc::c_char;`
- `let e = std::io::Error::last_os_error();`
- `const NT_ARM_SYSTEM_CALL: usize = 0x404;`
- `if libc::WIFEXITED(status) || libc::WIFSIGNALED(status) {`
- `use std::sync::atomic::{AtomicU64, Ordering};`

未发现带项目特征的逻辑块、中文注释、独特错误信息或测试夹具逐行重合。

### 4. 仓内登记

`PROVENANCE.md` 与 `THIRD-PARTY-LICENSES.md` 未登记任何同类 proot 项目的在仓源码、
衍生代码或预编译二进制；`rust/proot/src/lib.rs` 明确声明仅参考 Linux 内核 UAPI 与公开
ptrace/seccomp 文档，不包含、不移植任何上游 proot 源码。第三方依赖仅保留各自的
许可证与声明，不受第一方专有许可影响。

## 结论

在本审计覆盖的 5 个同类 Rust proot 项目与当前第一方 `rust/proot/src` 之间，**未发现
源码复制或移植证据**；最高 5.65% 的 10-token 滑窗重合度、最长 39 token 连续片段及
仅命中通用 Rust/libc 惯用句的长行匹配，符合独立实现同类系统编程的自然重合水平。

后续维护仍需遵守：

1. 参考同类 GPL/MPL 项目时只参考公开行为、协议与规格，不复制源码、注释、测试夹具或补丁原文；
2. 若确需引入任何外部代码，先在 `PROVENANCE.md` / `THIRD-PARTY-LICENSES.md` 登记来源与许可证，并评估与当前专有许可的兼容性；
3. 新增第一方源码若参考了外部项目，应在提交说明和文件头注明参考边界。

> 说明：本审计是源码相似度启发式比对（token 滑窗、最长公共片段、长行匹配），用于技术尽调与留档，不等同于司法/法律鉴定。