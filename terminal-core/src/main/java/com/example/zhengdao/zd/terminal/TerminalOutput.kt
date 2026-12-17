package com.example.zhengdao.zd.terminal

import java.nio.charset.StandardCharsets

/** 终端输出回调（原 Termux TerminalOutput；P2 起由 Rust 仿真核心经 JNI 回调）。 */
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
}
