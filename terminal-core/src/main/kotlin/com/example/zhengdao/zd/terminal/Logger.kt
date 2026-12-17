// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import android.util.Log
import java.io.IOException
import java.io.PrintWriter
import java.io.StringWriter

/** 终端内核日志桥（有客户端走客户端，否则落 logcat）。 */
object Logger {

    @JvmStatic
    fun logError(client: TerminalSessionClient?, logTag: String, message: String?) {
        if (client != null) client.logError(logTag, message ?: "") else Log.e(logTag, message ?: "")
    }

    @JvmStatic
    fun logWarn(client: TerminalSessionClient?, logTag: String, message: String?) {
        if (client != null) client.logWarn(logTag, message ?: "") else Log.w(logTag, message ?: "")
    }

    @JvmStatic
    fun logInfo(client: TerminalSessionClient?, logTag: String, message: String?) {
        if (client != null) client.logInfo(logTag, message ?: "") else Log.i(logTag, message ?: "")
    }

    @JvmStatic
    fun logDebug(client: TerminalSessionClient?, logTag: String, message: String?) {
        if (client != null) client.logDebug(logTag, message ?: "") else Log.d(logTag, message ?: "")
    }

    @JvmStatic
    fun logVerbose(client: TerminalSessionClient?, logTag: String, message: String?) {
        if (client != null) client.logVerbose(logTag, message ?: "") else Log.v(logTag, message ?: "")
    }

    @JvmStatic
    fun logStackTraceWithMessage(
        client: TerminalSessionClient?,
        tag: String,
        message: String?,
        throwable: Throwable?,
    ) {
        logError(client, tag, getMessageAndStackTraceString(message, throwable))
    }

    @JvmStatic
    fun getMessageAndStackTraceString(message: String?, throwable: Throwable?): String? {
        return when {
            message == null && throwable == null -> null
            message != null && throwable != null -> "$message:\n${getStackTraceString(throwable)}"
            throwable == null -> message
            else -> getStackTraceString(throwable)
        }
    }

    @JvmStatic
    fun getStackTraceString(throwable: Throwable?): String? {
        if (throwable == null) return null
        return try {
            val errors = StringWriter()
            PrintWriter(errors).use { pw -> throwable.printStackTrace(pw) }
            errors.close()
            errors.toString()
        } catch (e: IOException) {
            e.printStackTrace()
            null
        }
    }
}
