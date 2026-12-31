DONE

# 证道终端虚径/虚席 Rust 化第一阶段（Rustify Phase 1）交付报告（2026-12-31）

> **本单状态：DONE**（本阶段计划内全部交付完成并验证）。注意口径：DONE 仅指本阶段；**虚径/虚席 Rust 化整体未完成，不得据此宣称"已 Rust 化"或"已可替换 C 版 zd_sv"**——`zd_sv.c`（9,530 行）guest 引擎仍为 C，按设计文档 §6 时序在 M5（C 降 oracle）/M6（从构建移除）替换；E4 v2 结论未触碰，本轮产物均为中间态、不继承 E4。

- **分支**：`feat/zd-vseat-rustify-phase1-20261231`（工作树 `C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-rustify-phase1`）
- **基线**：`feat/zd-vseat-e4-ab-v2-20261231 @ 15c53d0c41359ad16e9c1c79c039b3d352babcc9`（E4 v2 收口；开工时该树 clean）
- **边界**：未 push、未 merge、未 tag、未发版；未改 `proto/zd-sv`、`0124a9f`、E4 报告/预注册/证据、生产默认 `ENGINE_LEGACY`、`versionCode`/`versionName`、`libzd_proot.so`/PINNED、`libzd_sv.so`、旧工作树与主仓用户 WIP。

## 1. 设计与差分计划

- `docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md`：`zd_sv.c` 模块/入口映射（§2，带行号：trap 分发表 6739–9020、路径解析 1395–2653、虚席 guest 桥 2713–4309、exec 4562–6068、seccomp filter 9202–9353、构造器 9354–9530 等）；vseat-host/vpath-host/vpath-launch 职责边界（§3）；crate 目标布局与 16KB/指纹/零第三方约束（§4）；差分方案（§5）；**按"替换/淘汰 C 版"口径的里程碑与替换 cutover（§6：M1–M6，含新候选重建→真机→重新预注册→重跑 E4 流程）**；生产注入/启动链设计论证（§7：LD_PRELOAD 原型通道不默认沿用，M6 优先 SECCOMP_RET_USER_NOTIF 监督进程方案，PoC 未过则 Rust 静态编入启动器备选）；共享头 parity 与声明门禁（§8）。

## 2. vseat-host 生产收编

- `tools/zd-sv/vseat-host` → `rust/zd_vseat`（git mv，包名 `zd_vseat`，lib 名 `zd_vseat`，套件 bin 保持 `zd_vseat_host`）；8 模块（ldisc/seat/output/panes/suite/unix/main/lib）行为不变、零第三方 crate；`rust/zdjni` 依赖改 `../zd_vseat`（`session_api.rs`/`vseat_backend.rs` 22 处引用同步）。
- 源码指纹口径三处同步：`rust/zdjni/build.rs`、`tools/check-security-gates.py`（`JNI_SOURCE_DIRS`/`JNI_CRATES`）、`.github/workflows/ci.yml`（内嵌指纹 Python 与 cargo test 循环补 `rust/zd_vseat`，并补齐此前缺失的 vpath-launch 口径）。
- unsafe 门禁：`check-unsafe.py` 登记 `rust/zd_vseat/src/unix.rs`，32 处 unsafe 全部补/留 `// SAFETY:`（仅注释，行为零改动），`docs/UNSAFE-AUDIT.md` 增补条目。
- 共享契约头 parity：`seat.rs` 补 `TTY_NAME`，新增 `zd_vseat_seat_h_parity` 测试逐项核对 MAGIC/VERSION/PAGE_SIZE/FD 198/TTY_*/ST_DEV/ST_INO、offset 表 0–160、尺寸 36/8/8、c_cc 索引 13 项、termios flag 17 项；编译期断言逐条镜像 `_Static_assert`。`zd_vseat_seat.h` 保留为 oracle，未改任何布局。

## 3. zd_sv_launch Rust 等价迁移

- 新增 `rust/zd_sv_launch`（`lib.rs` 纯决策 `plan` + `main.rs` 薄 FFI `execv`/`perror`；声明头与 C 版头两行用途一致保留）。契约：`argc<2` → stderr `usage: <argv0> <guest-path> [args...]` + exit 2；`execv(argv[1], &argv[1])`；失败 `perror("zd_sv_launch: execv")` + exit 127。
- **QA 产物替换决定：已替换**。`terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so` 现为 Rust 构建 **272,208 B / SHA-256 `caeb44bb518a9c0c38fb9d90e27b72d0c362dfe291d946c8f41408b38f310e8e`**（ET_DYN、4 LOAD `p_align=0x4000`，NDK r27.2 + `cargo build --release --locked --offline --target aarch64-linux-android -j 2`，16KB RUSTFLAGS）；PROVENANCE §4 标注**"中间候选，E4 不继承"**并保留旧 C 版 6,496 B / `3cfd74ad…` 记录作对照。`libzd_sv.so` 未重建（133,312 B / `f66a21dc…` 不变）。
- 真机差分：`tools/zd-sv/diff/run-launch-diff.sh`（真机 `AD3J023824001723` shell 域）5 用例全过：`no-args rc=2`、`missing-target rc=127`、`empty-path rc=127`、`exec-true rc=0`、`exec-argv-passthrough rc=7`，exit + stderr 逐字节一致（脚本含 oracle 自检与空输出防假 PASS 门）。C oracle 由 `build-proto.sh` 同配方编译（本机复建 6,496 B 与旧登记一致）。

## 4. 差分/等价门禁底座

- `tools/zd-sv/diff/`：`run-launch-diff.sh`（launcher C-vs-Rust）、`run-lextrim-diff.sh`（纯函数 C-vs-Rust）、`lextrim-corpus.txt`（42 语料：`.`/`..`/重复斜杠/尾斜杠/混合/空串/超长）。无 NDK/cargo/设备时输出 `*_NOT_RUN`，不伪称通过。
- `rust/zd_sv` crate：`util::proc_lex_trim_dots` 逐条对齐 `zd_sv.c:2103`（含容量边界语义）+ 5 项单测 + 真机差分驱动 bin；`lib.rs` 逐条保留 `zd_sv.c:1-19` 代码头边界说明（trap 清单/clone3/vfork/exec 线程清理/-ENOSYS 兜底/fail-closed 等）。真机差分 **LEXTRIM_DIFF_OK cases=42**（C 侧从 `zd_sv.c` 原样 awk 提取编译）。
- 未搬 `zd_sv.c` 主库；未宣称 guest 引擎 Rust 化。

## 5. 产物哈希与验证读数

| 产物 | 字节 | SHA-256 | 状态 |
|---|---|---|---|
| `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`（生产） | 14,225,520 | `6dac61a08622ff38b45852dafe450160c7bdd2a7de11bc36c126556f6dcbb8d6` | 重编（NDK r27.2，release+locked，4 LOAD 0x4000） |
| `native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so`（QA） | 14,062,912 | `862848aea0f823269b43143dcf6757c8d02eba86e6e054a2d42f0003efb0c796` | 重编（`--features vseat-qa`，无 PTY/prootExec 导出，门禁验证） |
| `terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so` | 272,208 | `caeb44bb518a9c0c38fb9d90e27b72d0c362dfe291d946c8f41408b38f310e8e` | **Rust 替换（中间候选，E4 不继承）** |
| `terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv.so` | 133,312 | `f66a21dcd70ded9189de47a4d71c4897b7846f60967bd338f96603bcd59e8f9c` | 未变 |

测试/门禁读数（详单见 `docs/ZD-VSEAT-RUSTIFY-PHASE1-TESTS-20261231.xml`，tests=112 failures=0 errors=0 skipped=0，含产物 mtime/SHA）：
- Windows host：`cargo test --quiet` `rust/zd_vseat` 46/46、`rust/zd_sv_launch` 4/4、`rust/zd_sv` 5/5 全绿。
- aarch64 交叉：zdjni default+vseat-qa release 构建通过；`zd_vseat`/`zd_sv` `cargo check --target aarch64-linux-android` 通过。
- 静态门禁：`check-security-gates.py` PASS（指纹一致）、`check-unsafe.py` PASS（290 处）、`check-purity-and-deps.py` PASS、`jni_bridge_manifest.py --check` 88 项 PASS、`check-declarations.sh` `ZD_SV_DECLARATIONS_OK files=38`、`git diff --check` PASS。
- NOT_RUN：`check_jni_signatures.py`（需 `:native-core:compileDebugKotlin`，本机未跑 Gradle）；Kotlin/Gradle 单测（本单无 Kotlin 改动，QA jniLibs 替换不触碰 Kotlin 源）；真机 zprobe 套件（本单未重建 `libzd_sv.so`/`libzd_vseat_host.so`，套件基线不变）。

## 6. 仍未 Rust 化的 C 范围与下一阶段入口

- **未 Rust 化**：`zd_sv.c` 全量 guest 引擎（路径解析 1395–2653、/proc/sys 策略 1213–1394、虚席 guest 桥 2713–4309、fake-root 身份 4310–4499、ELF exec 4562–6183、AF_UNIX 6185–6464、分发表 6739–9020、SIGSYS/filter/init 9021–9530）；`libzd_sv.so` 仍为 C 产物；`vpath-host`/`vpath-launch` 仍在 `tools/zd-sv/`。
- **下一阶段入口**：按设计文档 §6 M2（`zd_sv::policy`+`zd_sv::util` 搬迁，`smoke-policy.sh` 98 项同读数）起步；差分底座与语料框架已在 `tools/zd-sv/diff/`；新候选重建/验证/E4 重跑流程见 §6"替换后的新候选验证流程"。
