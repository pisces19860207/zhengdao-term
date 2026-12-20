// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * 终端 git 加速 + 加固薄入口。
 *
 * T13 阶段 2 起：`.gitconfig` 合并/加固键、包装器正文、镜像链（含历史镜像前缀）与
 * 落盘/权限位全部收口到 `rust/core/src/gitaccel.rs`；本对象只做 op 转发与 hex 回执解码，
 * Rust 不可用直接抛异常（fail-closed），不保留 Kotlin 回退字面量。
 */
object GitAccel {

    const val BEGIN = "# >>> zhengdao git accel >>>"
    const val END = "# <<< zhengdao git accel <<<"
    const val WRAPPER_MARK = "# zhengdao git accel wrapper"
    const val WRAPPER_REL_PATH = "usr/local/bin/git"
    const val LOG_PATH = "/root/.zz-git-accel.log"

    /** 把托管段合进既有 `.gitconfig`：返回 null 表示无需写盘（幂等）。 */
    fun mergeConfig(existing: String?): String? {
        val out = CoreNative.op("gitaccel.merge_config", existing)
            ?: throw IllegalStateException("Rust gitaccel.merge_config 不可用（libzd_jni.so 加载失败）")
        return if (out.isEmpty()) null else out
    }

    /** `/usr/local/bin/git` 包装器正文（镜像链与日志路径默认值由 Rust 唯一持有）。 */
    fun wrapperScript(): String {
        val out = CoreNative.op("gitaccel.wrapper_script", null, LOG_PATH)
            ?: throw IllegalStateException("Rust gitaccel.wrapper_script 不可用（libzd_jni.so 加载失败）")
        return out
    }

    /** 落盘 `.gitconfig` 与 `/usr/local/bin/git`，返回动作列表（幂等时为空）。 */
    fun apply(rootfsDir: File, homeDir: File): List<String> {
        val raw = CoreNative.op(
            "gitaccel.apply",
            rootfsDir.absolutePath,
            homeDir.absolutePath,
        ) ?: throw IllegalStateException("Rust gitaccel.apply 不可用（libzd_jni.so 加载失败）")
        if (raw.isEmpty()) return emptyList()
        return raw.split('\n').map { RuntimeLaunchCodec.unhex(it) }
    }
}