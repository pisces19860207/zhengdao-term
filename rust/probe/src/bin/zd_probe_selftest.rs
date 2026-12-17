// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 真机自测程序：直接打印能力探测结果（adb push + shell 运行）。
//! 仅做探测，不因能力缺失而失败退出——结果由调用方判读。

#[cfg(unix)]
fn main() {
    println!("{}", zd_probe::linux::probe_all().line());
}

#[cfg(not(unix))]
fn main() {
    println!("ZD_PROBE 仅支持 Unix/Linux/Android");
}
