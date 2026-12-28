DONE

# zd_sv 热路径优化报告（2026-12-28）

> 结论：**主判据通过，冲刺目标达成**。在 `perf/zd-sv-hotpath-20261228` 分支上，先提交 docs-only 协议、再做独立 `ZD_SV_STATS=1` 剖面与最小候选 v2 实现；四臂同轮（`native`／冻结 v1／优化 v2／旧后端 v0.2.7 自研生产 `zd_proot`）同 App 域实测六场景（不含 `exec_100`）`v2/v1` 几何平均 **0.6898**（整体降耗 **31.02%**，满足 ≤0.80 且达到 ≤0.70 冲刺目标），6/6 场景单独 ≤0.85，最差场景 0.763（≤1.05），六个改善场景均在 5/5 次独立重复同向（要求 ≥4/5）。`exec_100` 单列 `v2/v1=0.961x`（快 3.9%，3/5 重复更快），未出现慢 >10% 且方向一致，不触发停查。真机 App 域完整探针硬门与新对抗回归均通过。冻结代码、冻结库与冻结 tag 未动；仅本地提交，未 push。

## 1. 边界、冻结对象与分支

- 起点：`proto/zd-sv` 的 `f6cf1212baed2310b9a458a07fd2b55f23069bf2`；本地 perf 分支 `perf/zd-sv-hotpath-20261228`，独立 worktree `C:\Users\guoli\AndroidStudioProjects\wt-zd-sv-hotpath`。
- 冻结对象（未改）：代码 `0b849c0` + 文档 `baf7041`；冻结记录提交 `eb28de8`；本地 annotated tag `accept/20261228/zd-sv-prototype` 仍指向 `eb28de8`；冻结版 arm64 `libzd_sv.so` 90,952 B / `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`；x86_64 仅编译检查 5,840 B / `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`。
- 旧后端：v0.2.7 仓库既有自研生产 `zd_proot`（**不是第三方 proot**），`terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so`，785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`。
- 主工作树 `proto/zd-sv` 仍为 `f6cf1212baed2310b9a458a07fd2b55f23069bf2`；`main` 仍为 `a7e99299a6f271711e0e21faa8defad78c5cf2ec`；`v0.2.7` 仍为 `e49fad417676236032cf87ac959ded5a24fbb183`；主工作树既有 `docs/FEATURE-LEDGER.md` WIP 与 `.workbuddy/`、`.worldbook/`、`docs/ZD-GUI-DISPLAY-BRAINSTORM.md`、`docs/ZD-SV-PRIOR-ART.md`、`docs/ZD-VT-PRIOR-ART.md` 未纳入、未覆盖、未删除。
- 边界遵守：只做热路径优化；未扩大 trap 覆盖，未改路径/信号/exec 语义，未放松白名单或隔离规则；未做契约固化、vPTY、Rust 化或生产接入；未改冻结 tag/库；未 push、未合 `main`、未动 `v0.2.7`/`vPTY`。benchmark-only 夹具只留在独立本地分支 `bench/zd-sv-hotpath-20261228`，未合入 `proto/zd-sv` 或冻结对象。

## 2. 提交链与改动摘要（file:line）

### perf/zd-sv-hotpath-20261228（本地，未 push）

| 顺序 | 提交 | 类型 | 文件:行与改动摘要 |
|---|---|---|---|
| 1 | `ed8c0df8e4b2f53035f2a3792504f36b73aa6e36` | 协议（docs-only） | `docs/ZD-SV-HOTPATH-PROTOCOL-20261228.md:1-88`：写死主判据、冲刺目标、四臂轮换与场景偏移、25 样本口径、同域身份校验、先剖面后动手、正确性硬门、止损与证据路径。 |
| 2 | `71a093086a9330f35d8e0297a3cf3c88e964535e` | 实现 | `tools/zd-sv/zd_sv.c:3901-4050` 新增 4 个第一方 fast helper：`zd_fast_simple_rel`（简单绝对路径/无 `.`/`..`/重复尾斜杠/组件≤255/保护 bind 拒绝，选 rootfs 或普通 bind fd）、`zd_fast_open_simple`（一次 `openat2` + `RESOLVE_BENEATH|NO_SYMLINKS|NO_MAGICLINKS|NO_XDEV`）、`zd_fast_stat_simple`（`O_PATH` openat2 + `fstat` + `zdsv_user_write`，按 follow 区分 stat/lstat）、`zd_fast_readlink_simple`（父路径 O_PATH openat2 + 最终分量 readlinkat）；`tools/zd-sv/zd_sv.c:5817-5840` 在公共路径 handler 的 `openat`/`newfstatat`/`readlinkat` 入口（`empty_fd_op` 之后）尝试快速路径，任何失败/符号链接/挂载点/非法 flags/内核不支持全部返回 0 回退原 `resolve_at()`；总改动 +175 行。 |
| 3 | `0cb756059930a9796691170012f5ab66591e0f53` | 回归 | `tools/zd-sv/hotpath-adv-test.c:1-345`：新增独立 App 域对抗回归；`worker` 在 `:69-122`（8 线程 ×120 轮改名/删除/软链接变更/读写校验），`main` 在 `:145-337`，覆盖基础 flags/尾斜杠既有语义（`:157-174`）、软链接变更/dangling/循环/O_NOFOLLOW/O_EXCL（`:176-207`）、改名/删除/目录软链接引用变更（`:209-228`）、bind `/dev/shm`、`/dev/null`、`/proc` 策略与 `..`（`:230-242`）、相对 dirfd `openat`/`fstatat`/`readlinkat`（`:244-275`）、越界/宿主哨兵/长路径/符号链接逃逸（`:277-304`）、坏 guest 指针 EFAULT（`:306-317`）、8 线程并发（`:319-337`）。 |
| 4 | `2b52b16cf1ac1f65da30c20be82af740594544c4` | 测量记录（docs-only） | `docs/ZD-SV-HOTPATH-MEASUREMENT-20261228.md:1-67`：机器汇总表、四臂身份/环境校验说明、R1–R5 原始结果/CSV/JSON/Markdown/环境日志/剖面/v2 探针/对抗回归的字节数与 SHA-256。 |
| 5 | 本次报告提交（见 `git log` 顶层） | 报告（docs-only） | 本文件 `docs/ZD-SV-HOTPATH-OPT-20261228.md:1` 起。 |

### benchmark-only 分支（独立测试夹具，不并入 perf，本地未 push）

- 分支 `bench/zd-sv-hotpath-20261228`，基于既有 benchmark-only 提交 `dbd753b6be04d7578d0faf9ea1f2017feff89439`；提交 `809baaeebeaf2ea16b81d2b0a9a84766f0a04d67`（`test(zd-sv): add four-arm same-domain hotpath harness`）。
- worktree：`C:\Users\guoli\AppData\Local\Temp\zd_r8_hotpath_harness_wt`。
- 改动：`tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`（仅新增 `zd_mode=bench4` 四臂入口、`zd_mode=hotadv` 对抗回归入口与 v1/v2/zd_proot 身份校验，原 probe/bench/bench3 路径未改）；`tools/zd-sv/probe/build-probe.sh`（benchmark-only 测试 APK 额外打包 v2 作为 asset、编译 `libzd_adv.so`，校验 v1/v2/proot/bench 钉住哈希；不触碰冻结探针逻辑）；`tools/zd-sv/bench4_summary.py`（四臂汇总与严格校验）。
- 四臂 harness 测试 APK：`harness_build\zdsv-probe.apk`，1,422,441 B / `51bcee8f6cc93d67bf20066a21bfb5f21f2838c1d8f70374272ce44ceccce02f`；`adb install -r` 覆盖安装，保留原包数据/rootfs 与 UID 10161。

## 3. 先剖面后动手：v1 独立 `ZD_SV_STATS=1` 剖面读数

- `env_profile_pre.log`：2026-12-28 16:29:27 +0800，`load average: 14.14, 14.35, 14.21`，AC/USB 接入、电量 100%、温度 24.0°C、亮度 15。该次为独立、非计时剖面（`ZD_SV_STATS=1`），不混入任何计时样本。
- 原始日志：`profile_pre\bench_result.txt`（10,266 B / `be4262fdca5b219132578ad87afaf7ee6dd7665d94a4b3f5f30c76633449c687`），`profile_pre_run.log`（3,999 B / `19e1eeb4b533c76b6c92d431e9e4c3e78fc0dfe4f7fa71d1cd34f05d1b7baea7`）。

| 场景 | traps | resolve | steps | 主要 syscall 计数（`ZD_SV_STATS`） |
|---|---:|---:|---:|---|
| open_close | 20,025 | 10,010 | 30,018 | openat=10006, newfstatat=1, readlinkat=0, exec=1 |
| stat | 10,025 | 10,010 | 30,018 | newfstatat=10001, openat=6, exec=1 |
| readlink | 10,025 | 10,010 | 30,018 | readlinkat=10000, openat=6, exec=1 |
| open_read_close | 6,025 | 3,010 | 9,018 | openat=3006, exec=1 |
| walk_2000 | 6,337 | 6,133 | 24,384 | newfstatat=6061, openat=69, fdlookup=126, exec=1 |
| exec_100 | 25 | 10 | 18 | openat=6, newfstatat=1, exec=1 |
| mt_open_4x | 24,019 | 11,959 | 35,301 | openat=11989, newfstatat=1, exec=1 |

- 主耗时判断：v1 对 10,000 次 `open_close` 产生 20,025 traps、10,010 次 resolve、30,018 steps（约 3 steps/路径）：`resolve_at()` 每个路径组件都要重复做 `readlinkat` 以及 `O_PATH` 打开/关闭，并伴随 `process_vm_readv`/`gettid` 等安全拷贝与读回；`open_close` 每迭代约 2 个 trap，`stat`/`readlink` 约 1 trap/迭代，`walk_2000` 与 `mt_open_4x` 主要是组件级重复解析成本。候选方向因此限定为“缩短/减少重复路径解析、降低安全拷贝/内核往返”，未扩大 trap 覆盖，也未改语义。

## 4. v2 构建与正确性硬门

### 4.1 构建

- 构建 flags 与冻结版一致：NDK `27.2.12479018`，`aarch64-linux-android35`，`-O2 -fno-stack-protector -fno-builtin -Wl,-z,max-page-size=16384 -shared -fPIC`。
- 优化版 v2 arm64：`libzd_sv.so` **93,184 B** / SHA-256 **`2f29373170cde6a7602e20313b86c4c434e50797c66941b4f2c1e6fad812a92a`**；`llvm-readelf -l` 实测 4 个 LOAD 对齐均为 `0x4000`（16 KB 页对齐）。
- x86_64 仅编译检查：`probe_v2b\x86_64\libzd_sv.so` 5,840 B / `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（仍为 fail-closed 桩，未做 x86_64 运行时验证）。
- 实现为无状态快速路径，**未引入缓存、未新增第三方依赖**；因此无缓存失效/泄漏问题，也无“开关开/关两臂”分支（快速路径默认启用，已先通过下方完整探针与对抗回归再进入测量）。正确性失败的任何快速尝试均回退冻结版 `resolve_at()`，包括符号链接、挂载点/跨 bind、非法 flags、内核不支持等。

### 4.2 完整真机 App 域 `run-probe.sh` 硬门

最终 v2 库的完整探针结果：`probe_v2b\app_result.txt`（13,491 B / `37d42e70d3787ef52619d04945b46b5c7cfdd1e5757b3be6e4013c0d5833e7da`）；运行日志 `probe_v2b_run.log`（19,135 B / `51f3dfebf782fd2357c3d1530a813323f5169d24bc4667b43012cad7b3daedd1`）。

- 头部身份：`APP_ABI=arm64-v8a`、`APP_UID=10161`、`APP_DOMAIN=u:r:untrusted_app_34:s0:c161,c256,c512,c768`、`APP_SECCOMP=NoNewPrivs: 0; Seccomp: 2; Seccomp_filters: 1;`。
- 结果标记：`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
- 回归标记全部出现：`ZD_SV_REVIEW4_REGRESS_OK`、`ZD_SV_REVIEW5_REGRESS_OK`、`ZD_SV_REVIEW6_REGRESS_OK`、`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_GAPS_SMOKE_OK`、`ZD_SV_INSTALL_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK`。
- 退出码：`BINDS_DUP_GUEST_EXIT=127`、`BINDS_DUP_HOST_EXIT=127`、`BINDS_ROOTFS_ALIAS_EXIT=127`；`APT_EXIT=0`、`DPKG_EXIT=0`、`PYTHON_EXIT=0`、`PY_MP_EXIT=0`、`NODE_EXIT=0`、`NPM_EXIT=0`、`PY_SCRIPT_EXIT=0`、`UV_EXIT=0`；`SMOKE_EXIT=0`、`SMOKE_FULL_EXIT=0`、`SMOKE_MT_EXIT=0`、`SMOKE_EXEC_EXIT=0`、`SMOKE_GAPS_EXIT=0`、`SMOKE_INSTALL_EXIT=0`、`SMOKE_PATHS_EXIT=0`、`SMOKE_PATHFUZZ_EXIT=0`、`SMOKE_POLICY_EXIT=0`、`DIAG_EXIT=0`、`TRUE_EXIT=0`、`ECHO_EXIT=0`、`BASH_C_EXIT=0`、`BUSYBOX_EXIT=0`。
- 路径模糊：`PATHFUZZ_ROUNDS=420`、`PATHFUZZ_CASES=948`、`PATHFUZZ_COV_CELLS=501`、`PATHFUZZ_ESCAPE_MATRIX_OK=1`、`PATHFUZZ_BLOCKERS_OK=1`、`PATHFUZZ_GUEST_OPS_OK=1`；`POLICY_CHECKS=50`。
- 开发中首次完整探针（`probe_v2\app_result.txt`，13,540 B / `46afdc61bf6bcad1fb4e96d1771d9db2b6d99999d6e1ef936f7c65f646231a92`）曾在 `SMOKE_PATHFUZZ` 报 2 项失败：`PF_FAIL escape_sym1_stat`、`PF_FAIL escape_sym6_stat`。根因是 `follow=1` 的 stat 快速路径使用 `O_PATH|O_NOFOLLOW`，使 `openat2` 把符号链接本身打开为 symlink fd；修正为向 `zd_fast_stat_simple` 传 `follow`（`follow=1` 不带 `O_NOFOLLOW`，让内核 `RESOLVE_NO_SYMLINKS` 返回 ELOOP 并回退原解析器；`follow=0` 保留 `O_NOFOLLOW` 取 lstat 语义）后重新构建并复跑完整探针，全部通过。失败日志保留未删。

### 4.3 新对抗回归（`zd_mode=hotadv`，App 域实测）

- 原始结果：`hotadv\hotadv_result.txt`（5,125 B / `bfd648d0d71c6e27ad34ed18c67d4f150429d1773c4da9628039d12791f3a025`）；测试二进制 `harness_build\arm64\libzd_adv.so`（440,456 B / `270404bf4f8f034b7d1fab5006caebdbf49c8a5909adc5fdf39753a81c81e18f`）。
- 在真实 App 域（harness UID 10161、`u:r:untrusted_app_34:s0:c161,c256,c512,c768`、App `Seccomp:2; Seccomp_filters:1`）下，用同一份 `/tmp/zd_hot_adv` 测试目录分别对冻结 v1 与优化 v2 各跑一次：
  - v1：`HOTPATH_ADV_CHECKS=1019`、`HOTPATH_ADV_FAILS=0`、`HOTPATH_ADV_OK`、`HOTADV_ARM_V1_OK=1`；其中 8 线程并发 `HOTPATH_MT checks=960 fails=0`。
  - v2：`HOTPATH_ADV_CHECKS=1019`、`HOTPATH_ADV_FAILS=0`、`HOTPATH_ADV_OK`、`HOTADV_ARM_V2_OK=1`；其中 8 线程并发 `HOTPATH_MT checks=960 fails=0`。
- 覆盖：简单路径 open/stat/lstat/readlink 与 `O_CREAT|O_EXCL`/`O_NOFOLLOW`；`/tmp/zd_hot_adv/file.txt/` 尾随斜杠的既有行为（冻结版词法归一化会去尾斜杠，v1/v2 均 `stat` 成功，记为 legacy parity，不是 v2 改变语义）；软链接换目标、换为普通文件、dangling、循环、父目录软链接改指向；目录/文件改名与删除后旧路径 ENOENT、新路径可读；bind `/dev/shm`、`/dev/null`、`/proc/self/status` 放行与 `/proc/self/attr/current` 拒绝、`/dev/../etc/debian_version` 归一化；相对 dirfd 的 `openat`/`fstatat`/`readlinkat`、dirfd 内软链接/`..`、软链接变更；宿主侧逃逸哨兵 `files/zd_sv_escape_guard` 不可经 `/../zd_sv_escape_guard`、`/system/build.prop`、深层 `..` 或符号链接访问，超长组件返回 `ENAMETOOLONG`；坏 guest 指针在 stat/readlink/open 快速路径返回 `EFAULT`；8 线程 ×120 轮并发改名/删除/软链接变更/读写全部一致。

## 5. 四臂同轮同域测量

### 5.1 协议、环境与身份证据

- 四臂：`native`、冻结版 `zd_sv`（v1）、优化版 `zd_sv`（v2）、旧后端 v0.2.7 自研生产 `zd_proot`。四臂均由 App 进程 `ProcessBuilder` 启动；`run-as` 只用于每轮删旧结果文件与读取结果文本，未用于启动或包裹任何测量进程；未用 root，未关 seccomp/SELinux，未换宽松域。
- 设备与环境（`fourarm\env.log`、`fourarm\run_all.log`）：`AD3J023824001723`，HONOR `PGT-AN10`，Android 17 / API 37，`arm64-v8a`，`PAGE_SIZE=4096`，内核 `5.15.194-android13-8-gd1cdcc28f0f7 #1 SMP PREEMPT Tue Nov 3 08:40:08 UTC 2026 aarch64`。AC 与 USB 接入、电量 100%、充电状态 2；开始温度 25.0°C，R1–R5 期间 25.0–26.0°C；屏幕亮度 15（`screen_brightness_mode=1`）；每轮前 load average 15.13–16.19（记录为设备实时负载，未清后台）；探针 Activity 前台。
- 同一 rootfs（App 私有 `files/rootfs`；每次重复 harness 输出并经汇总脚本校验）：`etc/zhengdao-rootfs.info` `2d0769e608608d9b0dff44e3d78c9427c1e270937535c0bd71cdfbb842041891`；`var/lib/dpkg/status` `7ffe973c6b4a208e05b579dc3ef0b032ddc6325b51df00d931073c930fd0601e`；`etc/debian_version` `3bb928134ac9aa360aadc2ccefaf74fac5a5bf251b2e5e3aa25a92b85321e030`；`etc/os-release` `dc9c3051d3ba0ff2fd430e1698fa4e223e4a20625fbc200975cb5c3ed56dff79`。
- 夹具：`libzd_bench.so` 432,776 B / `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`（每次重复钉住哈希校验）。`libzd_sv_launch.so` 6,496 B / `3cfd74ade24d24f674eafe8980ead8c494251726526c61f547f812622e4edf4a`；`libzd_ident.so` 424,840 B / `2b8681544dc15aa07fb720b40f051cf2e01958474afa9c75249d29a7e85c3997`。
- 每轮记录并校验库哈希：v1 90,952 B / `10c4db1e…2b5540`；v2 93,184 B / `2f29373170cde6a7602e20313b86c4c434e50797c66941b4f2c1e6fad812a92a`；zd_proot 785,960 B / `c6571196…da6a4`。
- 轮换：R1 `native → v1 → v2 → zd_proot`（场景偏移 0）；R2 `zd_proot → v2 → v1 → native`（偏移 2）；R3 `v1 → v2 → zd_proot → native`（偏移 4）；R4 `v2 → v1 → native → zd_proot`（偏移 6）；R5 `zd_proot → native → v2 → v1`（偏移 1）。每轮 4 后端 × 7 场景 × (1 预热 + 5 计时) = 168 段；5 份原始文件共 840 段，其中 700 个计时样本（25 计时样本/后端/场景）与 140 个预热样本全部保留。
- 身份校验（R1–R5 每轮 4 后端各一次，共 20 次，全部 `uid_ok=1`、`domain_ok=1`、`seccomp_ok=1`）：`native` 为 UID 10161、`u:r:untrusted_app_34:s0:c161,c256,c512,c768`、`Seccomp:2; Seccomp_filters:1; NoNewPrivs:0`；v1/v2 为 App 进程内 `LD_PRELOAD`，guest 读 `attr/current` 按冻结版既有 `/proc/self` 白名单返回 `ERR_OPEN`，以同进程 App 域（harness `HARNESS_DOMAIN=u:r:untrusted_app_34:s0:c161,c256,c512,c768`）+ UID 10161 + 实测 `Seccomp:2; Seccomp_filters:2; NoNewPrivs:1` 校验；旧后端 `zd_proot` 为 UID 10161、**真实** `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（非 `runas_app`）、`Seccomp:2; Seccomp_filters:2; NoNewPrivs:1`（非 `Seccomp:0`）。脚本对旧后端域/seccomp 不符会中止并写 `BENCH_BLOCKED=old_backend_domain_or_seccomp_mismatch`；本轮未触发，5/5 次全部通过。
- `ZD_SV_STATS` 在正式计时中从未设置（默认关闭）；统计只用于前述独立非计时剖面。

### 5.2 七场景原始汇总（25 个计时样本/后端/场景；µs 或 exec ms；CV=样本标准差/中位数）

| 场景 | native 中位数（最小–最大，CV） | v1 中位数（最小–最大，CV） | v2 中位数（最小–最大，CV） | zd_proot 中位数（最小–最大，CV） |
|---|---:|---:|---:|---:|
| open_close | 3.916 µs（2.280–4.952，20.2%） | 15.759 µs（13.250–17.640，7.1%） | 10.155 µs（7.307–11.540，11.1%） | 64.981 µs（54.671–83.588，12.4%） |
| stat | 3.116 µs（2.023–3.816，17.0%） | 15.284 µs（13.991–17.652，5.8%） | 8.468 µs（6.753–9.682，8.2%） | 48.480 µs（39.412–64.267，14.3%） |
| readlink | 3.022 µs（1.492–4.240，20.7%） | 10.295 µs（9.084–11.429，5.1%） | 7.860 µs（5.886–9.459，10.1%） | 93.600 µs（77.241–107.945，9.5%） |
| open_read_close | 7.541 µs（3.634–10.250，23.4%） | 17.628 µs（15.498–20.227，6.8%） | 12.559 µs（10.029–14.461，8.1%） | 64.469 µs（59.509–93.256，16.6%） |
| walk_2000 | 5.505 µs（4.105–6.641，11.5%） | 15.294 µs（11.061–17.051，10.4%） | 11.117 µs（8.481–12.914，11.0%） | 71.646 µs（50.698–106.530，20.7%） |
| exec_100（单列） | 1.261 ms（0.712–1.713，20.9%） | 4.796 ms（3.969–7.007，13.0%） | 4.610 ms（3.535–6.995，20.5%） | 25.915 ms（19.811–30.189，8.7%） |
| mt_open_4x | 2.178 µs（0.944–2.731，18.0%） | 5.221 µs（4.921–6.222，6.2%） | 3.984 µs（3.671–5.075，8.0%） | 26.234 µs（22.830–27.592，5.3%） |

### 5.3 同轮比值与门禁判读

| 场景 | v2/v1 | v1/native | v2/native | zd_proot/native | zd_proot/v2 | v2 更快重复（/5） |
|---|---:|---:|---:|---:|---:|---:|
| open_close | 0.644x | 4.024x | 2.593x | 16.593x | 6.399x | 5/5 |
| stat | 0.554x | 4.904x | 2.717x | 15.557x | 5.725x | 5/5 |
| readlink | 0.763x | 3.407x | 2.601x | 30.971x | 11.909x | 5/5 |
| open_read_close | 0.712x | 2.337x | 1.665x | 8.549x | 5.133x | 5/5 |
| walk_2000 | 0.727x | 2.778x | 2.020x | 13.016x | 6.445x | 5/5 |
| exec_100（单列） | 0.961x | 3.804x | 3.657x | 20.554x | 5.621x | 3/5 |
| mt_open_4x | 0.763x | 2.398x | 1.829x | 12.047x | 6.585x | 5/5 |

- **主判据（六场景，不含 `exec_100`）**：`v2/v1` 几何平均 **0.6898**（整体降耗 **31.02%**，≤0.80 通过；≤0.70 冲刺目标通过）；单独 ≤0.85 场景 **6/6**（要求 ≥4/6）；任一场景最差 **0.763**（≤1.05，无慢 >5% 场景）；六个改善场景每场景均 **5/5** 次独立重复同向（要求 ≥4/5）。主判据全部满足，记为**达标**。
- **`exec_100` 单列**：v2 中位 4.610 ms vs v1 4.796 ms，`v2/v1=0.961x`（快约 3.9%）；v2/v1 的 CV 为 20.5%/13.0%，范围 3.535–6.995 ms / 3.969–7.007 ms 有重叠；5 次独立重复中 v2 较快 3/5，未出现“慢 >10% 且重复方向一致”，不触发停查；不声称 `exec_100` 为改善点。
- **四臂同轮声明**：上表所有 `native`、`v1`、`v2`、`zd_proot` 数字均来自本轮同一批 R1–R5 四臂同域数据，未与上一份基线或上一轮旧后端数字拼接计算倍数。`zd_proot/v2` 为旧后端相对优化版 v2 的比值；旧后端仍是 v0.2.7 自研生产 `zd_proot`，不是第三方 proot。

## 6. 前一份基线可比性与证据

- 与上一份基线 `f6dae44` 及上一轮旧后端同域报告（`dbd753b`）**同设备、同 rootfs、同夹具、同场景协议**，但**不是同条件**：本轮是四臂同轮（新增 v2 与同轮冻结 v1）；环境记录为亮度 15（上一轮旧后端报告记录亮度 25/255）、温度 25–26°C（上一轮 21–22°C）、load average 15.13–16.19（上一轮 13.79–15.97），且时间/设备实时负载不同。故上一份基线及上一轮旧后端数字只能作历史参考，**不能**与上一轮数字拼接算公平倍数；公平结论只使用本轮四臂同轮数据（例如本轮 `zd_proot/v2` 为 5.13x–11.91x，`exec_100` 为 5.62x，全部来自同一轮四臂）。
- 原始证据根目录：`C:\Users\guoli\AppData\Local\Temp\zd_r8_hotpath_bench\`（完整 SHA-256/字节数 manifest：`evidence_hashes.txt`，以及测量记录的 `docs/ZD-SV-HOTPATH-MEASUREMENT-20261228.md`）。关键文件：
  - 四臂原始结果：`fourarm\r1_bench4_result.txt`…`r5_bench4_result.txt`（各 33,631–33,639 B；哈希见测量记录 §原始证据表）；`fourarm\raw_all.csv`（42,488 B / `0de23dfeadea37f82e995bc969dadb60cb09891f3482e303a1d9227243e290b4`，含预热+计时）、`fourarm\raw_timed.csv`（35,460 B / `2ab4004bd20d6601c7ff77aa00fb471aa4792eb798fd1dfd0893fb36ddc9d2a7`，仅计时）、`fourarm\summary.json`（32,612 B / `f40ee72ac3819314ea5e11767fbc8c71a37f3481b8a6ba7afb4c1b6e5ae42d14`）、`fourarm\summary.md`（3,944 B / `63dd7a111017ce158eb24b059b066d261ecaf9de93fc650afff65892410c744d`）。
  - 环境与轮次日志：`fourarm\env.log`（979 B / `27a5a52a50b69d184cdc8bbecafc1d45a102f85dde1c9291644fe0ec58d858a6`）、`fourarm\run_all.log`（2,215 B / `546d891c366e339e9223e94317e27ffbe3332427dffa2a9cdd7e2445de336987`）、`fourarm\run_one.ps1`（2,614 B / `d3e423cac2109da185baef402a72228b909d46f90c399fbd8680834766a543fd`）。
  - 独立剖面：`profile_pre\bench_result.txt`（10,266 B / `be4262fdca5b219132578ad87afaf7ee6dd7665d94a4b3f5f30c76633449c687`）、`profile_pre_run.log`（3,999 B / `19e1eeb4b533c76b6c92d431e9e4c3e78fc0dfe4f7fa71d1cd34f05d1b7baea7`）、`env_profile_pre.log`（250 B / `2a08fd8744c0f91f564be3474bfaf2b7cc978ab2e87b1825a1c275ee5a3857bb`）。
  - v2 探针与回归：`probe_v2b\app_result.txt`（13,491 B / `37d42e70d3787ef52619d04945b46b5c7cfdd1e5757b3be6e4013c0d5833e7da`）、`probe_v2b_run.log`（19,135 B / `51f3dfebf782fd2357c3d1530a813323f5169d24bc4667b43012cad7b3daedd1`）、`probe_v2\app_result.txt`（首次失败保留，13,540 B / `46afdc61bf6bcad1fb4e96d1771d9db2b6d99999d6e1ef936f7c65f646231a92`）、`hotadv\hotadv_result.txt`（5,125 B / `bfd648d0d71c6e27ad34ed18c67d4f150429d1773c4da9628039d12791f3a025`）。
  - 构建产物与测试包：`v1_build\libzd_sv.so`（90,952 B / `10c4db1e…2b5540`）、`probe_v2b\arm64\libzd_sv.so`（93,184 B / `2f29373170cde6a7602e20313b86c4c434e50797c66941b4f2c1e6fad812a92a`）、`probe_v2b\x86_64\libzd_sv.so`（5,840 B / `25c4e64c…a9e2`）、`harness_build\zdsv-probe.apk`（1,422,441 B / `51bcee8f6cc93d67bf20066a21bfb5f21f2838c1d8f70374272ce44ceccce02f`）、`harness_build\arm64\libzd_adv.so`（440,456 B / `270404bf4f8f034b7d1fab5006caebdbf49c8a5909adc5fdf39753a81c81e18f`）。

## 7. 实际墙钟

- 独立剖面环境记录时间：2026-12-28 16:29:27 +0800。
- 正式四臂测量：R1 16:56:57–16:58:03（约 66.7 s）；R2 16:58:23–16:59:32（约 68.1 s）；R3 16:59:44–17:00:49（约 64.6 s）；R4 17:01:00–17:02:08（约 67.9 s）；R5 17:02:17–17:03:23（约 66.4 s）；R1–R5 连续协议墙钟约 **386.5 s（6 分 27 秒）**，不含构建/探针/对抗回归时间。协议提交时间 16:27:45 +0800 至本报告整理时约 40 余分钟（含独立剖面、两次构建与完整探针、对抗回归、安装与五次四臂测量）。

## 8. 未做项、残余与声明边界

- 未做（按边界）：契约固化、vPTY、Rust 化/生产接入、扩大 trap 覆盖、改路径/信号/exec 语义、放松白名单/隔离、热路径进一步加码（最小候选一次即达标，未做第二次修正）、缓存/开关两臂（未引入缓存或开关）、改冻结库/tag、改 `main`/`v0.2.7`/`vPTY`、合并 benchmark-only 分支、push。
- 残余/限制：仅在设备 `AD3J023824001723`（PGT-AN10、Android 17、arm64-v8a、4KB 页）与本轮 rootfs/夹具上测得；未验证完整 Android 设备矩阵、16KB 运行时、P1-C 阻塞清位路径（探针仍如实保留 `P1C_IO_PGETEVENTS_THREAD_ENOSYS`／`BLOCK_PATH_UNVERIFIED` 记录，不能据此宣称 P1-C 通过）；未设置回归阈值；`exec_100` 波动较大且仅 3/5 重复同向，不作为改善声明；旧后端 `zd_proot` 使用既有基准 tracer 参数，不是完整生产 launcher 参数（未含 `--kill-on-exit`、`--link2symlink`、`-0`、`-w /root`、`-b home:/root`），且仍为 v0.2.7 自研生产 `zd_proot`，不是第三方 proot。
- 声明边界：本轮通过只代表冻结 v1 与优化 v2 在本次设备/rootfs/夹具/协议下有了可复现对照读数；**不代表**可以替换 proot 或生产 `zd_proot`，**不是安全沙箱**，不代表现代工具链完整 Android 矩阵、16KB 运行时或 P1-C 已通过。冻结代码 `0b849c0` 与文档 `baf7041`、冻结记录 `eb28de8`、tag `accept/20261228/zd-sv-prototype` 未动；未 push；benchmark-only 夹具与分支仍只在本地 `bench/zd-sv-hotpath-20261228`（`809baae`）。

## 验收并入补记（2026-12-28）

- 本报告记录的热路径 v2 已通过验收，并在本地 `proto/zd-sv` 以 `git merge --ff-only perf/zd-sv-hotpath-20261228` 并入：`f6cf121 → ed8c0df → 71a0930 → 0cb7560 → 2b52b16 → 5ff69ab → 808bbaf → 77ec870`；并入后代码树 HEAD 为 `77ec870`，随后追加 docs-only 状态更新提交（最终 `proto/zd-sv` HEAD 见 `git log` 最新一条；本补记随该 docs 提交落地）。**v2 是已验收并入 `proto/zd-sv` 的热路径优化版，不是新的冻结 tag**；v1 冻结对象仍为代码 `0b849c0`＋文档 `baf7041`、冻结记录 `eb28de8`，tag `accept/20261228/zd-sv-prototype` 仍指向 `eb28de8`，未动。
- 并入内容为既有 commit，未改写本报告测量数据与历史表述；`zd_sv.c` 自 `5ff69ab` 未变，性能结论仍属 `5ff69ab` 那一轮，本轮仅并入与同步文档，未重跑四臂或真机探针。下一步按既有 roadmap 进入契约固化前收口（fd 元数据、`/proc/self/maps`／guest fd 视图、`BENEATH`／`IN_ROOT` 等），再等契约固化后才进 vPTY；旧限制（x86_64 仅编译检查、现代工具链矩阵、16KB 运行时、P1-C、旧后端基准 tracer 参数、非安全沙箱、不能宣称替换 proot）均保留。