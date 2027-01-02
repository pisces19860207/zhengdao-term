# AGENTS.md — 本仓作业纪律

本文件是所有 coding agent 与协作者在本仓干活前的硬约束，不是建议。开工前先读本文件、根目录 `README.md` 的「构建与测试」与 `docs/FEATURE-LEDGER.md` 的当前欠账；与本文件冲突的临时指令，先停下来向用户确认。

## 1. 原生产物与 Rust 源码必须同提交

本仓的 `libzd_jni.so` / `libzd_sv_launch.so` 是预编入库产物，CI 会校验源码指纹/哈希；**只改 Rust 不更新 `.so` 是红线**。APK 不再包含 proot 与内核 PTY，`libzd_proot.so` 已删除；`rust/proot` 冻结为源码档案，不再构建或入库。

- 改动以下任一目录的 `.rs`、`Cargo.toml` 或 `Cargo.lock`：
  `rust/zdjni`、`rust/core`、`rust/scene3d`、`rust/vt`、`rust/pty`、`rust/probe`、`rust/session`、`rust/zd_vseat`、`tools/zd-sv/vpath-launch`
  → 必须用 NDK r27 重编并同提交：
  - `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`（以及 QA `native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so`）
  - 同步 `PROVENANCE.md` §4 中该产物的字节数与 SHA-256。
- 改动 `rust/zd_sv`、`rust/zd_sv_launch` 或 `tools/zd-sv/build-embedded-launcher.sh`
  → 必须重编并同提交：
  - `terminal-core/src/main/jniLibs/arm64-v8a/libzd_sv_launch.so` 与 `terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv_launch.so`
  - 同步 `terminal-core/src/main/kotlin/com/example/zhengdao/terminal/VseatBinaries.kt` 的 `PINNED` 哈希，以及 `PROVENANCE.md` §4。
- 一键重建命令（需要 NDK `27.2.12479018`）：
  ```bash
  ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash rust/build-android.sh
  ```
- 本机缺 NDK / 无法重编时，**不要**先提交或推送 Rust 改动硬闯 CI；停在本地并明确告知阻塞，等能重编后再交。CI 校验的是 `zd-jni-source:<sha256>` 指纹、ZdJni 导出符号、JNI 描述符、16 KB 页对齐，以及 `tools/check-security-gates.py` 的 PROVENANCE/PINNED/JNI 源码指纹一致性，漏重编必红。

## 2. 提交前门禁

- Rust 改动：在对应 crate 跑 `cargo test --quiet --locked`；涉及 aarch64 的另做 Android 目标交叉编译检查（`libzd_proot.so` 已不再构建，`rust/proot` 仅为冻结档案）。
- Kotlin 改动：跑受影响模块的单元测试，例如
  `./gradlew :app:testDebugUnitTest :terminal-core:testDebugUnitTest`。
- JNI 声明改动：跑 `python3 tools/check_jni_signatures.py`。
- 提交前跑 `python3 tools/check-security-gates.py`：锁 Manifest 导出面、jniLibs/PROVENANCE/PINNED 一致性、Kotlin 宿主执行/WebView/ACTION_VIEW 边界、密钥泄漏与 CI 只读权限。
- 提交前用 `git diff --cached --stat` / `git status` 自查：只提交本次任务文件，不夹带日志、构建目录或别人的 WIP。
- 工作区里不属于本次任务的未提交改动（用户或其他任务的 WIP）不要 stage、commit、revert 或覆盖；无法确认归属时先问。

## 3. CI 结论必须看具体 run

- 推送后要看该 commit 对应的 GitHub Actions run 的 **Status、Annotations 与各 job 结果**；不要用页面上的泛化 "success" 字样、旧 run 或本地通过代替。
- 如果变红：先读失败 job 的 annotation/日志，定位根因修复并重推，再向用户汇报；不能只说「已修复」。
- 汇报时区分：静态检查 / 本地实跑 / CI 结果 / 未执行范围。

## 4. 发布边界

- 不擅自修改 `versionCode` / `versionName`，不擅自打 tag、发 Release、上传 APK 或 rootfs 资产。
- 开发任务完成后按用户约定验收、提交、推送 `main`；发版必须等用户明确给出指令或提示词。

## 5. 仓库红线

- `jniLibs` 只放本仓第一方 Rust 预编产物，不引入第三方终端源码或预编译库；保持 16 KB 页对齐（`PT_LOAD.p_align >= 0x4000`）。
- 改许可证、第三方依赖或预编二进制时，同步更新 `PROVENANCE.md` / `THIRD-PARTY-LICENSES.md` 及对应门禁。
- 做安全/审查整改时，先核对源码事实与目标 aarch64 行为，不用其他版本假设或未实测结论冒充已验证。