候选级 PASS（证据链闭合；带非阻断注记；仅覆盖本预注册冻结候选，不授权生产 cutover）

# 证道终端虚席 E4 A/B v5 作者外独立复审报告（2027-01-01）

- 复审角色：作者外独立只读复审（只读审查 + 可确定性重算；未重跑/未重采样 E4，未改被审预注册、冻结脚本、阈值、候选 APK、证据、默认/版本/PINNED，未碰 E4 v1/v2/v3/v4 原始证据）。
- 被审对象：分支 `feat/zd-vseat-e4-ab-v5-20270101 @ 46114ff7176ebadc6fff046cda3ecb3d55eae103`，工作树 `wt-zd-vseat-e4-ab-v5`（复核时 HEAD 正确、worktree clean），从 v4 更正后 HEAD `81989e9a1db80375a04d479a083efeca8d3ebfcb` 新建；提交链 `b4895442`（M6c）→ `2b61dd24` → `07171b5b` → `2f8489fd` → `02c3ea0a`（v4 原报告）→ `81989e9a`（v4 更正）→ `a620d5e6`（v5 预注册）→ `53658725`（仅删 `__pycache__`）→ `46114ff7`（v5 报告/证据）。
- 审阅落点：分支 `review/zd-vseat-e4-ab-v5-20270101`，工作树 `wt-zd-vseat-e4-ab-v5-review`，基于 `46114ff7`，仅新增本文件；未改被审树，未 push/merge/tag。
- 复审时间基准：2027-01-01（UTC+8）。

## 0. 结论摘要

按 v5 预注册逐项核验后，**v4 纠正只改报告且仍为 FAIL**、**v5 实际顺序 R1=AB / R2=BA / R3=AB / R4=BA / R5=AB（R2/R4 B 先）成立**、**冻结脚本/预注册采样后零改动**、**功能线继承合法成立（同一对冻结 APK、同设备/Android/rootfs/同日；v4 独立复审 `26bc6cb` 已确认 B 侧 F1–F15 全 PASS、F8 两臂两路径 PASS）**、**冻结检测器主指标独立重算 median(B−A)=−0.2666s ≤ 0.3000s，性能线 PASS**、**AMENDMENT-2 早期命中仅作冻结口径主判定且动画结束帧敏感性独立重算仍 PASS（median d=−0.0333s）**、**MANIFEST 165/165 与设备只读清理核对均成立**。v5 报告首行 `DONE` 与预注册判定式（预注册 `:77`：功能继承成立 + 新性能线 PASS = DONE）一致，未发现阻断项。

**总体判定：候选级 PASS（带非阻断注记 N1–N6，见 §2）**。本结论不授权生产准入/合并 main/切默认/发版。

## 1. 逐项核验（A1–E12）

### A. v4 纠正 / v5 预注册冻结

**A1 v4 更正只改报告、保持 FAIL；v4 证据未改 — PASS**

- `git diff --name-status 02c3ea0a..81989e9a` 仅 `M docs/ZD-VSEAT-E4-AB-V4-20270101.md`，numstat `39 7`；`git show 81989e9a:docs/ZD-VSEAT-E4-AB-V4-20270101.md | Select-Object -First 1` 为 `FAIL（独立复审阻断 B1：性能执行顺序违反预注册；功能/数值子项不抵消）`。原提交 `02c3ea0a` 仍在其父历史中未被重写，v4 DONE 未改判为 PASS。
- v4 更正报告已登记独立复审 `review/zd-vseat-e4-ab-v4-20270101 @ 26bc6cb7a2e5d537e2d1ea1e989635eab3344832`（22:55:11）、阻断 B1、五轮实际 A→B、§3 表 R2/R4「误标；实际 A→B」及 N1–N5。`docs/e4-ab-v4-20270101/` 在 `02c3ea0a..81989e9a` 与 `02c3ea0a..46114ff7` 均零改动（证据/脚本/预注册/修正案未改）。
- 现场重验 v4 `MANIFEST.sha256`（SHA-256 `5c47a149f2e4a4aa5307b4ae8beea4a2b36a5134347d944638d915f9774dd037`）：260 条全部匹配，bad=0、missing=0，260 个证据文件存在。

**A2 v5 预注册祖先/指纹/冻结零改动、提交范围 — PASS**

- `git merge-base --is-ancestor a620d5e6 46114ff7` rc=0。预注册 `docs/ZD-VSEAT-E4-AB-V5-PREREG-20270101.md`：16,508 B / 83 行 / SHA-256 `aba5b80411d21592acc0f8e2a61eb8f8a569d4f26fafeb0c3710b46aa62527be`（与报告 §0 `:11` 一致）；报告 16,719 B / 109 行 / 首行 `DONE` / SHA-256 `68ad6b968240575f040ba92635404d9c1d7847af6c50b9fb1a33c4c371abe8b7`。
- 提交链：`a620d5e6` 23:03:59（预注册）→ `53658725` 23:04:06（`git show --stat` 仅删除 6 个 `scripts/__pycache__/*.pyc`，0 插入）→ `46114ff7` 23:29:23（报告/证据）。`git diff --name-status a620d5e6..46114ff7 -- docs/ZD-VSEAT-E4-AB-V5-PREREG-20270101.md docs/e4-ab-v5-20270101/scripts` 仅 6 个 `.pyc` 删除，**预注册与 6 个冻结脚本零行改动**；采样项目 23:11–23:20 晚于预注册与清缓存提交。
- `git diff --name-only b4895442..46114ff7 -- ':!docs'` 为空（0 项）；v5 分支相对 M6c 基线只改 `docs/`，未改源码/APK/默认/版本。v5 预注册 §0 `:10` 明确 v4 FAIL 不改判、不复用 v4 样本/stats；§6 `:82-83` 冻结声明与红线完整。
- 冻结脚本 SHA-256 现场核对：`e4v2_detect.py` `aa0454d7…ad8bf`、`e4v2_detect_all.py` `69d63172…af94`、`e4v2_dump_keys.py` `1341204d…3581`、`e4v2_stats.py` `e79395cc…e386b`，四者与 v2/v4 blob 相同（Git blob `adeac849…`/`5e44c592…`/`87ae50c7…`/`71534d35…`）；`e4v5_perf.py` `db161c3a…0afa` 与 v4 `e4v4_perf.py` 同 blob `5634446d…`，相对 v2 `e4v2_perf.py` 仅 line 25 `COMP["B"]`、line 29 `PKG["B"]` 两行包名差异（符合预注册 `:47`）；`e4v5_rounds.py` 17,139 B / 371 行 / `59cc5f82…22f2`。无 amendment（预注册前的 `5365872` 仅清 `__pycache__`，不属协议修订）。

### B. B1 修复：实际顺序、安装/数据身份

**B3 实际顺序独立原始时间戳核验（不依赖作者 ORDER_VERIFY） — PASS**

- 独立解析 10 份 `perf/R*_install.json`（`switch_start`/`mode`/`host_sha256`/`host_bytes`/`device_after`）、10 份 `perf/R*_sample.json`（`t_home`/`t_rec_done`）、10 份 `perf/R*_amstart.txt`，结果：

| 轮 | 预注册 | 原始时间戳推导实际 | 位置1（切换起→home→done） | 位置2（切换起→home→done） | 模式 |
|---|---|---|---|---|---|
| R1 | AB | **AB** | A 23:11:08.826(verify)→23:11:17.849→23:11:37.639 | B 23:11:52.969(install)→23:12:04.783→23:12:24.509 | A校验/B装 |
| R2 | BA | **BA** | **B** 23:13:09.882(verify)→23:13:18.808→23:13:38.517 | **A** 23:13:53.886(install)→23:14:05.514→23:14:25.218 | B校验/A装 |
| R3 | AB | **AB** | A 23:15:10.632(verify)→23:15:19.728→23:15:39.440 | B 23:15:54.826(install)→23:16:06.437→23:16:26.138 | A校验/B装 |
| R4 | BA | **BA** | **B** 23:17:11.496(verify)→23:17:20.388→23:17:40.069 | **A** 23:17:55.450(install)→23:18:06.989→23:18:26.642 | B校验/A装 |
| R5 | AB | **AB** | A 23:19:12.009(verify)→23:19:20.970→23:19:40.722 | B 23:19:56.106(install)→23:20:07.479→23:20:27.234 | A校验/B装 |

- 关键项：R2 B 的 `switch_start 23:13:09.882` 早于 A `23:13:53.886`；R4 B `23:17:11.496` 早于 A `23:17:55.450`；均与报告 §3.2 `:48-52`、`:54` 及原始 `R*_install.txt/.json` 一致（报告 §0 `:14` 写 R1 起点 `23:11:08.825`，原始为 `.826`，1 ms 文字误差，见 N5）。交替序列为 A验证→B装→B验证→A装→A验证→B装→B验证→A装→A验证→B装，符合「已是目标臂只校验不重装」（预注册 `:51`）。
- 10/10 `host_sha256/host_bytes` 与冻结候选一致：A `41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8` / 11,802,181 B；B `25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe` / 12,001,051 B。10/10 `device_after.device_sha256` 等于当臂 SHA、`versionCode=28`/`versionName=0.2.7`、安装样本 `install_rc=0` 且文本含 `Success`、每份 `firstInstallTime=2027-01-01 23:04:38`（仅 `lastUpdateTime` 变化）；`R*_amstart.txt` 10/10 含 `Status: ok` 与 `LaunchState: COLD`，`am_start_rc=0`。
- 轮内第一臂 `t_rec_done` → 第二臂 `switch_start` 15.33–15.39s（≥15s）；上一轮 `done` → 下一轮 `switch_start` 45.00–45.01s（按上一轮末样本 `t_rec_done` 到下一轮 `switch_start` 为 45.36–45.41s，亦 ≥45s）；每样本校验/安装后到 `t_home` 8.49–8.62s（预注册固定等待 8.0s + 驱动准备）。安装后 `firstInstallTime` 全程不变，支持覆盖安装未清数据。
- 预飞继承现场：`preflight/00_identity.txt`（23:04:25）无 term 包/残留、rootfs 201,999,860 B/`da37be1d…41db`、两 APK 字节/SHA/签名 `b93169f2…c86ec2`/包名版本/zipalign 全核到；`01_install_A.txt` A 安装 Success、`firstInstallTime 23:04:38`；`11_switch_A_to_B.txt` 23:07:05.429、`16_switch_B_to_A.txt` 23:07:34.876 均 `Success` 且 base SHA 精确对应、`firstInstallTime` 不变。已目视 `03_A_first.png`/`05_A_perm_checked.png`/`07_A_install_screen.png`/`08_A_install_progress.png`（A 真实 UI 授权、系统 shell 解压、安装完成 + `root@zhengdao:~#`）、`09_A_write.png`（`PERSIST_MARKER_v5 13.8 1798816005`）、`15_B_check.png`（B `root@localhost:~#`、DEBIAN 13.8、marker 同值、`MAPS_LIBZDSV=4/MAPS_LIBZDSV_LAUNCH=4`、4 段映射原始路径指向 APK 内 `lib/arm64/libzd_sv_launch.so`）、`20_A_check.png`（切回 A marker 保留、DEBIAN 13.8、`MAPS_LIBZDSV=0`、`/.zhengdao-rootfs-ok`）。文本 `A_check_a1/a2`、`B_check_b1`、`A_ps/A_ps2`（proot 链）、`B_ps`（app→子进程 `libzd_sv_launch.so`）与目视一致。

**B4 性能样本/安装身份、10/10 COLD/ok、MP4 可解码、0 排除 0 补跑 — PASS**

- 10/10 样本 `R*_install.txt` 含 `Performing Streamed Install`/`Success` 或 verify-only 身份；10/10 `R*_sample.json` 的 `mp4_sha256/mp4_bytes` 与 MP4 实测 10/10 一致；`stats`/`detection_results` 仅含 `R1_A..R5_B` 10 个正式样本，无 `P1_*`（预飞 pilot 仅在 `preflight/pilot/`，显式顺序 `BA`：B install 23:08:02.606、A install 23:08:49.414，P1_B E2E 1.0000、P1_A 1.2667）。
- 在云主机临时副本对 10 个 MP4 独立执行 `ffmpeg -v error -i f -f null -`：全部 `rc=0`；stderr 仅有屏幕录制变帧率导致的 null muxer 重复 DTS 提示（如 `non monotonically increasing dts ... 49 >= 49`），非解码错误。`ffprobe` 均为 H.264 1312×2848、约 14.98–15.03s。无排除、无补跑（10 样本 + 10 MP4 + 10 amstart 完整对应）。

### C. 功能继承 / 数据 / 证据

**C5–C8 功能线继承合法成立；v5 未重跑 F1–F15，按预注册继承 — PASS（带 N4/N6 注记）**

- v4 独立复审报告 `wt-zd-vseat-e4-ab-v4-review/docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md @ 26bc6cb`（SHA-256 `ec58229e0d944b92dd80d402f8a905d2b9abe123b2455287cd31a3a9dcbd21f7`）逐项确认 B 侧 F1–F15 全 PASS（LIMITED L1–L6 不计）、F8 两臂两路径 PASS（选区条复制→粘贴、标题栏复制→整屏粘贴执行，含 Toast/logcat `setPrimaryClip/getPrimaryClip`/二次 `CLIP_F8_CHECK`/actions.log），v4 唯一阻断 B1 是性能执行顺序，不涉及功能线或数值。
- v5 预注册 §2 `:32-37` 先于采样写死继承范围：同一对冻结 APK、同 rootfs `da37be1d…41db`、同设备 SN `AD3J023824001723`、同 Android 17、2027-01-01 同日；若候选/环境/rootfs/功能证据变化则继承失效。现场预飞逐项复核均满足（见 B3），且 v5 未重跑 F1–F15；继承条件成立，非事后缩窄。
- v4 功能原证据未改：`docs/e4-ab-v4-20270101/` 在 `02c3ea0a..46114ff7` 与 `02c3ea0a..81989e9a` 均零 diff，`fn/actions.log`、F2/F3/F5/F8/F10/F11/F12/F13/F14/F15 关键证据仍在 v4 证据目录。v5 预飞 `preflight/` 独立复核了 A↔B 覆盖安装后 `firstInstallTime` 不变、`/root/e4v5_persist.txt` 标记跨 A→B→A 读回一致、Debian 13.8 双向可用、B 生产默认链（4 段 `libzd_sv_launch.so` maps 原始路径、无 proot；包内另有 `terminal-core/build.gradle.kts:61/64` QA false / release `VSEAT_PROD=true`、`b4895442..46114ff7` 非 docs diff 空支持候选未变）。`B_ps.txt` 是过滤输出，单独不直接证明无 `/system/bin/sh`，但 maps 原始路径 + 包内无 `libzd_sv.so` + 生产开关 + 进程链共同支持（N6）。

**C8 证据清单/新鲜度 — PASS**

- v5 `docs/e4-ab-v5-20270101/MANIFEST.sha256` SHA-256 `49e7e2c2f780c239ab15bb4f97baface112326272be314750c2b6082596aaea9`：现场重算 165 条 `ok=165 bad=0 missing=0`，证据文件数 165 + MANIFEST 自身=166；目录分布 `preflight/` 56（含 `pilot/` 21）、`perf/` 103、`scripts/` 6，与报告 `:107` 一致。
- 新鲜度：v5 正式样本 2027-01-01 23:11–23:20，v4 正式样本为 21:48–21:57；v5 10 个 MP4/PNG/JSON/stats 与 v2/v3/v4 旧证据 SHA 交集仅 7 项非样本资产（2 个 0 字节 pilot detect.err、4 个冻结脚本、`e4v5_perf.py`=`e4v4_perf.py`），无旧录屏/旧关键帧/旧 stats 复用；预飞 pilot 不进入正式检测/统计（`detection_results.json` 键严格为 `R1_A..R5_B`）。报告 §4 `:76-97` 已登记 v4 纠正、尾检事故、0 排除 0 补跑、无 amendment/阈值/ROI/检测器改动、pilot 显式顺序、浮窗、B environ/maps、rootfs 标记、device-lock 清理副作用，无未登记改协议/改阈值/改脚本/改候选。

### D. 性能重算 / AMENDMENT-2 敏感性 / 结论

**D7 冻结检测器与统计独立重算 — PASS**

- 在云主机临时副本运行冻结 `scripts/e4v2_detect_all.py perf 5`（使用 `/usr/bin/ffmpeg` shim）重跑 10 个 MP4：10 样本 `app_ready/terminal_first/prompt_first/E2E_s/T_nav_s/frames` 与提交 `detection_results.json` 语义完全一致（作者提交 JSON 为 CRLF，重生成 LF；归一化换行后 `cmp` 字节一致）。另用不导入作者脚本、仅按冻结 ROI/阈值重写的独立逐帧程序重算 10 个 MP4，全部结果一致：A ready→prompt `68→106 / 70→108 / 71→108 / 72→109 / 70→107`、B `72→101 / 70→100 / 72→101 / 71→101 / 72→102`。
- 在临时副本运行冻结 `e4v2_stats.py perf`：结果与提交 `stats.json` 语义完全一致（归一化 CRLF/LF 后 `cmp` 字节一致；作者提交 `stats.json` SHA-256 `b46f849b1b394df74e7e330bf483399856d11eb66d275032fec5fb91480a1cb2`）。A/B 中位 **1.2333 / 1.0000 s**；逐轮 d=**[-0.3000, -0.2667, -0.2666, -0.2333, -0.2333]**；中位差 **−0.2666 s**；阈值 `max(10%×1.2333, 0.3000)=0.3000 s`；`perf_pass=true`。次要指标 TotalTime 中位 193/208 ms、PSS 中位 113,235/111,718 KB，与提交/报告 §3.3 表一致。逐样本 TotalTime A/B `190/208,196/179,193/222,198/186,183/266`；PSS `113350/111482,113219/111718,113008/111651,113235/111872,113595/111874`。
- 阈值/定义/检测器冻结：`e4v2_stats.py` 与 v2 同 blob，判定式 `perf_pass = medD <= max(0.10*medA, 0.300)`；`e4v2_detect.py` ROI/阈值/判定链（`DARK_MIN=0.50`、`LIGHT_MIN=0.85`、`BAR_MIN=0.50`、`SETTLED_MIN=0.90`、`SALMON_MIN=300`、`WTOP_MIN=300`、`WBELOW_MAX=100`）未改；预注册 `:41`、`:56` 明示沿用冻结 v2/v4 口径，采样后脚本零改动。

**D8 AMENDMENT-2 早期命中与动画结束帧敏感性 — PASS（已登记偏差；不升阻断）**

- 目视关键帧确认：B 的 5 个冻结 `prompt_first` 帧均处于终端从右滑入的动画中（左侧仍见主界面、终端覆盖约右半屏，提示符 `root@localhost:~#` 已在滑动窗口内出现）：`R1_B_f101 / R2_B_f100 / R3_B_f101 / R4_B_f101 / R5_B_f102`；A 的 5 个 `prompt_first` 帧（`f106/f108/f108/f109/f107`）均为完全稳定终端页。冻结检测器在 B 命中时 `dark≥0.50 且 settled≥0.90` 已满足，salmon 段触发提前命中，属检测器把滑入动画中的提示符当首帧，不是动画结束（B 真实动画结束约晚 0.2s）。
- 主判定只使用冻结检测器原始 `prompt_first`：`e4v2_stats.py` 只读 `perf/detection_results.json`，敏感性文件 `perf/sensitivity_settled.json` 未接入判定；报告 §3.3 `:73` 与预注册 `:59` 明确“描述性、不参与判定”，预注册已事前引用 AMENDMENT-2 口径，不存在把描述性敏感性偷换为判定。
- 独立敏感性复算：按预注册 `:59` 的动画结束帧口径（`dark≥0.50 & settled≥0.90 & salmon≥300 & wbelow≤100`）对 5 个 B MP4 逐帧重算，帧号 `108/107/109/107/108`，E2E `1.2000/1.2333/1.2333/1.2000/1.2000`，中位 **1.2000s**；与 A 冻结 E2E 配对差 `-0.0667/-0.0334/0.0000/-0.0333/-0.0333`，中位 **−0.0333s**，同样 ≤ 0.3000s（`sens_pass=true`）。与提交 `sensitivity_settled.json` 完全一致，报告“B 五个 1.2–1.2333 / 中位约 −0.0333s”属实。两种口径均过阈值；按预注册以冻结主判定 PASS，并登记早期命中偏差（N3），不改阈值/ROI/检测器。

**C5/D10 结论 DONE 判定 — PASS**

- 预注册 `:77` 判定式：功能继承成立 + 新性能线 PASS（顺序 100% 符合预注册）→ DONE；顺序违规或继承不成立 → FAIL/BLOCKED。现场两项均成立：功能继承合法（A1/A2/C5–C8），性能线顺序 100% 符合且冻结主指标/敏感性均 PASS（B3/D7/D8），故作者报告首行 `DONE` 与预注册一致，未先验采信。

### E. 事故 / 清理 / 边界

**E6 尾检事故（冻结 `e4v5_rounds.py` bug） — 非阻断，登记充分**

- 冻结 `e4v5_rounds.py`（`59cc5f82…22f2`）在 `run` 中把轮标签记为字符串 `"R1"`（line 273），尾部终检 line 357 `got = {int(x["round"]): ...}` 对字符串转 int 必抛 `ValueError: invalid literal for int() with base 10: 'R1'`；在临时副本复现该行得到同异常。现场无 `ORDER_ABORT.json`；`perf/ORDER_CHECK.json` 有完整 5 轮条目、`updated=2027-01-01 23:20:27.601`，但无 `final_check`/`finished` 字段，与「五轮完成后尾部自检退出非 0、未写 final_check」事实一致。
- 发生时间：R5 第二臂 `t_rec_done=23:20:27.234`、轮 done `23:20:27.593`、ORDER_CHECK 落盘之后；所有样本、MP4、安装日志、`ORDER_CHECK` 逐轮条目均已落盘，故未影响任何样本/顺序/排除/统计/判定。报告 §4.2 `:83-87` 已如实登记（未改冻结脚本、改用独立核验），满足「采样后不得改冻结脚本」。
- 独立 `ORDER_VERIFY.json` 可信度：`preflight/verify_order_v5.py` 与 `sensitivity_v5.py`、`mp4_check_v5.py` 均在最终报告 commit `46114ff7` 才入库，属采样后新建的派生核验脚本；它们只读 `perf/` 原始 `install.json/sample.json/amstart.txt` 或 MP4，写派生 `ORDER_VERIFY.json`/`sensitivity_settled.json`/`MP4_DECODE_CHECK.txt`，不改样本/排序/阈值/判定。其 `ORDER_VERIFY.json`（`verified_at=23:21:02.182`、`result=PASS`、`errors=[]`）五轮 actual_order 与本次独立原始解析完全一致，可复现；不依赖作者脚本 PASS 作为唯一依据。归入党 N1/N2。

**E9 清理/设备现场只读核对 — 已执行（非 NOT_RUN）；未复跑 E4**

- 复审时设备在线（`adb devices -l`：`AD3J023824001723 PGT-AN10`）。只读命令结果：`pm path com.example.zhengdao.term` 为空、`pm dump com.example.zhengdao.term` `Unable to find package`；`pm list packages | grep -iE "zhengdao|vseat"` 仅 `com.example.zhengdao.test`、`com.example.zhengdao`（无关调试应用），无 `com.example.zhengdao.term`/`vseatqa`；`ps -A | grep -Ei 'zhengdao|proot|libzd_sv|vseat'` 为空；`/sdcard/Download/证道/e4abv5`、`/sdcard/e4v2_*.mp4`、`/sdcard/wt_dump.xml` 均不存在；rootfs 原件 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 在位 201,999,860 B、设备端 `sha256sum` 为 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`；`device-lock.ps1 -Status` 显示 `FREE (no lease)`，`.device-lease` 不存在；作者 `preflight/90_cleanup.txt`（23:27:57）与现场状态一致。
- 未复跑 E4、未写设备/系统设置；复审所需临时副本（云主机 `/tmp/v5review` 与 Windows `%TEMP%` 下临时目录/压缩包）已清理，未覆盖作者证据。

## 2. 非阻断项清单

- **N1（尾检 bug，已登记）**：冻结 `e4v5_rounds.py` 尾部终检 `int("R1")` ValueError，未写 `ORDER_CHECK.json` 的 `final_check`；仅影响脚本尾部输出，样本/顺序/录屏/统计完整，独立原始时间戳与 `ORDER_VERIFY.json` 补证。建议后续版本（新预注册）修复类型，不回改本次冻结脚本/证据。
- **N2（采样后派生核验脚本）**：`verify_order_v5.py`/`sensitivity_v5.py`/`mp4_check_v5.py` 为采样后入库的只读派生脚本（报告与预注册亦允许报告附录脚本）；不改变任何样本/排序/阈值/判定，且结果可被独立复算，非协议改动；建议报告在文件清单处显式区分“冻结脚本 6 个”与“采样后派生核验脚本 3 个”。
- **N3（AMENDMENT-2 早期命中，已登记）**：B prompt_first 在滑入动画中命中（比动画结束早约 0.2s），主判定按冻结检测器 PASS；动画结束帧敏感性中位差 −0.0333s 亦 PASS；结论依赖冻结主口径，报告 `:73`/`:92` 已明确披露，未改检测器。不得事后因该偏差改阈值/ROI。
- **N4（第三方浮窗环境混杂，已登记）**：目视全部 10 个 `prompt_first` 关键帧与 5 个 B 动画结束帧，屏幕左下持续存在 `com.phoenix.read` 悬浮视频窗；报告 `:94` 已登记未逐样本落盘坐标。浮窗不覆盖 prompt/settled ROI（上部提示符区/右缘），但覆盖 DARK ROI 下方区域；两臂同样存在且 10/10 均检出。属环境混杂与证据粒度限制，非阻断；后续洁净室测量建议关浮窗或单独登记逐帧坐标。
- **N5（报告文字小误差）**：报告 `:14` R1 起点 `23:11:08.825` 比原始 `23:11:08.826` 早 1 ms；`:55` “20 条安装记录 `firstInstallTime`”实际为 10 份 install 文件 × before/after 共 20 次观测，建议写“10 份安装记录（20 次 before/after 观测）”；`:56` 轮间 45.00–45.01s 系从轮 done 到下一轮 start 计算（从末样本 `t_rec_done` 计算为 45.36–45.41s），两者均满足 ≥45s。均不影响判定。
- **N6（证据粒度）**：`preflight/B_ps.txt` 为过滤后的进程输出，不能单独证明无 `/system/bin/sh`；结合 maps 原始路径全指向 `lib/arm64/libzd_sv_launch.so`、包内无 `libzd_sv.so`、`build.gradle.kts` release `VSEAT_PROD=true`、app→子进程链，继承条件成立。`pm list packages` 在 Android 17 shell 下对部分命令报 `SecurityException user 100`（作者清理与本次只读复核均复现），`pm path`/`pm dump` 已确认 term 包不存在，属平台 shell 限制。

## 3. 复审边界

- 仅覆盖冻结 E4 v5 的 A `11,802,181 B / 41b5ceb8…37d8` 与 B `12,001,051 B / 25ed7c09…ef8fe`、设备 PGT-AN10/Android 17/SN AD3J023824001723、rootfs `da37be1d…41db`、2027-01-01 当日样本；30fps 量化 33ms。
- E4 v5 候选级 PASS = 功能线继承 + 本轮新性能线 PASS，**不等于生产准入、合并 main、正式切默认或发版**；E4 v1/v2/v3 结论不改判，**v4 判定仍为 FAIL 未改判**；本复审不授权生产 cutover；后续生产合入/默认切换/发行仍需用户明确批准，并在需要时履行新的发布门禁与作者外复核。未复跑 F1–F15/真实 agent CLI L6/多设备多日多 rootfs，均属未做范围。
