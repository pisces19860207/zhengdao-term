// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

/**
 * 自研 Rust PTY JNI 桥（rust/pty → libzd_pty.so；2026-12-17 自研替换原 Termux termux.c）。
 * JNI 导出符号：`Java_com_example_zhengdao_zd_terminal_ZdPtyJni_*`（Kotlin object 实例方法）。
 */
internal object ZdPtyJni {

    init {
        System.loadLibrary("zd_pty")
    }

    external fun createSubprocess(
        cmd: String,
        cwd: String,
        args: Array<String>?,
        envVars: Array<String>?,
        processId: IntArray,
        rows: Int,
        columns: Int,
        cellWidth: Int,
        cellHeight: Int,
    ): Int

    external fun setPtyWindowSize(fd: Int, rows: Int, cols: Int, cellWidth: Int, cellHeight: Int)

    external fun setPtyUTF8Mode(fd: Int)

    external fun waitFor(processId: Int): Int

    external fun close(fileDescriptor: Int)
}
