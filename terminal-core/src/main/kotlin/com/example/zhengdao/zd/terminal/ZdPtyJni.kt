// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import com.example.zhengdao.zdjni.ZdJni

/**
 * 自研 Rust PTY 兼容转发层（第二百五十批统一 JNI 桥）。
 * 真正的 JNI 导出符号已统一到 `Java_com_example_zhengdao_zdjni_ZdJni_*`（libzd_jni.so）。
 */
internal object ZdPtyJni {

    fun createSubprocess(
        cmd: String,
        cwd: String,
        args: Array<String>?,
        envVars: Array<String>?,
        processId: IntArray,
        rows: Int,
        columns: Int,
        cellWidth: Int,
        cellHeight: Int,
    ): Int = ZdJni.createSubprocess(
        cmd, cwd, args, envVars, processId, rows, columns, cellWidth, cellHeight,
    )

    fun setPtyWindowSize(fd: Int, rows: Int, cols: Int, cellWidth: Int, cellHeight: Int) =
        ZdJni.setPtyWindowSize(fd, rows, cols, cellWidth, cellHeight)

    fun setPtyUTF8Mode(fd: Int) = ZdJni.setPtyUTF8Mode(fd)

    fun waitFor(processId: Int): Int = ZdJni.waitFor(processId)

    fun close(fileDescriptor: Int) = ZdJni.close(fileDescriptor)
}