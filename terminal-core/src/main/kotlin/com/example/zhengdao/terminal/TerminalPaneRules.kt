// 独立开发声明：本文件为本项目原创。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative

/**
 * 分屏块数的客户端计数规则（纯逻辑，可单测）。
 *
 * `-1` = **未知**：恢复旧会话时服务端有几块我们问不到。
 * 未知时的取舍：
 * - 分屏：按"开出来就是两块"记（`-1`/`0` 都进 [nextPaneCountAfterSplit] 的 else 分支）；
 * - 关闭：至少还留一块（`1` 及以下都收敛到 `1`）。
 */

/**
 * 分屏块数的客户端计数规则（纯逻辑，可单测）。
 *
 * `-1` = **未知**：恢复旧会话时服务端有几块我们问不到。
 * 未知时的取舍：
 * - 分屏：按"开出来就是两块"记（`-1`/`0` 都进 [nextPaneCountAfterSplit] 的 else 分支）；
 * - 关闭：至少还留一块（`1` 及以下都收敛到 `1`）。
 */
fun nextPaneCountAfterSplit(current: Int): Int =
    CoreNative.op("term.pane_next_split", current.toString())?.toIntOrNull()
        ?: if (current > 0) current + 1 else 2

/**
 * 分屏块数的客户端计数规则（纯逻辑，可单测）。
 *
 * `-1` = **未知**：恢复旧会话时服务端有几块我们问不到。
 * 未知时的取舍：
 * - 分屏：按"开出来就是两块"记（`-1`/`0` 都进 [nextPaneCountAfterSplit] 的 else 分支）；
 * - 关闭：至少还留一块（`1` 及以下都收敛到 `1`）。
 */
fun nextPaneCountAfterClose(current: Int): Int =
    CoreNative.op("term.pane_next_close", current.toString())?.toIntOrNull()
        ?: if (current > 1) current - 1 else 1
