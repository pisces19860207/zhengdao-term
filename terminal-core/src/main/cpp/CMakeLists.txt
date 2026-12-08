# 独立开发声明：本 CMake 脚本为本项目原创。
# 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
#
# v3.9（2026-10-05）：自研 JNI PTY 桥（pty.c / libzhengdao_pty.so）已随终端渲染层
# 切换为 Termux TerminalView 而退役删除——进程创建与 IO 现由 Termux 官方
# terminal-emulator 的 native 半边（libtermux.so）承担。历史实现保留在 git 中。
cmake_minimum_required(VERSION 3.22)

# ⚠️ 2026-12-08：显式钉住 NDK 平台版本。
#
# 本仓 ndkVersion = 27.2.12479018（r27.2），它的**最高支持 API 是 35**；而 minSdk / compileSdk
# 已经抬到 36 / 37。不钉的话工具链会**静默**钳到 35 —— 行为一样，但没人知道自己在编 35，
# 本机与 CI 也会各自"猜"。钉死之后 CMakeCache 里就是确定的 `ANDROID_PLATFORM=android-35`。
#
# ⚠️ 注意：这**不能**消掉构建日志里那条
#   "Platform version 36 is beyond 35, the maximum API level supported by this NDK."
# —— 那是 **AGP 自己**在 `Configure project :terminal-core` 阶段报的（它拿 minSdk 去比 NDK 上限），
# 与 CMake 无关，所以保留它是好事：它一直在提醒"NDK 比声明的 SDK 老"。
# 真要抬到 36+ 得换 NDK r28+ 并同步两处 ndkVersion（terminal-core / native-core），
# 且要确认 CI 镜像里也装了同一个 NDK，否则 CI 会红。
# ⚠️ 必须在 project() 之前：ANDROID_PLATFORM 由 toolchain 文件在 project() 时读取。
set(ANDROID_PLATFORM "android-35" CACHE STRING "NDK r27.2 支持的最高 API（见上方注释）" FORCE)

project(zhengdao C)

# Termux 官方终端 JNI（terminal-emulator / terminal-view 的 native 半边，v0.119.0-beta.3）
# ⚠️ 许可证更正：这两个库为 Apache-2.0（见上游 termux-app/LICENSE.md 的 Exceptions 一节），
# 仅 termux-app 主应用本体为 GPL-3.0，本项目未聚合主应用。此前误标为 GPL-3.0。
add_library(termux SHARED termux/termux.c)

target_link_libraries(termux PRIVATE log)

# 16KB 页对齐：Android 15+ 的 16KB 页设备必需（设计文档 §4）
target_link_options(termux PRIVATE "-Wl,-z,max-page-size=16384")
