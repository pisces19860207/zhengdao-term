# zd_sv 热路径四臂同域基准 · 机器汇总记录（2026-12-28）

> 本文件是 `perf/zd-sv-hotpath-20261228` 提交链中的“测量”docs-only 记录，内容由 `%TEMP%\zd_r8_hotpath_bench\fourarm\summary.md` 与 `summary.json` 生成并校验；原始逐轮日志、预热值、CSV、身份段与哈希保留在 `%TEMP%\zd_r8_hotpath_bench\`，未清理。判读与结论见同分支报告 `docs/ZD-SV-HOTPATH-OPT-20261228.md`。

- 四臂：`native`、冻结版 `zd_sv`（v1，90,952 B / `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`）、优化版 `zd_sv`（v2，93,184 B / `2f29373170cde6a7602e20313b86c4c434e50797c66941b4f2c1e6fad812a92a`）、旧后端 v0.2.7 自研生产 `zd_proot`（785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`）。
- 夹具：`libzd_bench.so`，432,776 B / `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`。
- 设备：`AD3J023824001723`（HONOR PGT-AN10，Android 17 / API 37，arm64-v8a，PAGE_SIZE=4096），App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`，UID 10161。
- 样本：4 后端 × 7 场景 × 5 独立重复 × (1 预热 + 5 计时) = 25 计时样本/后端/场景；预热保留不入统计；异常轮全部保留。`ZD_SV_STATS` 在正式计时中未设置。
- 环境状态：AC+USB 接入，电量 100%，电池温度 25.0–26.0°C，屏幕亮度 15（自动模式 1），每轮前 load average 15.13–16.19；记录见 `fourarm\env.log` 与 `fourarm\run_all.log`。
- 校验：汇总脚本 `bench4_summary.py` 严格校验 5 份原始文件的 `BENCH_REPEAT`、后端与场景轮换顺序、168 段/份、25 计时样本/后端/场景、每份 4 个身份校验及库/夹具钉住哈希；全部通过。

## 原始结果汇总（生成自 summary.md）

| 场景 | native 中位数（范围，CV） | v1 中位数（范围，CV） | v2 中位数（范围，CV） | zd_proot 中位数（范围，CV） |
|---|---:|---:|---:|---:|
| open_close | 3.916 µs（2.280–4.952，20.2%） | 15.759 µs（13.250–17.640，7.1%） | 10.155 µs（7.307–11.540，11.1%） | 64.981 µs（54.671–83.588，12.4%） |
| stat | 3.116 µs（2.023–3.816，17.0%） | 15.284 µs（13.991–17.652，5.8%） | 8.468 µs（6.753–9.682，8.2%） | 48.480 µs（39.412–64.267，14.3%） |
| readlink | 3.022 µs（1.492–4.240，20.7%） | 10.295 µs（9.084–11.429，5.1%） | 7.860 µs（5.886–9.459，10.1%） | 93.600 µs（77.241–107.945，9.5%） |
| open_read_close | 7.541 µs（3.634–10.250，23.4%） | 17.628 µs（15.498–20.227，6.8%） | 12.559 µs（10.029–14.461，8.1%） | 64.469 µs（59.509–93.256，16.6%） |
| walk_2000 | 5.505 µs（4.105–6.641，11.5%） | 15.294 µs（11.061–17.051，10.4%） | 11.117 µs（8.481–12.914，11.0%） | 71.646 µs（50.698–106.530，20.7%） |
| exec_100（单列） | 1.261 ms（0.712–1.713，20.9%） | 4.796 ms（3.969–7.007，13.0%） | 4.610 ms（3.535–6.995，20.5%） | 25.915 ms（19.811–30.189，8.7%） |
| mt_open_4x | 2.178 µs（0.944–2.731，18.0%） | 5.221 µs（4.921–6.222，6.2%） | 3.984 µs（3.671–5.075，8.0%） | 26.234 µs（22.830–27.592，5.3%） |

| 场景 | v2/v1 | v1/native | v2/native | zd_proot/native | zd_proot/v2 | v2 更快重复 |
|---|---:|---:|---:|---:|---:|---:|
| open_close | 0.644x | 4.024x | 2.593x | 16.593x | 6.399x | 5/5 |
| stat | 0.554x | 4.904x | 2.717x | 15.557x | 5.725x | 5/5 |
| readlink | 0.763x | 3.407x | 2.601x | 30.971x | 11.909x | 5/5 |
| open_read_close | 0.712x | 2.337x | 1.665x | 8.549x | 5.133x | 5/5 |
| walk_2000 | 0.727x | 2.778x | 2.020x | 13.016x | 6.445x | 5/5 |
| exec_100（单列） | 0.961x | 3.804x | 3.657x | 20.554x | 5.621x | 3/5 |
| mt_open_4x | 0.763x | 2.398x | 1.829x | 12.047x | 6.585x | 5/5 |

- 六场景（不含 `exec_100`）`v2/v1` 几何平均：**0.6898**（整体降耗 **31.02%**）。
- 六场景单独 `≤0.85`：**6/6**；单独 `≤1.05`：**6/6**；最差场景比值：**0.763**。
- 声称改善的六个场景均满足 5/5 次独立重复同向（`v2 < v1`）；`exec_100` 单列，v2 中位比 v1 快 3.9%（0.961x），重复方向 3/5 同向，未出现“慢 >10% 且方向一致”。

## 原始证据位置与哈希（`%TEMP%\zd_r8_hotpath_bench\`）

| 文件 | 字节数 | SHA-256 |
|---|---:|---|
| `fourarm\r1_bench4_result.txt` | 33,636 | `2644d93b7544a8f58d36d49d0885be3197af36a38ebd84e9fbcbc90ac0f3bf5b` |
| `fourarm\r2_bench4_result.txt` | 33,637 | `2c6178433884d29f86e2f77eef1a4910f959fbdb785d0c66bbd35cf28fe8a85d` |
| `fourarm\r3_bench4_result.txt` | 33,634 | `0d8aa337aca3c9d02f108b76fe2405126d1fe56e763a2dae83eb25ef4dc9f088` |
| `fourarm\r4_bench4_result.txt` | 33,631 | `50b13c3785450ce2dccba3070407cc6dc290f22920cbcfd7893fe1de8f4bfe93` |
| `fourarm\r5_bench4_result.txt` | 33,639 | `e3822a83e10e7262ac40efc5d17ab47ddb6a7ce98ddb49c1beaf1eb3bfbfbc56` |
| `fourarm\raw_all.csv`（含预热与计时） | 42,488 | `0de23dfeadea37f82e995bc969dadb60cb09891f3482e303a1d9227243e290b4` |
| `fourarm\raw_timed.csv`（仅计时） | 35,460 | `2ab4004bd20d6601c7ff77aa00fb471aa4792eb798fd1dfd0893fb36ddc9d2a7` |
| `fourarm\summary.json` | 32,612 | `f40ee72ac3819314ea5e11767fbc8c71a37f3481b8a6ba7afb4c1b6e5ae42d14` |
| `fourarm\summary.md` | 3,944 | `63dd7a111017ce158eb24b059b066d261ecaf9de93fc650afff65892410c744d` |
| `fourarm\env.log` | 979 | `27a5a52a50b69d184cdc8bbecafc1d45a102f85dde1c9291644fe0ec58d858a6` |
| `fourarm\run_all.log` | 2,215 | `546d891c366e339e9223e94317e27ffbe3332427dffa2a9cdd7e2445de336987` |
| `fourarm\run_one.ps1` | 2,614 | `d3e423cac2109da185baef402a72228b909d46f90c399fbd8680834766a543fd` |
| `env_profile_pre.log`（独立剖面环境） | 250 | `2a08fd8744c0f91f564be3474bfaf2b7cc978ab2e87b1825a1c275ee5a3857bb` |
| `profile_pre\bench_result.txt`（独立剖面） | 10,266 | `be4262fdca5b219132578ad87afaf7ee6dd7665d94a4b3f5f30c76633449c687` |
| `profile_pre_run.log` | 3,999 | `19e1eeb4b533c76b6c92d431e9e4c3e78fc0dfe4f7fa71d1cd34f05d1b7baea7` |
| `probe_v2b\app_result.txt`（v2 最终通过探针） | 13,491 | `37d42e70d3787ef52619d04945b46b5c7cfdd1e5757b3be6e4013c0d5833e7da` |
| `probe_v2b_run.log` | 19,135 | `51f3dfebf782fd2357c3d1530a813323f5169d24bc4667b43012cad7b3daedd1` |
| `probe_v2\app_result.txt`（首次失败记录，保留） | 13,540 | `46afdc61bf6bcad1fb4e96d1771d9db2b6d99999d6e1ef936f7c65f646231a92` |
| `hotadv\hotadv_result.txt`（新对抗回归） | 5,125 | `bfd648d0d71c6e27ad34ed18c67d4f150429d1773c4da9628039d12791f3a025` |
| `v1_build\libzd_sv.so`（冻结 v1） | 90,952 | `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540` |
| `probe_v2b\arm64\libzd_sv.so`（v2） | 93,184 | `2f29373170cde6a7602e20313b86c4c434e50797c66941b4f2c1e6fad812a92a` |
| `probe_v2b\x86_64\libzd_sv.so`（仅编译检查） | 5,840 | `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2` |
| `harness_build\zdsv-probe.apk` | 1,422,441 | `51bcee8f6cc93d67bf20066a21bfb5f21f2838c1d8f70374272ce44ceccce02f` |
| `harness_build\arm64\libzd_adv.so` | 440,456 | `270404bf4f8f034b7d1fab5006caebdbf49c8a5909adc5fdf39753a81c81e18f` |

- 汇总脚本位置：benchmark-only 分支 `bench/zd-sv-hotpath-20261228` 提交 `809baae` 的 `tools/zd-sv/bench4_summary.py`；完整 manifest 见 `%TEMP%\zd_r8_hotpath_bench\evidence_hashes.txt`。