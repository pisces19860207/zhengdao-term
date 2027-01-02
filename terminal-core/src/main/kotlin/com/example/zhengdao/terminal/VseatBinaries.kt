// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import android.content.Context
import java.io.File

/**
 * 自研虚径启动器（`libzd_sv_launch.so`，静态内嵌 Rust `zd_sv` 引擎）的**单一真相源**。
 *
 * 打包位置：APK 的 `jniLibs/arm64-v8a/libzd_sv_launch.so`，安装器解压到
 * `nativeLibraryDir`（天然带执行位，W^X 下唯一放行 exec 的位置）。虽然文件名带 `.so`，
 * 它实际是可直接 execve 的 PIE 可执行文件。
 *
 * 本 object 只做路径与名字收口：一次性执行 [GuestExec]、会话 [ProotLauncher.LaunchPlan]
 * 与工作台环境体检共用。APK 不再包含 proot 或内核 PTY 原生库。
 */
object VseatBinaries {

    /** 内置虚径启动器（jniLibs 文件名 → 钉住的 SHA256；与 PROVENANCE.md、CI 门禁共用同一组值）。 */
    val PINNED: Map<String, String> = mapOf(
        "libzd_sv_launch.so" to "5ed9b619a9c8f2d2606d1463c03413323cfa66b477076e6254189838f67d39ee",
    )

    /** APK 安装器解压原生库的目录（只读、带执行位；W^X 规则放行 exec 的位置）。 */
    fun nativeLibDir(context: Context): File =
        File(context.applicationInfo.nativeLibraryDir)

    /** 宿主侧被 execve 的虚径启动器本体。 */
    fun launcherSo(context: Context): File = File(nativeLibDir(context), "libzd_sv_launch.so")
}
