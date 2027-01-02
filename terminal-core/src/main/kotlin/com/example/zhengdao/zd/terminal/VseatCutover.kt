// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import com.example.zhengdao.termcore.BuildConfig as TermCoreBuildConfig

/**
 * 生产/QA Rust 虚席默认统一开关（M6c）。
 *
 * - [QA_SWITCH]：既有 QA 测试开关 `BuildConfig.VSEAT_QA` 语义不变，仅 QA 变体为 true；
 * - [PRODUCTION_DEFAULT]：debug/release 均默认走 Rust 虚席（ENGINE_VSEAT），
 *   不依赖 QA 包或 QA 测试开关；
 * - [ENABLED]：所有会话入口的统一判据。为 true 时禁止回退 proot/系统 shell/内核 PTY，
 *   rootfs 未安装或规划/引擎切换/宿主创建失败一律 fail-closed；
 * - `ENGINE_LEGACY=0` 仅保留常量与 JNI 显式拒绝语义，旧 proot + 内核 PTY 路径已切离。
 */
object VseatCutover {
    const val QA_SWITCH: Boolean = TermCoreBuildConfig.VSEAT_QA
    const val PRODUCTION_DEFAULT: Boolean = TermCoreBuildConfig.VSEAT_PROD
    const val ENABLED: Boolean = QA_SWITCH || PRODUCTION_DEFAULT

    /** rootfs 未就绪时 fail-closed，绝不回退旧 shell/PTY。 */
    fun requireRootfsReady(rootfsReady: Boolean, label: String) {
        if (!rootfsReady) {
            throw IllegalStateException("$label：Debian rootfs 未安装，拒绝回退系统 shell/PTY")
        }
    }
}
