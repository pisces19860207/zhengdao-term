// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.zdjni.ZdJni

/**
 * 内核能力探测（P0）的 Kotlin 桥：Rust 实现仍来自 `rust/probe`，已统一编进
 * `libzd_jni.so`（符号 `Java_com_example_zhengdao_zdjni_ZdJni_nativeProbe`）。
 *
 * 探测在 fork 出的子进程里做（不污染本进程的 NNP / seccomp 状态），返回单行：
 * `ZD_PROBE nnp=.. seccomp_filter=.. seccomp_notif=.. seccomp_addfd=.. ptrace_seize=.. ptrace_sysinfo=.. kernel=..`
 *
 * 用途：诊断/能力上报（目前仅 MainActivity 以 debug 日志形式读取）。
 * 当前 zd_proot 跟踪器为纯 ptrace 实现，尚未消费这些能力位选择 seccomp user-notify 快路径；
 * 不要把本探测结果当作已有快路径的依据。
 * 失败一律不抛（返回 `ZD_PROBE error=...`），调用方按「能力全无」处理。
 */
object ZdCapabilities {

    /** 探测全部能力；桥没加载成功或 native 抛异常都返回带 `error=` 的单行。 */
    fun probe(): String {
        if (!ZdJni.available) return "ZD_PROBE error=lib_unavailable"
        return runCatching { ZdJni.nativeProbe() }
            .getOrElse { "ZD_PROBE error=${it.javaClass.simpleName}:${it.message}" }
    }
}