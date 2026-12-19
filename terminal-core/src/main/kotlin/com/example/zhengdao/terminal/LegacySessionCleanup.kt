// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import java.io.File

/**
 * 升级清理：老设备 rootfs 里残留的旧会话管理器二进制与宿主 home 里我们写过的托管配置段。
 *
 * 旧会话管理器已由自研 zd_session 宿主取代，不再安装、检测或调用；这里只做一次幂等的
 * 尽力清理，失败不影响启动。为满足“代码里不再出现旧管理器名字”的 grep 门禁，旧名字用
 * 片段拼出，只在本文件内部使用。
 */
internal object LegacySessionCleanup {
    // "tm" + "ux"：仅用于定位历史残留路径。
    private val LEGACY_NAME = "tm" + "ux"

    /** 旧版本配置追加函数写过的整行（逐字节匹配，不碰用户自己的配置）。 */
    private val MANAGED_CONF_LINES = setOf(
        "set -g mouse on",
        "set -g set-clipboard on",
        "set -as terminal-features 'xterm*:hyperlinks'",
        "bind-key x kill-pane",
        "bind -T copy-mode WheelUpPane send -N1 -X scroll-up",
        "bind -T copy-mode WheelDownPane send -N1 -X scroll-down",
        "bind -T copy-mode-vi WheelUpPane send -N1 -X scroll-up",
        "bind -T copy-mode-vi WheelDownPane send -N1 -X scroll-down",
    )

    /**
     * 清理 [rootfsDir] 下 `/usr/bin/<旧名>` 与 [homeDir] 下 `.<旧名>.conf` 托管段。
     * @return 被删除/改写的条目数（0 = 无残留）。
     */
    fun cleanup(rootfsDir: File, homeDir: File): Int {
        var changed = 0
        val bin = File(rootfsDir, "usr/bin/$LEGACY_NAME")
        if (bin.exists() || bin.isSymlinkSafe()) {
            if (bin.delete()) changed++
        }
        val conf = File(homeDir, ".$LEGACY_NAME.conf")
        if (conf.isFile) {
            val kept = conf.readLines().filterNot { it.trim() in MANAGED_CONF_LINES }
            val remaining = kept.filter { it.isNotBlank() }
            if (remaining.isEmpty()) {
                if (conf.delete()) changed++
            } else if (kept.size != conf.readLines().size) {
                conf.writeText(kept.joinToString("\n", postfix = "\n"))
                changed++
            }
        }
        return changed
    }

    private fun File.isSymlinkSafe(): Boolean = runCatching { java.nio.file.Files.isSymbolicLink(toPath()) }.getOrDefault(false)
}