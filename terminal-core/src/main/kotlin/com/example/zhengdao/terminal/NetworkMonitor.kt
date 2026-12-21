// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料：Android Developers《读取网络状态》（registerDefaultNetworkCallback）。
package com.example.zhengdao.terminal

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * 默认网络监听（Wi-Fi / 蜂窝 / 以太网 / VPN / 系统代理 / DNS）。
 *
 * 设计依据（Android 官方行为）：
 * - 默认网络切换后，**新连接**走新网络，旧网络上的连接会被系统在一段时间后强制断开；
 * - `registerDefaultNetworkCallback` 注册即回调当前状态，之后在 onAvailable / onLost /
 *   onCapabilitiesChanged / onLinkPropertiesChanged 通知变化。
 *
 * 因此我们不能只在请求开始时读一次代理：
 * - 每次语义变化把「在线状态 + 网络 key + 传输类型/VPN + 系统代理 + DNS」推给 Rust
 *   `net.update`；Rust 递增网络代际并清空连接池、DNS 缓存与熔断器；
 * - 下载中的 `@system` 请求在切网后立即用新代理/DNS 重建连接并从 .part 续传；
 * - 已安装 rootfs 时同时刷新 guest `/etc/resolv.conf`（VPN/Wi-Fi 下发 DNS 优先 + 公共兜底）。
 *
 * 本类只做平台薄适配（采集网络事实），所有策略都在 Rust 侧。
 */
object NetworkMonitor {

    private const val TAG = "NetworkMonitor"

    @Volatile
    private var started = false
    private lateinit var appContext: Context

    /** 仅回调线程读写；用于过滤旧网络迟到的 capabilities/linkProperties 事件。 */
    @Volatile
    private var currentNetwork: Network? = null

    /** 幂等启动：ZhengdaoApp.onCreate 在 httpInit 之后、任何 HTTPS 请求之前调用。 */
    fun start(context: Context) {
        if (started) return
        synchronized(this) {
            if (started) return
            val app = context.applicationContext
            val cm = app.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            if (cm == null) {
                Log.w(TAG, "ConnectivityManager 不可用，跳过网络监听")
                return
            }
            appContext = app
            started = true
            // 先同步抓一份当前快照：保证紧随其后的 AgentManifest / 索引请求已有代理与 DNS 状态。
            val initial = runCatching { cm.activeNetwork }.getOrNull()
            currentNetwork = initial
            pushSnapshot(cm, initial, "seed")
            val monitorThread = HandlerThread("zd-net-monitor").apply { start() }
            val handler = Handler(monitorThread.looper)
            val callback = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    currentNetwork = network
                    pushSnapshot(cm, network, "available")
                }

                override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                    // 旧网络迟到事件不覆盖新网络快照
                    if (currentNetwork == null || currentNetwork == network) {
                        currentNetwork = network
                        pushSnapshot(cm, network, "capabilities")
                    }
                }

                override fun onLinkPropertiesChanged(network: Network, lp: LinkProperties) {
                    if (currentNetwork == null || currentNetwork == network) {
                        currentNetwork = network
                        pushSnapshot(cm, network, "linkprops")
                    }
                }

                override fun onLost(network: Network) {
                    // 只有当前默认网络丢失才算离线；Wi-Fi→蜂窝时旧网络的 onLost 不应打翻新网络。
                    if (currentNetwork == network) {
                        currentNetwork = null
                        pushSnapshot(cm, null, "lost")
                    }
                }
            }
            runCatching { cm.registerDefaultNetworkCallback(callback, handler) }
                .onFailure { t ->
                    Log.w(TAG, "注册默认网络回调失败: ${t.javaClass.simpleName}: ${t.message}")
                    RunLog.log("网络变化监听启动失败：${t.message}")
                }
        }
    }

    private fun pushSnapshot(cm: ConnectivityManager, network: Network?, reason: String) {
        try {
            val caps = network?.let { runCatching { cm.getNetworkCapabilities(it) }.getOrNull() }
            val lp = network?.let { runCatching { cm.getLinkProperties(it) }.getOrNull() }
            val online = network != null && caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
            val label = transportLabel(caps)
            val vpn = caps?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true
            val metered = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) != true
            val validated = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true
            val meta = "$label|vpn=${if (vpn) 1 else 0}|metered=${if (metered) 1 else 0}|validated=${if (validated) 1 else 0}"
            val key = network?.let { "net:${it.networkHandle}" } ?: ""
            val proxy = if (online) pickProxy(cm, lp) else null
            val dns = if (online) dnsServers(lp) else emptyList()
            val payload = buildString {
                append("proxy=").append(proxy ?: "").append('\n')
                for (server in dns) {
                    append("dns=").append(server).append('\n')
                }
            }
            val out = CoreNative.op(
                "net.update",
                if (online) "1" else "0",
                key,
                meta,
                payload,
            )
            if (out == null) {
                Log.w(TAG, "net.update 无返回（Rust 不可用？） reason=$reason")
                return
            }
            if (!out.contains("changed=1")) return
            Log.i(TAG, "网络变化[$reason] $out")
            RunLog.log(networkChangeSummary(reason, online, label, vpn, proxy != null, dns.size))
            if (online && dns.isNotEmpty()) {
                syncGuestDns()
            }
        } catch (t: Throwable) {
            // 网络回调线程不能抛异常，否则后续变化不再通知。
            Log.w(TAG, "处理网络变化失败[$reason]: ${t.javaClass.simpleName}: ${t.message}")
        }
    }

    private fun transportLabel(caps: NetworkCapabilities?): String {
        if (caps == null) return "none"
        val parts = ArrayList<String>(2)
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) parts.add("wifi")
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) parts.add("cellular")
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) parts.add("ethernet")
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) parts.add("vpn")
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_BLUETOOTH)) parts.add("bluetooth")
        return if (parts.isEmpty()) "other" else parts.joinToString("+")
    }

    /**
     * 当前默认网络生效的 HTTP 代理（`host:port`）；PAC 交给系统 ProxySelector 解析。
     * 以 `ConnectivityManager.getDefaultProxy()` / 当前 LinkProperties 为准，避免切到无代理网络后
     * 还拿着上一张 Wi-Fi 的代理地址。
     */
    private fun pickProxy(cm: ConnectivityManager, lp: LinkProperties?): String? {
        val info = runCatching { cm.defaultProxy }.getOrNull() ?: lp?.httpProxy
        if (info != null) {
            val host = info.host
            val port = info.port
            if (!host.isNullOrBlank() && port > 0) {
                return if (host.contains(':')) "[$host]:$port" else "$host:$port"
            }
            // 配置了 PAC：由系统 ProxySelector 解析最终代理
            if (info.pacFileUrl != null) return CoreNative.systemProxy()
            return null
        }
        // 极少数 ROM 下 LinkProperties 没带代理但全局代理仍生效
        return CoreNative.systemProxy()
    }

    private fun dnsServers(lp: LinkProperties?): List<String> {
        val list = lp?.dnsServers ?: return emptyList()
        val out = ArrayList<String>(list.size)
        for (addr in list) {
            val host = runCatching { addr.hostAddress }.getOrNull()?.trim().orEmpty()
            if (host.isEmpty()) continue
            // 去掉 IPv6 scope（fe80::1%wlan0 这类链路本地地址由 Rust 侧过滤）
            out.add(host)
            if (out.size >= 8) break
        }
        return out
    }

    private fun networkChangeSummary(
        reason: String,
        online: Boolean,
        label: String,
        vpn: Boolean,
        hasProxy: Boolean,
        dnsCount: Int,
    ): String {
        if (!online) return "网络已断开（$reason）；下载将等待网络恢复后续传"
        val net = when (label) {
            "wifi" -> "Wi-Fi"
            "cellular" -> "移动网络"
            "ethernet" -> "有线网络"
            "other" -> "其他网络"
            else -> label.replace("wifi", "Wi-Fi").replace("cellular", "移动网络").replace("vpn", "VPN")
        }
        val proxyText = if (hasProxy) "系统代理" else "直连"
        return "网络已切换：$net${if (vpn) "（VPN）" else ""}，$proxyText，DNS $dnsCount 个；连接池与 DNS 缓存已刷新"
    }

    /** 已安装 rootfs 时把当前网络 DNS 刷进 guest resolv.conf；绝不提前创建未安装的 rootfs 目录。 */
    private fun syncGuestDns() {
        try {
            val rootfs = File(appContext.filesDir, "rootfs")
            if (!File(rootfs, ".zhengdao-rootfs-ok").isFile) return
            val etc = File(rootfs, "etc")
            if (!etc.isDirectory) return
            EnvSelfHeal.syncNetworkDns(File(etc, "resolv.conf"), File(etc, "hosts"))
        } catch (t: Throwable) {
            Log.w(TAG, "同步 guest DNS 失败: ${t.javaClass.simpleName}: ${t.message}")
        }
    }
}