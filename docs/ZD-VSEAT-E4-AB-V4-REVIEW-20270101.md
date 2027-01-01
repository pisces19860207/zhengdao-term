候选级 FAIL（复审阻断 1；未登记的预注册性能顺序偏差与报告失实）

# 证道终端虚席 E4 A/B v4 作者外独立复审报告（2027-01-01）

- 复审角色：作者外独立只读复审（只读审查与确定性重算；未重跑/未重采样 E4，未改被审预注册、修正案、候选、脚本、阈值、作者证据或设备状态）。
- 被审对象：分支 `feat/zd-vseat-e4-ab-v4-20270101 @ 02c3ea0a6b2ea0f8ebc93add809e11d9d0c09f8a`，工作树 `wt-zd-vseat-e4-ab-v4`（复核时 HEAD 正确、worktree clean）；提交链为 `b489544287c55aa78daccddf2dce18f907760a9d`（M6c）→ `2b61dd241525d55cc7a1d2e92d2da1df267922db`（预注册）→ `07171b5b7f021459597e02f77ab4ee5ef37b0c34`（AMENDMENT-1）→ `2f8489fde5e4bec97238d1696c49abbb75bc05a5`（AMENDMENT-2）→ `02c3ea0a6b2ea0f8ebc93add809e11d9d0c09f8a`（报告）。
- 审阅落点：分支 `review/zd-vseat-e4-ab-v4-20270101`，工作树 `wt-zd-vseat-e4-ab-v4-review`，仅新增本文件；未改被审树，未 push/merge/tag。
- 复审时间基准：2027-01-01（UTC+8）。

## 0. 结论摘要

按预注册逐项核验后，**功能线 B 侧 F1–F15 全 PASS（LIMITED L1–L6 不计）**，**F8 两臂两路径 PASS**，**冻结检测器主指标数值重算 PASS**，**AMENDMENT-2 早期命中登记属实且敏感性口径亦 PASS**，**A 同源重建候选身份可核验**，**MANIFEST 260/260 与设备清理可独立核到**。但发现 **1 项阻断**：

- **阻断 B1（未登记的预注册性能顺序偏差 + 报告失实）**：预注册 `docs/ZD-VSEAT-E4-AB-V4-PREREG-20270101.md:78` 写死顺序 **R1=AB, R2=BA, R3=AB, R4=BA, R5=AB**；报告 §3 `docs/ZD-VSEAT-E4-AB-V4-20270101.md:70,75,77` 声称 R2/R4 为 BA，`perf/R2_env.txt:1`、`perf/R4_env.txt:1` 也写 `order=BA`。但原始切换/安装与采样时间戳证明 **R1–R5 五轮实际全部为 A 先 B 后（A→B）**：R2_A 切换 21:50:22.696、R2_A `t_home` 21:50:34.342、完成 21:50:54.087，R2_B 切换 21:51:09.749、R2_B `t_home` 21:51:21.439、完成 21:51:41.146；R4_A 切换 21:54:31.192、完成 21:55:02.611，R4_B 切换 21:55:18.234、完成 21:55:49.731（均见各 `perf/R*_install.txt` 与 `perf/R*_sample.json`）。报告 §4 line 88/90 却称“全部登记，无静默改协议”“技术性排除 0、补跑 0”，未登记该协议偏差。该偏差使臂别与轮内位置完全混杂（B 永远第二位），破坏预注册 AB/BA 平衡设计，不能以“统计数值仍过线”替代协议成立；报告首行 `DONE` 不成立。

因此本复审总体判定为 **候选级 FAIL（阻断 1；非功能 FAIL、非数值未达，属预注册协议/报告完整性阻断）**。5 项非阻断项见 §2。

## 1. 逐项核验（A1–E12）

### A. 预注册/修正案/候选冻结

**A1 预注册祖先、时间线、文件指纹与采样后零改动 — PASS**

- `git merge-base --is-ancestor 2b61dd24 02c3ea0a` 成立；`b489544` 为 v4 分支起点（M6c），`f85cfd2` 属 phase6，不适用本单范围。
- 提交时间（`git show -s --format=%cI`）：预注册 `2b61dd2` = `2027-01-01T21:23:53+08:00`；AMENDMENT-1 `07171b5` = `21:32:43+08:00`；AMENDMENT-2 `2f8489f` = `21:35:54+08:00`；报告 `02c3ea0` = `22:06:01+08:00`。首个正式功能动作 `fn/actions.log:17` = `2027-01-01 21:36:13.247`，晚于 AMENDMENT-2；预飞 `preflight/00_switch_A.txt` 安装 21:24:15.837、`preflight/90_cleanup.txt` 清理 22:04:51，均不早于预注册。
- 文件指纹（现场字节哈希）：预注册 16,019 B / 97 行 / `386561fa440957a1f67aa5f9cd41d6f3647bbbc9aae45564dd842f5ff151eeec`；AMENDMENT-1 2,110 B / 15 行 / `e72b86b4cec62959deac9e30e1840b24a1d4b22e97b919b4208585a946da5464`；AMENDMENT-2 1,799 B / 14 行 / `cf7cb51dcd943007b0d8655226625ae4c72dd7490a140d78adf70e7bf471dcec`；报告 17,440 B / 108 行，首行 `DONE`。与报告 §0 line 10–11 一致。
- 提交内容：`git diff --name-status 2b61dd2..07171b5` 仅新增 AMENDMENT-1 与 `scripts/e4v4_fn.py`、`scripts/e4v4_perf.py`；`07171b5..2f8489f` 仅新增 AMENDMENT-2；`2f8489f..02c3ea0` 仅新增报告、`MANIFEST.sha256` 与证据文件。`git diff --name-only 2f8489f..02c3ea0 -- docs/e4-ab-v4-20270101/scripts docs/ZD-VSEAT-E4-AB-V4-PREREG-20270101.md docs/ZD-VSEAT-E4-AB-V4-PREREG-AMENDMENT1-20270101.md docs/ZD-VSEAT-E4-AB-V4-PREREG-AMENDMENT2-20270101.md` 为空，确认**首次正式样本后预注册/修正案/脚本零改动**。
- 修正案范围：AMENDMENT-1 未改预注册/检测器/阈值/ROI/时序，仅同包 B 组件/设备目录适配；AMENDMENT-2 仅在采样前登记早期命中与描述性敏感性，不改检测器/阈值/ROI/判定。`b489544..02c3ea0` 共 265 个变更文件，**均在 `docs/` 下，无源码/APK/默认/版本改动**。

**A2 候选 APK、签名、A 同源重建、冻结脚本 — PASS**

- A：`wt-zd-vseat-e4-ab-v4-armA/app/build/outputs/apk/release/app-release.apk`，11,802,181 B / `41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8`（mtime 21:23:12，早于预注册提交 21:23:53；预注册已冻结该哈希，属候选先行构建，不是采样后改动）；构建树 HEAD `a7e99299a6f271711e0e21faa8defad78c5cf2ec`（= 仓库 `main`），detached、worktree clean；`aapt2 dump badging` 包名 `com.example.zhengdao.term` / versionCode 28 / versionName 0.2.7；zip 82 entries，含 `libzd_jni.so` 13,934,368 / `66714b1e32d404a1401caac5169f44c7da48d0779c3b12fc6033b0e501bd69d3`、`libzd_proot.so` 785,960 / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`，无 `libzd_sv_launch.so`/`libzd_sv.so`。
- B：`wt-zd-vseat-rustify-cutover/app/build/outputs/apk/release/app-release.apk`，12,001,051 B / `25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe`；构建树 HEAD `b489544`、clean；包名/版本同 A；zip 83 entries，含 `libzd_sv_launch.so` 196,648 / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`、`libzd_jni.so` 14,225,448 / `5d03c795723627940ba69dda7eae4cfe55d3960a55f2a6ef0c8a26bbf06a84da`、`libzd_proot.so` 785,960 / `c6571196…6a4`，无 `libzd_sv.so`；`terminal-core/build.gradle.kts:60-64` release `VSEAT_PROD=true`，无 `.vseatqa` 字符串。
- 签名：`apksigner verify --verbose --print-certs` 两 APK 均仅 v2 scheme true，DN `CN=Zhengdao, O=Zhengdao, C=CN`，证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`，RSA 4096；`zipalign -c -P 16 4` 两 APK rc=0。A 从 `main a7e9929` 同源重建属实；旧归档不存在属否定性事实，但源码树/构建产物/签名/哈希一致。
- 冻结脚本：对 `docs/e4-ab-v4-20270101/scripts/` 的 6 个宿主 v2 脚本 + 10 个 guest 脚本与 E4 v2（`docs/e4-ab-v2-20261231/scripts/`）逐一 `git hash-object` 比较，**16/16 blob 相同**；`e4v4_perf.py` 与 `e4v2_perf.py` 逐行 diff 仅 `COMP["B"]`、`PKG["B"]` 两行（lines 25/29）；`e4v4_fn.py` 与 `e4v2_fn.py` 仅注释目录示例、`HOSTDIR` `e4abv2→e4abv4` 与 `PKG["B"]`（lines 13-14/23/25），符合 AMENDMENT-1。预注册所列 `e4v2_*` SHA-256 前缀现场复算全部一致。

### B. A/B 同包交替安装与数据保留

**B3 同包不能并装前提、交替 `install -r`、身份、`firstInstallTime`、数据/rootfs 保留 — PASS（带 N1 注记）**

- 两 APK 同 `applicationId` / 28 / 0.2.7 / 同证书，Android 同槽不能并装的前提成立；F1 按 v4 预注册 §1 line 28–30 定义为同一安装槽 `install -r` 交替覆盖，不是 v3 的并装。
- 对 `preflight/00_switch_A.txt`、`10_switch_A_to_B.txt`、`13_switch_B_to_A.txt`、`16_switch_A_to_B2.txt`、`18_switch_B_to_A2.txt`、`fn/00_switch_A_for_fn.txt`、`fn/01_switch_B_for_fn.txt` 及 `perf/R1_A..R5_B_install.txt` 共 17 份安装记录程序化核对：全部含 `Performing Streamed Install / Success`；安装后 `pm path` 的 base.apk SHA 均精确等于目标臂（A `41b5ceb8…` / B `25ed7c09…`）；`firstInstallTime` 全部为 `2027-01-01 21:24:17`（仅 `lastUpdateTime` 更新）。
- rootfs 首装由 A 真实 UI 完成：`preflight/00_switch_A.txt` 21:24:15.837；截屏 `preflight/02_A_first.png`（0.2.7 首次授权/安装界面）、`03_A_perm.png`、`04_A_after_click.png`（“使用本地缓存包（192 MB，不联网下载）— 正在校验并解压”）、`05_A_terminal.png`（“安装完成！安装包已保留在缓存”+ `root@zhengdao:~#`，mtime 21:25:04），均早于首次切 B（21:25:23）。
- 数据/rootfs 保留：实际可核链为 **A 写 → B 读 → 切回 A 读**：`fn/actions.log:10-11` 21:27:27 A 执行 `persist_write.sh`，`A_preflight_A_write.png` 显示 `WROTE ... PERSIST_MARKER_v4 13.8 1798810047`；切 B 后 `actions.log:13-14` 21:28:03 读回同内容且 `DEBIAN=13.8`、`MAPS_LIBZDSV=4`（`fn/B_preflight_B_after_A.png`）；切回 A 后 `actions.log:15-16` 21:28:32 读回同内容且 `DEBIAN=13.8`、`MAPS_LIBZDSV=0`（`fn/A_preflight_A_after_B2.png`）。正式功能两臂 `A_f2_debian.png`/`B_f2_debian.png` 均为 13.8。
- **N1 注记**：`actions.log:6-9` 中 B 侧 21:26:26 的 `persist_write.sh` 实际停在 Settings 界面（`fn/B_preflight_B_write.png` 为设置页，不是终端），21:26:48 A 首次检查显示 marker 不存在（`fn/A_preflight_A_after_B.png`），因此“B 写→A 读”未发生/未验证；已验证的是 A 文件跨 A→B→A 保留。预注册 F1 line 44 只要求切换后 rootfs/数据保留与 Debian 13.x 可用，故 F1 仍满足；但若后续要声称“两臂各写一次双向写读”，需补证。另预注册 line 28 要求每次切换记录 `.zhengdao-rootfs-ok` 存在性，全部 switch 文本均无该字段（rootfs 保留由上述截屏/guest 读取间接证明）。

**B4 性能样本身份、`am start`、MP4、排除/补跑 — PASS（顺序问题另见 E9/B1）**

- 10 份 `perf/R*_install.txt` 的当臂身份全部匹配（A/B 哈希如上，`firstInstallTime` 21:24:17，全部 Success）；`R*_amstart.txt` 10/10 为 `Status: ok`、`LaunchState: COLD`、`am_start_rc=0`；TotalTime 逐样本 223/188、197/229、183/215、189/209、206/218 ms，与报告表一致。
- 10/10 MP4 在云主机临时副本以 `ffprobe`/`ffmpeg -v error -i f -f null -` 完整解码，**全部 rc=0**（stderr 仅有 null muxer 的重复 DTS 提示，非解码错误）；10 个 MP4 SHA-256 与各 `*_sample.json` 的 `mp4_sha256` 一致。
- 样本时间/环境：10/10 AC powered、亮度 21（mode 1）、WiFi enabled、电池温度 28–29°C、焦点 `com.example.zhengdao.term/com.example.zhengdao.ComposeTerminalActivity`；轮内 A 完成→B 起始 27.2–27.5s，轮内 amstart 间隔 47.0–47.3s；轮间冷却 63.6–64.1s，均满足 ≥15s/≥45s。11 份样本安装前切臂日志与采样间隔约 11.6–12.1s（满足 8.0s 固定等待）。`stats` 输入仅 10 个正式样本，预飞 pilot 未计入；0 排除、0 补跑有原始文件支持。

### C. 功能 F1–F15/F8/F15

**C5 B 侧 F1–F15 全 PASS（LIMITED L1–L6 不计）— PASS**

- F1 PASS（身份/切换/数据保留见 B3）；F2 PASS：`fn/B_f2_debian.png` 实测 `cat /etc/debian_version`=`13.8`，A 同为 13.8；F3 PASS：`fn/B_b_tty.txt` `ttyname(0)=/dev/pts/0`、`fstat(0)=(90,1,8192,34816)==stat_pts`、`identity_match=True`、`/dev/tty` O_RDWR fd=3、`stty size=32 48`，`fn/B_f3_tt12.png` 显示 `T0_OK/T1_OK/T2_OK/T12_DONE`，A `(19,3,8192,34816)` 同样 PASS；F4 PASS：`fn/B_f4_split.png`/`B_f4_split2.png` 双 pane 提示符、`B_f4_collapsed.png` 恢复单 pane；F5 PASS：`fn/B_b_ws_base/split/restored.txt` = 32×48(1200,2048) → 16×48(1200,1024) → 32×48，A 相同；F6 PASS：`B_b_cwd.txt` `/root` → `/workspace`；F7 PASS：`B_f7_ime.png` 见输入法，`B_f7_inputshown.txt` `mInputShown=true`，`id`→`uid=0(root)`；F9 PASS：`B_f9_home.png`/`B_f9_reopen.png` 重开回到提示符；F10 PASS：`B_f10_exit.png` 会话结束、`B_f10_newsession.png` 新会话提示符；F11 PASS：`B_b_bg_pid.txt`=27829，`B_b_bgcheck.txt` `old_proc_alive=no`（guest `ps` 的 L1 报错计入 LIMITED），A PID 24523 `old_proc_alive=no`；F12 PASS：`B_b_codes.txt` `code=42`、`wait_rc=143`，`B_f12_sigint.png` 回提示符、`B_f12_after_eof.png` 见 `AFTER_EOF`，A 同；F13 PASS：`B_f13_less.png`/`B_f13_less_quit.png` 全屏 `less` 与 `q` 干净退出，`B_f13_curses.png` 画框 `E4AB CURSES OK 32x48`、`B_b_curses_rc.txt`=0，A 同；F14 PASS：`B_b_bigout.txt` 588,895 B / 100,000 行 / SHA-256 `b2bc7d3f8b652d2ec96865b68ad8f80e22cca174abe1aed7889e242a747d590f`，与宿主 `seq 1 100000` 及 A 输出一致（文件逐字节相同）；F15 PASS：`B_b_ps.txt` app 27876→子进程 `libzd_sv_launch.so` 27955，无 proot/系统 shell 会话主体；`A_a_ps.txt` app 24565→`libzd_proot.so` 24672→24686；B 包内仅有 `libzd_sv_launch.so`、无 `libzd_sv.so`（A2），`fn/B_preflight_B_after_A.png` 显示 `MAPS_LIBZDSV=4` 且 `MAPS_LIBZDSV_LAUNCH=4`（N4 证据粒度见 §2）。
- LIMITED L1–L6 按预注册不计 PASS/FAIL：L1 B guest `ps` 报 `mount -t proc proc /proc`/A `Unable to get system boot time`；L2–L5 与预注册一致；L6 真实 agent CLI NOT_RUN。

**C6 F8 两臂两路径独立目视/原始 logcat — PASS**

- 路径①（选区条复制→粘贴）：A `fn/A_f8_a_copy_toast.png` Toast「已复制 13 个字符」、`A_f8_a_paste_toast.png`「正在粘贴 13 个字符…」、`A_f8_a_result.png` 第二次输出 `CLIP_F8_CHECK`；`fn/A_f8_logcat.txt` 21:40:10.677 `setPrimaryClip` / 21:40:18.443 `getPrimaryClip`，`callingPackage=com.example.zhengdao.term`。B `B_f8_b_copy_toast.png`/`B_f8_b_paste_toast.png`/`B_f8_b_result.png` 同样 13 字符与第二次输出；`B_f8_logcat.txt` 21:45:12.749 set / 21:45:20.510 get。两臂均 PASS。
- 路径②（标题栏复制整屏→选区条粘贴执行）：A `A_f8_a_p2_copy.png` Toast「已复制屏幕内容（201 字）」、`A_f8_a_p2_paste.png`「正在粘贴 201 个字符…」、`A_f8_a_p2_result.png` 整屏文本进命令行、回车后被 bash 执行（可见 `bash: ... command not found`）；`A_f8_p2_logcat.txt` 21:40:26.850 set / 21:40:33.327 get。B `B_f8_b_p2_copy.png`「已复制屏幕内容（119 字）」、`B_f8_b_p2_paste.png`「正在粘贴 119 个字符…」、`B_f8_b_p2_result.png` 整屏回车执行；`B_f8_p2_logcat.txt` 21:45:28.999 set / 21:45:35.322 get。两臂均 PASS。
- 坐标按当前截屏确认并写入 `fn/actions.log`（A 输出行 250,710 / 复制 477,464 / 粘贴 656,464 / 标题栏复制 1176,207；B 250,454 / 476,467 / 656,467 / 1176,207）；Ctrl+V 按预注册不作 must-pass。两臂 logcat 包名相同，以截屏时钟与当臂切换身份/时间戳区分。

### D. 性能重算与 AMENDMENT-2 早期命中

**D7 冻结 `e4v2_stats.py` 重算主指标/阈值/检测器冻结 — PASS（数值与脚本；顺序协议问题见 E9）**

- 将 `docs/e4-ab-v4-20270101/perf/` 复制到临时目录（不覆盖作者证据），运行 `python scripts/e4v2_stats.py <temp>`：临时 `stats.json` 与提交件哈希完全相同（`stats.json` 现场 SHA-256 `5532f3471f802ba1af595dcc615b886d4b7dc8838420311e393c6f58fb7f3d3d`）；A/B E2E 中位 **1.2667 / 1.0000 s**，逐轮 d=**[-0.3333, -0.2000, -0.2333, -0.2667, -0.3000]**，中位差 **−0.2667 s**，阈值 `max(10%×1.2667, 0.3000)=0.3000 s`，`perf_pass=true`；TotalTime 中位 197/215 ms、PSS 中位 113,139/111,459 KB，均与提交 `stats.json`/报告表一致。
- 冻结性：`e4v2_stats.py`/`e4v2_detect.py`/`e4v2_detect_all.py`/`e4v2_dump_keys.py` 与 v2 blob 相同，`2f8489f..02c3ea0` 脚本零改动；阈值公式见 `e4v2_stats.py` `max(0.10*medA, 0.300)`，ROI/判定条件见 `e4v2_detect.py`（30fps、`prompt_first` 判据），未被事后改动。冻结检测器在云主机临时副本重跑 10 个 MP4 的 JSON 与提交 `detection_results.json` 语义完全一致（仅 CRLF/LF 行尾差异）。
- 注：D7 的数值 PASS 仅说明冻结公式代入这 10 个样本的结果；预注册要求的执行顺序未满足，见 E9/B1。

**D8 AMENDMENT-2 早期命中与敏感性 — PASS（按预注册判定并已登记偏差，不升阻断）**

- 目视与指标均确认冻结检测器在 B 终端滑入动画中提前命中：`perf/keyframes/R1_B_prompt_first_f100.jpg` 显示终端刚从右侧滑入、首页仍在左侧，提示符已在动画中出现；`R1_A_prompt_first_f109.jpg` 为完全稳定终端。独立逐帧复算 R1_B：f100（冻结 `prompt_first`）指标 `dark=0.6638, settled=1.0, salmon=2543, wtop=23657, wbelow=140643`（`wbelow` 远大于 100，动画未结束）；f107 满足敏感性阈值（`salmon≥300` 且 `wbelow≤100`），确认早期命中是动画中 salmon 段触发，而不是动画结束。
- 主判定只用冻结检测器原始输出：A prompt_first `[109,107,108,106,108]` → E2E `[1.3333,1.2000,1.2333,1.2667,1.2667]`；B 冻结 prompt_first `[100,102,101,101,101]` → E2E `[1.0000,1.0000,1.0000,1.0000,0.9667]`；`e4v2_stats.py` 仅读取 `perf/detection_results.json`，未把敏感性结果接入判定；报告 §3 line 82 主判定 d 中位 −0.2667s ≤0.3000s PASS，line 85 明确敏感性“不参与判定”。
- 敏感性独立复算（`preflight/sensitivity.py` 在临时副本重跑结果与提交 `sensitivity_settled.json` 完全相同）：B 动画结束帧 `wbelow≤100 & salmon≥300` = `[107,109,108,108,109]` → B E2E 均 `1.2333s`；与 A 冻结 E2E 配对差 `[-0.1000,+0.0333,0.0000,-0.0334,-0.0334]`，中位 **−0.0334s**（报告“约 −0.0334s”属实），同样 ≤0.3000s。两种口径均过线；AMENDMENT-2 在任何正式样本前提交（21:35:54 < 21:36:13），报告 §4 line 92 已登记该偏差；按用户口径不列阻断，但必须明确登记：**冻结主指标对 B 的真实动画结束存在约 0.2333s 的提前命中**，结论依赖该冻结口径。

### E. 证据/清单/清理/边界

**E9 MANIFEST、旧数据复用、§4 登记 — FAIL（阻断 B1；MANIFEST/复用本身 PASS）**

- MANIFEST：`MANIFEST.sha256` SHA-256 `5c47a149f2e4a4aa5307b4ae8beea4a2b36a5134347d944638d915f9774dd037`；逐行校验 260 个证据文件全部匹配、无缺失/额外文件；加 MANIFEST 共 261 文件、144,241,675 B；子目录 `preflight/` 51、`fn/` 103、`perf/` 88、`scripts/` 18，与报告 §6 line 106 计数一致。
- 新鲜度：将 v4 全部非脚本证据与 E4 v2/v3 证据目录做 SHA-256 交集，**无任何 `.mp4`/`.png`/`.jpg`/`.json` 重叠**；仅 17 个确定性文本/二进制输出（`A/B bigout.txt`、`tty.txt`、`ws_*`、`curses_rc.txt`、pilot detect.err）与旧版逐字节相同，属同一冻结脚本/同一 `seq`/相同 winsize 的确定性输出，不是旧截屏/旧录像/旧 stats 复用。18 个脚本中 16 个与 v2 同 blob 属预注册冻结要求，2 个适配脚本差异仅限 AMENDMENT-1 声明处；预飞 pilot 无正式统计接入。
- **阻断 B1（未登记协议顺序偏差与报告失实）**：预注册 line 78 要求 AB/BA/AB/BA/AB；`perf/R2_install`/`R2_*_sample.json`/`perf/R4_install`/`R4_*_sample.json` 证明 R2/R4 实际 A 先 B 后，R1/R3/R5 switch 日志也为 A 先 B 后（R1 21:48:18→21:49:05、R3 21:52:26→21:53:13、R5 21:56:35→21:57:22），即五轮全为 AB。报告 line 70 写“顺序 AB/BA/AB/BA/AB”、line 75/77 写“R2（BA）/R4（BA）”，`R2_env.txt`/`R4_env.txt` 也写 `order=BA` 且 `done` 分别是实际最后 B 样本结束的 21:51:41/21:55:50；报告 §4 line 88/90 仍称全部登记、无静默改协议。此偏差未在 AMENDMENT/§4 登记，且报告陈述与原始证据相反，构成复审阻断。
- 其他偏差登记核对：AMENDMENT-1/2、F8 坐标、浮窗未逐样本 frame（登记证据缺口）、A 同源重建均在报告 §4 line 91–96 登记；guest 路径 `e4abv2/out` 与 `t13py` 镜像已在 line 93 登记（N3），但 `actions.log:20-60` 中 A 首次 `e4abv4/out` 拉取 0 字节、F4/F5 重试过程未逐条写进 §4，属登记粒度不足非协议改判。

**E10 设备清理只读核对 — PASS（清理已独立核到；真机复跑 NOT_RUN）**

- 只读 `adb -s AD3J023824001723` 现场：`pm path com.example.zhengdao.term` 为空 rc=1（生产包已卸载）；`pm list packages | grep zhengdao` 仅见 `com.example.zhengdao.test` 与 `com.example.zhengdao`（shell user 100 提示不影响包列表），无 `vseatqa`/`com.example.zhengdao.term`；`ps -A | grep -Ei "zhengdao|libzd_sv|proot|libzd"` 为空；`/sdcard/Download/证道/e4abv2`、`e4abv4`、`/sdcard/wt_dump.xml`、`/sdcard/e4v2_*.mp4` 均不存在；rootfs `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 201,999,860 B / `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db` 完整；`device-lock.ps1 -Status` = `FREE (no lease at C:\Users\guoli\AndroidStudioProjects\.device-lease)`；与 `preflight/90_cleanup.txt` 22:04:51 一致。
- 真机功能/性能复核：**NOT_RUN**（按约束未重跑 E4、未安装/卸载/修改设备状态）；本复审的实机结论均基于作者原始素材与云主机/本地确定性离线重算，临时副本已清理。

**E11 作者 DONE 判定 — FAIL（DONE 不成立；B1）**

- 预注册判定规则：功能 B 全 PASS + 性能线 `median(d)≤max(10%×median(A),0.300s)` = DONE。独立核验：功能 B F1–F15（含 F8 两路径）确实 PASS；冻结 stats 数值确实 −0.2667s≤0.3000s PASS；10/10 有效、0 排除 0 补跑。但预注册协议包含 line 78 的顺序设计，实际五轮全 AB 且报告误写 BA、未登记；因此不能确认“达到预注册标准”，**报告首行 DONE 不被接受**。这不是先验采信问题，而是原始时间戳与报告的直接冲突。

**E12 结论范围与授权边界 — PASS（边界声明正确；本复审不授权 production cutover）**

- 报告 §5 line 100–101 限定仅覆盖 A `41b5ceb8…` / B `25ed7c09…`、rootfs `da37be1d…`、设备 PGT-AN10/Android 17/SN `AD3J023824001723`、2027-01-01 同日样本；明确 DONE ≠ 生产准入/合并 main/正式切默认/发版，E4 v1/v2/v3 不改判。本复审结论边界相同且更严格：即使后续作者修正报告并重审，本报告也不授权任何生产默认切换、合并、发布或 M6c 生产 cutover；这些仍需作者外复审通过后由用户明确批准。

## 2. 阻断项与非阻断项清单

**阻断项**

- **B1 — 未登记的预注册性能顺序偏差 + 报告失实（阻断）**。证据：预注册 `docs/ZD-VSEAT-E4-AB-V4-PREREG-20270101.md:78`；报告 `docs/ZD-VSEAT-E4-AB-V4-20270101.md:70,75,77,88,90`；原始日志 `perf/R1_A_install.txt`/`R1_B_install.txt`…`R5_*_install.txt`、`perf/R2_A_sample.json`/`R2_B_sample.json`、`perf/R4_A_sample.json`/`R4_B_sample.json`、`perf/R2_env.txt:1`、`perf/R4_env.txt:1`。影响：A/B 与轮内位置完全混杂，破坏预注册平衡顺序；报告 DONE 不能成立。按本轮只读复审约束不重采样、不改报告；需作者在新预注册（或用户明确裁决的后续轮次）中按冻结顺序重跑/补正并重新接受独立复审，不能以现有证据直接生产准入。

**非阻断项**

- **N1 — F1 的“双向写读”证据边界**：`actions.log:6-9` 与 `B_preflight_B_write.png`/`A_preflight_A_after_B.png` 表明 B 侧 21:26 的写入停在 Settings 页未执行，B 首次读取时 marker 不存在；实际已验证为 A 写 21:27:27 → B 读 21:28:03 → A 读 21:28:32（A→B→A 保留 + Debian 13.8 + maps 计数）。预注册 F1 只要求切换后 rootfs/数据保留，F1 仍 PASS；若需“B 写→A 读”证明需补测。另各 switch 文本未记录预注册 line 28 的 `.zhengdao-rootfs-ok` 存在性；由 B/A 读回与截屏证明 rootfs 实际保留。
- **N2 — F10/F11 force-stop 命令未落 `actions.log`**：`fn/actions.log:107-111,184-188` 无 `am force-stop` 行；`B/A_f10_newsession.png` 的干净新会话、`B_b_bgcheck.txt`/`A_a_bgcheck.txt` `old_proc_alive=no` 支持强停清理，但命令级追溯缺口与 v3 复审 N4 同类，非阻断。
- **N3 — guest 路径重试的登记粒度**：预注册 line 36 写 `/workspace/e4abv4/out`，冻结 guest 脚本实际硬编码 `/workspace/e4abv2/out`（`B_b_tty.txt` `fd1_link=/workspace/e4abv2/out/tty.txt`）；`actions.log:20-60` 可见 A 首次按 `e4abv4/out` 拉取全为 0 字节、F4 split2/F5 多次重试后才用 `e4abv2` 镜像成功。报告 §4 line 93 已登记硬编码与 `t13py` 镜像，但未逐条列出这些 0 字节/重试；最终证据为当日新产物且内容有效，属透明度/追溯性不足。
- **N4 — F15 guest maps 证据粒度**：`fn/B_preflight_B_after_A.png` 保存的是 `MAPS_LIBZDSV=4`、`MAPS_LIBZDSV_LAUNCH=4` 计数，未保存 4 行 `/proc/self/maps` 原始路径；`B_b_ps.txt` 进程链 app 27876→`libzd_sv_launch.so` 27955、包内仅 `libzd_sv_launch.so` 与无 `libzd_sv.so` 支持结论，不阻断，但“全部路径均指向 APK 内 launch.so”缺原始路径行。
- **N5 — 报告若干文字小误**：报告 line 63 将 paste Toast 写成“已粘贴 13 个字符”，原始截屏为“正在粘贴 13 个字符…”（预注册 line 64 判据正是“正在粘贴”，证据满足）；line 84 的 R3/R5 完成时刻 `21:53:46`/`21:57:55` 与 `R3_env.txt`/`R5_env.txt` 实际 `21:53:45`/`21:57:54` 差 1 秒；line 106 “约 139 MB”与 MANIFEST 261 文件实算 144,241,675 B（约 137.6 MiB）不一致。均不影响判据与证据有效性。

## 3. 复审方法与声明

- 只读检查被审树 `wt-zd-vseat-e4-ab-v4`、A 树 `wt-zd-vseat-e4-ab-v4-armA`、M6c 树 `wt-zd-vseat-rustify-cutover` 与 `main a7e9929`；未修改任何被审提交/候选/脚本/阈值/证据，未触碰生产默认、版本号、PINNED、E4 v1/v2/v3，未 push/merge/tag/发版。
- 确定性重算：Windows 临时副本运行冻结 `e4v2_stats.py`；云主机临时副本用 `ffprobe`/`ffmpeg` 解码 10 个 MP4、重跑冻结 `e4v2_detect_all.py`/`e4v2_detect.py` 与 `preflight/sensitivity.py` 并独立逐帧复算敏感性；全部临时目录已清理，未覆盖作者证据。
- 设备只读核对：`adb devices`/`pm path`/`pm list packages`/`ps -A`/`ls`/`stat`/`sha256sum` 与 `device-lock.ps1 -Status`；未执行任何 E4 重采样或设备状态写操作。
- 复审结论只覆盖上述冻结候选/设备/rootfs/2027-01-01 样本；**本复审为 FAIL，不构成生产准入、替代 proot/内核 PTY、合并 main、正式切默认为生产、发版或任何生产 cutover 授权**；E4 v1/v2/v3 结论未改判。
