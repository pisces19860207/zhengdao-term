# zhengdao_core crate —— Rust 核心纯逻辑库

本 crate 是证道终端的 Rust 纯逻辑核心（`rlib`），**不再产出独立 `.so`，也不含 JNI 代码**。
全部 JNI 导出已统一收口到 `rust/zdjni`（`libzd_jni.so` / `com.example.zhengdao.zdjni.ZdJni`），
本 crate 由 `zdjni` 静态链接。

## 结构

```
rust/core/
├── Cargo.toml          # 纯 rlib；sha2 asm feature 仅 android 目标
├── src/lib.rs          # 模块注册
├── src/ops.rs          # 统一 dispatch（zhengdao_core::ops::dispatch）
├── src/sha256.rs       # sha256_hex / Sha256Stream
├── src/extract.rs      # extract_pipeline：SHA 流式校验 → zstd/gzip 解压 → tar 落盘
├── src/install.rs      # rootfs 安装标记、原子换树、残局清理、目录体积
├── src/ed25519.rs      # Ed25519 验签
├── src/selfheal.rs / cacheclean.rs / ...
├── src/kb.rs           # 知识库索引、检索与摘要
├── src/prootrules.rs   # proot 启动参数/绑定/环境规则
├── src/gitaccel.rs     # Git 加速配置合并与包装脚本
├── src/rootfscache.rs  # rootfs 版本/归档/缓存选择
└── src/storageaudit.rs # 存储审计与缺失包判定
```

Android 侧调用链：Kotlin 门面（`CoreNative` / `ProotLaunchRules` / `GitAccel` / `RootfsCache` /
`StorageAudit` 等）→ 统一桥 `ZdJni`（`System.loadLibrary("zd_jni")`）→ `rust/zdjni` →
`zhengdao_core::ops::dispatch` / 专用导出函数。

## 协议

- `op(name, json)`：入参 JSON，返回 JSON；错误统一为 `{"ok":false,"code":"...","error":"..."}`。
- 纯逻辑模块（kb / proot / gitaccel / rootfscache / storageaudit）通过 `op` 的前缀分发进入。
- `nativeExtract` 等旧接口仍返回 JSON 报告（Android stderr 不进 logcat，故错误必须显式返回）。
- 进度回调由 `rust/zdjni/src/callback.rs` 统一附着线程并回调 `ZdJni.onProgress`。

## 语义要点

- zstd 主壳 + gzip 兜底（魔数识别），zstd 解码用纯 Rust `ruzstd`。
- 目录/符号链接/普通文件；硬链接复制落地，前向引用二阶段补齐。
- FIFO/设备节点跳过（proot -b /dev 方案不需要）。
- 路径穿越防护与软链 linkname 边界校验（越界不建链接、空文件占位）。
- 目标目录 pipeline 开头 create_dir_all（穿越判定依赖 canonicalize）。

## 构建与验证

- 交叉编译入口：`rust/build-android.sh`（只构建 `zdjni` 与 `proot`，安装 `libzd_jni.so` 与 `libzd_proot.so`）。
- 单测：`cargo test --locked`（本 crate 覆盖核心纯逻辑与各下沉模块）。
- 16KB 页对齐由 `rust/zdjni` 链接参数负责，产物验收见 `PROVENANCE.md` §4。
- 真机端到端测试尚未执行；最近验证以 Rust 单测、交叉编译符号核对与 Gradle JVM 单测为准。