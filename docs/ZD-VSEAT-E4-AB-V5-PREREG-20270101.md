# 证道终端虚席 E4 A/B v5 预注册（冻结版，2027-01-01）

状态：FROZEN（本文件与随附冻结脚本在 E4 v5 任何预飞/正式采样开始前单独 commit；commit hash、提交时间、文件 SHA-256 与行数见 v5 结果报告首部回执）

## 0. 目的、与 v4 的关系及边界

- 本单是 **E4 v4 纠正后的性能线重新预注册与重新采样（E4 v5）**，**不是把 v4 数据改判**：
  - E4 v4 作者报告原判 DONE，但作者外独立复审（分支 `review/zd-vseat-e4-ab-v4-20270101 @ 26bc6cb7a2e5d537e2d1ea1e989635eab3344832`，`docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md`）判**候选级 FAIL（阻断 B1）**：预注册要求 R1=AB、R2=BA、R3=AB、R4=BA、R5=AB，实际五轮全部 A 先 B 后，报告误写 R2/R4 为 BA 且未登记偏差、并称「全部登记，无静默改协议」。
  - v4 记录已在 v4 分支追加 docs 更正提交 `81989e9a1db80375a04d479a083efeca8d3ebfcb`（2027-01-01 23:02:04 +0800）：报告首行改 `FAIL（独立复审阻断 B1：性能执行顺序违反预注册；功能/数值子项不抵消）`，登记实际五轮 A→B 与原始时间戳、复审阻断 B1 与非阻断 N1–N5，明确 v4 DONE 作废；v4 原始证据（截屏/MP4/sample/install 日志/预注册/修正案/MANIFEST）未被删除或改写。
  - **E4 v4 判定为 FAIL 不改判，v4 的 10 个性能样本/录屏/stats 不得复用为 v5 数据，v5 不"修正" v4 数值。**
- 问题（v5 仅重验性能线）：在冻结的同一对 A/B APK 上，**脚本强制且可验证的 AB/BA/AB/BA/AB 顺序**下，生产默认 Rust vseat release 候选 B 相对旧生产 0.2.7（legacy proot + 内核 PTY）A 的端到端 `app_ready → prompt_first` 配对差是否达到 v2/v4 冻结通过线。
- **E4 v5 通过 = v4 功能线继承成立（见 §2）+ 本轮新性能线 PASS**；功能线不在 v5 重跑。
- 边界：E4 v5 达到标准 ≠ 生产准入、≠ 合并 main、≠ 正式切默认、≠ 发版；仍需作者外独立复审与用户明确批准。本单不改候选 APK/源码/版本/默认/PINNED，不重新构建 A/B，不合并/发布/打 tag/冻结/发版，不删文件，不碰 `_zd-private`；不修改 v4 分支、v4 证据或 review 分支。
- 基线：v5 分支 `feat/zd-vseat-e4-ab-v5-20270101` / 工作树 `wt-zd-vseat-e4-ab-v5` 从 v4 更正后 HEAD `81989e9a1db80375a04d479a083efeca8d3ebfcb` 新建；`main = a7e99299a6f271711e0e21faa8defad78c5cf2ec`；M6c `b4895442`；公开记录 `origin/main 0435f096`。

## 1. 两臂（与 v4 冻结的同一两个 APK，不改候选）

| 项 | A（旧生产基线 0.2.7 release） | B（M6c 生产默认 Rust vseat release 候选） |
|---|---|---|
| 包名 / 版本 | `com.example.zhengdao.term` / versionCode 28 / versionName 0.2.7 | 同左 |
| 来源 | `main @ a7e99299…` 重建产物（`wt-zd-vseat-e4-ab-v4-armA/app/build/outputs/apk/release/app-release.apk`，只读复用） | M6c `b489544` 构建产物（`wt-zd-vseat-rustify-cutover/app/build/outputs/apk/release/app-release.apk`，只读复用） |
| APK 字节 / SHA-256（开工现场复核一致） | **11,802,181 B / `41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8`** | **12,001,051 B / `25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe`** |
| 签名 | release `CN=Zhengdao, O=Zhengdao, C=CN`，证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`（RSA 4096） | 同一证书 |
| 包内库 | `libzd_jni.so` 13,934,368 / `66714b1e…bd69d3`；`libzd_proot.so` 785,960 / `c6571196…6a4`；无 `libzd_sv_launch.so`/`libzd_sv.so` | `libzd_sv_launch.so` 196,648 / `d8193372…0d0f`；`libzd_jni.so` 14,225,448 / `5d03c795…84da`；`libzd_proot.so` 785,960 / `c6571196…6a4`；无 `libzd_sv.so` |
| 引擎 | legacy proot + 内核 PTY | 生产默认 Rust vseat（`VSEAT_PROD=true`，`ENGINE_VSEAT`，no_std 内嵌启动器） |

- 同 `applicationId` 同版本同签名 → 不能并装；沿用 v4 的**同槽 `adb install -r` 交替覆盖**协议。
- 预飞须现场核对：两 APK 存在且 SHA-256/字节完全一致、`apksigner` 证书指纹一致、`aapt2` 包名/版本一致；任一不符即停止并报告 BLOCKED。
- 设备：荣耀 PGT-AN10，Android 17（API 37），SN `AD3J023824001723`，arm64-v8a。开工现场：AC 插电 100%、电量 100、亮度 21（mode 1）、WiFi enabled、无 `com.example.zhengdao.term` 安装、无 zhengdao/proot/libzd_sv 进程残留、浮窗 `com.phoenix.read` 保持现状（不改系统设置）。正式样本须同设备、同日（2027-01-01）完成。
- rootfs 原件：`/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`，201,999,860 B / SHA-256 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（现场复核一致）。当前设备无生产包（v4 已清理），**v5 需重装 A 并由 A 真实 App UI 安装 rootfs**（首次授权→系统「所有文件」开关→打开终端并安装环境→缓存归档解压）；之后 A/B 仅 `adb install -r` 交替，不清数据、不卸载。

## 2. 功能线：继承 E4 v4 独立复审已核结论（v5 不重跑 F1–F15）

- 继承依据：E4 v4 独立复审（`review/zd-vseat-e4-ab-v4-20270101 @ 26bc6cb`，`docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md`）逐项核对确认：B 侧 F1–F15 全 PASS（含 F8 两臂两路径；LIMITED L1–L6 不计）、A/B 候选身份、同包交替安装与数据保留、MANIFEST 260/260、设备清理均成立；仅性能执行顺序违规（B1）。
- 继承范围严格限定：**同一对冻结 APK（A `41b5ceb8…37d8` / B `25ed7c09…ef8fe`）、同 rootfs 归档 `da37be1d…41db`、同设备 SN `AD3J023824001723`、同 Android 17、2027-01-01 同日**；v5 预飞仅做身份/签名/rootfs/数据保留/新链现场抽查，不重跑 F1–F15。
- 不继承条件：若预飞发现任一 APK 哈希/签名/版本变化、设备或 Android 版本变化、rootfs 归档变化、候选/源码/默认/版本被改动，或功能证据有效性被否定 → 功能继承不成立，停止本单并另立预注册，不得用 v5 性能结果补位。
- F1 在本轮的复核口径：只现场验证「A/B 同包同版本同签名可 `install -r` 互换、**数据/rootfs 保留**、每样本安装身份（base.apk SHA）可核验」；rootfs 就绪与 Debian 13.8 由预飞 guest 读取记录，并尽力记录 rootfs 标记探测结果（release 版 shell 无权限时如实记录 rc，不伪报）。

## 3. 性能线（冻结 v2/v4 口径，不重采样不改判；顺序由脚本强制）

- 主指标 **E2E** = `app_ready → prompt_first`（视频 pts 时间轴，帧号/30 秒，30fps 抽帧）；检测参数与 ROI 沿用冻结 `e4v2_detect.py`（`aa0454d7…ad8bf`）：`app_ready`=lightbg≥0.85 且 darkbar≥0.50；`terminal_first`=其后首个 dark≥0.50；`prompt_first`=其后首个 dark≥0.50 且 settled≥0.90 且（salmon≥300 或（wtop≥300 且 wbelow≤100））。不改 ROI/阈值/检测逻辑。
- 冻结脚本（全部随本预注册 commit 入库，采样后零改动；SHA-256）：
  - `docs/e4-ab-v5-20270101/scripts/e4v2_detect.py` `aa0454d7bafb28a4732f33b1c8702b4a2eeafae921e940fb6a854a24d68ad8bf`（与 v2/v4 blob 相同）
  - `e4v2_detect_all.py` `69d63172b94764e02032699eac4c8d502f32831fae62d2fa373b2051c63baf94`（同上）
  - `e4v2_dump_keys.py` `1341204d679898d9b85ca4776553b025a2ab2341c196d5770237701babb93581`（同上）
  - `e4v2_stats.py` `e79395ccc1d5ce54325153786ea9e93ea0a80b668afc3979cc89ae6e687e386b`（同上）
  - `e4v5_perf.py` `db161c3aeaf391d15e66e973852076065362c5409712e2f7d5da7687e35f0afa`（= v4 AMENDMENT-1 适配 `e4v4_perf.py` 逐字节相同副本；相对 `e4v2_perf.py` 仅 `COMP["B"]`/`PKG["B"]` 两行包名，因 v4/v5 同包）
  - `e4v5_rounds.py` `59cc5f8213cfe0af73b9f9822784dc768852420b27bd6c76b733d6e3b26722f2`（**新增：v5 顺序强制编排**）
- **顺序强制与验证（修复 B1 的核心）**：
  - `e4v5_rounds.py` 内硬编码唯一顺序表 `PREREG_ORDER = {1:"AB", 2:"BA", 3:"AB", 4:"BA", 5:"AB"}`，模块加载即 assert；正式模式 `run <outdir>` **不接受任何顺序参数**，逐轮按表执行 `for pos, arm in enumerate(order, 1)`（R2/R4 必须 B 先 A 后）。
  - 每样本开始前 `install_or_verify`：读设备 `pm path` + `base.apk` SHA-256；若当前不是目标臂则 `adb install -r <目标 APK>`，安装后再次读设备 SHA 校验；若已是目标臂则只校验不重装（如 R1 末 B → R2 首 B，验证不重装）。任一校验失败（宿主 APK SHA/字节、设备 base.apk SHA、versionCode 28/versionName 0.2.7、install 非 Success）→ 立即写 `ORDER_ABORT.json` 并以退出码 3 中止；**不得事后重标顺序**。
  - 每样本落盘 `perf/R{r}_{arm}_install.txt` 与 `R{r}_{arm}_install.json`：含轮次、位置（1/2）、`prereg_order`、目标臂、`mode`（install/verify-only）、切换起止时间戳、安装前后设备 SHA、`pm path`、版本、`firstInstallTime`/`lastUpdateTime`、宿主 APK 路径/SHA/字节、rootfs 标记探测结果。
  - 每轮结束校验并落盘 `ORDER_CHECK.json`：`prereg_order`、`actual_order`（由实际处理序列得出）、`install_first_before_second`、`first_t_home_before_second_t_home`、`first_sample_done_before_second_install`、`second_install_before_second_t_home`，及每样本 `t_home`/`t_am_start_issue`/`t_rec_done`/`am_status_ok`/`am_cold`/`device_sha256`；并写 `R{r}_env.txt` 为 `# R{r} prereg_order=.. actual_order=.. first_arm=.. second_arm=.. done=..`（不再用标签冒充顺序）。五轮结束后终检 `actual_order` 表 == `PREREG_ORDER`，不符即 FAIL/BLOCKED。
- 每样本流程：安装/校验目标臂 → 固定等待 **8.0 s** → 冻结 `e4v5_perf.py sample`（HOME → force-stop → 3s 冷置 → 15s/4Mbps 录屏 → 2s 预热 → `am start -W -n com.example.zhengdao.term/com.example.zhengdao.term.MainActivity; sleep 1.0; input tap 656 1563` → 4.5s 后 meminfo/env → pull mp4）。安装/校验时间不计入性能窗。
- 时序：轮内第二臂前 ≥15 s；轮间冷却 ≥45 s；每轮实际顺序以安装与采样时间戳为准。
- 判定（写死，与 v2/v4 相同）：5 配对轮（每臂 5 次、共 10 样本），`d_i = B_i − A_i`，**`median(d_i) ≤ max(10% × median(A_i), 0.300s)`**；要求 10/10 `am start` 为 `Status: ok` 且 `LaunchState: COLD`、10/10 MP4 可解码、0 排除 0 补跑（或排除仅按冻结技术性规则并逐条登记）。
- 技术性排除仅限：App 崩溃、adb 断连、录屏损坏（无法解码/moov 缺失）、15s 录制窗内提示符未出现、`am start` 非 COLD/失败；**性能慢不得删样**；排除/补跑逐条登记，排除后是否补样按冻结规则并在报告写明。若出现顺序违规 → 不补采、不重标，报告 FAIL/BLOCKED。
- 次要指标（描述，不参与判定）：`am start -W` TotalTime/LaunchState、`dumpsys meminfo` TOTAL PSS、电量/温度/亮度/焦点（每样本 `*_env.txt`）。
- **AMENDMENT-2 早期命中/敏感性**：沿用 v4 AMENDMENT-2 的登记事实（B 提示符为 salmon `root@localhost`+白 `~#`，冻结检测器可能在终端滑入动画中命中 `prompt_first`）；主判定只用冻结检测器原始输出；另按相同描述性口径（动画结束帧 `dark≥0.50 且 settled≥0.90 且 salmon≥300 且 wbelow≤100`）给出 B 的敏感性描述（`preflight/sensitivity_v5.py` 或报告附录脚本，结果 `perf/sensitivity_settled.json`，**不参与判定**）。若预飞/正式观测到 B 提示符未被冻结 ROI 检出或提前命中模式与 v4 不同，如实登记并按预注册判定，不改检测器。
- **不得复用 v4 数据**：不得把 v4 的 10 个样本/录屏/`detection_results.json`/`stats.json` 重算后当 v5 结果；v5 全部样本为 2027-01-01 本轮新录。预飞 pilot 数据不计入正式统计。

## 4. 预飞（不计正式统计）

1. 现场核：设备 SN/Android 版本、两 APK 字节/SHA-256、`apksigner` 证书、`aapt2` 包名版本、`zipalign -P16`；rootfs 原件 SHA；设备无 `com.example.zhengdao.term` 与残留进程。
2. 安装 A → 真实 App UI 授权（打开「所有文件」访问开关）→「打开终端并安装环境」用本地缓存归档安装 rootfs 到 app filesDir → 截屏与终端提示符；确认 A 为 proot 链（`ps -A` 可见 `libzd_proot.so`）与 guest `cat /etc/debian_version`=`13.8`；写入持久标记 `/root/e4v5_persist.txt`（guest 脚本，证据 `preflight/`）。
3. `install -r` 切 B → 核对 base.apk SHA=`25ed7c09…`、versionCode/Name、`firstInstallTime` 不变 → 起会话确认 B 生产默认新链（进程为 app 子进程 `libzd_sv_launch.so`、无 proot/`/system/bin/sh` 主体）→ guest 读回 A 写入标记、`/etc/debian_version`=13.8、`grep -c libzd_sv /proc/self/maps`>0、`ls -la /.zhengdao-rootfs-ok`（如可见）。
4. `install -r` 切回 A → 核对 SHA=`41b5ceb8…`、数据保留、marker 读回、proot 链。
5. **编排自检（顺序强制）**：以 `python scripts/e4v5_rounds.py pilot BA preflight/pilot` 跑一次**显式 B 先 A 后**的预飞配对（标签 `P1_B`/`P1_A`，输出 `preflight/pilot/`），确认：脚本实际先安装并采样 B 再 A；`P1_*_install.json` 时间戳 B 早于 A；`PILOT_ORDER.json` `actual_order=BA`；冻结 `e4v2_detect.py` 对两段 pilot 录像均可检出 `app_ready`/`prompt_first` 且 E2E 合理（适用性确认）；同时核 `detect_all` 不把 P1 纳入正式 `perf/`。
6. 预飞失败（候选/签名/rootfs/新链/检测器/顺序编排任一项不成立）→ 停止正式采样，报告 BLOCKED/FAIL。

## 5. 正式采样、统计与报告

1. 预飞通过后运行 `python scripts/e4v5_rounds.py run perf`（唯一正式入口；顺序表硬编码）。执行前确认 `perf/` 无任何 `R*_sample.json`（脚本亦会拒绝复用目录）。全程不手工改顺序、不在轮间重装其它臂。
2. 采后运行冻结 `e4v2_detect_all.py perf 5` → `detection_results.json`；`e4v2_stats.py perf` → `stats.json` 与摘要；`e4v2_dump_keys.py perf` → `keyframes/`。人工核对：`ORDER_CHECK.json` 五轮 `actual_order` 与 `PREREG_ORDER` 一致（R2/R4 B 在前）且安装/采样原始时间戳支持；10/10 `Status: ok / LaunchState: COLD`；10 个 MP4 存在且 SHA-256 与 `*_sample.json` 一致、可解码；各样本 `*_install.json` 的 `device_sha256` 与当臂一致；`R*_env.txt` 的 `prereg_order==actual_order`。
3. 证据目录 `docs/e4-ab-v5-20270101/`：`preflight/`、`perf/`（含 `R*_install.txt/.json`、`R*_amstart.txt`、`R*_meminfo.txt`、`R*_env.txt`、`R*_sample.json`、`R*_*.mp4`、`detection_results.json`、`stats.json`、`ORDER_CHECK.json`、`keyframes/`、`sensitivity_settled.json`）、`scripts/`、`MANIFEST.sha256`；不覆盖 v4 任何文件。
4. 报告 `docs/ZD-VSEAT-E4-AB-V5-20270101.md` 首行按实际：`DONE` / `PARTIAL` / `FAIL` / `BLOCKED`；须写：v4 B1 纠正与引用（v4 更正 commit、复审 commit）、功能线继承依据、A/B APK/签名/身份、v5 预注册 commit/SHA/行数、实际每轮顺序与安装/采样时间戳、性能逐轮/重算/阈值、早期命中敏感性、MANIFEST、设备清理、未做项与结论边界。
5. 判定：功能继承成立 + 新性能线 PASS（顺序 100% 符合预注册）→ `DONE`；功能继承不成立或候选/环境变化 → 停止（`BLOCKED`/`FAIL`）；性能线未达阈值或顺序违规 → `FAIL`。`DONE` 仅代表 A/B 候选 E4 验收（继承功能 + 新性能线），仍待作者外独立复审，不等于生产准入/合并 main/正式切默认/发版。
6. 清理：`adb uninstall com.example.zhengdao.term`；删 `/sdcard/Download/证道/e4abv5` 与设备临时物（`/sdcard/wt_dump.xml`、`/sdcard/e4v2_*.mp4`）；**保留 rootfs 原件**；核 `ps -A` 无残留；释放 device-lock；证据与报告同分支提交，worktree clean，不 push/merge/tag。

## 6. 冻结声明与红线

- 本文件 + `docs/e4-ab-v5-20270101/scripts/` 单独 commit 后冻结；采样开始后不得改预注册/脚本/阈值/ROI/检测器/候选。任何必要偏差须在看到正式结果前另写 amendment（新 commit+时间戳+原因）；采样后只允许登记，不得改协议或事后重标顺序。
- 红线：不改候选/源码/默认/版本/PINNED；不把 v4 FAIL 改成 PASS；E4 v1/v2/v3/v4 结论不改判；当前生产仍 proot + 内核 PTY、NO-GO；整体 Rust 化未完成。
