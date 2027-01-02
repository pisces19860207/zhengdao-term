PARTIAL

# 证道终端 vseat guest hostname 修复（2027-01-02；未发版）

## 0. 回执

| 项 | 值 |
|---|---|
| 用户请求 | 「把我刚说的那个什么localhost换成zhengdao做了吧」——修复 v0.2.8 生产默认 Rust vseat 路径终端提示符显示 `root@localhost`（v0.2.7 的 proot 路径为 `root@zhengdao`）；本轮不 bump 版本、不打 tag、不发 Release |
| 分支 / 工作树 | `fix/zd-vseat-hostname-20270102` / `D:\zd-wt\wt-zd-hostname-20270102`，基于 `main af2cccc`（含 0.2.8 release 与报告）；主 checkout WIP 未碰 |
| 结论 | **DONE**：代码修复、NDK r27 重编产物、PROVENANCE/门禁/单测、release 开发构建 APK 完成，并于 2027-01-02 09:59–10:05 在设备 `AD3J023824001723` 补做真机复验——`adb install -r` 覆盖安装成功（数据/rootfs 保留、`firstInstallTime` 保持 00:24:27），终端提示符 `root@zhengdao:~#`，`uname -n`/`hostname`/`echo $HOSTNAME`/`cat /etc/hostname` 均为 `zhengdao`，`/proc/sys/kernel/hostname` 按白名单隐藏，会话进程为 `libzd_sv_launch.so`、全机无 proot（见 §5/§6 与 `device/09_VERIFY_SUMMARY.txt`）；版本号仍 `29 / 0.2.8`，未发版 |
| 根因 | 纯 Rust `zd_sv` 引擎（静态内嵌于 `libzd_sv_launch.so`）迁移时未实现伪 root 下 `uname(2)` nodename 虚拟化（`rust/proot` 有、vpath-launch 告警亦登记 `guest_identity_uname=host_view`）；guest 的 bash `\h`/`hostname`/`uname -n` 经 glibc `gethostname()`→`uname(2)` 取到宿主 nodename（`localhost`） |
| 修复 | `rust/zd_sv`（fake-root 下 trap `NR_UNAME`=160，真实 `uname` 后把 `struct new_utsname.nodename`（偏移 65、65 字节）改写为 `ZD_GUEST_HOSTNAME` 规范化值，默认 `zhengdao`）；`tools/zd-sv/vpath-launch` 告警/注释更新；`tools/zd-sv/check-declarations.sh` 豁免证据快照目录 |
| 重编产物（NDK 27.2.12479018，16KB 对齐，4 LOAD `p_align=0x4000`） | `libzd_sv_launch.so`（生产+QA 同一份）**197,360 B / `e8d6d77b6eca21b8cc524bc478f1fcdf285684388eba6f2afe611dc799d21393`**（旧 196,648 B / `d8193372…0d0f`）；`libzd_jni.so` 生产 **14,225,224 B / `069bbd5b1f2bdcf3becbc4418c6e19f4a0c125e73a8d90947b3d0671ea658f4d`**、QA **14,062,584 B / `868b6d2341718fdd1a9da7ddd703c2f9f40464f9b9c1f55d9d3b908e48954af4`**（内嵌源码指纹均 `zd-jni-source:25c1377dd33064c8385994917388649da28963c44209ea47817d383b1579df16`）；QA `libzd_sv.so` 档案保持 M5 值；`libzd_proot.so` / `PROVENANCE` PINNED 未改 |
| 验证 | host：`rust/zd_sv` 51 tests（+1 新测）、`rust/zd_sv_launch` 4、`vpath-launch` 8 全绿；Gradle `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` 全绿（app 24 files/167 tests，terminal-core 57 files/438 tests，0 失败）；静态门禁 security / unsafe(603) / purity / JNI 桥(88) / JNI 描述符(88) / proot 矩阵(61/63/12) / 声明头(47) 全通过；release 开发构建 APK **12,000,895 B / `05b332b9b4a2f5a9413109f0a883c0d4857b1cfcfd3b599109c37a67b2529b84`**（仍 29/0.2.8、同签名、`zipalign -P16` OK、包内新 libs 哈希一致）；**真机复验 PASS（2027-01-02 09:59–10:05，见 §6）** |
| CI | run **`53177805304`**（`189d911`，event push）：`completed / success`；job `build`（26 steps）success、job `proot-integration-arm64`（7 steps）success；`build` 唯一 annotation 为 `actions/upload-artifact@v5` 的 Node.js 20 弃用 warning（非阻断） |
| 证据 | `tools/zd-sv/diff/evidence/hostname-fix-20270102/`（sources / gates / tests / apk / device / MANIFEST.sha256） |

## 1. 用户请求与口径

- 用户在前一轮 0.2.8 发布后发现并指出：v0.2.8 生产默认路径（Rust vseat）终端提示符是 `root@localhost`，而 0.2.7（proot 路径）是 `root@zhengdao`；当时用户选择「先发 0.2.8，hostname 下版修」，本版已把它登记为已知偏差。
- 本轮用户指示直接修复（「做了吧」）。按 `AGENTS.md` 发布边界：**只做代码修复、重编产物、门禁与开发构建验证；不改 `versionCode`/`versionName`、不打 tag、不发 Release**（仍为 29 / 0.2.8）。
- 未重跑 E4 行为/性能 A/B，也不宣称修复后候选自动继承 E4 v5 结论；下一版本发布前仍需按届时流程做版本差异/真机验收。

## 2. 根因与行为口径

- proot 路径（`rust/proot/src/tracer.rs`）：伪 root 下 trap `NR_UNAME`=160，真实 `uname(2)` 成功后把 `buf+65` 的 65 字节 `nodename` 改写为 `ZD_GUEST_HOSTNAME`（`guest_hostname_bytes()`：非空、len<65、仅 ASCII alnum 与 `-_.`，否则回落 `zhengdao`）；`SETHOSTNAME`/`SETDOMAINNAME` 返回成功不改视图；`/etc/hostname` 与 `/proc/sys/kernel/hostname` 由 `guest_identity` 物化并 bind。
- vseat 路径（`vpath-launch` + `zd_sv` 纯 Rust 引擎）：已设 `ZD_GUEST_HOSTNAME=zhengdao`、写 `rootfs/etc/hostname=zhengdao` 与 `rootfs/run/zd-proc/hostname`；但 `zd_sv` 引擎（M5 迁移）没有实现 `uname(2)` 拦截，bash 提示符 `\h`、`hostname`、`uname -n` 取到宿主 nodename `localhost`。
- 本次修复只在 **engine + fake-root（`ZD_SV_FAKE_ROOT=1`）** 下生效（与 proot 的 `if fake` 一致；生产 vseat `SessionManager` 固定 `flags=4` 即 fake_root）：
  - `m5abi.rs`：新增 `NR_UNAME = 160`（NDK `asm-generic/unistd.h` 核实）。
  - `state.rs`：新增 `G_GUEST_HOSTNAME: Raw<[u8; 65]>` 与 `set_guest_hostname` / `guest_hostname`（带 SAFETY，一次性初始化后只读）。
  - `init.rs`：`zdsv_init` 从 `ZD_GUEST_HOSTNAME` 规范化写入（缺失/非法回落 `zhengdao`，与 proot `guest_hostname_bytes()` 同口径）。
  - `identity.rs`：`normalize_guest_hostname`（纯函数 + host 单测）与 `uname_guest`：`gate6(NR_UNAME, buf)` → 成功后 `user_write(buf+65, hostname[65])`；`gate6` 失败透传负 errno，写失败返回 `-EFAULT`（与 proot 覆盖 `regs[0] = -EFAULT` 一致）。
  - `filter.rs`：`TRAPPED_IDENTITY` 增加 `NR_UNAME`（19→20 项，仍只在 `ZD_SV_FAKE_ROOT=1` 时挂入 filter；host 单测锁定长度与成员）。
  - `dispatch.rs`：`handle_syscall` 的 fake-root 分支挂接 `NR_UNAME` → `identity::uname_guest`。
- 明确不改的部分：
  - `/proc/sys/kernel/hostname` 仍按 `policy.rs` 白名单隐藏（`smoke-policy.sh` 既有契约；非宿主视图）；`/proc/meminfo` 仍为宿主视图；两者缺口在 `vpath-launch` 告警保留登记；`/etc/hostname` 仍由 `prepare_identity` 写 `zhengdao`。
  - `sethostname`/`setdomainname` fake-root 下仍返回成功且不改视图（既有行为）。
  - **C oracle `tools/zd-sv/zd_sv.c` 不改**（冻结 oracle/档案，不进 APK/构建入口）；Rust 引擎在 fake-root `uname` nodename 行为上与 C oracle 有意分叉，C oracle 仍保持宿主视图。`LEGACY`/`zd_sv` 非 fake-root 路径行为不变。
- `tools/zd-sv/vpath-launch/src/lib.rs`：更新模块注释与 warnings——移除已修复的 `guest_identity_uname=host_view`，`guest_identity_proc_binds=unavailable` 改为准确描述（`/proc/meminfo` 宿主视图、`/proc/sys/kernel/hostname` 隐藏、未做单文件 bind）；测试增加「不再出现 `guest_identity_uname=host_view`」断言。
- `tools/zd-sv/check-declarations.sh`：豁免 `tools/zd-sv/diff/evidence/` 证据快照（设备采集 XML/日志/脚本样本/APK 对比脚本非第一方源码；此前 v0.2.8 证据入库后该构建前门禁会误报 28 个文件，导致 `build-embedded-launcher.sh` 无法运行）。其余 `tools/zd-sv/**` 源码仍要求声明头（47 files OK）。

## 3. 改动文件（工作树相对 `main af2cccc`）

- 源码（7 改）：`rust/zd_sv/src/{m5abi.rs,state.rs,init.rs,identity.rs,filter.rs,dispatch.rs}`、`tools/zd-sv/vpath-launch/src/lib.rs`、`tools/zd-sv/check-declarations.sh`（脚本）。
- 预编产物（4 改）：`native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`、`native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so`、`terminal-core/src/main/jniLibs/arm64-v8a/libzd_sv_launch.so`、`terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so`。
- 文档：`PROVENANCE.md`（§4 四行产物哈希 + 新历史条目 61）、`README.md`（当前状态新增「`main` 未发版修复」条目）、本报告、证据目录。
- 未改：`app/build.gradle.kts`（仍 `versionCode 29 / versionName "0.2.8"`）、`libzd_proot.so`、`ProotBinaries.PINNED`、`rust/zd_sv_launch`、`rust/zdjni` 源码、Kotlin/Compose、`ENGINE_LEGACY`、`VSEAT_PROD` 等默认语义、`tools/zd-sv/zd_sv.c`。

## 4. 重建与产物核对

- 构建环境：Windows，NDK `27.2.12479018`，`aarch64-linux-android35-clang.cmd`，`RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"`，`RUSTC_STAGE=1`，`--release --locked --offline`。
- `libzd_sv_launch.so`：`tools/zd-sv/build-embedded-launcher.sh`（`zd_sv` staticlib `ffi,pure,embed` + `zd_sv_launch` no_std 启动器）。产出 197,360 B / `e8d6d77b…1393`；`ZD_ENGINE_IMPL=rust-m5` 出现 1 次、`_oracle_c` 0 次、含 `ZD_GUEST_HOSTNAME` 与回落串 `zhengdao`；4 LOAD `p_align=0x4000`。再构建一次到另一输出目录哈希相同（可复现）。复制到生产与 QA 两处 jniLibs（逐字节同一份）。
- `libzd_jni.so`：因 `vpath-launch` 源码改动，按 CI 同口径重建生产与 `--no-default-features --features vseat-qa` 两个变体：
  - 生产：14,225,224 B / `069bbd5b…8f4d`；88 个 ZdJni 导出与 Kotlin 完全一致，内嵌指纹 `25c1377d…df16`。
  - QA：14,062,584 B / `868b6d23…af4`；80 个导出 = 生产导出去掉设计上被 `vseat-qa` 移除的 8 个 PTY/prootExec 方法，无 `pty`/`prootExec` 符号，含 `sessionHostConfigureVseatPlan`/`sessionHostCreate`，指纹一致。
- `libzd_sv.so`（QA 档案/夹具，不进 APK）：按 M6a 处置保持 M5 gate 值 943,392 B / `53681f13…9313` 不重编，PROVENANCE 注明不含本次 uname 改写。
- `libzd_proot.so` / `PINNED`：未改（785,960 B / `c6571196…a6a4`）。
- PROVENANCE §4 四行已同步新字节/哈希与说明；`check-security-gates.py` 通过（「PROVENANCE/PINNED/JNI 源码指纹一致」）。

## 5. 验证结果（已实跑）

- 单测：`rust/zd_sv` **51 passed**（原 50 + 新增 `guest_hostname_normalizes_like_proot`：默认/缺失/空/超长/空格/换行/NUL 均回落 `zhengdao`，允许 `-_.` 与 64 字节边界，输出 NUL 填充，常量 65/65）；`rust/zd_sv_launch` 4 passed；`vpath-launch` 8 passed；Gradle `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` BUILD SUCCESSFUL（app 24 files / 167 tests / 0 fail / 1 skip；terminal-core 57 files / 438 tests / 0 fail / 94 skip）。
- 静态门禁（全部 exit 0）：`check-security-gates.py`；`check-unsafe.py`（603 处，464 带 SAFETY，允许模块 24）；`check-purity-and-deps.py`；`jni_bridge_manifest.py --check`（88 项）；`check_jni_signatures.py`（88 个描述符）；`check-proot-matrix.py`（61 syscalls / 63 PASS markers / 12 unit refs）；`check-declarations.sh`（`ZD_SV_DECLARATIONS_OK files=47`）。
- release 开发构建：`build-lock.ps1 -Heavy -Run ":app:assembleRelease --offline --max-workers=2 --no-build-cache"` → BUILD SUCCESSFUL in 5m12s（161 tasks；slot 已释放）。APK `app/build/outputs/apk/release/app-release.apk`：**12,000,895 B / SHA-256 `05b332b9b4a2f5a9413109f0a883c0d4857b1cfcfd3b599109c37a67b2529b84`**，`com.example.zhengdao.term` / 29 / 0.2.8，`apksigner` v2 验证通过（`CN=Zhengdao, O=Zhengdao, C=CN` / `b93169f2…c86ec2`），`zipalign -P16` 通过，83 entries；包内 `libzd_jni.so` 14,225,224 / `069b…8f4d`、`libzd_sv_launch.so` 197,360 / `e8d6…1393`、`libzd_proot.so` 785,960 / `c657…a6a4`、`libandroidx.graphics.path.so` 10,096 / `41e9…bfb6`；无 `libzd_sv.so`/C oracle。**该 APK 仅为本地开发构建，未上传、未发布。**
- 真机复验（2027-01-02 09:59–10:05，设备重新在线后补做；原始证据 `device/`）：
  - 装机前为官方 v0.2.8（`21ece653…72c5`，`firstInstallTime=00:24:27`）；`adb install -r` 修复构建（12,000,895 B / `05b332b9…9b84`）→ `Success`，`lastUpdateTime=10:00:41`，**`firstInstallTime` 保持 `00:24:27`**（数据/rootfs 保留），设备 base.apk SHA=`05b332b9…9b84`（`02_install_state.txt`）。
  - 主界面「版本 0.2.8」三步就绪（`03_main_ui.png/xml`）→ 打开终端：标题 `证道 - Debian 13.8`，**提示符 `root@zhengdao:~#`**（`04_terminal_prompt.png`）。
  - guest 校验（`05_guest_checks.png`/`06_guest_checks2.png`）：`uname -n`=`zhengdao`、`hostname`=`zhengdao`、`echo $HOSTNAME`=`zhengdao`、`cat /etc/hostname`=`zhengdao`、`id`=`uid=0(root)…`（fake-root 正常）、`cat /etc/debian_version`=`13.8`；`cat /proc/sys/kernel/hostname`=`No such file or directory`（按 `/proc` 白名单隐藏，非宿主 `localhost`）。`printenv HOSTNAME` 为空属正常（bash 的 HOSTNAME 是 shell 变量，不导出）。
  - 宿主 `ps -A`：`com.example.zhengdao.term`（4533）→ 子进程 `libzd_sv_launch.so`（5280），全机 `grep -c proot` = 0（`07_host_ps.txt`）。
  - 设备最终保留该修复构建（同版本 29/0.2.8 同签名）；guest 仅执行只读命令，无残留；早期 01:47–02:03 设备离线时间线见 `device/00_DEVICE_STATUS.txt`。
- CI：推送 `189d911` 后 run `53177805304` 结论 `completed / success`（`build` 26 steps + `proot-integration-arm64` 7 steps 全 success；`build` 唯一 annotation 为 `actions/upload-artifact@v5` 的 Node.js 20 弃用 warning，非阻断；本次源改动后的 `cargo test` 全套、`zd_jni` 交叉编译与源码指纹、安全/许可证/16KB 页对齐门禁均在 CI 内再跑通过）。

## 6. 真机复验（已按下列步骤执行，2027-01-02 09:59–10:05，结果见 §5）

1. ~~`adb -s AD3J023824001723 install -r app/build/outputs/apk/release/app-release.apk`~~ **已执行**：`Success`，`versionCode=29/0.2.8`、`lastUpdateTime=10:00:41`、`firstInstallTime` 保持 `00:24:27`、设备 `base.apk` SHA=`05b332b9…9b84`。
2. ~~启动 App → 进入终端~~ **已执行**：提示符 `root@zhengdao:~#`（不再 `root@localhost`）。
3. ~~终端内执行并记录~~ **已执行**：`uname -n`/`hostname`/`echo $HOSTNAME`/`cat /etc/hostname` 均为 `zhengdao`，`id` fake-root 正常，`cat /etc/debian_version`=`13.8`；宿主 `ps -A` 会话子进程为 `libzd_sv_launch.so`、全机无 proot；`cat /proc/sys/kernel/hostname` 按白名单隐藏（非 `localhost`）。
4. ~~保存证据~~ **已执行**：原始截图/包状态/logcat/ps 存 `device/`（00–09 系列），MANIFEST 已重建并校验；未发现问题，无需回滚。

## 7. 未做项与说明

- ~~真机验证 NOT_RUN~~ **已于 2027-01-02 09:59–10:05 补做并 PASS**（设备 `AD3J023824001723` 恢复在线后按 §6 执行；当时的离线时间线保留在 `device/00_DEVICE_STATUS.txt`）；下一版本发版前仍需连同版本差异验收一起记录。
- 未改版本号、未打 tag、未发 Release、未动 0.2.8 既有 tag/Release/fdroid 索引；`main` 若推送本次修复提交，仅作为未发版代码进入下一版本，不改变已发布 0.2.8 资产。
- 未重跑 E4 A/B 功能/性能线；未做新的预注册/独立复审（本轮是单点缺陷修复，不构成新 E4 结论）。
- `/proc/sys/kernel/hostname` 与 `/proc/meminfo` 的 `/proc` 单文件虚拟化仍为既有缺口（不在本次请求范围）；LIMITED L1–L6 口径不变；C oracle 不随动。

## 8. 证据（`tools/zd-sv/diff/evidence/hostname-fix-20270102/`）

- `sources/`：`rebuild_verify.txt`（ELF 对齐/JNI 导出/指纹）、`jni_sha256.txt`（prod/QA 六库字节与哈希）、`launcher_build.txt`（内嵌启动器构建日志与可复现哈希）、`source_changes.patch`、`docs_changes.patch`。
- `tests/`：`cargo_test_zd_sv.txt`、`cargo_test_zd_sv_launch.txt`、`cargo_test_vpath_launch.txt`、`gradle_unit_tests_summary.txt`、`gradle_unit_test_xml_summary.txt`。
- `gates/`：`g_security.txt`、`g_unsafe.txt`、`g_purity.txt`、`g_jnibridge.txt`、`g_jnisig.txt`、`g_prootmatrix.txt`、`g_decl.txt`（均含 `exit=0`）。
- `apk/`：`apk_sha256.txt`、`apk_bytes.txt`、`aapt2_badging.txt`、`apksigner.txt`、`zipalign.txt`、`apk_entries.sha256`。
- `device/00_DEVICE_STATUS.txt`：设备离线时间线与检查记录。
- `MANIFEST.sha256`：全部证据文件（LF 归一后）逐文件 SHA-256，`sha256sum -c` 校验。
- 证据来源临时目录（未入库）：`D:\zd-wt\hostname-build\`（构建输出）、`D:\zd-wt\wt-zd-hostname-20270102\app\build\`（APK 与测试结果）。
