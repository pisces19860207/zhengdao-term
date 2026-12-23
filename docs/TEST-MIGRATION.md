# 旧 Kotlin 测试 → Rust 单测迁移对照（2026-12-20）

> 背景：`4146bbd → fd6ac43` 批次删除了 10 个旧 Kotlin 测试文件（逻辑迁入 Rust）。本表逐项给出新 Rust 测试、覆盖边界、CI 任务与真机验证状态，防止"删了 Kotlin 测试但 Rust 覆盖变少"。

CI 任务：Rust 单测属于 `.github/workflows/ci.yml` 的「Rust 核心单元测试」（`rust/core` 等逐 crate `cargo test --locked`）；Android JVM 单测属于「单元测试」`:app:testDebugUnitTest :terminal-core:testDebugUnitTest`。

| 旧 Kotlin 测试 | 新 Rust 测试（file::test） | 覆盖边界条件 | CI 任务 | 真机验证 |
| --- | --- | --- | --- | --- |
| `AgentManifestIdGuardTest` | `agents.rs::parses_good_entries_and_sanitizes_fields` / `rejects_unsafe_ids_and_empty_required_fields` / `real_manifest_parses_four_factory_agents`；`ed25519.rs::真实agents清单_验签通过且篡改失败` | 非法 id、空必填字段、字段白名单、出厂 4 Agent 实清单解析、Ed25519 验签+篡改拒绝；`agents.fetch_verified` 缺 `.sig` 拉取失败/验签失败不返回正文 | Rust 核心单元测试 | 2026-12-20 Mock/真机刷新清单通过；Hermes direct 卡片 2026-12-22 已真机安装/启动/卸载验收（台账 §6.15） |
| `HermesEnvPruneTest` | `ops.rs::clone_tree_and_delete_relative` / `fs_delete_and_lengths` / `hermes_scripts_keep_key_anchors` / `hermes_uv_elf_wrapper_is_replaced_once_without_losing_real_binary` | 目录树计数删除、旧代清理不越界、repair 脚本关键锚点保留、uv ELF 真身挪 `uv.real` 后放 shim 并幂等 | Rust 核心单元测试 | 2026-12-20 真机 `hermes pm status` / 手动 repair 通过；App 内 `writeRepairScript` 调用点为可选后续、不挂账（台账 §6.5 A6） |
| `AgentInstallerPy314Test` | `ops.rs::hermes_scripts_keep_key_anchors` + `tools/check-proot-matrix.py` 对安装脚本锚点门禁 | Python 3.14 安装脚本前缀/锚点未被 Kotlin 删除后丢失 | Rust 核心单元测试 + proot 矩阵脚本 | 真机 Hermes vgit.3158e07 / Python 3.14.9 已跑 |
| `AgentInstallerStageLadderTest` | `ops.rs::hermes_scripts_keep_key_anchors` / `hermes_uv_elf_wrapper_is_replaced_once_without_losing_real_binary` | stage ladder 文本锚点与幂等；`agentstore.rs::record_roundtrip_update_and_preserve_other_ids` / `uninstall_only_removes_listed_paths_and_optional_configs` / `concurrent_record_put_and_delete_do_not_lose_updates` 覆盖安装记录与卸载 | Rust 核心单元测试 | 2026-12-20 安装记录/卸载路径真机数据既有；本次新增并发与路径安全仅 Linux 单测 |
| `GitAccelTest` | `gitaccel.rs::merge_empty_and_idempotent` / `drops_legacy_known_mirror_keeps_user_config` / `wrapper_has_no_placeholder_and_no_tls_bypass` / `wrapper_bounds_slow_sources_before_hermes_timeout` | 不写全局 insteadOf、保留用户配置、wrapper 无占位符且不绕 TLS、慢源在 Hermes 超时前降级 | Rust 核心单元测试 | 2026-12-20 真机 Git 镜像/直连下载既有；本次未改 |
| `EnvSelfHealTest` | `ops.rs::dns_files_are_self_healed_and_idempotent` / `hermes_uv_elf_wrapper_is_replaced_once_without_losing_real_binary` / `proot_env_has_truecolor`；`ops.rs::marker_roundtrip` | resolv.conf 多 DNS+timeout 自愈且只写一次、hosts 兜底、uv wrapper 幂等、环境变量 truecolor/marker | Rust 核心单元测试 | 2026-12-20 真机 rootfs 启动与 Hermes 通过 |
| `EnvSelfHealDnsTest` | `ops.rs::dns_files_are_self_healed_and_idempotent`；`zdhttp::dns::tests::*`（DoH 多解析器回退/TTL 缓存） | `/etc/resolv.conf` 223.5.5.5 + `options timeout`、只读权限、重复执行不重写；zdhttp DNS 回退与缓存 | Rust 核心单元测试 | 真机 DNS 自愈随环境启动通过；本次 zdhttp 三外网实测仍待真机复跑 |
| `EnvSelfHealUvWrapperTest` | `ops.rs::hermes_uv_elf_wrapper_is_replaced_once_without_losing_real_binary` | ELF `uv` 改名为 `uv.real`、原路径落 shim、已 shim 后再跑幂等，不丢原二进制 | Rust 核心单元测试 | 2026-12-20 真机 Hermes 运行通过 |
| `RootfsIndexSignatureTest` | `ed25519.rs::真实rootfs索引_验签通过且篡改与错钥匙失败`；`rootfscache.rs::sha_chain_priorities_and_alternates` / `sha_chain_stale_sidecar_and_name_mismatch` / `version_and_names`；`ops.rs::rootfs_index_parse_and_encode` | 真实 `rootfs/index.json` 验签、改字节/错钥匙拒绝、sha 链与 sidecar 陈旧/错名拒绝、索引编解码 | Rust 核心单元测试 | 2026-12-20 真机索引 HTTPS 抓取+验签通过；改字节/删 `.sig` 拒收欠账见 §6.5 A2 |
| `DocxTextExtractorTest` | `docx.rs::xml_to_text_extracts_paragraphs_and_entities` / `extracts_document_xml_from_stored_zip` / `normalize_collapses_whitespace_runs_without_char_vec` / `base64_decodes_standard_payload` | Word XML 段落/实体、stored zip 中 `word/document.xml` 提取、空白折叠、base64 解码 | Rust 核心单元测试 | ACP 附件读取真机既有 Mock 验收；本次未改 |

## 本轮新增/补强的测试（对应 ChatGPT 审查整改）

- zdhttp：`rejects_injected_headers_url_method_and_protocol_overrides_before_network`、`reused_connection_never_replays_non_idempotent_post`、`response_framing_ambiguity_and_trailer_limit_are_rejected`、`header_timeout_and_total_deadline_bound_trickle_servers`、`cancel_reset_removes_token_and_is_concurrency_safe`。
- OAuth loopback：`loopback_ignores_wrong_state_and_accepts_valid_code`、`loopback_caps_invalid_state_attempts`。
- ACPFS：`fd_walker_keeps_guest_symlink_semantics_and_blocks_escape`、`read_budget_is_enforced_on_single_fd_and_parent_symlink_swap_rejected`。
- AgentStore：`uninstall_never_recursively_deletes_dirs_or_follows_parent_symlink`、`concurrent_record_put_and_delete_do_not_lose_updates`。
- ProviderStore：`provider_list_redacts_api_keys`、`switch_transaction_rollback_and_journal_recovery_restore_old_config`、`staged_commit_failure_leaves_no_temp_and_rollback_restores`。
- ACP 生命周期：`pipe_overflow_keeps_latest_complete_utf8_tail`、`terminal_waiters_are_deduped_and_capped`。
- ProotExec 故障注入（Linux）：`setpgid_failure_is_start_error_not_silent`、`reader_thread_failure_cleans_child_and_reports_error`、`timeout_and_cancel_race_kills_group_and_reclaims_readers`、`parent_exit_kills_background_grandchild_holding_pipe`。
- TLS Kotlin 桥（JVM）：`CertificateVerifierTest` 覆盖过期/未生效/吊销/链校验/主机名/解析错误分类与 EKU 限制（`serverAuth` 通过、`clientAuth` 拒绝）。

## 本轮新增/补强的测试（运行时保真度加固，2026-12-22）

- guest 身份与 `/proc` 白名单：`guest_identity.rs::mem_budget_follows_audit_formula_with_clamps` / `synthetic_meminfo_is_self_consistent`；`runtime_launch.rs::prepare_launch_writes_profile_cache_and_plan`；`acpsession.rs::plan_has_expected_guest_argv_and_pipes_not_pty`；`ops.rs::proot_env_has_truecolor`；syscall 矩阵 `PASS(uname_nodename)` / `PASS(sethostname)` / `PASS(setdomainname)` / `PASS(proc_meminfo)`；`proot-integration-test.sh [5b/7]` 的 `zdcap` 断言。
- inotify 别名：`PASS(inotify_alias_name)`（bind + 软链目录别名写入事件 name）。
- PTY 作业控制与稳定性：`rust/session/src/host.rs::interactive_ctrl_c_and_background_job_control_survive_pty`、`natural_exit_reaps_same_pgrp_background_child`；`rust/session/tests/soak.rs` 的 `repeated_spawn_exit_does_not_leak_fds_or_threads`、`large_output_and_split_close_cycles_stay_responsive`、`#[ignore] soak_sustained_spawn_exit_fd_thread_rss_stable`（CI 显式 `--ignored --test-threads=1`）。
- VT grapheme 与回滚预算：`multi_codepoint_graphemes_stay_in_one_cell_and_preserve_text`、`grapheme_cluster_at_right_margin_wraps_once_and_stray_zwj_is_dropped`、`grapheme_fuzz_never_panics_or_breaks_snapshot_invariant`、`transcript_rows_are_capped_by_cell_budget_on_wide_screens`；`assert_snapshot_invariant` 改为逐行 cell 宽度和/宽字符续格/样式长度三重断言。

## 仍缺的真机/平台验证（不掩盖）

- ~~TLS 系统 TrustManager 端到端正反例矩阵仍需要 Android 真机 instrumentation 或手工夹具验证~~ **✅ 已完成（2026-12-20，Android 17 / API 37 / PGT-AN10，证据见 `docs/FEATURE-LEDGER.md` §6.5 A7/§6.9）**：正确 CA/域名通过、错误域名边界、过期、尚未生效、不受信 CA、缺中间证书、仅 clientAuth EKU 被拒、CRL/装订 OCSP 与真实 GitHub 抓取均已在真机/设备探针实测；JVM 单测继续覆盖纯分类与 EKU。
- 真实 OAuth provider 授权码交换与刷新、真实 ACP Agent 全流程（若 T23 下线 ACP 入口则不再补）、zdhttp 三外网实测真机复跑，仍记在 `docs/FEATURE-LEDGER.md` §6.5 等待验收；~~DoT 本地 TLS 服~~ **✅ 已补（2026-12-23，T28；本地 rustls DoT 服务测试见 §6.28）**；~~新增快捷键条编辑/补全不同步行缓冲见 §6.5 E1~~ **✅ 已修（2026-12-23，T25，`d3cfa91`；见 §6.25）**。
