# E4 v4 预飞回执（2027-01-01 21:24–21:35 +0800）

结论：**PASS**。交替安装、同槽数据保留、A proot 链、B 生产默认 vseat 新链均成立；冻结检测器可用（B 早期命中现象已由 AMENDMENT-2 采样前登记）。预飞数据不计入正式统计。

- 设备：AD3J023824001723（PGT-AN10，Android 17），rootfs 原件 `da37be1d…41db` 完整。
- A 臂（main `a7e9929` 重建 release）：`41b5ceb8…37d8` 11,802,181 B，release 证书 `b93169f2…c86ec2`；首装后真实 UI 授权并从缓存归档安装 Debian 13.8；`ps -A` 见 `com.example.zhengdao.term` → `libzd_proot.so` 链（`00_switch_A.txt`、`06_A_runtime.txt`、`15_A_after_B_ps.txt`、`19_A_after_B2_ps.txt`）。
- B 臂（M6c release 候选）：`25ed7c09…ef8fe` 12,001,051 B，同证书；`install -r` A→B 成功，`firstInstallTime` 保持 2027-01-01 21:24:17（仅 `lastUpdateTime` 更新），`pm path` 设备 base.apk SHA 切换为 B；B 生产默认会话进程 `libzd_sv_launch.so`（`u0_a326 18879←18658`），无 proot/`/system/bin/sh` 主体；guest `/proc/self/maps` 4 段 `libzd_sv_launch.so`、无 `libzd_sv.so`；`00_switch_A.txt`、`10_switch_A_to_B.txt`、`12_B_runtime.txt`、`16_switch_A_to_B2.txt`、`17_B_after_A_ps.txt`。
- 数据保留（跨臂）：A 写 `/root/e4v4_persist.txt`（`PERSIST_MARKER_v4 13.8 1798810047`）→ 切 B 读回同内容且 `DEBIAN=13.8`（`fn/B_preflight_B_after_A.png`）→ 切回 A 读回同内容、`DEBIAN=13.8`、`MAPS_LIBZDSV=0`（`fn/A_preflight_A_after_B2.png`）。
- 先导（不计正式）：pilotA（`e4v2_perf.py`）E2E 1.2667（66→104）；pilotB 首次因 v2 驱动写死 `.vseatqa` 未启动（已由 AMENDMENT-1 适配 `e4v4_perf.py`），重跑 E2E 1.0000（69→99）。B 提示符含 salmon 段导致冻结检测器在滑入动画中命中，已由 AMENDMENT-2 登记（不改检测器；正式判定按冻结输出，另给动画结束帧描述性敏感性）。
- 环境：预飞实测亮度 21（mode 1）、AC 100%、WiFi enabled；正式样本逐样本记录。
