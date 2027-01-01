DONE

# 证道终端虚席 E4 A/B v5 正式结果报告（2027-01-01，v4 纠正后性能线重验）

## 0. 交付回执

| 项 | 值 |
|---|---|
| 分支 / 工作树 | `feat/zd-vseat-e4-ab-v5-20270101` / `wt-zd-vseat-e4-ab-v5`，从 v4 更正后 HEAD `81989e9a1db80375a04d479a083efeca8d3ebfcb` 新建；v4 树 `wt-zd-vseat-e4-ab-v4`、A 构建树 `wt-zd-vseat-e4-ab-v4-armA`、M6c 树 `wt-zd-vseat-rustify-cutover`、review 树均只读复用，未改 |
| v4 记录纠正 | `feat/zd-vseat-e4-ab-v4-20270101` 追加 docs 提交 **`81989e9a1db80375a04d479a083efeca8d3ebfcb`**（2027-01-01 23:02:04 +0800）：`docs/ZD-VSEAT-E4-AB-V4-20270101.md` 首行 `DONE` → `FAIL（独立复审阻断 B1：性能执行顺序违反预注册；功能/数值子项不抵消）`，登记复审 `review/zd-vseat-e4-ab-v4-20270101 @ 26bc6cb7a2e5d537e2d1ea1e989635eab3344832` 的阻断 B1 与非阻断 N1–N5、五轮实际 A→B 与原始时间戳；**v4 DONE 作废**（原因见 §4.1）；v4 原始证据（预注册、AMENDMENT-1/2、截屏、MP4、sample/install 日志、`MANIFEST.sha256`）零改动 |
| 本单预注册（冻结） | `docs/ZD-VSEAT-E4-AB-V5-PREREG-20270101.md`，commit **`a620d5e611421b29d754aec5852001dc7dd475ed`**（2027-01-01 23:03:59 +0800），SHA-256 **`aba5b80411d21592acc0f8e2a61eb8f8a569d4f26fafeb0c3710b46aa62527be`**，83 行；紧随清理提交 `5365872520c98e1e397ed87e009a0d488d34a9fe`（23:04:06）仅移除误入库的 `__pycache__`，预注册与冻结脚本内容零改动；采样后冻结脚本零改动 |
| 基线 | `main=a7e99299…`；M6c `b4895442`；`origin/main 0435f096`；设备/rootfs 现场核实 |
| 执行日期 / 设备 | 2027-01-01 同设备同日；荣耀 PGT-AN10，Android 17（API 37），SN `AD3J023824001723` |
| 样本时间窗 | 预飞 23:04:25–23:09:18；正式性能 R1 23:11:08.825 → R5 23:20:27.593（10 样本）；检测/统计 23:21–23:27；清理 23:27:57 |
| 结果一句话 | **E4 v5 达到本预注册标准（DONE）：功能线按 §2 继承 E4 v4 独立复审已核 F1–F15 全 PASS（含 F8 两臂两路径）且预飞现场复核继承条件成立；本轮新性能线在脚本强制、原始时间戳独立核验的 R1=AB / R2=BA / R3=AB / R4=BA / R5=AB 顺序下 10/10 COLD/ok、10/10 可解码、0 排除 0 补跑，冻结检测器主指标 median(B−A) = −0.2666s ≤ 阈值 0.3000s → 性能线 PASS。本结论仅覆盖本预注册冻结的同一对 A/B 候选、该设备/rootfs/当日样本，仍待作者外独立复审；不等于生产准入/合并 main/正式切默认/发版。** |

## 1. 两臂（与 v4 冻结同一对 APK，未改候选）

| 项 | A（旧生产基线 0.2.7 release） | B（M6c 生产默认 Rust vseat release 候选） |
|---|---|---|
| 包名 / 版本 | `com.example.zhengdao.term` / 28 / 0.2.7 | 同左 |
| 来源 | `main @ a7e99299…` 重建产物（`wt-zd-vseat-e4-ab-v4-armA/app/build/outputs/apk/release/app-release.apk`，只读复用） | M6c `b489544` 构建产物（`wt-zd-vseat-rustify-cutover/app/build/outputs/apk/release/app-release.apk`，只读复用） |
| APK 字节 / SHA-256 | **11,802,181 B / `41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8`** | **12,001,051 B / `25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe`** |
| 签名 | `CN=Zhengdao, O=Zhengdao, C=CN`，证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`（RSA 4096，v2 scheme，zipalign -P16 OK） | 同一证书（同左） |
| 引擎 | legacy proot + 内核 PTY | 生产默认 Rust vseat（`VSEAT_PROD=true`，`ENGINE_VSEAT`，内嵌 `libzd_sv_launch.so`，无 `libzd_sv.so`） |

预飞现场核对（`preflight/00_identity.txt`）：两 APK 字节/SHA 与上表及预注册逐字节一致；`apksigner` 均 `Verifies`、v2 true、同证书；`aapt2` 均 `com.example.zhengdao.term` 28/0.2.7、`native-code: arm64-v8a`；`zipalign -P16` 均 `Verification successful`。未重新构建候选，未改源码/版本/默认/PINNED。

## 2. 功能线：继承 v4 独立复审结论（v5 不重跑 F1–F15）

- 继承依据：`review/zd-vseat-e4-ab-v4-20270101 @ 26bc6cb`（`docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md`）核对确认 B 侧 F1–F15 全 PASS（含 F8 两臂两路径；LIMITED L1–L6 不计）、A/B 候选身份、同包交替安装与数据保留、MANIFEST 260/260、设备清理成立；v4 唯一阻断为性能执行顺序（B1），不涉及功能线或数值。
- 继承条件现场复核（`preflight/00_identity.txt`、`01`–`20_*`、`PREFLIGHT-SUMMARY.md`）：同一对冻结 APK 哈希/签名/版本一致；设备 SN/Android 一致；rootfs 归档 `da37be1d…41db` 一致；A 真实 UI 授权并安装 rootfs（`03`–`08_*`，`/.zhengdao-rootfs-ok` = `-rw------- root root 142 Jan 1 23:05`）；A 写 `/root/e4v5_persist.txt`（`PERSIST_MARKER_v5 13.8 1798816005`）→ `install -r` 切 B 读回同值且 `DEBIAN=13.8`、`MAPS_LIBZDSV=4`/`MAPS_LIBZDSV_LAUNCH=4`（4 段原始路径全部指向 APK 内 `lib/arm64/libzd_sv_launch.so`）、`ps -A` app 18747→子进程 18842 `libzd_sv_launch.so` 无 proot → 切回 A 读回同值、`libzd_proot.so` 链 19237→19314→19325；`firstInstallTime` 全程 `2027-01-01 23:04:38`（覆盖安装未清数据）。
- 结论：继承成立。若后续候选/环境/功能证据变化则继承失效须另立预注册。v5 未重跑功能线，F1–F15 原始证据见 `wt-zd-vseat-e4-ab-v4/docs/e4-ab-v4-20270101/fn/`。

## 3. 性能线（冻结 v2/v4 口径；顺序由脚本强制并经原始文件独立核验）

### 3.1 方法

- 冻结脚本（`docs/e4-ab-v5-20270101/scripts/`，与预注册所列 SHA 一致；`e4v2_detect/detect_all/dump_keys/stats` 与 v2/v4 blob 相同；`e4v5_perf.py` 与 v4 `e4v4_perf.py` blob 相同，仅 B 包名适配）：`e4v5_rounds.py`（新编排，硬编码 `PREREG_ORDER={1:AB,2:BA,3:AB,4:BA,5:AB}`，正式模式不接受顺序参数）、`e4v5_perf.py`、`e4v2_detect.py`、`e4v2_detect_all.py`、`e4v2_dump_keys.py`、`e4v2_stats.py`。
- 每样本：`install_or_verify` 读设备 `pm path`+`base.apk` SHA → 非目标臂则 `adb install -r` 并复核（已是目标臂则只校验，如 R2 首 B 续 R1 末 B、R3 首 A 续 R2 末 A）→ 固定等待 8.0s → 冻结 `e4v5_perf.py sample`（HOME→force-stop→3s 冷置→15s/4Mbps 录屏→2s 预热→`am start -W -n com.example.zhengdao.term/com.example.zhengdao.term.MainActivity; sleep 1.0; input tap 656 1563`→4.5s 采 env/meminfo→pull）。
- 每样本落盘 `R{r}_{arm}_install.txt/.json`（`prereg_order`、`position`、`mode`、切换起止、安装前后设备 SHA、版本、`firstInstallTime`、宿主机 APK SHA/字节）、`R{r}_{arm}_sample.json`；每轮 `R{r}_env.txt` 写 `prereg_order` 与 `actual_order`；每轮追加 `ORDER_CHECK.json`。
- 主指标 `E2E = (prompt_first − app_ready)/30`（30fps，1312×2848 原图，冻结 ROI/阈值）。判定：`median(d_i) ≤ max(10%×median(A_i), 0.300s)`。

### 3.2 实际执行顺序与安装/采样时间戳（`perf/ORDER_VERIFY.json`、`perf/ORDER_CHECK.json`、`perf/R*_install.txt`）

| 轮 | 预注册 | 实际 | 位置 1（切换开始 → t_home → 采样完成） | 位置 2（切换开始 → t_home → 采样完成） | 安装模式 |
|---|---|---|---|---|---|
| R1 | AB | **AB** | A 23:11:08.826(verify) → 23:11:17.849 → 23:11:37.639 | B 23:11:52.969(install) → 23:12:04.783 → 23:12:24.509 | A 校验 / B 安装 |
| R2 | BA | **BA** | **B** 23:13:09.882(verify) → 23:13:18.808 → 23:13:38.517 | **A** 23:13:53.886(install) → 23:14:05.514 → 23:14:25.218 | B 校验 / A 安装 |
| R3 | AB | **AB** | A 23:15:10.632(verify) → 23:15:19.728 → 23:15:39.440 | B 23:15:54.826(install) → 23:16:06.437 → 23:16:26.138 | A 校验 / B 安装 |
| R4 | BA | **BA** | **B** 23:17:11.496(verify) → 23:17:20.388 → 23:17:40.069 | **A** 23:17:55.450(install) → 23:18:06.989 → 23:18:26.642 | B 校验 / A 安装 |
| R5 | AB | **AB** | A 23:19:12.009(verify) → 23:19:20.970 → 23:19:40.722 | B 23:19:56.106(install) → 23:20:07.479 → 23:20:27.234 | A 校验 / B 安装 |

- 原始安装日志时间戳：R2 B `23:13:09.882` 早于 A `23:13:53.886`；R4 B `23:17:11.496` 早于 A `23:17:55.450`（`perf/R2_B_install.txt`/`R2_A_install.txt`/`R4_B_install.txt`/`R4_A_install.txt`）。
- 独立复算（`preflight/verify_order_v5.py` → `perf/ORDER_VERIFY.json`）：`result=PASS`、`errors=[]`；五轮 `order_match=true`、`first_install_before_second_install=true`、`first_t_home_before_second_t_home=true`、`first_t_rec_done_before_second_switch=true`、`all_device_sha_match=true`、`all_first_install_same=true`（20 条安装记录 `firstInstallTime=2027-01-01 23:04:38`）、`all_am_status_ok=true`、`all_am_cold=true`。
- 间隔：轮内第一臂采样完成 → 第二臂切换开始 15.33–15.39s（≥15s）；轮间 45.00–45.01s（≥45s）。每样本安装/校验后到 `t_home` 约 8.0–9.4s（固定 8.0s 等待 + 驱动自身 HOME/force-stop 准备）。

### 3.3 逐轮结果与判定（冻结 `e4v2_stats.py` 输出 `perf/stats.json`）

| 轮 | 实际顺序 | 帧号 A: ready→prompt | A E2E(s) | 帧号 B: ready→prompt | B E2E(s) | d=B−A(s) | A/B TotalTime(ms) | A/B PSS(KB) |
|---|---|---|---|---|---|---|---|---|
| R1 | AB | 68→106 | 1.2667 | 72→101 | 0.9667 | −0.3000 | 190 / 208 | 113,350 / 111,482 |
| R2 | **BA** | 70→108 | 1.2667 | 70→100 | 1.0000 | −0.2667 | 196 / 179 | 113,219 / 111,718 |
| R3 | AB | 71→108 | 1.2333 | 72→101 | 0.9667 | −0.2666 | 193 / 222 | 113,008 / 111,651 |
| R4 | **BA** | 72→109 | 1.2333 | 71→101 | 1.0000 | −0.2333 | 198 / 186 | 113,235 / 111,872 |
| R5 | AB | 70→107 | 1.2333 | 72→102 | 1.0000 | −0.2333 | 183 / 266 | 113,595 / 111,874 |
| **中位** | — | — | **1.2333** | — | **1.0000** | **−0.2666** | **193 / 208** | **113,235 / 111,718** |

- 通过线：`median(d) ≤ max(10%×1.2333, 0.3000)` = max(0.1233, 0.3000) = **0.3000s**；实测 **−0.2666s ≤ 0.3000s → 性能线 PASS**。
- 样本量 10/10；无排除、无补跑；`am start` 10/10 `Status: ok` / `LaunchState: COLD` / rc=0；10 个 MP4 存在，SHA-256 与各 `*_sample.json` 的 `mp4_sha256`/`mp4_bytes` 全部一致且 `ffmpeg` 全量解码 rc=0（`perf/MP4_DECODE_CHECK.txt`，`ALL_OK=True`）。
- 环境（`perf/R*_env.txt`）：10/10 AC powered true、电量 100、电池温度 29.0°C（`temperature: 290`）、亮度 21（mode 1）、WiFi enabled、焦点 `com.example.zhengdao.term/com.example.zhengdao.ComposeTerminalActivity`。
- 检测输入仅 10 个正式样本（`detection_results.json` 键 = `R1_A..R5_B`；预飞 pilot 在 `preflight/pilot/`、命名 `P1_*` 不进入 `perf/`）。
- **AMENDMENT-2 口径早期命中与描述性敏感性（不参与判定，`perf/sensitivity_settled.json`）**：B 提示符为 salmon `root@localhost:~#`，冻结检测器在终端从右滑入的动画中即命中（如 `keyframes/R1_B_prompt_first_f101.jpg` 可见左侧仍为主界面、终端滑入一半；A `R1_A_prompt_first_f106.jpg` 为稳定终端页）。按动画结束帧（`dark≥0.50 且 settled≥0.90 且 salmon≥300 且 wbelow≤100`）复算 B：帧 `108/107/109/107/108` → E2E `1.2000/1.2333/1.2333/1.2000/1.2000`，中位 1.2000s；与 A 冻结 E2E 配对差 `−0.0667/−0.0334/0.0000/−0.0333/−0.0333`，中位 **−0.0333s**，同样 ≤ 0.3000s。**主判定只用冻结检测器原始输出；结论依赖该冻结口径（B 真实动画结束约晚 0.2s）已如实登记，不用于判定。**
- 原始输出：`perf/detection_results.json`、`perf/stats.json`、`perf/ORDER_CHECK.json`、`perf/ORDER_VERIFY.json`、`perf/keyframes/`（20 张关键帧）。

## 4. 排除、偏差与事故（逐条登记，无静默改协议）

### 4.1 对 v4 B1 的纠正

- v4 原报告 `DONE` 因性能执行顺序违反预注册被独立复审判 FAIL（R2/R4 预注册 BA 实际 AB，且报告误标、称「全部登记，无静默改协议」失实）。v4 分支已追加更正提交 `81989e9a…`（§0），v4 判定为 **FAIL 不改判**；v4 的 10 个样本/录屏/stats 未被重算为 v5 数据，v5 全部 10 个样本为本文 §3 本轮新录（2027-01-01 23:11–23:20）。
- v5 的对策是**脚本强制**：`e4v5_rounds.py` 内硬编码顺序表，正式模式无顺序入参；每轮按表 `for pos, arm in enumerate(order, 1)` 执行，并在每轮写入 `actual_order` 校验与时间单调校验；五轮后按原始文件独立复算 `ORDER_VERIFY.json` 全部 PASS（§3.2）。

### 4.2 事故：冻结编排脚本尾部终检 bug（不影响采样与判定）

- 事实：`e4v5_rounds.py` 五轮全部完成、`R5` 结果与 `ORDER_CHECK.json` 已落盘（23:20:27.593）后，`run` 模式尾部终检行 `got = {int(x["round"]): ...}` 对 `round="R1"` 字符串转换抛 `ValueError: invalid literal for int() with base 10: 'R1'`，进程以非 0 退出；因此未写入 `ORDER_CHECK.json` 的 `final_check` 字段。
- 影响：仅影响脚本尾部自检输出；**未影响**任何安装/采样/录屏/`ORDER_CHECK` 逐轮条目/后续检测统计；未发生 `ORDER_ABORT.json`。
- 处置：遵守「采样后不得改冻结脚本」，**未修改** `e4v5_rounds.py`；改用独立核验脚本 `preflight/verify_order_v5.py`（只读 `perf/` 原始 `install.json`/`sample.json`/`amstart.txt`）重算实际顺序与时间单调、身份与 COLD/ok，输出 `perf/ORDER_VERIFY.json`（`result=PASS`, `errors=[]`）；报告中如实登记为本单实现缺陷，非协议偏差。预注册原义「五轮结束后终检 actual_order 表 == PREREG_ORDER」由该独立核验满足，且 `ORDER_CHECK.json` 五轮条目本身 `actual_order==prereg_order`。

### 4.3 其他登记

- 技术性排除：0 次；补跑：0 次；性能慢未删样；未改阈值/ROI/检测器/候选；无 amendment。
- B 提示符早期命中：与 v4 AMENDMENT-2 同一现象，本单预注册已声明沿用；`preflight/pilot/P1_B`（E2E 1.0000）与正式 B（0.9667–1.0000）一致；敏感性见 §3.3。
- 预飞 `pilot BA` 为**显式**顺序（验证编排能按指定顺序反序执行），与正式轮次分离，不计正式统计；正式 `run` 不接受顺序参数。
- 设备端 `com.phoenix.read` 浮窗保持现状未改系统设置；其画面位于截屏左下部，冻结检测 ROI/阈值下 10/10 正常检出（未逐样本落盘浮窗 frame 坐标，属证据粒度限制）。
- B guest `/proc/self/environ` 不可读（`persist_check.sh` 记录 stderr，`LD_PRELOAD` 字段为空）；B 包内无 `libzd_sv.so`/C oracle、`libzd_sv` 4 段映射全指向 `libzd_sv_launch.so` 已由 maps 原始路径证明。
- rootfs 标记 `/.../rootfs/.zhengdao-rootfs-ok` 在 release 版无法由 host shell 直读（`*_install.json` 的 `marker_probe` 如实记录 rc/输出）；由 guest 侧 `ls -la /.zhengdao-rootfs-ok` 读取证明存在（`A_check_a1.txt`/`A_check_a2.txt`/`B_check_b1.txt`）。
- `device-lock.ps1 -Release` 按其默认行为 `pm clear com.example.zhengdao`（与 E4 无关的调试应用，v4 同），不影响 rootfs 原件与证据。

## 5. 结论边界

1. 本结论仅覆盖：E4 v5 冻结的同一对 A/B APK（A `11,802,181 B / 41b5ceb8…37d8`；B `12,001,051 B / 25ed7c09…ef8fe`）、rootfs 归档 `da37be1d…41db`、设备 PGT-AN10/Android 17/SN AD3J023824001723、2027-01-01 同日样本；30fps 量化 33ms。
2. **E4 v5 DONE = A/B 候选 E4 验收（v4 功能线继承 + 本轮新性能线 PASS）**，仍待作者外独立复审；**不等于生产准入、合并 main、正式切默认或发版**。E4 v1/v2/v3 结论不改判；**v4 判定为 FAIL，未改判为 PASS**（B1 仍记录在 v4 更正报告与 review 分支）。
3. 当前生产仍 proot + 内核 PTY、NO-GO；整体 Rust 化未完成。未做：真实 agent CLI（L6）、多设备/多日/多 rootfs/其他 Android 版本、F1–F15 重跑、新指标。

## 6. 文件清单、清理

- 证据目录 `docs/e4-ab-v5-20270101/`：`preflight/` 56（含 `pilot/` 21）、`perf/` 103、`scripts/` 6，共 **165 个证据文件**；`MANIFEST.sha256` 记录全部证据文件 SHA-256（不含 MANIFEST 自身）。
- 清理（`preflight/90_cleanup.txt`，23:27:57）：`adb uninstall com.example.zhengdao.term` Success；`/sdcard/Download/证道/e4abv5`、`/sdcard/wt_dump.xml`、`/sdcard/e4v2_R*.mp4` 已删；`pm list` 无 `com.example.zhengdao.term`；`ps -A` 无 zhengdao/proot/libzd_sv 残留；rootfs 原件 `201,999,860 B / da37be1d…41db` 完整；device-lock 已释放（`FREE`）。
- 分支 `feat/zd-vseat-e4-ab-v5-20270101`，预注册/脚本/证据/报告同分支提交，worktree clean；未 push/merge/tag/发版。
