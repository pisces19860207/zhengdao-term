// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import android.util.Log
import com.example.zhengdao.core.IssueCenter
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * 环境自愈例程（DNS / 时区 / uv 配置 / hermes 内嵌 uv 包装）。
 *
 * 第 25 项：Kotlin 回退实现与内嵌脚本常量已全部删除，唯一实现在 Rust `env.*` op：
 * - `env.ensure_dns`：`resolv.conf` 多 DNS + 重试参数自愈与 `hosts` 兜底（含遥测屏蔽钉住与旧钉 IP 清理）；
 * - `env.ensure_timezone`：`/etc/localtime` → Asia/Shanghai + `/etc/timezone`；
 * - `env.ensure_uv`：`/etc/uv/uv.toml` `link-mode = "copy"`；
 * - `env.ensure_hermes_wrappers`：扫描全部 `uv-*` 目录写 shim（Rust 内嵌脚本，不钉版本）。
 *
 * Rust 不可用一律 fail-closed：记录 Issue 并返回 false，不写任何文件、不伪造成功。
 */
object EnvSelfHeal {

    private const val TAG = "EnvSelfHeal"

    /** DNS 兜底：缺 resolv.conf / 旧版本 / hosts 缺钉住项时自愈（幂等）。 */
    fun ensureDnsFiles(resolv: File, hosts: File): Boolean {
        return try {
            IssueCenter.resolve("selfheal-dns")
            val out = CoreNative.op("env.ensure_dns", resolv.absolutePath, hosts.absolutePath)
                ?: throw IllegalStateException("Rust env.ensure_dns 不可用（libzd_jni.so 加载失败）")
            val changed = out == "1"
            if (changed) RunLog.log("DNS 配置已自愈（Rust：resolv.conf/hosts）")
            changed
        } catch (t: Throwable) {
            Log.w(TAG, "DNS 修复失败: ${t.message}")
            IssueCenter.report(
                id = "selfheal-dns",
                title = "DNS 配置没能写入",
                detail = "${t.javaClass.simpleName}: ${t.message}；guest 内可能出现下载得动、上不了网。" +
                    "去设置页「修复环境」重解压系统层（约 30 秒）可恢复。",
                actionLabel = "去修复",
                actionId = IssueCenter.ACTION_REPAIR_ENV,
            )
            false
        }
    }

    /**
     * 网络切换时刷新 guest DNS（Rust `env.ensure_dns` 读取最新网络快照）：
     * 当前网络/VPN 下发的 DNS 优先，公共 DNS 兜底，保持 3 个以内适配 glibc/Go 解析器。
     * 与 [ensureDnsFiles] 不同：不弹 Issue，失败只留日志，等待下一次网络变化或进入终端时再自愈。
     */
    fun syncNetworkDns(resolv: File, hosts: File): Boolean {
        return try {
            val out = CoreNative.op("env.ensure_dns", resolv.absolutePath, hosts.absolutePath)
                ?: throw IllegalStateException("Rust env.ensure_dns 不可用")
            val changed = out == "1"
            if (changed) RunLog.log("guest DNS 已随当前网络更新（Rust：resolv.conf）")
            changed
        } catch (t: Throwable) {
            Log.w(TAG, "网络切换后刷新 DNS 失败: ${t.message}")
            RunLog.log("网络切换后刷新 guest DNS 失败：${t.message}")
            false
        }
    }

    /** 时区同步（Asia/Shanghai）；已是目标值时跳过（幂等）。 */
    fun ensureTimezone(rootfsDir: File): Boolean {
        return try {
            IssueCenter.resolve("selfheal-timezone")
            val out = CoreNative.op("env.ensure_timezone", rootfsDir.absolutePath)
                ?: throw IllegalStateException("Rust env.ensure_timezone 不可用（libzd_jni.so 加载失败）")
            val changed = out == "1"
            if (changed) RunLog.log("时区已校准: Asia/Shanghai（Rust）")
            changed
        } catch (t: Throwable) {
            Log.w(TAG, "时区修复失败: ${t.message}")
            IssueCenter.report(
                id = "selfheal-timezone",
                title = "时区没能校准",
                detail = "${t.javaClass.simpleName}: ${t.message}；guest 里 date 会按 UTC 显示" +
                    "（慢 8 小时），会话内由 TZ 环境变量兜底。",
                actionLabel = "去修复",
                actionId = IssueCenter.ACTION_REPAIR_ENV,
            )
            false
        }
    }

    /** uv 系统级配置（`/etc/uv/uv.toml` link-mode=copy）。 */
    fun ensureUvConfig(rootfsDir: File): Boolean {
        return try {
            IssueCenter.resolve("selfheal-uv")
            val out = CoreNative.op("env.ensure_uv", rootfsDir.absolutePath)
                ?: throw IllegalStateException("Rust env.ensure_uv 不可用（libzd_jni.so 加载失败）")
            val changed = out == "1"
            if (changed) RunLog.log("uv 系统级配置已重写（Rust：/etc/uv/uv.toml link-mode=copy）")
            changed
        } catch (t: Throwable) {
            Log.w(TAG, "uv 配置修复失败: ${t.message}")
            IssueCenter.report(
                id = "selfheal-uv",
                title = "uv 系统级配置没能写入",
                detail = "${t.javaClass.simpleName}: ${t.message}；hermes 装依赖时可能撞上硬链接不可用（proot 下 SELinux/bind 边界）。",
                actionLabel = "去修复",
                actionId = IssueCenter.ACTION_REPAIR_ENV,
            )
            false
        }
    }

    /** hermes 自带 uv 的包装器巡检：扫描所有 `uv-*` 目录，真身挪 `uv.real`，shim 注入 `UV_LINK_MODE=copy`。 */
    fun ensureHermesUvWrappers(homeDir: File): Boolean {
        return try {
            IssueCenter.resolve("selfheal-uv-wrapper")
            val out = CoreNative.op("env.ensure_hermes_wrappers", homeDir.absolutePath)
                ?: throw IllegalStateException("Rust env.ensure_hermes_wrappers 不可用（libzd_jni.so 加载失败）")
            val changed = out == "1"
            if (changed) RunLog.log("hermes 内嵌 uv 包装巡检完成（Rust：link-mode=copy）")
            changed
        } catch (t: Throwable) {
            Log.w(TAG, "hermes uv 包装巡检失败: ${t.message}")
            IssueCenter.report(
                id = "selfheal-uv-wrapper",
                title = "hermes 内嵌 uv 没能包装",
                detail = "${t.javaClass.simpleName}: ${t.message}；内嵌 uv 裸奔时硬链接必然失败" +
                    "（hermes 装/更新依赖会报错）。进一次终端会再巡检一次，也可去设置页处理。",
                actionLabel = "去设置",
                actionId = IssueCenter.ACTION_OPEN_SETTINGS,
            )
            false
        }
    }
}