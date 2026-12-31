FAIL

# 证道终端虚席 E4 A/B 正式结果报告（2026-12-31）

## 0. 交付回执

| 项 | 值 |
|---|---|
| 分支 / HEAD | `feat/zd-vseat-e4-ab-20261231`，工作树 `wt-zd-vseat-e4-ab`，最终 commit 见 §7（提交后 clean） |
| 预注册 | `docs/ZD-VSEAT-E4-AB-PREREG-20261231.md`，commit `fbb6168`（2026-12-31 13:59:07 +0800），文件 SHA-256 `260e1afdc9e3947d4c9f7c579377e0de63e06e47ff42cf058ee8f2f4fdc220c6` |
| 修正案 1 | `docs/ZD-VSEAT-E4-AB-PREREG-AMENDMENT1-20261231.md`，commit `a9a9ee4`（15:19:56 +0800），SHA-256 `d9ca25ac4821dad2ce6ae8c5f0f42d884277e1a205f8fff1f7b3794d20246e73` |
| 结果报告 | 本文件；SHA/行数见 §7 |
| 基线核对 | `proto/zd-sv=4924734`、`main=a7e9929`、`accept/20261228/zd-sv-contract^{}=d5e7ffc` 均未动；两臂从 `f281414` 出发 |
| 执行日期/设备 | 2026-12-31（全部正式样本同日），荣耀 PGT-AN10，Android 17，SN `AD3J023824001723` |
| 结果一句话 | **E4 未达到预注册标准（FAIL）：功能线 F8（剪贴板回环）在两臂同判 FAIL；其余 14 项功能项两臂全过（B 无一处劣于 A），性能线 B 非劣且五轮全部快于 A（配对中位差 −0.103s ≤ 0.300s 线）** |

## 1. 两臂与产物（使用前实测核对，全部一致）

| 项 | A（生产臂） | B（候选臂） |
|---|---|---|
| 包名 / 版本 | `com.example.zhengdao.term`，versionCode 28 / 0.2.7（已装，全程未卸载、未清数据、未改版本） | `com.example.zhengdao.term.vseatqa`，versionCode 28 / 0.2.7-qa（本单安装） |
| APK | 设备已装（`pm path` 见 fn/all_outputs_raw.txt） | 11,604,248 B / SHA-256 `c47e6d7bbafbd2a7d57f006937f000bb9083d3e2da97ed62eef42090381f1199` |
| 包内指纹 | — | `libzd_jni.so` `4744dd2e…`、`libzd_sv.so` `f66a21dc…`、`libzd_sv_launch.so` `3cfd74ad…`；无 `libzd_proot.so`/PTY 库（Python zipfile 实测） |
| 引擎 | proot + 内核 PTY（ENGINE_LEGACY） | 零 PTY 虚席（R8 包，不可调试） |
| rootfs | 两臂同一缓存归档：`/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`，201,999,860 B，SHA-256 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（设备实测）；A 原装 13.8（终端标题栏+os-release 双证），B 经 App UI 从同一归档安装；guest `/etc/debian_version`：A=13.8、B=13.8（fn/all_outputs_raw.txt：a_debian/b_debian）；B 侧 less 显示 `DEBIAN_VERSION_FULL=13.8`（e4f13_b_less.png） |

## 2. 功能 must-pass 判定（预注册 §2 冻结判据）

证据目录：`docs/e4-ab-20261231/fn/`（脚本机器输出 + 全部输出原始串 all_outputs_raw.txt + 截图）；`perf/`（性能录像）。

| # | 项 | B 判定 | A 对照 | 证据 |
|---|---|---|---|---|
| F1 | 并装与版本 | PASS：双包共存，A 版本 28/0.2.7 全程未变 | 同 | all_outputs_raw.txt（packages/a_version/b_version） |
| F2 | 安装 Debian 13.8 | PASS：B 首启 UI 授权→缓存归档安装→进入终端；guest 13.8 | PASS（原装 13.8） | bsetup1/5/6.png；a_debian/b_debian |
| F3 | 真实 tty 身份 | PASS：tty=/dev/pts/0、ttyname(0) 一致、fstat(0)==stat(/dev/pts/0)（dev=90 ino=1 rdev=8800, identity_match=True）、[−t1][−t2] 终端直挂 TT12_OK、stty 29×48、/dev/tty O_RDWR ok | PASS（dev=19 ino=3，自洽） | b_tty.txt/a_tty.txt；tt12_a/tt12_b |
| F4 | 主 pane 与 split | PASS：绿点分屏双 pane（截图），黄点收起恢复 | PASS（同操作） | e4f5_b_split.png / e4f5_a_split.png |
| F5 | resize（含 cell 像素） | PASS：29×48(xpixel1200,ypixel1856) ↔ 分屏 14×48(ypixel896) ↔ 收起复原；ioctl TIOCGWINSZ 含 ws_xpixel/ypixel | PASS：32×48 ↔ 16×48 | b_ws_base/split/restored；a_ws_base/split |
| F6 | cwd | PASS：pwd=/root、cd /workspace 成功、两侧同一宿主目录语义 | PASS | b_cwd.txt/a_cwd.txt |
| F7 | IME 输入 | PASS：点按键盘输入 `id` → uid=0(root) | PASS（同） | e4f7_b_ime.png / e4f7_a_ime.png |
| F8 | 剪贴板复制回环 | **FAIL**：echo CLIP_E4AB_12345 → 长按选中 → 复制（菜单可点、无报错）→ 粘贴路径（①选中态菜单粘贴 ②标题栏复制→菜单粘贴 ③CTRL+V 硬件键）均未把内容送入命令行 → 无法产生第二次输出 | **FAIL（同判）** | e4f8_b_s1/s2/full/ctrlv.png；e4f8_a_step1/step3.png |
| F9 | Home 返回/会话重开 | PASS | PASS | e4f9_b.png / e4f9_a_reopen.png |
| F10 | 退出/重开 | PASS：exit→logout→[Process completed]；强停重开新会话（echo REOPEN_OK） | PASS（同） | e4f10_b_full/b_new2.png；e4f10_a_exit/after/newsession.png |
| F11 | 强停重开+后台清理 | PASS：sleep 300& → force-stop → 重开 → /proc/<pid> 无、ps 无（注：B 的 ps -ef 受 L1 限制报错，判据以 /proc 检查+进程面为准） | PASS（old_proc_alive=no） | b_bgcheck（all_outputs_raw.txt） |
| F12 | ^C/EOF/退出码/作业控制 | PASS：code=42；kill→wait_rc=143；^C→SIGINT_RC=130；Ctrl-D→cat 退出 | PASS（同 42/143/130/EOF） | b_codes；e4f12_b_sigint2/b_eof.png；e4f12_a_*png |
| F13 | 全屏 TUI | PASS：less 全屏(END) 干净退出；python curses box curses_ok=1 rc=0 | PASS（同） | e4f13_b_less/b_curses.png；e4f13_a_less/a_curses2.png |
| F14 | 大输出完整性/背压 | PASS：seq 1 100000 tee+cat，行数 100000，SHA-256 `b2bc7d3f8b652d2ec96865b68ad8f80e22cca174abe1aed7889e242a747d590f` 与宿主参考值一致，终端可继续输入 | PASS（同哈希） | e4f14_b_after.png / e4f14_a_after.png；big_tee 哈希实测 |
| F15 | 无回退/进程面 | PASS：设备 ps -A 无 proot、无 /system/bin/sh 会话；B 会话进程=`libzd_sv_launch.so`(PID 27950，子于 app) | PASS（A 可见 libzd_proot.so 链 5209/5230） | b_ps/a_ps（all_outputs_raw.txt） |

**F8 失败定性**：两臂失败表现完全一致——该功能属**两臂共用的应用层 UI（剪贴板回环），与虚席/proot 引擎无关**；从自动化侧无法区分「复制未写入系统剪贴板」还是「粘贴未投递到命令行」（Android 13+ shell 读不到剪贴板）。**B 相对 A 在此项上没有任何差异**。按预注册 §6 冻结规则「功能线任一 FAIL = FAIL」如实判 FAIL，不得以「app 级共有问题」改判；建议另立修复单（候选与本单结果无关，属生产应用同有的问题，E4 之外处理）。

已知支持面限制（B 预期内，记 LIMITED，不计 PASS/FAIL）：L1 top/procps（/proc 宿主 passthrough）、L2 /dev/pts 遍历 EACCES、L3 realpath(/sdcard)（A 侧别名 /opt/zhengdao↔/workspace，B 侧 fd 链接直接显示 /workspace——别名语义差异随 D1/D3 一并记录）、L4 id 补充组为宿主组（实测 uid=0 gid=0 groups=0(root),3003,9997,…，两臂同现）、L5 uname 宿主内核、L6 agent CLI NOT_RUN（rootfs 与 App 均无）。

## 3. 性能（预注册 §3；观测方法见修正案 1 的 ROI 修正，A/B 两臂统一）

主指标 = am start -W TotalTime/1000 + T_nav（视频内部差值：终端页首帧→提示符首帧；30fps 抽帧，分辨率 33ms）。顺序 R1=AB, R2=BA, R3=AB, R4=BA, R5=AB，同设备同日，全程插电，电量 100%，温度 24.0°C（perf/R1_env.txt、R3_env.txt、R5_env.txt）。

| 轮 | A: TotalTime/T_nav/合计(s) | B: TotalTime/T_nav/合计(s) | 配对差 B−A(s) | 录像 SHA-256 |
|---|---|---|---|---|
| R1 | 217ms / 0.033 / 0.250 | 217ms / 0.000 / 0.217 | −0.033 | perf/R1_A.mp4 `0de02f38…`；R1_B `caf3a5bc…` |
| R2 | 197ms / 0.100 / 0.297 | 194ms / 0.000 / 0.194 | −0.103 | R2_A `1ab6f28d…`；R2_B `c76281a0…` |
| R3 | 188ms / 0.067 / 0.255 | 205ms / 0.000 / 0.205 | −0.050 | R3_A `74b22f2d…`；R3_B `be5a03df…` |
| R4 | 189ms / 0.100 / 0.289 | 183ms / 0.000 / 0.183 | −0.106 | R4_A `d5e8208f…`；R4_B `7c86ff5d…` |
| R5 | 197ms / 0.100 / 0.297 | 192ms / 0.000 / 0.192 | −0.105 | R5_A `520f0e57…`；R5_B `de11b6ba…` |

- 样本量：5 配对轮 × 2 臂，全部有效（无弃样）。
- A 臂合计中位数 0.289s；B 臂 0.194s；**配对差中位数 −0.103s**（B 五轮全部快于 A）。
- 通过线：max(10%×A 中位数=0.029s, 0.300s)=0.300s；−0.103s ≤ 0.300s → **性能线 PASS（B 非劣）**。
- 次要指标（只描述，不判定）：TotalTime A 中位 189ms / B 中位 194ms；提示符后 PSS：A 中位 108,204 KB / B 中位 107,757 KB（perf 各轮 meminfo 实测，见交付回执记录）。
- 冻结参数原始检测输出（B 三段漏检提示符的 ROI 缺陷证据）保留于 perf/detection_results_frozen_raw.json（`925d0a3d…`）；修正参数输出 perf/detection_results.json（`41010076…`）。

## 4. 排除与偏差（全部登记，无静默弃样）

见修正案 1 §其他登记：R2_B（am start 类名写法错误→重录）、R2_A（录屏被宿主任务提前终止→重录）、R5_A（两次宿主侧程序性问题→第三次补跑成功）、R1_B（force-stop 清屏时刻偏晚，宿主侧命令时序，锚定链完整，不弃样）、R2-B 首次执行窗外 debug am start（未计入样本）。所有补跑原因与次数如上；性能慢未被当异常删除。

## 5. 已知限制与结论边界

1. F8 剪贴板回环 FAIL（两臂同现，app 级）→ E4 判 FAIL；修复应另立单（与本候选无关）。
2. L1–L6 支持面限制照旧（E4-PREP §2.3 口径），生产前清单不变。
3. E4 FAIL ≠ 候选被否：除 F8（共有）外，B 未在任何功能项上劣于 A；性能线 B 非劣且更快。F8 修复后候选**需重新预注册再跑**（预注册 §7）。
4. 本单不改产品代码、不切生产默认、不合并、不 push、不发版；生产 `ENGINE_LEGACY`/`libzd_proot.so`/PINNED/versionCode/versionName 全程未动。

## 6. 设备清理回执（2026-12-31 15:0X，设备在线实测）

- QA 包 `com.example.zhengdao.term.vseatqa` 已卸载（`adb uninstall` → Success）；`pm list packages | grep zhengdao` 仅剩生产 `com.example.zhengdao.term` 与用户既有的 `com.example.zhengdao`、`com.example.zhengdao.test`。
- 作者测试目录 `/sdcard/Download/证道/e4ab`（脚本+输出）已删除；`/sdcard/Download/证道/` 恢复为用户原有内容（agents/cache/docs/logs/rootfs/产物/判决经验/截屏/技能/抱朴记忆/知识库/记忆 + 用户自建清单 txt），无测试残留。
- 进程面：仅生产 App 进程与其自身 `libzd_proot.so` 链（生产正常会话），无 QA/zd_sv/proot 异常残留。
- 生产 0.2.7（versionCode 28）在位、用户数据未清、rootfs 缓存归档（13.8）在位。全程未删除任何用户文件；试点阶段的设备临时文件（e4pilot*.mp4/png、dump xml、e4ab_probe.txt）已于预注册冻结前删除并核实。

## 7. 文件清单与提交

（提交后回填 commit/SHA/行数）
