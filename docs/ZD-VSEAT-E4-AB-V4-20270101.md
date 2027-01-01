FAIL（独立复审阻断 B1：性能执行顺序违反预注册；功能/数值子项不抵消）

# 证道终端虚席 E4 A/B v4 正式结果报告（2027-01-01）

> **更正声明（2027-01-01，复审后追加；原判 DONE 作废）**
>
> - 作者外独立复审落点：分支 `review/zd-vseat-e4-ab-v4-20270101`，commit **`26bc6cb7a2e5d537e2d1ea1e989635eab3344832`**（2027-01-01 22:55:11 +0800），复审文档 `docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md`。复审判定 **候选级 FAIL（阻断 1）**；本报告原首行 `DONE` 不成立，**E4 v4 DONE 作废**。
> - **阻断 B1（未登记的预注册性能顺序偏差 + 报告失实）**：预注册 `docs/ZD-VSEAT-E4-AB-V4-PREREG-20270101.md:78` 写死顺序 **R1=AB, R2=BA, R3=AB, R4=BA, R5=AB**；原始 `perf/R*_install.txt` 与 `perf/R*_sample.json` 时间戳证明 **R1–R5 五轮实际全部为 A 先 B 后（A→B）**。根因：v4 轮次编排脚本对每轮都以固定 `for arm in A B` 执行，`order=BA` 只是写在 `R2/R4_env.txt` 的标签，未真正控制安装/采样顺序。因此本报告 §3 表与 §0/§3 文字中 R2/R4 的「BA」为**误标**；原文 §4「全部登记，无静默改协议」的表述**失实**——该协议偏差未被登记为偏差，反而被写成符合预注册。
> - 实际执行顺序（切换/首样本时间 → 采样完成，均取自原始 `perf/` 文件，未改动）：
>
> | 轮 | 预注册 | 实际 | 第一臂（A）切换 → t_home → 完成 | 第二臂（B）切换 → t_home → 完成 |
> |---|---|---|---|---|
> | R1 | AB | **A→B** | 21:48:18.129 → 21:48:30.226 → 21:48:50.022 | 21:49:05.617 → 21:49:17.248 → 21:49:36.978 |
> | R2 | BA | **A→B（违反预注册）** | 21:50:22.696 → 21:50:34.342 → 21:50:54.087 | 21:51:09.749 → 21:51:21.439 → 21:51:41.146 |
> | R3 | AB | **A→B** | 21:52:26.863 → 21:52:38.658 → 21:52:58.359 | 21:53:13.978 → 21:53:25.695 → 21:53:45.428 |
> | R4 | BA | **A→B（违反预注册）** | 21:54:31.192 → 21:54:42.856 → 21:55:02.611 | 21:55:18.234 → 21:55:30.012 → 21:55:49.731 |
> | R5 | AB | **A→B** | 21:56:35.777 → 21:56:47.562 → 21:57:07.312 | 21:57:22.898 → 21:57:34.860 → 21:57:54.526 |
>
> - 后果：臂别与轮内位置完全混杂（B 永远第二位），预注册的 AB/BA 平衡设计被破坏；冻结检测器对这 10 个样本的数值重算、功能线 F1–F15 的 PASS 均成立，但**不能抵消协议违反**，本报告不能作为达到预注册标准的依据。
> - 复审确认仍成立的部分（不计为 FAIL 抵消）：功能线 B 侧 F1–F15 全 PASS（含 F8 两臂两路径）、LIMITED L1–L6 不计；冻结 `e4v2_stats.py` 数值重算（A/B 中位 1.2667/1.0000 s，d 中位 −0.2667 s ≤ 0.3000 s）与 AMENDMENT-2 敏感性（约 −0.0334 s）属实且 PASS；A/B 候选身份、同包交替安装、数据保留、MANIFEST 260/260、设备清理均可独立核到。
> - 复审非阻断项（原文登记，不改判）：N1 F1「双向写读」证据边界（仅 A 写→B 读→A 读成立，B 首次写入停在 Settings 未执行；switch 文本未记 `.zhengdao-rootfs-ok`）；N2 F10/F11 `am force-stop` 命令未落 `actions.log`；N3 guest 硬编码 `/workspace/e4abv2/out` 与多次 0 字节重试未逐条登记；N4 F15 guest maps 仅存计数未存原始路径行；N5 报告文字小误（paste Toast 文案、R3/R5 完成时刻差 1 秒、证据体积口径）。
> - 本更正**只改本报告文档**：原始预注册、AMENDMENT-1/2、`docs/e4-ab-v4-20270101/` 下全部证据（截屏、MP4、sample JSON、install 日志、`MANIFEST.sha256`、`fn/actions.log`）与脚本均**未被删除、改写或替换**；§3 表保留作原始记录并逐行标注误标。本报告被复审时版本（`02c3ea0a` blob）SHA-256 `76f38d2f94f8146f6cfb39cddbb9e07b79502a738b07e06e13c1da3c127ef0ca`，17,440 B / 108 行。
> - 后续：E4 v5（`feat/zd-vseat-e4-ab-v5-20270101`）在新预注册下重新做性能线（脚本强制并按实际安装时间戳验证 R1=AB/R2=BA/R3=AB/R4=BA/R5=AB），功能线仅按复审已核结论继承；v4 数据不重算为 v5 数据，v4 FAIL 不改判。

## 0. 交付回执

| 项 | 值 |
|---|---|
| 分支 / 工作树 | `feat/zd-vseat-e4-ab-v4-20270101` / `wt-zd-vseat-e4-ab-v4`，从 M6c HEAD `b489544287c55aa78daccddf2dce18f907760a9d` 新建；A 臂构建树 `wt-zd-vseat-e4-ab-v4-armA`（detached `main a7e99299a6f271711e0e21faa8defad78c5cf2ec`，只读复用）；旧树/E4 v1–v3/review/M6a/M6c 只读未动 |
| 预注册（冻结） | `docs/ZD-VSEAT-E4-AB-V4-PREREG-20270101.md`，commit **`2b61dd241525d55cc7a1d2e92d2da1df267922db`**（2027-01-01 21:23:53 +0800），SHA-256 **`386561fa440957a1f67aa5f9cd41d6f3647bbbc9aae45564dd842f5ff151eeec`**，97 行 |
| 采样前修正案 | AMENDMENT-1 commit `07171b5b7f021459597e02f77ab4ee5ef37b0c34`（SHA `e72b86b4…da5464`，同包 B 组件驱动适配，不改阈值/ROI/检测器）；AMENDMENT-2 commit `2f8489fde5e4bec97238d1696c49abbb75bc05a5`（SHA `cf7cb51d…71dcec`，B salmon 提示符早期命中登记，检测器不改）。均提交于任何正式样本采集之前；采样后冻结脚本/阈值/ROI/候选零改动 |
| 基线 | `main=a7e99299a6f271711e0e21faa8defad78c5cf2ec`；M6c `b4895442`；origin/main `0435f096`；设备/rootfs 现场核实 |
| 执行日期 / 设备 | 2027-01-01 同设备同日；荣耀 PGT-AN10，Android 17（API 37），SN `AD3J023824001723` |
| 样本时间窗 | 预飞 21:24–21:36；功能 F1–F15 21:36–21:48；性能 R1–R5 21:48:17–21:57:55；清理 22:04:51（均在预注册/修正案之后） |
| 结果一句话 | **【原文作废，见文首更正声明】原写：E4 v4 达到预注册标准（DONE）：同包同版本同 release 签名的 A/B 通过 `adb install -r` 同槽交替切换、数据/rootfs 保留且每臂安装身份可核验；功能线 B（M6c 生产默认 Rust vseat release 候选 `25ed7c09…`）F1–F15 全 PASS（含 F8 两臂两路径，LIMITED L1–L6 照旧不计）；性能线冻结检测器主指标配对差中位 −0.2667s ≤ 阈值 0.3000s（10/10 COLD/ok 全部有效）。** 实际判定 **FAIL（阻断 B1：R2/R4 未按预注册 BA 执行，五轮全为 A→B 且未登记）**；功能线与数值子项 PASS 不抵消协议违反。 |

## 1. 两臂、签名与交替安装

| 项 | A（旧生产基线 0.2.7 release） | B（M6c 生产默认 Rust vseat release 候选） |
|---|---|---|
| 包名 / 版本 | `com.example.zhengdao.term` / 28 / 0.2.7 | 同左 |
| 来源 | `main @ a7e99299…` 用 `:app:assembleRelease --offline --max-workers=2 --no-build-cache` + 既有 release 签名重建（设备无旧 A 归档）；构建锁 slot1 pid 6436，BUILD SUCCESSFUL 3m58s（158 tasks） | M6c `b489544` 构建产物（`wt-zd-vseat-rustify-cutover/app/build/outputs/apk/release/app-release.apk`，只读复用） |
| APK 字节 / SHA-256 | **11,802,181 B / `41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8`** | **12,001,051 B / `25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe`** |
| 签名 | `CN=Zhengdao, O=Zhengdao, C=CN`，证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`（RSA 4096，v2 scheme，zipalign -P16 OK） | 同一证书 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`（同左） |
| 包内库 | `libzd_jni.so` 13,934,368 / `66714b1e…bd69d3`；`libzd_proot.so` 785,960 / `c6571196…6a4`；无 `libzd_sv_launch.so`/`libzd_sv.so` | `libzd_sv_launch.so` 196,648 / `d8193372…0d0f`；`libzd_jni.so` 14,225,448 / `5d03c795…84da`；`libzd_proot.so` 785,960 / `c6571196…6a4`；无 `libzd_sv.so`、C oracle 0 |
| 引擎 | legacy proot + 内核 PTY | 生产默认 Rust vseat（`VSEAT_PROD=true`，release BuildConfig 实测；`ENGINE_VSEAT`，no_std 静态内嵌启动器；非 QA 包、无需 `VSEAT_QA`） |

**交替安装与数据保留**：A/B 不能并装，共用同一安装槽。rootfs 先在 A 上经真实 App UI（去授权→系统开关 checked→打开终端并安装环境→缓存归档安装）落到 `com.example.zhengdao.term` filesDir；此后只在轮次切换时 `adb install -r`。证据：
- 身份切换：`preflight/00_switch_A.txt`、`10_switch_A_to_B.txt`、`13_switch_B_to_A.txt`、`16_switch_A_to_B2.txt`、`18_switch_B_to_A2.txt`、`fn/00_switch_A_for_fn.txt`、`fn/01_switch_B_for_fn.txt`，以及每样本 `perf/R*_install.txt`——每次 `install -r` 后 `pm path` 的 `base.apk` SHA 严格交替为 A `41b5ceb8…` / B `25ed7c09…`；`firstInstallTime` 全程保持 `2027-01-01 21:24:17`（仅 `lastUpdateTime` 更新），证明是覆盖而非重装。
- 数据/rootfs 保留：A 写 `/root/e4v4_persist.txt`（`PERSIST_MARKER_v4 13.8 1798810047`）→ 切 B 读回同内容且 `DEBIAN=13.8`（`fn/B_preflight_B_after_A.png`）→ 切回 A 读回同内容且 `DEBIAN=13.8`（`fn/A_preflight_A_after_B2.png`）；正式测试两臂 `cat /etc/debian_version` 均 `13.8`。
- rootfs 原件 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 201,999,860 B / `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`，清理后完整。

## 2. 功能 must-pass 判定（F1 重定义；F2–F15 沿用 v2）

证据目录 `docs/e4-ab-v4-20270101/fn/`（103 文件：两臂截屏、文本输出、F8 logcat、`actions.log`）；预飞证据 `preflight/`（51 文件）。

| # | 项 | B 判定 | A 对照 | 证据（fn/） |
|---|---|---|---|---|
| **F1** | 同包同版本同签名交替 `install -r` + 数据保留 + 身份核验 | **PASS**：两 APK 均 `com.example.zhengdao.term` 28/0.2.7、同证书 `b93169f2…c86ec2`；A→B、B→A 多次 `install -r` Success；`base.apk` SHA 精确切换；`firstInstallTime` 21:24:17 不变；跨臂 `/root/e4v4_persist.txt` 与 Debian 13.8 保留 | 同左（同槽对照） | `fn/A_f1_versions.txt`、`fn/B_f1_versions.txt`、`fn/00_switch_A_for_fn.txt`、`fn/01_switch_B_for_fn.txt`、`preflight/00/10/13/16/18_switch*.txt`、`perf/R*_install.txt` |
| F2 | Debian 13.8 | **PASS**：继承 A 首次真实 UI 安装的 rootfs，B 起会话提示符在；guest `cat /etc/debian_version` = `13.8` | PASS（13.8） | `B_f2_debian.png`、`A_f2_debian.png`、`preflight/02..05`、`preflight/11_B_launch.txt` |
| F3 | 真实 tty 身份 | **PASS**：`tty`/`ttyname(0)`=`/dev/pts/0`；`fstat(0)`=(90,1,8192,34816)==`stat_pts`，`identity_match=True`；`/dev/tty` O_RDWR ok(fd=3)；`stty size`=32 48；直挂 `T0_OK/T1_OK/T2_OK/T12_DONE` | PASS：`fstat(0)`=(19,3,8192,34816)==stat_pts，`identity_match=True`，`T0/T1/T2/T12_OK` | `B_b_tty.txt`、`A_a_tty.txt`、`B_f3_tt12.png`、`A_f3_tt12.png` |
| F4 | 主 pane 与 split | **PASS**：绿点 (307,249) 分屏→双 pane 各自提示符；黄点 (198,249) 收起恢复单 pane | PASS（同操作） | `B_f4_split.png`、`B_f4_split2.png`、`B_f4_collapsed.png`；`A_f4_*.png` |
| F5 | resize | **PASS**：`TIOCGWINSZ` 32×48(1200,2048) → 16×48(1200,1024) → 32×48 | PASS（逐项一致） | `B_b_ws_base/split/restored.txt`、`A_a_ws_base/split/restored.txt` |
| F6 | cwd | **PASS**：`pwd`=`/root`；`cd /workspace && pwd`=`/workspace` | PASS | `B_b_cwd.txt`、`A_a_cwd.txt` |
| F7 | IME 输入 | **PASS**：tap 聚焦→`input text id`→回车→`uid=0(root)`；`mInputShown=true` 且截屏见输入法/扩展键区 | PASS（同） | `B_f7_ime.png`、`A_f7_ime.png`、`B/A_f7_inputshown.txt` |
| **F8** | **剪贴板复制回环（v2 修正判据）** | **PASS（两路径，见 §2.1）** | **PASS（两路径）** | 见 §2.1 |
| F9 | Home 返回/会话重开 | **PASS**：Home→重新 `am start`→终端会话恢复提示符在 | PASS | `B_f9_home.png`、`B_f9_reopen.png`；`A_f9_*.png` |
| F10 | 退出/重开 | **PASS**：`exit`→会话结束→force-stop 重开→新会话提示符 | PASS | `B_f10_exit.png`、`B_f10_newsession.png`；`A_f10_*.png` |
| F11 | 强停重开+后台清理 | **PASS**：`sleep 300 &` PID 27829 → force-stop → 重开 → `/proc/27829` 不存在（`old_proc_alive=no`） | PASS（PID 24523→`no`） | `B_b_bg_pid/bgcheck.txt`、`A_a_bg_pid/bgcheck.txt` |
| F12 | Ctrl-C/EOF/退出码/作业控制 | **PASS**：`code=42`、`wait_rc=143`、`sleep 60`+^C 回提示符、`cat >/dev/null`+Ctrl-D 后 `AFTER_EOF` 输出 | PASS（同） | `B_b_codes.txt`、`B_f12_sigint/after_eof.png`；`A_a_codes.txt`、`A_f12_*.png` |
| F13 | 全屏 TUI | **PASS**：`less /etc/os-release` 全屏、`q` 退出；curses 画框 `E4AB CURSES OK 32x48`、`curses_rc=0` | PASS（curses_rc=0） | `B_f13_less/quit/curses.png`、`B_b_curses_rc.txt`；`A_f13_*.png`、`A_a_curses_rc.txt` |
| F14 | 大输出完整性/背压 | **PASS**：100000 行，SHA-256 `b2bc7d3f8b652d2ec96865b68ad8f80e22cca174abe1aed7889e242a747d590f` 与宿主 `seq 1 100000` 一致；`AFTER_BIG` 正常 | PASS（同哈希） | `B_b_bigout.txt`、`B_f14_responsive.png`；`A_a_bigout.txt`、`A_f14_responsive.png` |
| F15 | 无回退/进程面 | **PASS**：设备 `ps -A` 见 app 27876→子进程 `libzd_sv_launch.so` 27955，无 proot、无 `/system/bin/sh` 会话主体；guest `/proc/self/maps` 4 段全为 APK 内 `libzd_sv_launch.so`、无 `libzd_sv.so`/C oracle | PASS（A 可见 `libzd_proot.so` 链：app 24565→proot 24672→24686） | `B_b_ps.txt`、`A_a_ps.txt`、`preflight/12_B_runtime.txt`、`17_B_after_A_ps.txt`、`fn/B_preflight_B_after_A.png` |

**LIMITED（B 预期内，不计 PASS/FAIL）**：L1 `top`/procps（guest `/proc` 宿主 passthrough，F11 guest `ps` 报 `mount -t proc proc /proc`）；L2 `/dev/pts` 遍历 EACCES；L3 `realpath /sdcard`；L4 `id` 补充组为宿主补充组；L5 `uname` 显示宿主内核；L6 真实 agent CLI 无 → NOT_RUN。

### 2.1 F8 剪贴板复制回环 —— 两臂两路径实测

坐标按当前截屏确认并记入 `fn/actions.log`。A：输出行 (250,710)、复制 (477,464)、粘贴 (656,464)、标题栏复制 (1176,207)；B：输出行 (250,454)、复制 (476,467)、粘贴 (656,467)、标题栏复制 (1176,207)。

| 路径 | A（`41b5ceb8…`） | B（`25ed7c09…`） |
|---|---|---|
| ① 选区条复制→粘贴 | 长按 (250,710) → 点复制 (477,464)：Toast **「已复制 13 个字符」**（`A_f8_a_copy_toast.png`）、logcat `setPrimaryClip callingPackage=com.example.zhengdao.term`（`A_f8_logcat.txt`）；输入 `echo ` → 长按 → 点粘贴 (656,464)：Toast **「已粘贴 13 个字符」**（`A_f8_a_paste_toast.png`）、`getPrimaryClip`；回车后命令行 `echo CLIP_F8_CHECK` 并**第二次输出 `CLIP_F8_CHECK`**（`A_f8_a_result.png`） → **PASS** | 长按 (250,454) → 点复制 (476,467)：Toast **「已复制 13 个字符」**（`B_f8_b_copy_toast.png`）、logcat `setPrimaryClip`（`B_f8_logcat.txt`）；输入 `echo ` → 长按 → 点粘贴 (656,467)：Toast **「已粘贴 13 个字符」**（`B_f8_b_paste_toast.png`）、`getPrimaryClip`；回车后**第二次输出 `CLIP_F8_CHECK`**（`B_f8_b_result.png`） → **PASS** |
| ② 标题栏复制整屏→选区条粘贴执行 | 点 (1176,207)：Toast **「已复制屏幕内容（201 字）」**（`A_f8_a_p2_copy.png`）、`setPrimaryClip`；长按 (250,710) → 粘贴 (656,464)：整屏文本进命令行、`getPrimaryClip`（`A_f8_a_p2_paste.png`、`A_f8_p2_logcat.txt`）；回车被 bash 执行（`A_f8_a_p2_result.png`） → **PASS** | 点 (1176,207)：Toast **「已复制屏幕内容（119 字）」**（`B_f8_b_p2_copy.png`）、`setPrimaryClip`（`B_f8_p2_logcat.txt`）；长按 (250,454) → 粘贴 (656,467)：整屏文本进命令行、`getPrimaryClip`；回车被 bash 执行（`B_f8_b_p2_result.png`） → **PASS** |

Ctrl+V 按预注册不作 must-pass；两臂 logcat 包名相同（v4 协议），以截屏时间戳与当臂安装身份区分。

## 3. 性能（冻结 v2 检测口径，不改阈值/ROI/检测器）

方法：`scripts/e4v4_perf.py`（`e4v2_perf.py` 仅改 B 包名，AMENDMENT-1）逐样本：切换/校验该臂 → 等待 8.0s → 冻结流程 HOME → force-stop → 3s 冷置 → 15s 录屏 → 2s 预热 → `am start -W; sleep 1.0; input tap 656 1563` → 4.5s 采 meminfo/env；`scripts/e4v2_detect.py`（与 v2 同 blob `aa0454d7…ad8bf`）30fps 抽帧，`E2E_s=(prompt_first−app_ready)/30`。预注册顺序 AB/BA/AB/BA/AB；**实际执行顺序五轮均为 A→B（未按预注册，见文首更正声明与 §4 更正）**；每样本安装/校验记录 `perf/R*_install.txt`。

> **更正标注：下表「轮（顺序）」列中 R2/R4 原标「（BA）」为误标——实际五轮均 A 先 B 后。表内数值为冻结脚本对当日 10 个原始 MP4 的确定性输出，保留原样，但顺序列以本标注为准。**

| 轮（顺序） | 帧号 A: ready→prompt | A E2E(s) | 帧号 B: ready→prompt | B E2E(s) | 配对差 d=B−A(s) | A/B TotalTime(ms) | A/B PSS(KB) |
|---|---|---|---|---|---|---|---|
| R1（AB） | 69→109 | 1.3333 | 70→100 | 1.0000 | −0.3333 | 223 / 188 | 113,139 / 111,459 |
| R2（BA，**误标；实际 A→B**） | 71→107 | 1.2000 | 72→102 | 1.0000 | −0.2000 | 197 / 229 | 113,388 / 111,499 |
| R3（AB） | 71→108 | 1.2333 | 71→101 | 1.0000 | −0.2333 | 183 / 215 | 113,299 / 111,563 |
| R4（BA，**误标；实际 A→B**） | 68→106 | 1.2667 | 71→101 | 1.0000 | −0.2667 | 189 / 209 | 112,883 / 111,241 |
| R5（AB） | 70→108 | 1.2667 | 72→101 | 0.9667 | −0.3000 | 206 / 218 | 112,804 / 111,429 |
| **中位** | — | **1.2667** | — | **1.0000** | **−0.2667** | **197 / 215** | **113,139 / 111,459** |

- 样本量 10/10，无排除、无补跑；每样本 `am start` 均为 `Status: ok / LaunchState: COLD`；10 个 MP4 全部可解码；每样本 `*_install.txt` 的 `base.apk` SHA 与当臂一致（A `41b5ceb8…` / B `25ed7c09…`）。
- 通过线：`median(d) ≤ max(10%×median(A), 0.300s)` = max(0.1267, 0.3000) = **0.3000s**；实测 **−0.2667s ≤ 0.3000s → 性能线 PASS**。
- 次要指标（不参与判定）：TotalTime 中位 A 197ms / B 215ms；PSS 中位 A 113,139 KB / B 111,459 KB。
- 环境常量：10/10 AC 100%、亮度 21（mode 1）、WiFi enabled、焦点均 `com.example.zhengdao.term/com.example.zhengdao.ComposeTerminalActivity`；电池温度 28.0–29.0°C。轮内间隔 ≥15s、轮间冷却 ≥45s（`perf/R*_env.txt` 完成时刻：R1 21:49:37、R2 21:51:41、R3 21:53:46、R4 21:55:50、R5 21:57:55）。
- **AMENDMENT-2 描述性敏感性（不参与判定）**：B 提示符含 salmon 段使冻结检测器在滑入动画中命中（`prompt_first` 100/102/101/101/101）；若取动画结束帧（`dark≥0.50 且 settled≥0.90 且 salmon≥300 且 wbelow≤100`）为 107/109/108/108/109，B E2E 均为 1.2333s，配对差中位约 −0.0334s，同样 ≤ 0.3000s（`perf/sensitivity_settled.json`）。
- 原始输出：`perf/detection_results.json`、`perf/stats.json`、`perf/keyframes/`（20 张关键帧；R1_A f069 主界面、f109 `root@zhengdao:~#`；R1_B f100 为滑入中提示符帧）。

## 4. 排除与偏差（**更正：原文标题“全部登记，无静默改协议”失实**）

> **更正（2027-01-01 复审后）：原文称“全部登记，无静默改协议”，但预注册 §3 要求的 R2=BA/R4=BA 实际未执行（五轮均 A→B），且该偏差未被登记而是以 `order=BA` 标签与报告文字误报为已执行（阻断 B1）。以下原文条目仅保留为当时记录；除此之外，技术性排除 0、补跑 0 与其余条目（AMENDMENT-1/2、guest 路径、F8 坐标、浮窗 frame 缺口、A 同源重建）经复审核对属实。**

- **技术性排除：0 次；补跑：0 次**；性能慢未删样。
- **未登记协议偏差（阻断 B1）**：预注册写明 R1=AB, R2=BA, R3=AB, R4=BA, R5=AB；实际 R1–R5 全部 A 先 B 后；`R2_env.txt`/`R4_env.txt` 写 `order=BA` 但为标签、未控制执行。原始安装/采样时间戳见文首更正声明。
- AMENDMENT-1（采样前）：v2 驱动 B 写死 `.vseatqa`，v4 同包改为 `e4v4_perf.py`/`e4v4_fn.py`（仅包名/证据目录差异）；预飞 pilotB 首次因此 `am start` 不存在而无效，已登记在 `preflight/pilot/`。
- AMENDMENT-2（采样前）：rootfs 由 A 初始化导致 B 提示符为 salmon `root@localhost` + 白 `~#`，冻结检测器在滑入动画中命中；检测器不变，正式判定按冻结输出，另给敏感性描述（§3）。
- guest 脚本硬编码 `/workspace/e4abv2/out` 与 `t13py.py` 路径：v4 将同一批冻结 guest 脚本镜像到设备 `e4abv2/scripts`（脚本内容零改动），A 首次 `curses_rc=2` 系 `t13py.py` 未镜像，镜像后重跑 A `curses_rc=0`（`A_a_curses_rc.txt`）。
- F8 两臂坐标按当前截屏重取（A 目标行 y=710，B y=454），首轮即得 13 字符与整屏证据。
- 浮窗 `com.phoenix.read` 未修改系统设置；截屏/录屏可见其存在，**未逐样本落盘 frame 坐标（登记证据缺口）**，不影响检测 ROI 判定（冻结检测仍 10/10 有效）。
- 预注册与 A 臂来源：旧 A 0.2.7 release APK 无归档，按任务允许的「同源 main 重建」路径由 `main a7e9929` 以既有 release key 重建（同包/同版本/同签名），重建产物只读复用。

## 5. 结论边界

1. 本结论仅覆盖：本 E4 v4 冻结的 production release 候选 B（`12,001,051 B / 25ed7c09…ef8fe`）、A（`11,802,181 B / 41b5ceb8…37d8`）、rootfs 归档 `da37be1d…41db`、设备 PGT-AN10/Android 17/SN AD3J023824001723、2027-01-01 同日样本；30fps 量化 33ms。
2. **【更正】E4 v4 判定为 FAIL（阻断 B1），原 DONE 作废**；即便后续重审通过，E4 达到标准也不等于生产准入、合并 main、正式切默认、发版，还需用户明确批准。E4 v1/v2/v3 结论不改判；M6c 生产候选与本轮重建 A 均未被本单修改。
3. 未做：真实 agent CLI（L6）、多设备/多日/多 rootfs/其他 Android 版本、E4 之外的新指标。

## 6. 文件清单、清理

- 证据目录 `docs/e4-ab-v4-20270101/`：**260 个证据文件 + `MANIFEST.sha256` 共 261 文件**（约 139 MB）；`MANIFEST.sha256` SHA-256 `5c47a149f2e4a4aa5307b4ae8beea4a2b36a5134347d944638d915f9774dd037`；子目录 `preflight/` 51、`fn/` 103、`perf/` 88、`scripts/` 18（冻结宿主 6 + v4 适配 2 + guest 10）。`fn/actions.log` 按 E4 规范 `git add -f` 入库。
- 清理（`preflight/90_cleanup.txt`）：`adb uninstall com.example.zhengdao.term` Success；`/sdcard/Download/证道/e4abv2`、`e4abv4` 与 `/sdcard/wt_dump.xml`、`/sdcard/e4v2_*.mp4` 删除；rootfs 原件完整；`ps -A` 无 zhengdao/proot/libzd_sv 残留；device-lock 已释放（release 按其默认行为 `pm clear com.example.zhengdao`，APK 保留）。
- 分支 `feat/zd-vseat-e4-ab-v4-20270101`，报告/预注册/修正案/脚本/证据同分支提交，worktree clean；未 push/merge/tag/冻结/发版。

## 7. 更正记录（2027-01-01 复审后）

- 触发：独立复审 `review/zd-vseat-e4-ab-v4-20270101 @ 26bc6cb7a2e5d537e2d1ea1e989635eab3344832`，`docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md`，候选级 FAIL（阻断 B1）+ 非阻断 N1–N5。
- 本提交仅改 `docs/ZD-VSEAT-E4-AB-V4-20270101.md`：首行 `DONE` → `FAIL（独立复审阻断 B1：性能执行顺序违反预注册；功能/数值子项不抵消）`；文首追加更正声明（B1 事实、五轮实际 A→B 时间戳表、根因、作废范围、复审非阻断项、不改原证据与原始报告 blob 指纹）；§0 结果一句话标注作废；§3 方法句更正实际顺序，表前加误标警示并逐行标注 R2/R4 误标；§4 标题与首条更正“全部登记，无静默改协议”失实并补未登记偏差条目；§5 第 2 条更正。
- 未改：`docs/ZD-VSEAT-E4-AB-V4-PREREG-20270101.md`、两份 AMENDMENT、`docs/e4-ab-v4-20270101/` 下全部证据与脚本、`MANIFEST.sha256`（SHA-256 `5c47a149…dd037`，260 条）、分支历史（未 amend/rebase/force-push）。原始报告 blob（`02c3ea0a`）SHA-256 `76f38d2f94f8146f6cfb39cddbb9e07b79502a738b07e06e13c1da3c127ef0ca`、17,440 B / 108 行，可由 `git show 02c3ea0a:docs/ZD-VSEAT-E4-AB-V4-20270101.md` 复核。
- 结论不变项：E4 v4 候选级 FAIL；E4 v1/v2/v3 结论不改判；本更正不构成任何生产准入、合并、切默认或发版授权。
