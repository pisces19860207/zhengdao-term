DONE

> 回填说明（2026-12-28）：benchmark-only 夹具与原始提交在本地分支 `bench/zd-sv-appdomain-oldbackend` 的 `dbd753b6be04d7578d0faf9ea1f2017feff89439`（父提交 `f6dae44`）；本轮只把报告原样纳入 `proto/zd-sv`，未合并该分支的夹具或脚本。原始证据在 `%TEMP%\zd_r8_appdomain_bench\`。原始读数和结论未改。

# zd_sv 补充性能对照：旧后端 v0.2.7 `zd_proot` 真实 App 域三后端测量（2026-12-28）

> 结论：旧后端 **v0.2.7 自研生产 `zd_proot`** 已在不改冻结版、不用 `run-as`/root 启动测量进程的前提下，于真实 App 域（`u:r:untrusted_app_34:s0:c161,c256,c512,c768` + `Seccomp:2; Seccomp_filters:2`）完成七场景 5 次独立重复测量；本轮三后端同包、同 UID、同 rootfs、同夹具、同协议的同域对照已完成。冻结对象保持不变：代码 `0b849c0` + 文档 `baf7041`（tag `accept/20261228/zd-sv-prototype`；基线提交 `f6dae44`）。本轮只测不改，不 push。

## 1. 冻结对象、测试分支与 harness 边界

- 冻结对象（未改）：代码 `0b849c0`，文档 `baf7041`，冻结记录提交 `eb28de8`，本地 annotated tag `accept/20261228/zd-sv-prototype`，正式基线报告提交 `f6dae44`。主工作树 `proto/zd-sv` 的 HEAD 仍为 `f6dae44d3d350db348fe8db451ce46291a003d58`，既有 `docs/FEATURE-LEDGER.md` 的 T36／§6.64 WIP 与未跟踪资料未触碰。
- 独立 benchmark-only 分支：`bench/zd-sv-appdomain-oldbackend`，基于 `f6dae44`，独立 worktree `C:\Users\guoli\AppData\Local\Temp\zd_r8_appbench_wt`；不并入冻结版，不修改冻结提交、`zd_sv.c`、冻结库或生产 `zd_proot`。
- 分支内仅新增/修改测试夹具与入口：
  - `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`：仅新增 `zd_mode=bench3` 独立三后端 benchmark 入口与身份校验；原 `bench`/`probe` 路径未改。
  - `tools/zd-sv/probe/bench_ident.c`：静态身份探针，打印 UID、`/proc/self/attr/current`、`Seccomp`／`Seccomp_filters`／`NoNewPrivs`；仅构建进 benchmark-only 测试 APK。
  - `tools/zd-sv/probe/build-probe.sh`：仅扩展 benchmark-only 测试 APK 的打包内容与哈希校验；冻结版 `libzd_sv.so` 作为 APK asset 打包，运行时校验钉住 SHA-256 后再加载；把仓库内 v0.2.7 `terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so` 原样拷入测试 APK lib，不改其字节。
  - `tools/zd-sv/bench3_summary.py`：本轮三后端汇总校验脚本。
- 测试 APK（仅本地测试包，未入仓、未并入冻结版）：包名 `com.example.zdsvprobe`，versionCode 0 / minSdk 36 / targetSdk 36，debug 证书 SHA-256 `44e2fe86b1f62a9fdb2e86805fe0a4dae7cad0c3024dbf6af84d0c45b5a3be18`，APK 1,172,446 B，SHA-256 `673ec1a43e88bed53611ebb777043e80e831cc3a37c17ef13d62d8bfda4ff5cf`（`zdsv-probe.apk`）。`adb install -r` 覆盖安装，保留原包数据/rootfs 与 UID 10161；设备上当前为该 benchmark-only 测试包。
- 三后端实际启动方式（全部由 App 进程 `ProcessBuilder` 启动；**没有用 `run-as` 或 root 启动任何测量进程**）：
  - `native`：`nativeLibraryDir/libzd_bench.so --root <rootfs>/bench --exec <nativeBench> --only <scenario>`，空环境。
  - `zd_sv`：`nativeLibraryDir/libzd_sv_launch.so /tmp/zd_sv_bench --root /bench --exec /tmp/zd_sv_bench --only <scenario>`，环境含 `LD_PRELOAD=<files>/libzd_sv.so`、`ZD_SV_ROOT=<rootfs>`、`ZD_SV_BINDS=/dev=/dev,/proc=/proc,/sys=/sys,/dev/shm=<rootfs>/run/zd-shm`（与冻结探针一致的 01777 `/dev/shm` 前置）；未设置 `ZD_SV_STATS`。
  - `zd_proot`：`nativeLibraryDir/libzd_proot.so -r <rootfs> -w / -b /dev -b /proc -b /sys -b <rootfs>/run/zd-shm:/dev/shm -- /tmp/zd_sv_bench --root /bench --exec /tmp/zd_sv_bench --only <scenario>`；环境仅 `PATH`/`HOME`/`TMPDIR`，无 `LD_PRELOAD`。这是仓库既有基准口径的 tracer 参数，**不是**完整生产 launcher 参数（未加 `--kill-on-exit`、`--link2symlink`、`-0`、`-w /root`、`-b home:/root`）。实际二进制是 v0.2.7 自研生产 `zd_proot`，不是第三方 proot：785,960 B，SHA-256 `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`（`PROVENANCE.md`/`ProotBinaries.PINNED` 钉住）。
  - **关于 `run-as` 的边界**：只在每轮启动前用于删除旧 `files/bench3_result.txt`，以及每轮结束后用 `run-as cat` 读取结果文本；从未用 `run-as` 启动或包裹任何基准进程。结果文本读取不参与执行域。
- 钉住哈希实测（5 次重复全部一致）：`libzd_sv.so` 90,952 B / `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`（APK asset → `files/libzd_sv.so`）；`libzd_proot.so` 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`；`libzd_bench.so` 432,776 B / `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`；`libzd_sv_launch.so` `3cfd74ade24d24f674eafe8980ead8c494251726526c61f547f812622e4edf4a`；`libzd_ident.so` `2b8681544dc15aa07fb720b40f051cf2e01958474afa9c75249d29a7e85c3997`。

## 2. 执行域证据（每次重复的 identity 段）

5 次重复（R1–R5）每次均输出并经汇总脚本严格校验，全部 `uid_ok=1 / domain_ok=1 / seccomp_ok=1`：

| 后端 | 进程实际 UID | SELinux 域（`/proc/self/attr/current`） | Seccomp | 说明 |
|---|---:|---|---|---|
| `native` | 10161 | `u:r:untrusted_app_34:s0:c161,c256,c512,c768` | `Seccomp:2; Seccomp_filters:1; NoNewPrivs:0` | App 进程直接 fork/exec 的静态夹具 |
| `zd_sv` | 10161 | `ERR_OPEN`（`/proc/self/attr/current`） | `Seccomp:2; Seccomp_filters:2; NoNewPrivs:1` | 在 App 进程内以 `LD_PRELOAD` 运行（同一 harness 进程为 `untrusted_app_34` + `Seccomp:2; filters:1`）；冻结版 `zd_sv` 的 `/proc/self` 白名单故意只放行 `status`/`maps`/`comm`/`task`/`root`/`fd/N`，不放行 `attr/current`，故 guest 内读该文件返回 `ERR_OPEN`，不是落在其他域；以 UID+seccomp 实测校验 |
| `zd_proot`（旧后端） | 10161 | `u:r:untrusted_app_34:s0:c161,c256,c512,c768` | `Seccomp:2; Seccomp_filters:2; NoNewPrivs:1` | **真实 App 域**，非 `runas_app`；非 `Seccomp:0`；未关闭 seccomp/SELinux，未换宽松域 |

- 校验条件：旧后端必须同时满足 `IDENT_UID=10161`、`IDENT_DOMAIN` 含 `untrusted_app_34` 且不含 `runas_app`、`Seccomp:2` 且 `Seccomp_filters>=1`；否则 harness 立即写入 `BENCH_BLOCKED=old_backend_domain_or_seccomp_mismatch` 并中止，不产出计时数据。本轮全部 5 次通过。
- 开发中曾发现：用未区分策略的 identity 探针首次冒烟时，`zd_sv` 因上述 `/proc/self` 白名单返回 `ERR_OPEN` 被误判为域校验失败；确认这是冻结版既有路径策略后，harness 对 `zd_sv` 改按进程内 App 域 + UID/seccomp 实测校验，随后冒烟与正式测量均通过。未改冻结版任何代码或策略。

## 3. 环境、rootfs 与协议

- 设备（同一台真机）：`AD3J023824001723`，HONOR `PGT-AN10`，Android 17 / API 37，`arm64-v8a`，`PAGE_SIZE=4096`；build `HONOR/PGT-AN10/HNPGT:17/HONORPGT-AN10/11DLDLD125CHNC00E125:user/release-keys`，显示版本 `PGT-AN10 11.0.0.125(CHNC00E125R208P1)`，内核 `5.15.194-android13-8-gd1cdcc28f0f7 #1 SMP PREEMPT Tue Nov 3 08:40:08 UTC 2026 aarch64`；boot_id `2ba216c5-9ceb-4c78-8749-cc8fcd2f3757`。
- 设备状态（本地 `%TEMP%\zd_r8_appdomain_bench\env.log`）：屏幕 Awake、亮度 25/255；AC 与 USB 均接入、电量 100%、充电状态 2；开始电池温度 21.0°C（`temperature: 210`），R1–R5 每轮开始温度 21–22°C；未强制清理后台应用，探针 Activity 在前台；每轮前记录 load average 约 13.79–15.97（属设备实时负载，保留记录）；未使用云主机或旧 §6.58 数字。
- 同一 rootfs（App 私有 `files/rootfs`；5 次重复 harness 实测哈希全部一致）：`/etc/zhengdao-rootfs.info` `2d0769e608608d9b0dff44e3d78c9427c1e270937535c0bd71cdfbb842041891`；`/var/lib/dpkg/status` `7ffe973c6b4a208e05b579dc3ef0b032ddc6325b51df00d931073c930fd0601e`；`/etc/debian_version` `3bb928134ac9aa360aadc2ccefaf74fac5a5bf251b2e5e3aa25a92b85321e030`；`/etc/os-release` `dc9c3051d3ba0ff2fd430e1698fa4e223e4a20625fbc200975cb5c3ed56dff79`。Debian 13.8 (trixie) arm64，glibc 2.41，python 3.13，node 26；未对可写整棵 rootfs 做全量 808MB 摘要。
- 统一夹具与数据：`tools/proot-fixtures/bench_proot.c` 编译的静态 `libzd_bench.so`；每轮 harness 在该 App 私有 rootfs 内重建同一 `bench` 数据集（`--prepare` 输出 `PREPARED tree_files=2000`），guest 夹具 `/tmp/zd_sv_bench`，目录 `/bench`，各后端使用完全相同的七场景命令参数；每轮结束后 harness 清理本轮 `bench` 与 guest 夹具文件。
- 场景与协议：七个场景 `open_close`、`stat`、`readlink`、`open_read_close`、`walk_2000`、`exec_100`、`mt_open_4x`；每场景每后端每重复 1 个预热轮（round 0，不计入）+ 5 个计时轮（round 1–5），5 次独立重复 → **25 个计时样本/后端/场景**（另 5 个预热样本保留在原始日志、不进汇总）。`ZD_SV_STATS` 始终未设置（默认关闭），本轮没有统计模式测量，未把统计混入读数。
- 轮换：同一轮内按后端置换顺序执行（R1 `native,zd_sv,zd_proot`；R2 `zd_proot,native,zd_sv`；R3 `zd_sv,zd_proot,native`；R4 `native,zd_proot,zd_sv`；R5 `zd_proot,zd_sv,native`），每轮内场景按循环偏移轮换（偏移依次 0,2,4,6,1）。每轮预热+计时的原始顺序、配置与结果均写入 `rN_bench3_result.txt`。
- 时间：2026-12-28 15:54:54–16:02:28（UTC+8），`run_all.log` 记录每轮开始前温度/uptime 与完成状态。

## 4. 读数汇总

数值为夹具内 `CLOCK_MONOTONIC` 每操作耗时（`ns/op` 换算；`exec_100` 按每次 exec 显示 ms，其余 µs）；CV 为样本标准差/中位数（与上一份基线同口径）。R1–R5 全部保留，未挑选或剔除任何轮。

### 4.1 三后端同域汇总（25 个计时样本/后端/场景）

| 场景 | native 中位数 | native 最小–最大 | native CV | zd_sv 中位数 | zd_sv 最小–最大 | zd_sv CV | zd_proot 中位数 | zd_proot 最小–最大 | zd_proot CV | zd_sv/native | zd_proot/native | zd_sv/zd_proot |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| open_close | 3.76 µs | 1.73–4.74 µs | 24.5% | 15.48 µs | 14.41–17.76 µs | 5.0% | 128.13 µs | 94.24–274.96 µs | 29.3% | 4.11x | 34.04x | 0.12x |
| stat | 2.99 µs | 1.24–4.07 µs | 27.0% | 14.34 µs | 13.30–16.21 µs | 4.7% | 80.20 µs | 29.61–194.46 µs | 54.3% | 4.79x | 26.80x | 0.18x |
| readlink | 3.10 µs | 1.78–4.61 µs | 20.0% | 10.08 µs | 9.11–10.77 µs | 4.1% | 198.64 µs | 110.14–338.07 µs | 34.9% | 3.26x | 64.12x | 0.05x |
| open_read_close | 7.94 µs | 3.68–10.16 µs | 21.5% | 16.97 µs | 15.65–19.60 µs | 6.6% | 129.74 µs | 53.84–148.10 µs | 19.4% | 2.14x | 16.35x | 0.13x |
| walk_2000 | 5.39 µs | 3.91–6.18 µs | 12.9% | 14.55 µs | 9.05–16.57 µs | 12.9% | 117.40 µs | 63.34–196.19 µs | 32.9% | 2.70x | 21.77x | 0.12x |
| exec_100 | 1.769 ms | 0.624–2.569 ms | 37.0% | 5.645 ms | 2.752–11.055 ms | 37.9% | 50.861 ms | 25.422–56.329 ms | 12.9% | 3.19x | 28.75x | 0.11x |
| mt_open_4x | 2.15 µs | 0.93–2.73 µs | 26.7% | 5.24 µs | 4.89–6.99 µs | 10.6% | 24.60 µs | 23.61–27.96 µs | 4.6% | 2.43x | 11.43x | 0.21x |

- 同域公平比值（中位数）：zd_sv 为 native 的 **2.14x–4.79x**（`exec_100` 3.19x）；旧后端 zd_proot 为 native 的 **11.43x–64.12x**（`exec_100` 28.75x）；zd_sv 为 zd_proot 的 **0.05x–0.21x**，即旧后端/zd_sv 为 **4.70x–19.70x**。
- `exec_100` 单列波动说明：三后端 CV 分别 37.0% / 37.9% / 12.9%，范围重叠且离散明显（`zd_sv` R3 中位数 10.462 ms 为偏慢轮，native 范围 0.624–2.569 ms，zd_proot 范围 25.422–56.329 ms）；该场景波动大，不能只看单场景或单轮下全局结论，故原文保留全部 raw 值与每轮中位数。

### 4.2 每轮中位数（每次取该次 5 个计时轮中位数；R1–R5 全保留）

| 场景 | native R1–R5 | zd_sv R1–R5 | zd_proot R1–R5 |
|---|---|---|---|
| open_close | 2.25 / 4.16 / 4.19 / 2.85 / 4.30 µs | 14.93 / 15.57 / 16.38 / 14.80 / 15.69 µs | 126.27 / 128.17 / 128.94 / 129.60 / 122.03 µs |
| stat | 2.11 / 3.46 / 3.49 / 2.78 / 3.27 µs | 14.31 / 13.98 / 14.41 / 14.79 / 13.60 µs | 78.43 / 106.83 / 80.24 / 88.11 / 72.17 µs |
| readlink | 3.10 / 2.65 / 3.71 / 3.38 / 3.01 µs | 10.07 / 10.08 / 10.19 / 9.68 / 10.23 µs | 222.50 / 118.19 / 259.52 / 198.64 / 214.22 µs |
| open_read_close | 6.31 / 8.50 / 9.09 / 7.94 / 7.24 µs | 18.53 / 17.36 / 17.58 / 16.97 / 16.43 µs | 143.09 / 134.38 / 124.85 / 119.31 / 137.42 µs |
| walk_2000 | 4.85 / 5.49 / 5.74 / 4.97 / 5.57 µs | 15.04 / 15.03 / 10.76 / 15.05 / 14.27 µs | 92.98 / 117.40 / 120.01 / 104.90 / 144.23 µs |
| exec_100 | 0.853 / 2.273 / 2.180 / 1.025 / 1.961 ms | 6.430 / 5.348 / 10.462 / 5.299 / 6.723 ms | 49.414 / 51.158 / 45.191 / 51.115 / 51.776 ms |
| mt_open_4x | 1.93 / 2.42 / 2.22 / 1.02 / 2.52 µs | 5.00 / 5.22 / 5.18 / 5.52 / 5.60 µs | 25.55 / 24.13 / 24.43 / 24.60 / 25.64 µs |

### 4.3 原始证据账（本地文件，未入仓）

| 文件 | 大小 | SHA-256 |
|---|---:|---|
| `%TEMP%\zd_r8_appdomain_bench\r1_bench3_result.txt` | 26,992 B | `5ed60f6bb54364611fa91d11a102bec66aa648c5b183e2f44eb5535c886003b9` |
| `%TEMP%\zd_r8_appdomain_bench\r2_bench3_result.txt` | 26,994 B | `9c1f16724186a854edf746348cc4fce8bc72edec5356c884c52d2462482962fd` |
| `%TEMP%\zd_r8_appdomain_bench\r3_bench3_result.txt` | 26,999 B | `c373b71e86601b3685cea522549c41b0775ce28b17df9436a1545fa6baa2b0b5` |
| `%TEMP%\zd_r8_appdomain_bench\r4_bench3_result.txt` | 26,988 B | `cb5cc7e0fd9a50fff8ad5db27cebc44e1d43fb0a359a74aa89e9006372a271f9` |
| `%TEMP%\zd_r8_appdomain_bench\r5_bench3_result.txt` | 26,994 B | `f1592abea4e93fe126b6a31c385cb97caa76f98599ce3de267c0d306e6de1251` |
| `%TEMP%\zd_r8_appdomain_bench\raw_timed.csv`（525 个计时样本） | 33,305 B | `c5aee5651118f310a17b8dda68be2d819b8428db234fcad1f37efef96796326f` |
| `%TEMP%\zd_r8_appdomain_bench\summary.json` | 39,932 B | `462709c329b4cba5efc5611096de5b644c2fbc3bc028dc08485f15cc196ecfb6` |
| `%TEMP%\zd_r8_appdomain_bench\summary.md` | 5,232 B | `bf282a16d14103b2efee2611a6ebff4da8bd9695cf3adc812101bed181f99d3b` |
| `%TEMP%\zd_r8_appdomain_bench\env.log` | 1,269 B | `56c4cab97c4e4abd8ed95f62b5fac0d9cb5480f67656e0e0f273286070fa17281` |
| `%TEMP%\zd_r8_appdomain_bench\run_all.log` | 1,295 B | `e6e473791b7fda63024660b8c85b4c7a0547fb3e3631a477b27dcea6c0b5e55b` |
| `%TEMP%\zd_r8_appdomain_bench\build\zdsv-probe.apk` | 1,172,446 B | `673ec1a43e88bed53611ebb777043e80e831cc3a37c17ef13d62d8bfda4ff5cf` |

- 每份 `rN_bench3_result.txt` 含 126 个 `BENCH_SECTION`（3 后端 × 7 场景 × 6 轮：1 预热 + 5 计时）与 `BENCH_FAILS=0`、`BENCH_SUITE_DONE=1`、三个 `BENCH_IDENT_CHECK ... uid_ok=1 domain_ok=1 seccomp_ok=1`；5 份合计 630 段、525 个计时样本、105 个预热样本。原始 warmup 值与每轮原始 ns 也保留在 `rN_*` 中（`raw_timed.csv` 含全部样本及 `warmup` 列）。
- 运行环境日志：`%TEMP%\zd_r8_appdomain_bench\env.log`；逐轮驱动日志：`%TEMP%\zd_r8_appdomain_bench\run_all.log`。

## 5. 与上一份基线的可比性

- 上一份正式基线（`f6dae44`）中：native / zd_sv 在 App 域（`untrusted_app_34` + `Seccomp:2; filters:1`）由冻结探针 APK 测量；旧后端 `zd_proot` 经 `run-as` 在 `runas_app` + `Seccomp:0` 下测量，因此上一张旧后端列只能参考，不能与 App 域公平对照。
- 本轮**已完成旧后端同域对照**：`zd_proot` 实测为 `untrusted_app_34` + `Seccomp:2; filters:2`（5 次重复均验证），与 native、zd_sv 同包名/同 UID 10161/同 rootfs 哈希/同夹具/同协议；本报告第 4 节三后端表是同一轮、同域可比的公平对照。
- 与上一份基线的 native / zd_sv 数值**不做严格同条件可比合并**：虽然设备、rootfs 哈希、冻结库 hash、夹具 hash 相同，但测试入口不同（本轮为独立 benchmark-only APK，上一轮为冻结探针 APK）、执行顺序不同（本轮内三后端轮换，上一轮每次固定 native→zd_sv 再另跑旧后端）、设备热/负载与时间窗口不同。因此不把上一份 native/zd_sv 数字与本轮旧后端数字拼接算倍数；上一份 run-as 旧后端数字与本轮 App 域旧后端也不构成同域对比，只能作历史参考。
- 本轮数值只代表该设备、该 rootfs、该 benchmark-only harness 与本次协议下的观测；不构成对上一份基线或生产环境的永久结论。

## 6. 这些数能说什么、不能说什么

**能说：**

- 用独立 benchmark-only 分支/测试包，未改冻结提交（代码 `0b849c0`＋文档 `baf7041`）与冻结 `libzd_sv.so`（`10c4db1e…2b5540`），在真机 App 域完成了旧后端 v0.2.7 自研生产 `zd_proot`（`c6571196…da6a4`，非第三方 proot）同域测量；旧后端实测身份为 `untrusted_app_34` + `Seccomp:2; Seccomp_filters:2`，未用 `run-as`/root 启动测量进程。
- 同一轮、同一 App UID/包/rootfs/夹具/协议下，七场景中位数：zd_sv/native 2.14x–4.79x（`exec_100` 3.19x），zd_proot/native 11.43x–64.12x（`exec_100` 28.75x），zd_sv/zd_proot 0.05x–0.21x（旧后端/zd_sv 4.70x–19.70x）。
- 原始每轮值、预热轮、CSV、JSON、身份段、哈希均保留；`exec_100` 波动单列，不挑轮；`ZD_SV_STATS` 默认关闭，未把统计混入。

**不能说：**

- 不能据此宣称可以替换 proot／生产 `zd_proot`，本轮只是 benchmark-only 对照测量；不能把旧后端列为第三方 proot（它是自研 v0.2.7 钉住二进制）。
- 不能宣称安全沙箱、现代工具链完整矩阵已通过、16KB 内核运行时已验证（仅既有 ELF 对齐/编译检查）、P1-C 阻塞路径已验（既有静态核对路径不可达）、或其他未跑项已覆盖。
- 不能把本轮数值当成跨环境/跨版本的生产保证，也不能把上一份基线 `run-as` 旧后端列与本轮 App 域旧后端列混用；不能把 `exec_100` 单场景波动外推为全局结论；不能把 `zd_sv` guest 内 `ERR_OPEN` 误读为落在其他 SELinux 域（原因是其 `/proc/self` 白名单策略，且同进程 harness 身份为 `untrusted_app_34`）。
- 不能声称本轮做了热路径优化、参数调整、回归阈值或统计模式测量；均未做。

## 7. 未跑项与残余

- 未改任何冻结代码/探针逻辑/库/生产代码，未进入 APK/`jniLibs`，未改 `main`/`v0.2.7`/vPTY，未 push；本轮只提交 benchmark-only 分支的测试入口、身份探针、汇总脚本与本报告。
- 未重跑冻结版完整功能探针（上一轮 canonical `%TEMP%\zd_r8_probe_frozen\app_result.txt` 仍为该冻结版证据）；本报告只补性能同域对照缺口。
- 现代工具链 Android 完整矩阵、16KB 运行时、P1-C 阻塞清位路径、CLOEXEC 裸 `EBADF`、共享 `/proc`、guest `/proc/self/fd/<n>`、fd 型元数据 trap、`io_uring_enter` 临时 sigset、postinst/联网安装/rootfs 包重建签发等仍未验；rootfs 未做 808MB 全树 digest。
- 旧后端本次使用基准 tracer 参数（未含完整生产 launcher 的 `--kill-on-exit`、`--link2symlink`、`-0`、`-w /root`、`-b home:/root`）；这是与仓库既有 benchmark 口径保持一致，不代表完整生产参数矩阵已验。
- 设备当前保留 benchmark-only 测试 APK（同包名/UID 10161/rootfs）；`run-as` 仅用于读取结果文本与删除旧结果文件，从未用于启动测量进程。等待用户查看本轮同域对照后再决定下一步（如热路径优化）。