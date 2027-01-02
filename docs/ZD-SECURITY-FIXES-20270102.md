# 安全审计修复批次：OSC 52 剪贴板 / 粘贴语义 / fake-root getgroups / 虚席信号 TOCTOU / Ed25519 严格验签（2027-01-02）

基线：`main@40e2c16`（已含 hostname 修复与 Hermes 1.1.3 同步）。本批按 2027-01-02 只读审计指出的漏洞与测试缺口落地修复；所有编译、重编与 Rust 单测均在云主机（Linux x86_64，rustc 1.101.0，NDK r27c `27.2.12479018`）完成。未改 `versionCode`/`versionName`，未打 tag、未发 Release。

## 1. 修复项

### 1.1 P1：OSC 52 剪贴板自动读取/注入

- **读取（`rust/vt/src/emulator.rs`）**：`osc_clipboard` 收到 `?` 查询时直接 `return`，不再触发 `paste_from_clipboard` 回调。前台 guest 打印 `ESC ] 52;c;?BEL` 不能再让宿主读取剪贴板并灌入终端 stdin。回归：`rust/vt/src/tests.rs::osc_52_clipboard_copy_and_paste_query` 断言 `paste_requests == 0`。
- **写入确认（`app/src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt` + 新增 `ClipboardWriteConfirmDialog.kt`）**：`copyTextCallback` 不再直接写系统剪贴板，而是先弹确认框展示内容摘要与字符数，仅用户点「允许写入」才写入剪贴板、记复制历史并提示；取消/返回为默认安全出口。
- **纵深防御（`terminal-core/.../SessionManager.kt`）**：`onPasteTextFromClipboard(session)` 改为 no-op（不再调用 `onPasteRequest` 自动读剪贴板粘贴）；用户主动粘贴仍走 UI 按钮/菜单/快捷键的 `doPaste()`。
- 保留 `paste_from_clipboard` 回调与 VT 侧 OSC 52 写回调的原语，但 guest 无法再静默读或静默写宿主剪贴板。

### 1.2 P2：粘贴绕过 `zd_vt::Emulator::paste()`（换行归一与 bracketed paste）

- **Rust（`rust/vt/src/emulator.rs`）**：新增 `paste_payload(text)`，统一做 `\r\n`/`\n` → `\r` 归一，并在终端处于 bracketed paste 模式时包裹 `ESC[200~` / `ESC[201~`；`paste()` 复用同一实现。新增回归：`paste_payload_normalizes_newlines_and_wraps_when_bracketed`。
- **JNI（`rust/zdjni/src/term_api.rs`、`tools/jni-bridge.tsv`、`bridge_generated.rs`、`ZdJni.kt`、`docs/JNI-BRIDGE.md`）**：新增 `nativePreparePaste(handle, text): String?`（JNI 桥 89 项），在主线程只做一次轻量载荷准备；`ZdTermNative.nativePreparePaste` 与 `TerminalEmulator.preparePaste` 包装。
- **宿主（`ComposeTerminalActivity.doPaste()`）**：改为解析当前活动 pane（主/副）的 `TerminalSession` 与其 `TerminalEmulator`，由 Rust 按该 pane 的当前 bracketed-paste 状态生成 payload，再交给后台单线程 `TerminalPasteWriter` 按 4096B 分块定向写入同一 `TerminalSession`（不再走活动 pane 可能漂移的 `SessionManager.write`；`SessionManager.activeSession()` 提供只读入口）。载荷准备失败时提示会话未就绪而不是退回原始写入；保留后台分块避免主线程被 `ByteQueue(4096)` 背压阻塞。

### 1.3 P2：fake-root 未 trap `getgroups(2)`

- **`zd_sv`（`rust/zd_sv`）**：`m5abi.rs` 补 `NR_GETGROUPS = 158`；`filter.rs` 的 `TRAPPED_IDENTITY` 扩展到 21 项并纳入 `NR_GETGROUPS`；`dispatch.rs` 在 fake-root 分支分派到 `identity::getgroups_guest`；`identity.rs` 实现只虚拟返回补充组 gid 0（`size == 0` 返回 1；负 size → `EINVAL`；空/不可写 list → `EFAULT`；成功写入 4 字节 0 并返回 1），不泄露宿主真实补充组。新增单测 `getgroups_guest_bounds` 与 filter 计数断言。
- **`proot`（`rust/proot`）**：`tracer.rs` 补 `NR_GETGROUPS = 158` 与 fake-root 分支、`seccomp.rs` 的 `FAKE_ROOT_TRACE_SYSCALLS` 纳入 `NR_GETGROUPS`；抽出 `fake_getgroups_reply` 纯函数，语义与 `zd_sv` 一致（负 size → `EINVAL`，空/越界 list → `EFAULT`，`size==0` 返回 1，成功返回 1 并写 gid 0）。补 tracer 单测 `fake_root_getgroups_matches_zero_gid_contract`；`docs/PROOT-SYSCALL-MATRIX.md` 登记 `getgroups(158)`（矩阵 62 项）。

### 1.4 虚席 `check_guest_signal_target` → `kill(-pgid)` TOCTOU（原 `docs/ZD-HARDENING-20270102.md` §1.4 残余）

- **`rust/zd_vseat/src/unix.rs`**：新增 `Session::signal_guest_pgid(pgid, sig)`：枚举 guest session 中 `pgrp == pgid` 的成员（解析 `/proc/<pid>/stat` 增加 `sid` 与 `starttime` 字段），逐成员 `pidfd_open` 后重新读取 `/proc/<pid>/stat` 校验 `starttime`/`pgrp`/`sid` 未变（防 pid 复用与进程组被替换），再 `pidfd_send_signal(fd, sig, NULL, 0)`；`ffi` 增加 `syscall`/`close` 声明，不引入第三方 crate。`try_feed_input` 与 `apply_winsize` 两处旧的「预检 → `kill(-fresh, sig)`」均改用该函数，保留失败回滚 winsize 语义。
- **边界/残余**：若宿主内核无 `pidfd_open`（返回 `ENOSYS`，很旧的 Android 内核），仅在此情形退回原有「归属检查 + `kill(-pgid)`」路径以保持终端 Ctrl+C/窗口信号可用；在支持的设备（内核 ≥5.1，含 Android 13+ 常见 4.14/5.x 回溯）走 pidfd 原子路径。该兼容回退是其唯一残余，报告中如实登记。
- **回归**：`parse_proc_stat_entry_extracts_state_pgrp_sid_starttime`（含进程名带 `)` 的解析）、`pidfd_signal_rejects_foreign_pgid_and_accepts_guest_pgid`（宿主 canary 组被拒 `-EPERM` 且不被杀，guest 组通过 pidfd 检查）；既有 `resize_rejects_tampered_fg_pgid_and_preserves_geometry` 通过。

### 1.5 B17①：Ed25519 严格验签与信任根负例

- **`rust/core/src/ed25519.rs`**：新增 `is_small_order`（三次倍点判 `[8]P == O`），`verify` 现在拒绝小阶点公钥 A 与签名点 R（覆盖全零公钥/签名与单位元点退化输入），并拒绝 `S >= L`（含 `S == L` 与 `S + L`）；保留 `y >= p` 非规范点编码拒绝与长度校验。新增测试：`小阶点退化输入_严格验签拒绝`、`非规范s与边界长度_一律拒绝`（`S+L`、`S==L`、截断/超长签名与公钥、非规范 `y`、R/S 比特翻转）；替换旧的“全零输入通过”边界测试。
- **`rust/core/src/agents.rs`**：新增 `verify_manifest_fail_closed_on_tamper_and_bad_inputs`（正文改一字节/错正文/坏 base64/截断公钥/空签名均拒绝，合法测试向量通过）；`runtime_rootfs` 既有 RFC 8032 官方向量、`rootfs-index` 篡改与 fail-closed 测试保持通过。

## 2. 构建产物与同步

| 产物 | 字节 | SHA-256 |
|---|---:|---|
| `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so` | 9702064 | `b1074cd71f404f06eee348f96ff22a5d7c65a51b85d097bcd15ab008eb7e3826` |
| `terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so` | 550120 | `3d5c6f56bc0c40259e978e09b25e43009f7014a7e15def847ae6f1fca8f49d97` |
| `terminal-core/src/main/jniLibs/arm64-v8a/libzd_sv_launch.so` | 210976 | `5b9046154bc1ebe74896f7f823e93ac95f6d3b715d890b675508b060ce5b1399` |
| `native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so` | 9600792 | `ebe6f0e6120d61d76170dbb7843aeb79871a85305a7bdbbb7e11c91b32d3ec99` |
| `terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so` | 210976 | `5b9046154bc1ebe74896f7f823e93ac95f6d3b715d890b675508b060ce5b1399` |

- 生产与 QA `libzd_jni.so` 同源码指纹 `zd-jni-source:42c0d6a7cb288265cd118ba6e8336859481c6d4c05aaab7e42eeb802e921531e`；`llvm-readelf`：4 个 `PT_LOAD p_align=0x4000`、`BIND_NOW`、无 `.symtab`、无构建机路径残留（`guoli`/`rustup`/`C:\`/`wt-zd` 均 0）。`llvm-nm -D` 生产/QA JNI 导出 89/81 个，含 `nativePreparePaste`；QA 无 `pty`/`prootExec` 符号。`libzd_sv_launch.so` 含 `ZD_ENGINE_IMPL=rust-m5`、无 `_oracle_c`。
- `PROVENANCE.md` §4、`ProotBinaries.PINNED`、`bridge_generated.rs`/`docs/JNI-BRIDGE.md` 已同步。

## 3. 验证

- 云主机 Rust host 单测（`cargo test --quiet --locked`）：`core` 327+5 passed（3 ignored）、`vt` 98 passed、`zdjni` 26 passed、`zd_sv` 52 passed、`zd_vseat` 56 passed、`zd_sv_launch` 4 passed、`proot` 24+3 passed；`zd_vseat --features suite --bin zd_vseat_host` 编译检查通过。
- 门禁（云主机）：`check-security-gates.py` PASS；`check-unsafe.py` PASS（605 处，466 处带 SAFETY 说明）；`check-purity-and-deps.py` PASS；`check-proot-matrix.py` PASS（62 syscalls / 63 PASS markers / 13 unit refs）；`jni_bridge_manifest.py --check` PASS（89 项）；`check-declarations.sh` PASS（47 文件）；`git diff --check` PASS。
- 未执行/边界：
  - 云主机无 Android SDK/Gradle，**Kotlin/Gradle 编译与 Android 单测 NOT_RUN**；`check_jni_signatures.py` 需 `ZdJni.class`，同样 NOT_RUN（以 `jni_bridge_manifest --check` 覆盖源码桥一致性，最终由 CI 的 `:native-core:compileDebugKotlin` 等步骤校验 Kotlin 新弹窗与调用点）。
  - x86 云主机不编译 `rust/proot` 的 aarch64 tracer 模块到宿主测试二进制：新增的 `tracer.rs` 单测在 ARM CI（`proot-integration-arm64`）执行；本机仅通过 NDK arm64 release 构建与 `check-proot-matrix.py` 静态校验。
  - 未跑真机/设备端验证（OSC 52 弹窗、粘贴分块、`getgroups`、Ctrl+C/resize、`id` 补充组均待设备或下一版 APK 复核）。
  - 未改版本号、未打 tag、未发 Release；`docs/ZD-VSEAT-PRODUCTION-CUTOVER-20270102.md` 的 v0.2.8 历史 LIMITED L4 记录保持原样（本轮修复晚于该 release）。
  - 已登记但本批未动的大项：T32 proot 路径解析 TOCTOU（openat2 锚定）、T33 proot 策略沙箱、T34 rootfs 自动清理，以及 B17 其余项（②③④⑤⑥）；本批只关闭 B17① 与上述安全漏洞。
