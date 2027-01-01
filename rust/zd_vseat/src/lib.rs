// 证道终端第一方原型 · zd_vseat host 公共模块
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 第一方 Rust，零第三方 crate；仅用于 T35 A vseat 原型候选验证。
pub mod ldisc;
pub mod output;
pub mod panes;
pub mod seat;

// 真机探针套件（约 5000 行）只服务 QA 探针 bin `zd_vseat_host`，默认不编入生产 libzd_jni.so；
// 需要时 `--features suite`（见 Cargo.toml [features] 与 [[bin]] required-features）。
#[cfg(all(unix, feature = "suite"))]
pub mod suite;
#[cfg(unix)]
pub mod unix;
