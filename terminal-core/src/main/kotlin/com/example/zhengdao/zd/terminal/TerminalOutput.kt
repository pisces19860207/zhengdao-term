// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import java.nio.charset.StandardCharsets

/** 终端输出回调：由 Rust 仿真核心经 JNI 回调到会话层。 */
abstract class TerminalOutput {

    /** 以 UTF-8 写入字符串到终端客户端。 */
    fun write(data: String?) {
        if (data == null) return
        val bytes = data.toByteArray(StandardCharsets.UTF_8)
        write(bytes, 0, bytes.size)
    }

    abstract fun write(data: ByteArray, offset: Int, count: Int)

    abstract fun titleChanged(oldTitle: String?, newTitle: String?)

    abstract fun onCopyTextToClipboard(text: String)

    abstract fun onPasteTextFromClipboard()

    abstract fun onBell()

    abstract fun onColorsChanged()

    /**
     * Shell Integration 语义标记（OSC 133）：
     * [mark] 为 `'A'`（提示符开始）、`'B'`（提示符结束）、`'C'`（命令提交）、`'D'`（命令结束）；
     * [exitCode] 仅 `D` 可能有效，缺失时为 -1。
     */
    open fun onSemanticMark(mark: Int, exitCode: Int) {}
}
