// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.app.Application
import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.terminal.AppVisibility
import com.example.zhengdao.terminal.DocBridge
import com.example.zhengdao.terminal.NetworkMonitor
import com.example.zhengdao.ui.AgentManifest

/**
 * 进程级初始化（P5 第 24 项）：在任何 HTTPS 请求前把 Application Context 交给
 * `rustls-platform-verifier`（Rust 侧 `nativeHttpInit`），否则 Android 上系统 TrustManager
 * 取不到 ClassLoader/Context，HTTPS 会全部失败。
 */
class ZhengdaoApp : Application() {
    override fun onCreate() {
        super.onCreate()
        CoreNative.httpInit(this)
        // 默认网络变化（Wi-Fi/蜂窝/VPN/代理/DNS）监听：先同步抓一份当前快照，再注册系统回调。
        NetworkMonitor.start(this)
        // T14 文档桥：清残 socket 并在 filesDir/home/.zhengdao/zd.sock 监听 guest `zd`。
        runCatching { DocBridge.start(this) }
        // 启动时按 TTL 刷新签名 Agent 清单；验签通过才写缓存，失败沿旧缓存/出厂版。
        AgentManifest.refresh(this)
        // 命令完成通知只在 App 不在前台时发（OSC 133 后台通知）。
        AppVisibility.register(this)
    }
}