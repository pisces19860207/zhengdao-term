# 0.2.8 两个新件加固收口：路径/符号清理、overflow-checks、suite 移出生产（2027-01-02）

范围：0.2.8 生产默认的两个 Rust 新件（基线为 `main` 的 `a9926a3`，已含 2027-01-02 hostname 修复 `189d911`）——`rust/zd_sv`（证道·虚径引擎，内嵌进 `libzd_sv_launch.so`）与 `rust/zd_vseat`（证道·虚席 host，编入 `libzd_jni.so`）——按 2027-01-02 只读加固审查的结论落地：① 产物路径/符号清理、② release `overflow-checks`、③ BTI/PAC-RET 评估、④ 已知 TOCTOU 残余登记，并把 `zd_vseat::suite` 探针套件移出生产编入。全部编译在云主机（Linux x86_64、rustc 1.101.0、NDK r27c `27.2.12479018`）完成；因基线已含 hostname 修复，本节“旧字节”取重编前 `a9926a3` 入库值（0.2.8 发布包为 14,225,448 / 196,648 B）。

## 1. 改动

### 1.1 产物路径与符号清理（①）

- `rust/build-android.sh`、`tools/zd-sv/build-embedded-launcher.sh` 的 `RUSTFLAGS` 增加 `--remap-path-prefix`：`$HOME→/build`、`$RUSTUP_HOME→/rustup`、`$CARGO_HOME→/cargo`、仓库根→`/src`（宽前缀在前、具体在后：实测 rustc 1.101 多条命中时**靠后的**生效；即使将来改为先匹配优先，`$HOME` 仍兜底，不会回落出用户名；Git Bash 下用 `cygpath -m` 转 `C:/...`）。
- 符号表由 crate profile 的 `strip = "symbols"` 去掉：`rust/zdjni/Cargo.toml`、`rust/proot/Cargo.toml` 新增 `[profile.release]`（`overflow-checks = true` + `strip = "symbols"`）；`rust/zd_vseat`、`rust/zd_sv_launch` 原 `strip = true` 统一写为 `strip = "symbols"`。JNI 导出在 `.dynsym` 不受影响：88 个 `Java_com_example_zhengdao_zdjni_ZdJni_*` 与 Kotlin `external fun` 一致（`llvm-nm -D --defined-only`）。
- 结构不变：4 个 `PT_LOAD p_align=0x4000`、`BIND_NOW`（`FLAGS`/`FLAGS_1 NOW|PIE`）、`GNU_RELRO`、`GNU_STACK` 无执行位；`zd-jni-source:<sha256>` 指纹随源码重算并写入新产物。

| 产物 | 旧字节 | 新字节 | 旧残留（strings 命中数） | 新残留 |
|---|---|---|---|---|
| `libzd_jni.so`（生产） | 14,225,224 | 9,696,352 | 未 strip（`.symtab` 约 1.7 MB）；`guoli` 308、`rustup` 38、`C:\` 308、`.cargo` 227、`wt-zd` 43 | 全部 0；第三方 registry 路径统一为 `/cargo/registry/...`，仓内路径 `/src/...` |
| `libzd_proot.so` | 785,960 | 555,176 | 未 strip；`guoli`/`rustup`/`C:\` 各 6 | 全部 0 |
| `libzd_sv_launch.so` | 197,360 | 210,720 | `C:\Users\guoli\.rustup\...\core\src\slice\index.rs` ×1 | 0（且无任何 `/src`、`/cargo` 路径字符） |
| QA `libzd_jni.so`（`vseat-qa`） | 14,062,584 | 9,591,048 | 同上（未 strip） | 0 |
| QA `libzd_sv_launch.so` | 197,360 | 210,720（与生产同一文件） | 同上 | 0 |

说明：

- `libzd_sv_launch.so` 字节增大来自 `overflow-checks` 引入的溢出分支与 panic 文案，符号表仍已去除。
- 新库含 `attempt to add with overflow` / `attempt to subtract with overflow` / `attempt to multiply with overflow` 文案（旧库 0 处），为 `overflow-checks` 生效证据。
- `.comment` 只保留编译器指纹（`rustc version 1.101.0 (4fe83d837 2026-12-22)`、LLD 18.0.3、NDK clang 18.0.3），不含个人或构建机路径。
- `terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv.so`（`zd_sv` cdylib，M5 gate 档案夹具、不进入任何 APK）未重编，哈希不变。

### 1.2 release `overflow-checks = true`（②）

- 加入 `[profile.release]`：`rust/zd_sv`、`rust/zd_vseat`、`rust/zd_sv_launch`、`rust/zdjni`（根包 profile 对全部静态编入依赖生效：core/vt/pty/probe/scene3d/session/zd_vseat）、`rust/proot`。panic 策略沿用现状（zd_sv/zd_vseat/zd_sv_launch 为 `abort`；zdjni/proot 默认）。
- 证据：新产物含 `attempt to add/subtract/multiply with overflow` 文案，旧 0.2.8 产物 0 处。

### 1.3 BTI/PAC-RET（③，评估后不做）

- PAC-RET 需要 `-Z branch-protection=pac-ret`：stable rustc 1.101 报 `the option Z is only accepted on the nightly compiler`。
- `-C target-feature=+bti` 能被 stable 接受，但预编译 std（aarch64-linux-android 默认仅 `neon`）不带 BTI GNU property；实测最小 cdylib 加 `+bti` 链接后仍只有 `.note.android.ident`、没有 `.note.gnu.property`。`-Wl,-z,force-bti` 只能强行声明，未插桩代码在强制 BTI 的设备上会取指异常（伪造声明），不做。
- 结论：本项目继续不声明 BTI/PAC；等官方工具链/nightly `build-std` 可用后再评估。

### 1.4 已知残余（④，只登记不改）

- `rust/zd_vseat/src/unix.rs:1301-1305`（`try_feed_input`：`check_guest_signal_target` → `ffi::kill(-fresh, sig)`）与 `:1439-1450`（`apply_winsize` 同型）为 check→kill TOCTOU 残余（需 guest 侧恰好让目标 pid 退出并复用同号进程，低风险；reaper 侧仍由 leader zombie + `waitid(WNOWAIT)` 兜底）。 **后续（2027-01-02 安全批次）**：两处已改用 `Session::signal_guest_pgid`（枚举 guest session 目标 pgrp + `pidfd_open` + `starttime` 复核 + `pidfd_send_signal`），仅内核无 `pidfd_open`（ENOSYS）时回退旧路径；见 [`docs/ZD-SECURITY-FIXES-20270102.md`](ZD-SECURITY-FIXES-20270102.md) §1.4。

### 1.5 收口：`zd_vseat::suite` 移出生产库

- `rust/zd_vseat/Cargo.toml`：新增 `[features] suite = []`；`[[bin]] zd_vseat_host` 加 `required-features = ["suite"]`。
- `rust/zd_vseat/src/lib.rs`：`#[cfg(all(unix, feature = "suite"))] pub mod suite;`。`rust/zdjni` 未启用 `suite`，生产/QA `libzd_jni.so` 不再编译 `suite.rs`（5,003 行）。核对旧产物符号表：`zd_vseat::suite` 符号 0 个（`zd_vseat::` 共 114 个）——旧库虽随 rlib 编译了套件，最终 cdylib 已被链接器 gc 掉；本次改为编译期默认不带，省掉编译面，也避免将来被误引用带进产物。
- `tools/zd-sv/probe/build-probe.sh`：zd_vseat 探针构建加 `--features suite`（探针 bin 仍按原样产出 `libzd_vseat_host.so`）。
- `tools/zd-sv/check-declarations.sh`：排除 `tools/zd-sv/diff/evidence/**` 证据快照（`af2cccc` 恢复的 28 个 cutover 采集件是 xml/py/sh 原始证据而非第一方源码；此前该门禁为红，会卡住 `build-embedded-launcher.sh`）。

## 2. 构建产物（入库）

| 文件 | 字节 | SHA-256 |
|---|---|---|
| `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so` | 9696352 | `f2cf8e0f75a2bff3a1126ccccdc630d9eb8bec56ecccf36f3d29745ea5a3513e` |
| `terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so` | 555176 | `d25bb136cbd2d7e69376a838a5d8088513dc418cd4c912f5c1e8b553efe74611` |
| `terminal-core/src/main/jniLibs/arm64-v8a/libzd_sv_launch.so` | 210720 | `b07230cb2dce2ce0e836df65302cdf30aa93eb9814672f49003cb2db0b564b79` |
| `native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so` | 9591048 | `e2b7fb2dbb18b90314aa08d6a266fdc08a99c8c1a573256a6479d07536330c7b` |
| `terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so` | 210720 | `b07230cb2dce2ce0e836df65302cdf30aa93eb9814672f49003cb2db0b564b79` |

构建命令（云主机，NDK r27c = `27.2.12479018`，cargo/rustc 1.101.0）：

```bash
export PATH="$HOME/.cargo/bin:$PATH"
ANDROID_NDK_HOME=<ndk>/27.2.12479018 bash rust/build-android.sh
ANDROID_NDK_HOME=<ndk>/27.2.12479018 bash tools/zd-sv/build-embedded-launcher.sh <out> libzd_sv_launch.so
# QA 变体（与 build-android.sh 同 RUSTFLAGS）：
(cd rust/zdjni && cargo build --release --locked --no-default-features --features vseat-qa --target aarch64-linux-android)
```

`PROVENANCE.md` §4、`ProotBinaries.PINNED` 已同步为新字节/SHA-256；`zd-jni-source` 指纹已随源码更新（`d7af1b7bd9d15ff3291a05bb137ffcdbf5e2a44a8417d0394a34b6b1d157fe67`，生产与 QA 一致）。

## 3. 验证

- host 单测（Linux，rustc 1.101.0，`cargo test --quiet --locked`）：`zd_vseat` 54、`zd_sv` 51、`zd_sv_launch` 4、`zdjni` 26、`proot` 24+3，全过；`zd_vseat --features suite` 编译检查通过（54 项默认单测不受 feature 门控影响）。
- `python3 tools/check-security-gates.py`：通过（PROVENANCE/PINNED/源码指纹/QA 符号/Manifest/密钥）。
- `python3 tools/check-unsafe.py`、`tools/check-purity-and-deps.py`、`tools/jni_bridge_manifest.py --check`、`tools/check-proot-matrix.py`、`bash tools/zd-sv/check-declarations.sh`（`ZD_SV_DECLARATIONS_OK files=47`）：全过。
- `llvm-readelf`：见 §1.1（无 `.symtab`/debug 节，4 LOAD `0x4000`，`BIND_NOW`，`zd-jni-source` 指纹唯一）；`llvm-nm -D` 88 个 ZdJni 导出；`zd_sv_launch` 含 `ZD_ENGINE_IMPL=rust-m5`、`_oracle_c` 0 次。

## 4. 未做 / 边界

- 未跑真机/设备端探针，未跑 CI，未发版、未改 `versionCode`/`versionName`。
- 未重编 `terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv.so`（M5 gate 档案夹具，不进入 APK）。
- 本次 `.so` 由 Linux 云主机（rustc 1.101.0）重编，与 0.2.8 发布包（Windows 构建，rustc 1.99.0）字节不同属预期；行为差异仅来自 `overflow-checks`、`strip` 与路径 remap（源码已含 hostname 修复 `189d911`），不改其他业务逻辑。
