# Hermes 兼容补丁保留清单（P5 第 31 项）

结论：P2 直下包渠道尚未在真机验证能替代现有安装/修复链，**下列补丁全部保留**；脚本/规则正文已收归
Rust（`rust/core/src/ops.rs` + `rust/core/assets/hermes_env_repair.sh`），Kotlin 只保留 Android
平台编排与薄桥。真机验收项因本轮设备未连接，待设备可用后按第 7 节复跑并记录。

> **2026-12-21 通用化口径**：uv 硬链接 copy 模式、弱网并发/超时参数、uv 包装器巡检、安装阶段重试并非 Hermes 专属，其他自带 uv/安装器的 Agent 同样会遇到；这些能力**继续保留并迁移为通用 Agent 环境基线**（不随 Hermes 直下包退役）。Hermes 只是首个接入方，`ensureHermesUvWrappers`、`hermes.uv_wrap_script`、`hermes.stage_ladder` 等命名/接口在迁移时保留兼容入口，涉及 Rust/JNI 改名须按 `AGENTS.md` 重编 `.so` 并同步桥清单。仅 Hermes 专属的 gateway/systemd 脚本补丁、自更新锁恢复等，才在直下包路线真机验收通过后评估退役。

| # | 补丁 | 实现位置 | Rust 收口情况 | 结论 |
| --- | --- | --- | --- | --- |
| 1 | `SO_PEERCRED` 在 `-0` 下把 peer uid/gid 改写为 0（修 `unsafe_control_peer`，T7） | `rust/proot/src/tracer.rs`（`Action::PeerCred`） | Rust 原生 | 保留；aarch64 CI 夹具 `syscall_matrix.c` 的 `PASS(getsockopt_so_peercred)` + `proot-integration-test.sh` 的 `zd-dirfd --peer`（`peer_uid_gid=0:0`），见 `docs/PROOT-SYSCALL-MATRIX.md` |
| 1b | `--link2symlink` 下 SELinux 拒 `linkat` 时普通文件改独立复制（修 `hermes update` 永久已有更新运行中，T12） | `rust/proot/src/tracer.rs`（`link_fallback` / `renameat2(RENAME_NOREPLACE)`）、`rust/proot/src/policy.rs` | Rust 原生 | 保留；aarch64 CI 真实触发跨 `/dev/shm` EXDEV 回退、校验普通文件内容/权限/EEXIST 不覆盖，并验证同文件系统硬链接 inode 不变；另有 `link_fallback_*` 单测与 `policy.rs` errno 集合单测 |
| 2 | 安装脚本 gateway/systemd 降级补丁 | `tools/...`/Kotlin `HermesInstallScript` 调 Rust op `hermes.patch_gateway` | 补丁内容与判定在 Rust op | 保留（官方脚本更新后需重新校验匹配） |
| 3 | `facts.json` guest 路径映射、坏依赖代指针修复/备份、陈旧锁清理（`.recovery.lock` / `.repair-incomplete` / `.hermes-update-in-progress.lock`） | Kotlin `HermesEnv` + Rust `ops.rs`（`env.ensure_*`、guest 路径映射、repair 脚本） | repair 脚本已迁入 `rust/core/assets/hermes_env_repair.sh`；脚本/路径校验由 Rust op 产出 | 保留；`facts.json` 检查逻辑仍由 Kotlin 编排，待真机验证后再决定是否进一步下沉 |
| 4 | uv 硬链接规避与弱网调优：`/etc/uv/uv.toml` `link-mode = "copy"` + `ensure_hermes_uv_wrappers` 扫描 `uv-*`（真身 `uv.real`，shim 强制 `UV_LINK_MODE=copy`，并按 `HERMES_UV_WRAPPER_SCRIPT` 内容刷新旧 shim），`ProotLauncher` 每次启动巡检；shim 与 `uv python install 3.14` 注入 `UV_CONCURRENT_DOWNLOADS=4`、`UV_HTTP_TIMEOUT=15`、`UV_HTTP_CONNECT_TIMEOUT=6`、`UV_HTTP_RETRIES=6`（均可用同名环境变量覆盖），避免手机弱网下 50 路并发打满带宽或单条卡死连接拖住 `hermes update` | Rust `ops.rs`（`env.ensure_uv`、`env.ensure_hermes_wrappers`、`hermes.uv_wrap_script`/`hermes.uv_wrapper_script`，内嵌 `HERMES_UV_WRAPPER_SCRIPT`） | Rust 单源产出 | 保留，Kotlin 不再内嵌脚本正文 |
| 5 | `/usr/local/bin/hermes` → `/root/.local/bin/hermes`；`zz-local-bin-path.sh` 进 PATH；uv/npm/pip 缓存全部留私有 f2fs（共享存储 FUSE 无 symlink/flock/chmod+x，2026-12-22 实测 npm 全局安装/pnpm/pip 均会失败） | Rust `proot.startup_script`（`cursor`/`npm_registry`/`local_bin_path`/`colors`/`banner`/`hermes_link`）与 `cache.guest_command` | Rust 单源产出 | 保留 |
| 6 | 网络补丁：`GitAccel`（读操作走镜像、push 直连、HTTP/1.1）、`zz-npm-registry.sh`（`NPM_CONFIG_REGISTRY=https://registry.npmmirror.com`，按有效赋值行判重）、DNS 自愈 | Rust `gitaccel.*` op、`proot.startup_script("npm_registry")`、`env.ensure_dns`、第 24 项 HTTP 客户端 | Rust 单源产出 | 保留 |
| 7 | 递归 `find`/`grep` 偶发 EXDEV（P0 第 8 项） | `rust/proot/src/path.rs`（`canonicalize_host_bytes` 规范化 rootfs/bind 宿主路径） | Rust 原生 | 保留；aarch64 CI 以软链 rootfs/bind 别名跑 15 轮递归 find/grep（`zd-findgrep-stress.sh`），真机压测待设备 |
| 8 | 真机验收 | — | — | 2026-12-20 已复跑（PGT-AN10 / Android 17）：`hermes --version` rc=0（git 3158e07）、`pm status` rc=0、`update --check` 解析 stable v1.0.7；`SO_PEERCRED` uid/gid=0:0、`--link2symlink` 回退复制、25 轮 find/grep 均通过。2026-12-20 已清理旧设备中断 update 遗留（stale `gateway.lock`、host-update-restart obligation、`.hermes-update-in-progress.lock`），`hermes gateway status` 现 rc=0、仅显示 `Gateway is not running` 与自动启动 gateway idle 600s 的退出原因，无旧 update 未重启 / stale `gateway_state.json` 告警；`pm install/repair` 与搬家 facts.json 仍未单独复跑 |

## 真机验收清单（待设备连接后执行）

1. `hermes --version`
2. `hermes gateway status`（运行中、无 `unsafe_control_peer`）
3. `hermes update`（能过锁并完成网络拉取）
4. `hermes pm install/repair`（不报硬链接 EPERM）
5. 重装/搬家后 `facts.json` 路径正确（guest `/root/...`）
6. P0 第 8 项递归 `find`/`grep` 多轮压测无 `EXDEV`（见 `docs/PROOT-SYSCALL-MATRIX.md` 第 4 节）

> 2026-12-20 真机复跑结论：第 1、1b、7 项通过；第 2–6 项因旧设备遗留的 12/19 中断 `hermes update`（`.hermes-update-in-progress.lock` 与 paused-gateway claim、git 树 `flake.lock`/`pm/uv.lock` 被删）未能完整走完。已用 `rust/core/assets/hermes_env_repair.sh` 手工恢复两个 lock 文件并清除 in-progress lock，使 `hermes --version`/`pm status` 恢复；repair 脚本在 App 内尚无 UI 调用点（`HermesEnv.writeRepairScript` 未接线）。旧设备 gateway/update 遗留已于 2026-12-20 清理并复验：`hermes gateway status` rc=0、无 stale 告警（仅 `Gateway is not running` + auto-started idle 600s 退出原因）；`pm install/repair` 与搬家 facts.json 仍待复验；未验证前不删任何补丁。