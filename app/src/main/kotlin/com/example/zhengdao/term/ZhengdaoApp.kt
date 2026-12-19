// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.app.Application
import com.example.zhengdao.rust.CoreNative

/**
 * 进程级初始化（P5 第 24 项）：在任何 HTTPS 请求前把 Application Context 交给
 * `rustls-platform-verifier`（Rust 侧 `nativeHttpInit`），否则 Android 上系统 TrustManager
 * 取不到 ClassLoader/Context，HTTPS 会全部失败。
 */
class ZhengdaoApp : Application() {
    override fun onCreate() {
        super.onCreate()
        CoreNative.httpInit(this)
    }
}