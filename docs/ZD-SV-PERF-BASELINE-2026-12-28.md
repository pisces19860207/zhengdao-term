# zd_sv 冻结版正式性能基线（2026-12-28）

> 状态：**第七轮最终短复核=可过；`zd_sv` 原型契约冻结在代码 `0b849c0` + 文档 `baf7041`**（冻结记录提交 `eb28de8`，本地冻结标记 `accept/20261228/zd-sv-prototype`，均不 push）。冻结后未改 `zd_sv.c` 与探针逻辑；冻结版完整 App 域功能探针通过，正式性能基线完成。基线通过只代表冻结版有了可复现的对照读数，**不代表**可以替换 proot、不是安全沙箱、现代工具链／16KB 运行时／P1-C 阻塞路径仍未验。本轮只测不改，不设回归阈值、不改热路径。

## 1. 冻结对象与产物

- 冻结代码：`0b849c0`（`zd_sv: close round-7 conditional review P2s`）；冻结文档：`baf7041`（`docs: correct zd_sv P2-10 old-log attribution`）；冻结记录提交：`eb28de8`；本地 annotated tag：`accept/20261228/zd-sv-prototype`（未 push）。
- arm64 `libzd_sv.so`：90,952 B，SHA-256 `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`（冻结版代码重编；16KB ELF 对齐 `p_align=0x4000`）。
- x86_64 `libzd_sv.so`：5,840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（仅编译检查；非 aarch64 设置 `ZD_SV_ROOT` 即 fail-closed，不用于本轮运行）。
- 构建：NDK `27.2.12479018`，flags `-O2 -fno-stack-protector -fno-builtin -Wall -Wextra -Wl,-z,max-page-size=16384 -shared -fPIC`；静态夹具 `libzd_bench.so` 432,776 B，SHA-256 `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`。
- 测试探针 APK：`zdsv-probe` 由冻结版 `tools/zd-sv/probe/build-probe.sh` 重编（418,499 B）；5 次重编 APK hash 因打包/签名时间戳不同分别为 `9984fc9b…`、`b6278aee…`、`a7deccaf…`、`2605497c…`、`d071e44f…`，探针逻辑未改；约束以 arm64 `libzd_sv.so` 与夹具 hash 为准。

## 2. 冻结版完整 App 域功能探针

- 命令：`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh /tmp/zd_r8_probe_frozen`（重编并安装探针 APK，部署冻结库，启动 MainActivity，等待 `PROBE_DONE=1`）。
- 部署确认：设备内 `files/libzd_sv.so` SHA-256 = `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`，与冻结产物一致。
- 新 canonical 日志：`%TEMP%\zd_r8_probe_frozen\app_result.txt`，13,491 B，SHA-256 `751f70ffa8ba700826c1c3163ba2d1830625acf167558c0ab963840a173ee11e`，`P2C_FORK_KILL_WINDOW_OK children=12`（`children` 为运行时字段；此前同内容变体 13,491 B / `ccba2fd6…` children=12 与 13,492 B / `d99903d6…` children=14 不算固定证据）。
- 结果：`ALL_EXIT_OK=1`、`PROBE_DONE=1`；`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`ZD_SV_REVIEW4_REGRESS_OK`、`ZD_SV_REVIEW5_REGRESS_OK`、`ZD_SV_REVIEW6_REGRESS_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_GAPS_SMOKE_OK`、`ZD_SV_INSTALL_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK` 全部出现；`SMOKE_FULL/MT/EXEC/GAPS/INSTALL/PATHS/PATHFUZZ/POLICY_EXIT=0`、`APT/DPKG/PYTHON/PY_MP/NODE/NPM/PY_SCRIPT/UV_EXIT=0`；`BINDS_DUP_GUEST_EXIT=127`、`BINDS_DUP_HOST_EXIT=127`、`BINDS_ROOTFS_ALIAS_EXIT=127`；`POLICY_CHECKS=50`。`63e463b` 的前一版全量日志不再当作冻结版证据。

## 3. 基线环境与口径

- 设备：`AD3J023824001723`，HONOR `PGT-AN10`，Android 17 / API 37，build `HONOR/PGT-AN10/HNPGT:17/HONORPGT-AN10/11DLDLD125CHNC00E125:user/release-keys`，显示版本 `PGT-AN10 11.0.0.125(CHNC00E125R208P1)`，`arm64-v8a`，`PAGE_SIZE=4096`，内核 `5.15.194-android13-8-gd1cdcc28f0f7 #1 SMP PREEMPT Tue Nov 3 08:40:08 UTC 2026 aarch64`。
- App 域（原生 / zd_sv）：`APP_UID=10161`，SELinux `u:r:untrusted_app_34:s0:c161,c256,c512,c768`，`NoNewPrivs:0; Seccomp:2; Seccomp_filters:1`（来自 canonical 探针日志）。
- Rootfs：同一 App 私有 `files/rootfs`，Debian 13.8（trixie）arm64，glibc 2.41，Python 3.13，Node 26；`/etc/zhengdao-rootfs.info` SHA-256 `2d0769e608608d9b0dff44e3d78c9427c1e270937535c0bd71cdfbb842041891`，`/etc/debian_version` `3bb928134ac9aa360aadc2ccefaf74fac5a5bf251b2e5e3aa25a92b85321e030`，`/etc/os-release` `dc9c3051d3ba0ff2fd430e1698fa4e223e4a20625fbc200975cb5c3ed56dff79`，`/var/lib/dpkg/status` `7ffe973c6b4a208e05b579dc3ef0b032ddc6325b51df00d931073c930fd0601e`；未对可写 808MB 整棵树做全量 digest，以上为版本与包状态身份。
- 设备状态：屏幕亮起、亮度 25/255；AC 与 USB 均接入、电量 100%、充电状态 2；电池温度 22–24°C（`dumpsys battery temperature` 220–240）；未强制清理后台应用，基线期间探针 Activity 在前台；未使用云主机数字或旧 §6.58 数字。
- 场景与目录：夹具 `bench_proot.c` 七场景 `open_close`、`stat`、`readlink`、`open_read_close`、`walk_2000`、`exec_100`、`mt_open_4x`；同一 `files/rootfs/bench` 数据集（`--prepare` 生成 2000 个 tree 文件 + data 文件），同一参数，预热 1 轮（round 0）不计入，每场景每后端每重复 5 个计时轮。正常计时轮 `ZD_SV_STATS` 关闭；探针另有独立 `BENCH_STATS_SECTION`，仅作独立统计，不混入性能读数。
- 旧后端：**实际为自研生产 `zd_proot`（v0.2.7 钉住二进制）**，不是第三方 proot：`terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so`，785,960 B，SHA-256 `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`，经 `ProotBinaries.PINNED`/`PROVENANCE.md` 钉住。冻结探针 APK 没有旧后端 bench 模式，因此旧后端在**同一 App UID 与同一 `files/rootfs`、同一夹具**下经 `run-as com.example.zdsvprobe` 执行；其上下文为 `u:r:runas_app:s0:c161,c256,c512,c768`、`Seccomp:0; Seccomp_filters:0`，**不是** `untrusted_app_34` + seccomp 2 的 App 进程域，报告中所有 zd_proot 读数均带此口径限制。命令形态：

  ```sh
  run-as com.example.zdsvprobe sh -c 'timeout 180 \
    /data/user/0/com.example.zdsvprobe/files/rootfs/tmp/zd_r8_old/zd_proot \
    -r /data/user/0/com.example.zdsvprobe/files/rootfs -w / \
    -b /dev -b /proc -b /sys \
    -b /data/user/0/com.example.zdsvprobe/files/rootfs/run/zd-shm:/dev/shm -- \
    /tmp/zd_r8_old/zd_bench --root /bench --exec /tmp/zd_r8_old/zd_bench --only <scenario>'
  ```

- 执行与轮换：
  - App 域双后端命令：`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/bench-zd-sv.sh /tmp/zd_r8_bench/rN_app`，默认 `ZD_SV_BENCH_ROUNDS=5`（另含探针预热轮）。5 次独立重复全部 `BENCH_SUMMARY_OK=1`、`ZD_SV_BENCH_OK`、`BENCH_FAILS=0`，部署库 hash 均为 `10c4db1e…2b5540`。
  - 旧后端：同一套夹具与 1 预热 + 5 计时轮，5 次独立重复（每次正向或反向场景顺序），全部 42 个 `OLD_SECTION` 段有 `BENCH_DONE`、0 个 `FAIL`。
  - 轮换顺序：R1 App(native→zd_sv) → Old(forward)；R2 Old(reverse) → App(native→zd_sv)；R3 App(native→zd_sv) → Old(forward)；R4 Old(reverse) → App(native→zd_sv)；R5 App(native→zd_sv) → Old(forward)。**限制**：冻结探针一次调用内固定按 native→zd_sv 顺序执行七场景，无法在不修改冻结探针的情况下做同一调用内三后端逐轮换序；本轮按 App 双后端组与旧后端组交替前后、并轮换旧后端场景顺序减小热漂移，已在“不能说什么”中保留该口径限制。

## 4. 读数汇总

数值为夹具内 `CLOCK_MONOTONIC` 每操作耗时（`ns/op` 换算；`exec_100` 按每次 exec 显示 ms，其余 µs）。全部 25 个计时样本/后端/场景保留于 `%TEMP%\zd_r8_bench\`：`rN_app/bench_result.txt`、`rN_old/old_result.txt`、`baseline_raw_timed.csv`（SHA-256 `88d379917c25bbe04aa505069015848f0d2c13e920b72bd469f22cfc490d9272`）、`baseline_summary.json`（`22d061be…ece26`）；每轮中位数与范围见下。R1 App 为紧接功能探针/首次构建后的首次重复，明显高于 R2–R5（首次运行/预热与调度占主导），全部保留未剔除；`exec_100` 波动单列。

### 4.1 App 域双后端（原生 → zd_sv，25 样本）

| 场景 | 原生中位数 | 原生最小–最大 | 原生 CV | zd_sv 中位数 | zd_sv 最小–最大 | zd_sv CV | zd_sv/原生 |
|---|---:|---:|---:|---:|---:|---:|---:|
| open_close | 2.35 µs | 2.10–21.48 µs | 206.5% | 14.98 µs | 10.07–61.75 µs | 122.3% | 6.39x |
| stat | 1.49 µs | 1.15–6.56 µs | 129.9% | 14.37 µs | 12.39–142.36 µs | 199.4% | 9.63x |
| readlink | 2.85 µs | 1.51–7.72 µs | 51.5% | 9.99 µs | 7.31–10.83 µs | 11.7% | 3.50x |
| open_read_close | 7.17 µs | 2.89–17.39 µs | 46.5% | 16.96 µs | 12.44–19.71 µs | 11.8% | 2.36x |
| walk_2000 | 4.93 µs | 2.41–12.03 µs | 52.1% | 14.56 µs | 12.12–16.09 µs | 7.6% | 2.95x |
| exec_100 | 1.211 ms | 0.689–4.820 ms | 92.9% | 5.900 ms | 2.870–10.698 ms | 30.5% | 4.87x |
| mt_open_4x | 2.32 µs | 1.62–6.20 µs | 51.1% | 5.35 µs | 4.94–6.48 µs | 8.0% | 2.31x |

### 4.2 旧后端 zd_proot（run-as 同一 rootfs/夹具，25 样本；非 untrusted_app/seccomp 2）

| 场景 | zd_proot 中位数 | 最小–最大 | CV | zd_proot/原生 | zd_sv/zd_proot |
|---|---:|---:|---:|---:|---:|
| open_close | 266.46 µs | 212.07–292.19 µs | 6.8% | 113.61x | 0.06x |
| stat | 223.83 µs | 45.62–278.08 µs | 43.1% | 149.93x | 0.06x |
| readlink | 370.26 µs | 74.16–480.15 µs | 48.7% | 129.90x | 0.03x |
| open_read_close | 277.60 µs | 123.78–319.39 µs | 16.7% | 38.69x | 0.06x |
| walk_2000 | 246.91 µs | 60.43–355.06 µs | 49.9% | 50.07x | 0.06x |
| exec_100 | 60.947 ms | 56.424–65.445 ms | 4.0% | 50.32x | 0.10x |
| mt_open_4x | 91.65 µs | 45.80–112.01 µs | 17.3% | 39.49x | 0.06x |

### 4.3 每次独立重复的中位数（每次取 5 个计时轮中位数）

| 场景 | native R1/R2/R3/R4/R5 | zd_sv R1/R2/R3/R4/R5 | zd_proot R1/R2/R3/R4/R5 |
|---|---|---|---|
| open_close | 11.01 / 2.29 / 2.15 / 2.80 / 2.24 µs | 58.10 / 13.10 / 14.14 / 14.80 / 15.26 µs | 275.69 / 268.27 / 248.74 / 266.46 / 270.76 µs |
| stat | 6.12 / 1.50 / 1.49 / 1.47 / 1.38 µs | 56.75 / 13.74 / 13.78 / 13.84 / 14.57 µs | 223.83 / 53.29 / 218.79 / 260.88 / 167.60 µs |
| readlink | 4.97 / 2.85 / 2.40 / 3.07 / 2.12 µs | 7.38 / 9.78 / 10.33 / 10.08 / 10.47 µs | 471.77 / 434.38 / 82.25 / 84.49 / 451.33 µs |
| open_read_close | 12.43 / 6.47 / 5.75 / 7.17 / 7.77 µs | 12.95 / 18.63 / 17.68 / 16.96 / 16.92 µs | 277.60 / 259.53 / 287.76 / 271.89 / 308.64 µs |
| walk_2000 | 10.18 / 5.25 / 4.85 / 4.44 / 4.84 µs | 12.70 / 14.56 / 14.77 / 14.66 / 15.17 µs | 322.30 / 312.35 / 71.56 / 78.26 / 263.38 µs |
| exec_100 | 3.071 / 0.731 / 0.870 / 2.007 / 1.126 ms | 8.551 / 5.788 / 6.094 / 5.744 / 5.897 ms | 61.821 / 59.176 / 61.387 / 62.213 / 60.934 ms |
| mt_open_4x | 4.71 / 2.07 / 2.37 / 2.02 / 2.32 µs | 5.87 / 5.07 / 5.51 / 5.19 / 5.24 µs | 91.65 / 80.06 / 90.29 / 94.78 / 95.60 µs |

### 4.4 原始证据账（本地文件，未提交入库）

| 文件 | 大小 | SHA-256 |
|---|---:|---|
| `%TEMP%\zd_r8_probe_frozen\app_result.txt` | 13,491 B | `751f70ffa8ba700826c1c3163ba2d1830625acf167558c0ab963840a173ee11e` |
| `%TEMP%\zd_r8_bench\r1_app\bench_result.txt` | 22,484 B | `2395ebb280b297467d0c602b68efba24d5bc03093b93d115de36f73c4baeeca8` |
| `%TEMP%\zd_r8_bench\r2_app\bench_result.txt` | 22,474 B | `82ba67aae55ecd800be2127a6b572dd8711c9fa1848ae83603f3ac35c1861464` |
| `%TEMP%\zd_r8_bench\r3_app\bench_result.txt` | 22,477 B | `15781846fe0120d0877a6485247039d58540f4232fd7bf4a687e229882678208` |
| `%TEMP%\zd_r8_bench\r4_app\bench_result.txt` | 22,475 B | `1e213e477a11c70aa625ea7595846e2a9c3e359559d0e690b22337e178864abb` |
| `%TEMP%\zd_r8_bench\r5_app\bench_result.txt` | 22,481 B | `ef8b965cb726938270b6edc44a916c8e41f9debc2c56a65c316001fc04af167b` |
| `%TEMP%\zd_r8_bench\r1_old\old_result.txt` | 6,695 B | `b3c76ac3f327e1af1d8a362fdebc1135227db7bb10ce5cb7af84b1990e370334` |
| `%TEMP%\zd_r8_bench\r2_old\old_result.txt` | 6,694 B | `b9a915723087b5c1bd705ab28d8e6672dc0a42f8826fe848ed79445af1066246` |
| `%TEMP%\zd_r8_bench\r3_old\old_result.txt` | 6,691 B | `ae0a5ae91bd245e7a7b6c429dca20e64c84b3c50b147285d4bbf020ed76add39` |
| `%TEMP%\zd_r8_bench\r4_old\old_result.txt` | 6,693 B | `af5fbba19098efce8bcbe1d61408c75455b3711ac985a26f11ac021967a842d3` |
| `%TEMP%\zd_r8_bench\r5_old\old_result.txt` | 6,695 B | `d71bd8e81816eacad57a01d42f9dc2b582fc266d40466ce5ed16898b4e6c13ab` |
| `%TEMP%\zd_r8_bench\baseline_raw_timed.csv` | 26,739 B | `88d379917c25bbe04aa505069015848f0d2c13e920b72bd469f22cfc490d9272` |
| `%TEMP%\zd_r8_bench\baseline_summary.json` | 23,527 B | `22d061be2a4294e50c6d126239cca623f73a4dbb2c44df0fb8a25c963b8ece26` |
| `%TEMP%\zd_r8_bench\baseline_summary.md` | 4,000 B | `b2c004919f52b33416e10ae6e65c7da530391fe85aa603eb2c5602b42d149180` |

温度/时间日志：`%TEMP%\zd_r8_bench\env.log`；旧后端夹具脚本：`%TEMP%\zd_r8_old_suite.sh`；汇总脚本：`%TEMP%\zd_r8_summarize.py`。设备上生成的 `files/rootfs/bench`、`files/rootfs/tmp/zd_r8_old`、`/data/local/tmp/zd_r8_old` 已清理，设备内 `files/libzd_sv.so` 仍为 `10c4db1e…2b5540`。

## 5. 这些数能说什么、不能说什么

**能说：**

- 冻结版代码 `0b849c0` + 文档 `baf7041` 的 arm64 库 `10c4db1e…2b5540` 在真机 App 域通过完整探针（新 `app_result.txt` 13,491 B / `751f70ff…ee11e`），`ALL_EXIT_OK=1`、`PROBE_DONE=1`。
- 在同一台 PGT-AN10、同一 Debian 13.8 rootfs、同一夹具与同一轮数口径下，冻结版有了可复现的对照读数：zd_sv 相对原生七场景中位数为 2.31x–9.63x（`exec_100` 4.87x），绝对中位数如 `open_close` 14.98 µs、`stat` 14.37 µs、`exec_100` 5.900 ms；R1 首次 App 重复及 `exec_100` 波动大，已保留每轮原始值并给范围/CV，不拿单轮或最好轮下结论。
- 旧后端本轮实际跑的是 v0.2.7 钉住的 `zd_proot`（`c6571196…da6a4`），在同一 App UID/rootfs/夹具的 `run-as` 上下文下中位数为 38.69x–149.93x 原生，故同口径对照中 zd_sv 中位数约为 zd_proot 的 0.03x–0.10x；这是带上下文差异的对照参考，不是同域公平结论。

**不能说：**

- 不能说基线通过就代表可以替换 proot / `zd_proot`，也不能把 zd_proot 的 `run-as` + `Seccomp:0` 读数当成与 App 域 `untrusted_app_34` + `Seccomp:2` 完全同域的结论；冻结探针无旧后端 App 域模式，这是本轮已知限制。
- 不能声称本轮实现了同一调用内三后端逐轮轮换：冻结探针一次调用内固定 native→zd_sv；本轮仅交替 App 双后端组与旧后端组的前后顺序并轮换旧后端场景顺序。
- 不能把 R1 单独剔除或只取最好轮；不能把 `exec_100` 单场景波动外推成全局结论；不能把独立 `BENCH_STATS_SECTION` 的统计混入正常性能读数；本轮未调参、未做 `RESOLVE_CACHED`、未改热路径、未设回归阈值。
- 不能宣称安全沙箱、现代工具链 Android 完整矩阵通过、16KB 运行时验证（仅有 ELF 对齐/编译检查）、P1-C App 域阻塞清位路径验证（静态核对，路径不可达）、CLOEXEC 裸 `EBADF`、共享 `/proc/self/maps`、guest `/proc/self/fd/<n>`、fd 型元数据 trap、`io_uring_enter` 临时 sigset、`postinst`/联网安装/rootfs 包重建签发已通过；未进入 APK/`jniLibs`、未改生产 `zd_proot`、未改 `main`/`v0.2.7`、未 push。

## 6. 未跑项与残余

- 现代工具链完整 Android 矩阵：未跑；本轮未重做 prior-art/proot 全表/云主机对照；冻结版 16KB 内核运行时未验（仅编译与 ELF 对齐）。
- P1-C 阻塞清位路径：仍按既有口径不可达/未验证；CLOEXEC 裸 `EBADF`、共享 `/proc`、guest `/proc/self/fd/<n>`、fd 型元数据未 trap、`io_uring_enter` 临时 sigset 不可达、postinst/联网安装/rootfs 包重建签发等未验。
- 旧后端未在真实 App 进程域（`untrusted_app_34` + seccomp 2）内跑（冻结探针无此模式）；本轮无同调用内三后端轮换；rootfs 未做 808MB 全树 digest（仅版本标识与元数据 hash）。
- 下一步等待用户看这份基线后再决定是否进入热路径优化；冻结版本轮不顺手改任何代码、探针或参数。