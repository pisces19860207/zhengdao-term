DONE

# 虚径 P0-4 初始栈 argv 连续布局 / libuv / Node 24+26 回归报告（2026-12-30）

## 1. 基线、工作树与提交链

- 仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`
- 独立工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vpath-p0-argv`
- 分支：`feat/zd-vpath-p0-argv-20261230`
- 基线：`ded7d8c6ac9c8b51c03bd7a12156265d936d4ef2`（P0-1 静态 fake-root + P0-2 `/proc` 自路径候选；P0-2 已经作者之外独立 reviewer 复审通过）
- 实现提交 H1：`8bc10e9bb712d7e8799dcc472c96016c83108b02`（`feat(zd-sv): add P0-4 argv layout and libuv Node 24/26 regression`）
- 最终 HEAD：本报告所在的 docs 提交 H2（父提交为 H1；自引用 SHA 无法写入自身，最终值以 `git log -1` 为准）
- 提交链：`ded7d8c` → `8bc10e9`（实现+探针接线）→ H2（docs 报告）
- 冻结/保护边界复核：`accept/20261228/zd-sv-contract^{}` = `d5e7ffc61f38f2e9203e6618d4d31fc556782383`（未移动）；`proto/zd-sv`、`main`、`wt-zd-vpath-p0-proc`、`wt-zd-vseat-p0s-review`、`wt-zd-vpath-p0-identity`、`wt-zd-vpath-proot-audit`、`wt-zd-vseat-pty-audit` 及主 checkout 均未改动；未 push、未 merge、未打 tag、未冻结、未删除任何树/分支。
- 本单只关虚径 P0-4；未做生产接入/E4、未做虚径×虚席合流、未改虚席 proto。

### 改动文件与 SHA-256（H1 状态）

| 文件 | 改动 | 大小（bytes） | SHA-256 |
|---|---|---:|---|
| `tools/zd-sv/smoke-argv-layout.c` | 新增自写无第三方依赖 C helper（初始栈 argv/envp/auxv 布局断言 + libuv 式 `memset` + Node 24/26 真跑） | 25,947 | `A9846FBCFC4C08F2628EA28526D59D4B96D397C70D1CAED1A53A0EE3300BD24C` |
| `tools/zd-sv/probe/build-probe.sh` | 编译 arm64/x86_64 `zd_sv_argv_test`（静态、`max-page-size=16384`），纳入产物列表与 SHA 输出 | 9,774 | `0E839BFD7DB1B034123CC51D4362D2D403A86AC4B16145D227776F2F7CFF0C6D` |
| `tools/zd-sv/probe/run-probe.sh` | 部署/可执行校验 `zd_sv_argv_test`；固定 marker 新增 P0-4 项；阈值与 Node 版本正则 | 12,664 | `1BB1D445A553BA12B75C4F28AAA0E86B98048D48BBF0E5D3E92F2919DDAD4BF695` |
| `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java` | 非 x86 分支调用 `runGuest("ARGV", "/tmp/zd_sv_argv_test", "alpha", "beta", "gamma 0123456789")` | 27,098 | `9E0FA01EF9B2DE4CCA258EBD2949E8473205752B212E48E63CF9A6903A777291` |

H1 diff 统计：`4 files changed, 743 insertions(+), 2 deletions(-)`。

### 实现未改项

- `tools/zd-sv/zd_sv.c` **未修改**：大小 283,350 bytes，SHA-256 `0BDC042916F685F39373DEA4A45F8CED62861185458914A35421F3E6EF8BDDD6`（与 P0-2 基线一致；`git diff` 为空）。
- 经核对，基线实现已按生产 loader 约定布局初始栈：先逆序压入 envp 字符串、再逆序压入 argv 字符串，使 argv 字符串从低地址到高地址依次为 `argv[0]..argv[argc-1]`，紧随其后是 `env[0]..env[envc-1]`；argv/envp 指针数组在 auxv 上方、各自连续且 NULL 终止。因此本次未改实现，只补夹具与 Node 24/26 回归；如实写明“验证通过、未改实现”。

## 2. 夹具与断言（`tools/zd-sv/smoke-argv-layout.c`，706 行）

自写纯 C（无第三方依赖），全部断言输出 `ARGV_LAYOUT_OK/FAIL`、`ARGV_NODE_OK/FAIL`，结尾输出 `ZD_SV_ARGV_LAYOUT_CHECKS`、`FAILS`、`ZD_SV_ARGV_NODE_CHECKS`、`FAILS`、`ZD_SV_ARGV_*_OK`。

### 2.1 初始栈布局（56 checks，全绿）

- **argv 字符串**：逐项输出地址 `ARGV_ADDR i=... ptr=... len=...`；验证有界、无越界；`i=1..3` 每项地址严格等于前项 `ptr + len + 1`（递增且无间隙/无重叠）；总 span 等于各字符串含 NUL 之和（`ARGV_RANGE first=... end=... total=... cap=...`，`total == cap`）。
- **argv 指针数组**：`argv[argc] == NULL`；指针数组本身连续、条目数正确；不与 argv 字符串区重叠；输出 `ARGV_PTR_ARRAY start=... end_after_null=... entries=...`。
- **envp**：NULL 终止；`envp` 指针数组起点精确位于 `argv` 指针数组 NULL 项之后；首字符串精确等于 `argv` 区末尾（`envp_first_string_follows_argv_block`）；envp 字符串从低到高连续递增；输出 `ENVP_RANGE ptr_array=... end_after_null=... first_str=... end=... count=... total=...`。
- **auxv**：NULL 终止、位于 envp 指针数组 NULL 之后；栈区顺序为 argv 字符串 → envp 字符串 → auxv；输出 `AUXV_RANGE start=... pairs=... end_after_null=...`。
- **auxv 关键项**：存在 `AT_PHDR(3)`、`AT_PHENT(4)`、`AT_PHNUM(5)`、`AT_PAGESZ(6)`、`AT_BASE(7)`、`AT_ENTRY(9)`、`AT_UID(11)`、`AT_EUID(12)`、`AT_GID(13)`、`AT_EGID(14)`、`AT_PLATFORM(15)`、`AT_HWCAP(16)`、`AT_CLKTCK(17)`、`AT_SECURE(23)`、`AT_RANDOM(25)`、`AT_HWCAP2(26)`、`AT_EXECFN(31)`；`PAGESZ == sysconf(_SC_PAGESIZE)`；`PHDR/PHNUM/ENTRY/CLKTCK` 非零；`AT_SECURE == 0`；`AT_PLATFORM == aarch64`；输出 `AUXV_PLATFORM=aarch64`。
- **AT_RANDOM / AT_EXECFN**：`AT_RANDOM` 指针不落在 argv/auxv 区域，且 16 字节可读；`AT_EXECFN` 指向 guest 绝对路径，等于 `argv[0]` 且等于 `/proc/self/exe` 读回路径；输出 `AUXV_AT_RANDOM=...`、`AUXV_AT_EXECFN=... path=...`。
- **libuv 式 `memset`（Node `process.title` 路径）**：对 argv 连续区 cap 做整段 `memset('X')`、清零、写入 `"npm"`；验证不越界、不踩前/后 guard、不破坏 env 字符串、auxv、指针数组、AT_RANDOM 16 字节、最后 argv 指针；验证 `argv[0]` 读回 `npm`；输出 `ARGV_MEMSET_OK first=... cap=... title=npm`。

### 2.2 Node 24 LTS 与 Node 26 真机实测（10 checks，全绿）

- 两个版本均检查 `/opt/zd-node24/bin/node`、`/usr/bin/node` 与对应 npm/npx 可执行；`node --version` 退出 0 且 major 精确匹配 24/26；不匹配直接 FAIL（不是 NOT_RUN）。
- 对每个版本各跑：
  - `node -e "process.title='npm'; console.log('TITLE_READ='+process.title+' PROCESS_VERSION='+process.version)"`，要求 exit 0、无信号、输出 `TITLE_READ=npm`；
  - `npm --version`，要求 exit 0、无信号、输出实际版本；
  - `npx --version`，要求 exit 0、无信号、输出实际版本。
- 通过子进程 fork/execve 在虚径 guest 内真实执行（不是脚本/假程序/旧 Node 冒充），记录退出码与信号（若被杀则记录 signal number）。

## 3. 探针接线

- `build-probe.sh`：新增编译 `zd_sv_argv_test`（arm64 与 x86_64，`clang --target=... -O2 -static -s -Wl,-z,max-page-size=16384`），并将其加入 `ls -l` 与 `sha256sum` 产物清单。
- `run-probe.sh`：推送并部署到 `files/rootfs/tmp/zd_sv_argv_test`、`chmod 755`、部署后校验可执行；固定 marker 新增 `ZD_SV_ARGV_LAYOUT_OK`、`ZD_SV_ARGV_LAYOUT_FAILS=0`、`ZD_SV_ARGV_NODE_FAILS=0`、`ZD_SV_ARGV_NODE24_TITLE_OK`、`ZD_SV_ARGV_NODE24_NPM_OK`、`ZD_SV_ARGV_NODE24_NPX_OK`、`ZD_SV_ARGV_NODE26_TITLE_OK`、`ZD_SV_ARGV_NODE26_NPM_OK`、`ZD_SV_ARGV_NODE26_NPX_OK`、`ZD_SV_ARGV_NODE_OK`、`ZD_SV_ARGV_P0_4_OK`；并强制 `ZD_SV_ARGV_LAYOUT_CHECKS>=55`、`ZD_SV_ARGV_NODE_CHECKS>=10`、`^NODE24_VERSION=v24\.`、`^NODE26_VERSION=v26\.`。
- `MainActivity.java`：在非 x86 分支 `PROC` 调用之后追加 `runGuest("ARGV", "/tmp/zd_sv_argv_test", "alpha", "beta", "gamma 0123456789")`，失败计入 App 探针退出结果。
- 未弱化或删除任何既有断言/用例。

## 4. 测试 rootfs 的 Node 24 LTS 离线准备（设备端，不属仓库产物）

- 官方包：`https://nodejs.org/dist/v24.24.0/node-v24.24.0-linux-arm64.tar.xz`；tarball 31,173,808 bytes，SHA-256 `1d72b6c0f94bed300f455af7a57c373b1b899cf6768c51176b336a200db5de31`（与官方 `SHASUMS256` 一致）。
- 安装位置：设备 `/data/user/0/com.example.zdsvprobe/files/rootfs/opt/zd-node24`（另用 plain tar 推送后由设备 `tar -xf` 解压；因 Windows tar 权限/符号链接丢失，手工重建 `bin/npm`、`bin/npx`、`bin/corepack` 符号链接并 `chmod 755`）。
- 二进制复核（只读 `sha256sum`）：
  - `/opt/zd-node24/bin/node`：123,456,600 bytes，SHA-256 `b8f5804352b9aa4f85b08680b5f0f9d98b3fa1f8962ba6666b81bc9d4e1bc04d`（v24.24.0）
  - `/usr/bin/node`：153,812,800 bytes，SHA-256 `62ef2e996f2243b00e542354359321a1fad6325906847ae49f6df1db3c2b5f5b`（v26.15.1）
- 说明：此变更仅存在共享测试设备 rootfs，不在 git 仓库；复验者需在同一设备或自备 rootfs 预置 Node 24 才能复跑 P0-4。
- 两个 Node 版本自带的 npm/npx 实测均为 `11.21.3`。

## 5. 验证记录

### 5.1 静态门禁（恢复后最终状态，Git Bash；rc=0）

- `bash tools/zd-sv/check-declarations.sh`：`ZD_SV_DECLARATIONS_OK files=30`
- `bash -n tools/zd-sv/probe/build-probe.sh`：通过
- `bash -n tools/zd-sv/probe/run-probe.sh`：通过
- `python tools/check-security-gates.py`：`[通过] 安全门禁：Manifest 导出面、原生产物来源、Kotlin 宿主边界、密钥与 CI 权限全部通过`
- `git diff --check ded7d8c6ac9c8b51c03bd7a12156265d936d4ef2`（H1 提交前/恢复后）：通过
- 受保护 tag `accept/20261228/zd-sv-contract^{}`：`d5e7ffc61f38f2e9203e6618d4d31fc556782383`

### 5.2 官方 App 域探针最终有效全量运行（恢复后，设备空闲）

- 设备：`AD3J023824001723`（PGT-AN10，Android 17/API 37，`arm64-v8a`，`PAGE_SIZE=4096`，MagicOS，当前 MagicOS 共享测试设备）
- 输出目录（全新，未复用旧目录）：`C:/Users/guoli/AppData/Local/Temp/zd_vpath_p0_argv_restored3_20261230_1553`
- 运行条件：启动前 `ps` 检查无 `zdsvprobe/libzd_vseat_host/libzd_sv_launch/yczn_android_arm64_baseline`，日志首行 `DEVICE_IDLE_AT=2026-12-30T15:52:41.8894906+08:00`；结果文件生成时间 15:54:16 CST；`run-probe.sh` 返回 rc=0。
- 产物大小与 SHA-256：
  - `app_result.txt`：30,872 bytes，SHA-256 `E508DECC914920042F3EF4BCC30D947BFB67DF1F26577777D56204657CCE30F6`
  - 日志 `zd_vpath_p0_argv_restored3_20261230_1553.log`：40,530 bytes，SHA-256 `A4E5EA11A49F5705A5C89DC39F4C08BECA8ABCDB0D0B040A95F3B144901F3268`
  - `zdsv-probe.apk`：418,497 bytes，SHA-256 `580F57D66DD018A8390F8FBD6D60883AED48D94CE44A6FF543E0A1DD406FC51C`
  - arm64 `libzd_sv.so`：110,640 bytes，SHA-256 `875360EA2CCAD570CC397DF48FB320114CB089C581AA839034730C2BF0CF1179`（与基线/P0-2 一致，未改实现）
  - x86_64 `libzd_sv.so`：5,840 bytes，SHA-256 `25C4E64CE145C9318DFEB668965A45ABCE81571FA14513CEFA976B876590A9E2`
  - arm64 `zd_sv_argv_test`：440,232 bytes，SHA-256 `4FB3689BC23121AD1D3EF4CE6230E21423A66054F0729A09C7DEC726B1F6DA5C`
  - x86_64 `zd_sv_argv_test`：441,296 bytes，SHA-256 `276E6A2783459384813DE623B7C61D9B22514962CFD750C5F90F5395B153CBAE`（仅交叉编译，未运行）
- 固定 marker 与关键读数（均从 `app_result.txt` 核对）：
  - `ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`
  - P0-4：`ZD_SV_ARGV_LAYOUT_CHECKS=56`、`ZD_SV_ARGV_LAYOUT_FAILS=0`、`ZD_SV_ARGV_NODE_CHECKS=10`、`ZD_SV_ARGV_NODE_FAILS=0`、`ZD_SV_ARGV_LAYOUT_OK`、`ZD_SV_ARGV_NODE_OK`、`ZD_SV_ARGV_P0_4_OK`、`ARGV_EXIT=0`
  - Node 24：`NODE24_VERSION=v24.24.0`；`NODE24_TITLE_EXIT=0 SIGNAL=none OUT=TITLE_READ=npm PROCESS_VERSION=v24.24.0`；`NODE24_NPM_VERSION_EXIT=0 SIGNAL=none OUT=11.21.3`；`NODE24_NPX_VERSION_EXIT=0 SIGNAL=none OUT=11.21.3`；`ZD_SV_ARGV_NODE24_TITLE_OK`、`_NPM_OK`、`_NPX_OK`、`_NODE24_OK`
  - Node 26：`NODE26_VERSION=v26.15.1`；`NODE26_TITLE_EXIT=0 SIGNAL=none OUT=TITLE_READ=npm PROCESS_VERSION=v26.15.1`；`NODE26_NPM_VERSION_EXIT=0 SIGNAL=none OUT=11.21.3`；`NODE26_NPX_VERSION_EXIT=0 SIGNAL=none OUT=11.21.3`；`ZD_SV_ARGV_NODE26_TITLE_OK`、`_NPM_OK`、`_NPX_OK`、`_NODE26_OK`
  - 原有 P0-2：`ZD_SV_PROC_P0_2_CHECKS=53`、`ZD_SV_PROC_P0_2_FAILS=0`、`ZD_SV_PROC_P0_2_OK`（53 条 `PROC_OK`，无 `PROC_NOT_RUN`）
  - 既有身份：`IDENTITY_CHECKS=66`、`ZD_SV_IDENTITY_FAKE_OK`、`IDENTITY_OFF_CHECKS=24`、`ZD_SV_IDENTITY_OFF_OK`、`ZD_SV_IDENTITY_OK`
  - 既有热路径：`HOTPATH_MT checks=960 fails=0`、`HOTPATH_ADV_CHECKS=1019`、`HOTPATH_ADV_FAILS=0`、`HOTPATH_ADV_OK`、`ZD_SV_HOTPATH_REGRESS_OK`
  - 既有路径/策略/执行：`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`ZD_SV_EXEC_SMOKE_OK`、`EXEC_AT_RANDOM_FRESH_OK`、`EXEC_MODE_CHECK_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_INSTALL_SMOKE_OK`、`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_GAPS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`NODE_EXIT=0`、`NPM_EXIT=0`、`APT_EXIT=0`、`DPKG_EXIT=0`、`PYTHON_EXIT=0`、`UV_EXIT=0`
- 结束清理：`adb shell am force-stop com.example.zdsvprobe` 后 `ps` 检查 `zdsvprobe/libzd_vseat_host/libzd_sv_launch/yczn_android_arm64_baseline` 全部为空（`POST_FORCE_STOP_NO_RESIDUAL`）。

### 5.3 初始栈地址证据（来自最终有效运行 `restored3`）

- `ARGV_LAYOUT_START argc=4`
- `argv[0]` = `/tmp/zd_sv_argv_test`，len=20，ptr=`0x7a48486e99`
- `argv[1]` = `alpha`，len=5，ptr=`0x7a48486eae`（= 0x7a48486e99 + 20 + 1）
- `argv[2]` = `beta`，len=4，ptr=`0x7a48486eb4`（= 0x7a48486eae + 5 + 1）
- `argv[3]` = `gamma 0123456789`，len=16，ptr=`0x7a48486eb9`（= 0x7a48486eb4 + 4 + 1）
- `ARGV_RANGE first=0x7a48486e99 end=0x7a48486eca total=49 cap=49`
- `ARGV_PTR_ARRAY start=0x7a48486cc8 end_after_null=0x7a48486cf0 entries=4`
- `ENVP_RANGE ptr_array=0x7a48486cf0 end_after_null=0x7a48486d20 first_str=0x7a48486eca end=0x7a48487000 count=5 total=310`
- `AUXV_RANGE start=0x7a48486d20 pairs=20 end_after_null=0x7a48486e60`
- `AUXV_AT_RANDOM=0x7a48486e6c`；`AUXV_AT_EXECFN=0x7a48486e84 path=/tmp/zd_sv_argv_test`
- `ARGV_MEMSET_OK first=0x7a48486e99 cap=49 title=npm`
- 说明：地址含 ASLR 随机化，每次运行基址可不同；不变量是顺序、连续性、span/cap 与不重叠，均由断言校验。

### 5.4 单文件变异红绿（仅从自身备份恢复）

- 备份：`%TEMP%\zd_p0_argv_mutation_backup\zd_sv.c`，SHA-256 `0BDC042916F685F39373DEA4A45F8CED62861185458914A35421F3E6EF8BDDD6`。
- 变异：仅改 `tools/zd-sv/zd_sv.c` 初始栈 argv 字符串 push 循环，由逆序改为正序（`for (size_t i=0;i<argc;i++){...}`），其余文件未动；重编后 arm64 `libzd_sv.so` SHA-256 `FC438A9DF8812D4942394B655934138D65479E266DBFBA4A3E5AFB010822A4EE`。
- 红灯运行（设备空闲，全新目录 `%TEMP%\zd_p0_argv_mutation_red_20261230_1505`）：
  - `app_result.txt`：30,420 bytes，SHA-256 `9EB95B35DF1CAAD3622185EE89E1F9E8AEEBA2F83651CC41C162081856A419A4`
  - 日志：40,848 bytes，SHA-256 `235A0F3F6DBCC3D2749BD218DA18AF95187850C4FD3810F89554D50F9A7458EF`
  - APK：418,497 bytes，SHA-256 `CD2030999D51370C4BCD68D4C639FE90614BAEB6400FBC3307A26DFDC37EE65F`
  - 布局红：`ZD_SV_ARGV_LAYOUT_CHECKS=45`、`FAILS=6`；6 条失败为 `argv_string_contiguous_i1`、`argv_string_contiguous_i2`、`argv_string_contiguous_i3`、`argv_total_span_matches_sum cap=0 total=49`、`envp_first_string_follows_argv_block`、`envp_strings_ascending_contiguous`；`ARGV_RANGE first=0x6dd1461eb5 end=0x6dd1461eaa total=49 cap=0` 体现方向反转。
  - Node 回归红：`ZD_SV_ARGV_NODE_CHECKS=10`、`FAILS=6`；Node 24 与 Node 26 的 `process.title`、`npm --version`、`npx --version` 全部 `SIGNAL=11`（`NODE24_TITLE_EXIT=-1 SIGNAL=11`、`NODE24_NPM_VERSION_EXIT=-1 SIGNAL=11`、`NODE24_NPX_VERSION_EXIT=-1 SIGNAL=11`、`NODE26_TITLE_EXIT=-1 SIGNAL=11`、`NODE26_NPM_VERSION_EXIT=-1 SIGNAL=11`、`NODE26_NPX_VERSION_EXIT=-1 SIGNAL=11`）；`ARGV_EXIT=1`、`NPM_EXIT=139`、`SMOKE_FULL_EXIT=139`、`SMOKE_INSTALL_EXIT=1`、`ALL_EXIT_OK=0`；`run-probe.sh` rc=1，缺少 `ZD_SV_FULL_ROOTFS_SMOKE_OK`。
- 恢复：仅从 `%TEMP%\zd_p0_argv_mutation_backup\zd_sv.c` 还原该单文件，核对 SHA-256 回到 `0BDC042916F685F39373DEA4A45F8CED62861185458914A35421F3E6EF8BDDD6`，`git diff -- tools/zd-sv/zd_sv.c` 为空；未使用 `git checkout -- .` / `git reset --hard`。重编产物 SHA 回到 `875360...`；提交 H1 后在设备空闲窗口重跑 5.2 的 `restored3` 全绿（rc=0）。

### 5.5 过程记录与排除说明（如实披露）

- 此前有一次 `zd_vpath_p0_argv_final_20261230_1458` 全绿（与 `restored3` 结果一致）用作变异前基线；变异红有效；另一次恢复跑 `zd_vpath_p0_argv_restored_20261230_1512` 虽读数全绿，但启动时设备上有 `yczn_android_arm64_baseline soak_clean2` 运行，按“禁止并发”口径**不计入**最终有效证据，已改为设备空闲后重跑 `restored3`。
- `zd_vpath_p0_argv_restored2_20261230_1533` 因共享设备上其他探针清空 `/data/local/tmp/zdsv-probe-stage` 导致部署阶段失败（`cat: .../libzd_sv.so: No such file`），不计入，已排除并在空闲窗口重跑 `restored3`。
- 最终 `restored3` 启动前 `DEVICE_IDLE_AT=2026-12-30T15:52:41.8894906+08:00`，期间无其它探针/长测并发，`run-probe.sh` rc=0，结束后已 force-stop 并确认无残留。

## 6. 未做、边界与残余风险

- **明确 NOT_DONE**：不宣称生产接入、E4；不做/未验证虚径×虚席合流、P0-1 动态 UID/GID 状态机、P0-3 生产等价 launcher/session/vPTY、P1、0.2.7 功能矩阵、AppImage、.deb 全矩阵、现代工具链整矩阵。本单只关虚径 P0-4 一个 P0。
- 生产默认仍为 proot＋内核 PTY；生产准入仍 **NO-GO**；本单不构成替换 proot 的依据。
- x86_64 的 `zd_sv_argv_test` 仅交叉编译，未在 x86_64 设备/模拟器运行。
- 夹具只在共享测试 rootfs（含 `/opt/zd-node24` 手工安装的 Node 24.24.0）验证；Node 24 不属仓库产物，干净环境复验需按第 4 节重新准备，否则 P0-4 的 Node 24 marker 会失败而非跳过。
- 已实测 Node 版本仅 `v24.24.0` 与 `v26.15.1`；未来 Node/libuv 若改变 `process.title` 写法，可能超出当前 `memset` 覆盖模型，现有布局断言与 Node 子进程回归会继续暴露回归但需随版本补测。
- 初始栈夹具覆盖本轮 App 探针 argc=4/env=5 的形态与 Node 子进程；未穷举极大 argc/env/auxv 组合（既有 `exec_many_args`、`p2g_argv_envp_limits` 等 exec 既有回归保持通过）。
- 未自行做独立复审；本报告仅作为作者实现与自测证据，待蓝总管复验后再交作者之外独立 reviewer，不写“独立复审通过”。