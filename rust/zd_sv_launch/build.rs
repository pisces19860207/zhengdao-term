// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 证道终端第一方 · zd_sv_launch 静态内嵌引擎链接脚本（M6a）。
//
// Android arm64 目标：启动器二进制静态编入 M5 纯 Rust `zd_sv` 引擎静态库
// （`rust/zd_sv`，`--no-default-features --features ffi,pure,embed` 产出的
// `libzd_sv.a`），由链接器按需拉取：启动器引用锚点符号把含 `.init_array` 构造器
// （`zdsv_init`）的目标文件拉入，动态链接器在 `main` 之前运行它并安装
// seccomp filter；无需 LD_PRELOAD、无需独立 libzd_sv.so 注入通道。
//
// 路径由环境变量 `ZD_SV_EMBED_STATICLIB` 提供（官方构建入口
// `tools/zd-sv/build-proto.sh` 与 `tools/zd-sv/probe/build-probe.sh` 先构建静态库
// 再传入）。Android 目标缺少该变量时在构建期 fail-closed，不产出未内嵌引擎的
// 空启动器。

fn main() {
    println!("cargo:rerun-if-env-changed=ZD_SV_EMBED_STATICLIB");
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "android" {
        return;
    }
    let path = match std::env::var("ZD_SV_EMBED_STATICLIB") {
        Ok(p) if !p.trim().is_empty() => p,
        _ => panic!(
            "ZD_SV_EMBED_STATICLIB 未设置：静态启动器必须内嵌 M5 纯 Rust zd_sv 引擎静态库 \
             （先运行 tools/zd-sv/build-proto.sh 或 tools/zd-sv/probe/build-probe.sh）"
        ),
    };
    if !std::path::Path::new(&path).is_file() {
        panic!("ZD_SV_EMBED_STATICLIB 指向的静态库不存在: {path}");
    }
    // 引擎静态库内容变化（如 rust/zd_sv 重编）必须触发启动器重链接，否则会静默
    // 内嵌旧引擎（fail-closed：链上产物必须与源码指纹一致）。
    println!("cargo:rerun-if-changed={path}");
    // 按需拉取（不 --whole-archive）：main.rs 引用 zdsv_init 拉入引擎构造器目标文件，
    // 其余引擎目标文件由其符号引用传递拉入；静态库里打包的 compiler_builtins 副本
    // 不与 std 的 compiler_builtins 冲突（std 已提供同名符号，归档成员不重复拉取）。
    println!("cargo:rustc-link-arg={path}");
}
