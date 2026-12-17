// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import android.content.Context
import com.example.zhengdao.core.RunLog
import java.io.File

/**
 * 自研 Rust proot 引擎（`rust/proot` → `libzd_proot.so`）的**单一真相源**（P3 替换原 Termux 四件套）。
 *
 * 背景：原 Termux 官方发行二进制四件套（`libproot.so` / `libproot-loader.so` / `libtalloc.so` /
 * `libandroid-shmem.so`，GPL-2.0/LGPL-3.0/BSD-3）已于 2026-12-17 整体移除，改为本项目自研的
 * Clean-room Rust 引擎（单二进制，内含 ptrace tracer 与用户态 ELF loader，无第三方运行时依赖）。
 *
 * 打包位置不变：仍打进 APK 的 `jniLibs/arm64-v8a/libzd_proot.so`，安装器解压到
 * `nativeLibraryDir`（天然带执行位，W^X 下唯一放行 exec 的位置）。虽然文件名带 `.so`，
 * 它实际是可直接 execve 的 PIE 可执行文件（同 `libproot.so` 历史做法）。
 *
 * 本 object 只做"路径与名字"的收口：[ProotLauncher]（组参）、体检、关于页共用。
 */
object ProotBinaries {

    /** 内置自研引擎（jniLibs 文件名 → 钉住的 SHA256；与 PROVENANCE.md、CI 门禁共用同一组值）。 */
    val PINNED: Map<String, String> = mapOf(
        "libzd_proot.so" to "5c3021a31137e959c138f5ef5892ea316429c8536720eb14a68285426d2c8ea4",
    )

    /** APK 安装器解压原生库的目录（只读、带执行位；W^X 规则放行 exec 的位置）。 */
    fun nativeLibDir(context: Context): File =
        File(context.applicationInfo.nativeLibraryDir)

    /** 宿主侧被 execve 的自研引擎本体。 */
    fun prootSo(context: Context): File = File(nativeLibDir(context), "libzd_proot.so")

    /**
     * 运行期可写目录（`files/proot-runtime/`）：PinnedAssets 戳文件落这里
     * （nativeLibraryDir 只读，戳只能放可写处）。
     */
    fun runtimeDir(context: Context): File = File(context.filesDir, "proot-runtime")

    /**
     * 升级清理：删掉旧方案（assets 释放）的 `files/termux-proot/` 整目录。
     * 幂等；目录不在就是干净态。失败只记日志。
     */
    fun cleanupLegacyTermuxProot(filesDir: File) {
        runCatching {
            val legacy = File(filesDir, "termux-proot")
            if (legacy.isDirectory) {
                legacy.deleteRecursively()
                RunLog.log("已清理旧版 proot 目录 ${legacy.absolutePath}（第⑳刀：改用 jniLibs 内置）")
            }
        }.onFailure { RunLog.log("旧版 proot 目录清理失败（忽略，下次再试）: ${it.message}") }
    }
}
