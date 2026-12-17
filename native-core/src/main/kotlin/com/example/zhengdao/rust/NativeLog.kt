// 独立开发声明：本文件为本项目原创。
// 第二百四十九批：拆掉 :native-core → :core 的反向依赖，让 :core 也能调用 Rust 核
// （资料库/知识库已迁入 rust/core）。本模块不再 import com.example.zhengdao.core.*；
// 日志通过可注入 sink 交给上层，未注入时退到 android.util.Log。
package com.example.zhengdao.rust

import android.util.Log

object NativeLog {
    private const val TAG = "ZhengdaoNative"

    /** 由 :core 的 RunLog 在初始化时挂接；空则直接写 logcat。 */
    @Volatile
    var sink: ((String) -> Unit)? = null

    fun log(msg: String) {
        val s = sink
        if (s != null) {
            if (runCatching { s(msg) }.isSuccess) return
        }
        runCatching { Log.w(TAG, msg) }
    }
}