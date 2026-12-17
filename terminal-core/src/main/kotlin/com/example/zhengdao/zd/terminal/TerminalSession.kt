// 本文件原为 Termux terminal-emulator（Apache-2.0，v0.119.0-beta.3）衍生文件；已由证道项目改写为 Kotlin
// 并保留全部补丁（isRunning 判据 mShellPid > 0、fd dup 等）。修改点见 PROVENANCE.md §3。
package com.example.zhengdao.zd.terminal

import android.annotation.SuppressLint
import android.os.Handler
import android.os.Message
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import java.io.File
import java.io.FileDescriptor
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.nio.charset.StandardCharsets
import java.util.UUID

/**
 * 一条终端会话：子进程 + PTY + 仿真器。
 * 子进程在 [initializeEmulator]（首次 updateSize）里由自研 Rust PTY JNI 启动；
 * 仿真/回调在主线程进行（MainThreadHandler）。
 */
class TerminalSession(
    private val mShellPath: String,
    private val mCwd: String,
    private val mArgs: Array<String>,
    private val mEnv: Array<String>,
    private val mTranscriptRows: Int?,
    private var mClient: TerminalSessionClient?,
) : TerminalOutput() {

    @JvmField
    val mHandle: String = UUID.randomUUID().toString()

    internal var mEmulator: TerminalEmulator? = null

    internal val mProcessToTerminalIOQueue = ByteQueue(64 * 1024)
    internal val mTerminalToProcessIOQueue = ByteQueue(4096)
    private val mUtf8InputBuffer = ByteArray(5)

    /** 进程 pid：0 = 还没启动，-1 = 已经结束。跨线程读写（输入线程/等待线程/主线程）。 */
    @Volatile
    private var mShellPid = 0
    private var mShellExitStatus = 0

    private var mTerminalFileDescriptor = 0
    private var mTerminalFdDup: ParcelFileDescriptor? = null

    /** 应用层用于标识会话的名字（非终端设置）。 */
    @JvmField
    var mSessionName: String? = null

    internal val mMainThreadHandler = MainThreadHandler()

    val emulator: TerminalEmulator?
        get() = mEmulator

    val isRunning: Boolean
        get() = synchronized(this) { mShellPid > 0 }

    val pid: Int
        get() = mShellPid

    fun getExitStatus(): Int = synchronized(this) { mShellExitStatus }

    fun getTitle(): String? = mEmulator?.title

    fun updateTerminalSessionClient(client: TerminalSessionClient?) {
        mClient = client
        mEmulator?.updateTerminalSessionClient(client)
    }

    /** 通知 PTY 新尺寸，并重排/初始化仿真器。 */
    fun updateSize(columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int) {
        if (mEmulator == null) {
            initializeEmulator(columns, rows, cellWidthPixels, cellHeightPixels)
        } else {
            ZdPtyJni.setPtyWindowSize(mTerminalFileDescriptor, rows, columns, cellWidthPixels, cellHeightPixels)
            mEmulator!!.resize(columns, rows, cellWidthPixels, cellHeightPixels)
        }
    }

    /** 设置仿真器尺寸并启动终端仿真（首次 spawn 子进程与读写/等待线程）。 */
    fun initializeEmulator(columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int) {
        val emulator = TerminalEmulator(
            this, columns, rows, cellWidthPixels, cellHeightPixels, mTranscriptRows, mClient,
        )
        mEmulator = emulator

        val processId = IntArray(1)
        mTerminalFileDescriptor = ZdPtyJni.createSubprocess(
            mShellPath, mCwd, mArgs, mEnv, processId,
            rows, columns, cellWidthPixels, cellHeightPixels,
        )
        mShellPid = processId[0]
        mClient?.setTerminalShellPid(this, mShellPid)

        val dup = dupTerminalFileDescriptor(mTerminalFileDescriptor, mClient)
        mTerminalFdDup = dup
        val terminalFileDescriptorWrapped: FileDescriptor = dup!!.fileDescriptor

        object : Thread("TermSessionInputReader[pid=$mShellPid]") {
            override fun run() {
                try {
                    FileInputStream(terminalFileDescriptorWrapped).use { termIn ->
                        val buffer = ByteArray(4096)
                        while (true) {
                            val read = termIn.read(buffer)
                            if (read == -1) return
                            if (!mProcessToTerminalIOQueue.write(buffer, 0, read)) return
                            mMainThreadHandler.sendEmptyMessage(MSG_NEW_INPUT)
                        }
                    }
                } catch (e: Exception) {
                    // Ignore, just shutting down.
                }
            }
        }.start()

        object : Thread("TermSessionOutputWriter[pid=$mShellPid]") {
            override fun run() {
                val buffer = ByteArray(4096)
                try {
                    FileOutputStream(terminalFileDescriptorWrapped).use { termOut ->
                        while (true) {
                            val bytesToWrite = mTerminalToProcessIOQueue.read(buffer, true)
                            if (bytesToWrite == -1) return
                            termOut.write(buffer, 0, bytesToWrite)
                        }
                    }
                } catch (e: IOException) {
                    // Ignore.
                }
            }
        }.start()

        object : Thread("TermSessionWaiter[pid=$mShellPid]") {
            override fun run() {
                val processExitCode = ZdPtyJni.waitFor(mShellPid)
                mMainThreadHandler.sendMessage(
                    mMainThreadHandler.obtainMessage(MSG_PROCESS_EXITED, processExitCode),
                )
            }
        }.start()
    }

    /** 写数据到 shell 进程。 */
    override fun write(data: ByteArray, offset: Int, count: Int) {
        if (mShellPid > 0) mTerminalToProcessIOQueue.write(data, offset, count)
    }

    /** 把 Unicode 码点按 UTF-8 编码写入终端（可选前置 ESC）。 */
    fun writeCodePoint(prependEscape: Boolean, codePoint: Int) {
        require(!(codePoint > 1114111 || (codePoint in 0xD800..0xDFFF))) {
            "Invalid code point: $codePoint"
        }
        var bufferPosition = 0
        if (prependEscape) mUtf8InputBuffer[bufferPosition++] = 27
        if (codePoint <= 0b111_1111) {
            mUtf8InputBuffer[bufferPosition++] = codePoint.toByte()
        } else if (codePoint <= 0b111_1111_1111) {
            mUtf8InputBuffer[bufferPosition++] = (0b1100_0000 or (codePoint shr 6)).toByte()
            mUtf8InputBuffer[bufferPosition++] = (0b1000_0000 or (codePoint and 0b11_1111)).toByte()
        } else if (codePoint <= 0b1111_1111_1111_1111) {
            mUtf8InputBuffer[bufferPosition++] = (0b1110_0000 or (codePoint shr 12)).toByte()
            mUtf8InputBuffer[bufferPosition++] = (0b1000_0000 or ((codePoint shr 6) and 0b11_1111)).toByte()
            mUtf8InputBuffer[bufferPosition++] = (0b1000_0000 or (codePoint and 0b11_1111)).toByte()
        } else {
            mUtf8InputBuffer[bufferPosition++] = (0b1111_0000 or (codePoint shr 18)).toByte()
            mUtf8InputBuffer[bufferPosition++] = (0b1000_0000 or ((codePoint shr 12) and 0b11_1111)).toByte()
            mUtf8InputBuffer[bufferPosition++] = (0b1000_0000 or ((codePoint shr 6) and 0b11_1111)).toByte()
            mUtf8InputBuffer[bufferPosition++] = (0b1000_0000 or (codePoint and 0b11_1111)).toByte()
        }
        write(mUtf8InputBuffer, 0, bufferPosition)
    }

    internal fun notifyScreenUpdate() {
        mClient?.onTextChanged(this)
    }

    fun reset() {
        mEmulator?.reset()
        notifyScreenUpdate()
    }

    /** 结束运行中的 shell（SIGKILL）。 */
    fun finishIfRunning() {
        if (isRunning) {
            try {
                Os.kill(mShellPid, OsConstants.SIGKILL)
            } catch (e: ErrnoException) {
                Logger.logWarn(mClient, LOG_TAG, "Failed sending SIGKILL: ${e.message}")
            }
        }
    }

    internal fun cleanupResources(exitStatus: Int) {
        synchronized(this) {
            mShellPid = -1
            mShellExitStatus = exitStatus
        }
        mTerminalToProcessIOQueue.close()
        mProcessToTerminalIOQueue.close()
        mTerminalFdDup?.let {
            try {
                it.close()
            } catch (ignored: IOException) {
                // 进程退出路径：关不上也不影响后续 ZdPtyJni.close。
            }
        }
        mTerminalFdDup = null
        ZdPtyJni.close(mTerminalFileDescriptor)
    }

    override fun titleChanged(oldTitle: String?, newTitle: String?) {
        mClient?.onTitleChanged(this)
    }

    override fun onCopyTextToClipboard(text: String) {
        mClient?.onCopyTextToClipboard(this, text)
    }

    override fun onPasteTextFromClipboard() {
        mClient?.onPasteTextFromClipboard(this)
    }

    override fun onBell() {
        mClient?.onBell(this)
    }

    override fun onColorsChanged() {
        mClient?.onColorsChanged(this)
    }

    /** shell 的当前工作目录；拿不到返回 null。 */
    fun getCwd(): String? {
        if (mShellPid < 1) return null
        try {
            val cwdSymlink = "/proc/$mShellPid/cwd/"
            val outputPath = File(cwdSymlink).canonicalPath
            var outputPathWithTrailingSlash = outputPath
            if (!outputPath.endsWith("/")) outputPathWithTrailingSlash += '/'
            if (cwdSymlink != outputPathWithTrailingSlash) return outputPath
        } catch (e: IOException) {
            Logger.logStackTraceWithMessage(mClient, LOG_TAG, "Error getting current directory", e)
        } catch (e: SecurityException) {
            Logger.logStackTraceWithMessage(mClient, LOG_TAG, "Error getting current directory", e)
        }
        return null
    }

    @SuppressLint("HandlerLeak")
    inner class MainThreadHandler : Handler() {
        val mReceiveBuffer = ByteArray(64 * 1024)
        override fun handleMessage(msg: Message) {
            val bytesRead = mProcessToTerminalIOQueue.read(mReceiveBuffer, false)
            if (bytesRead > 0) {
                mEmulator?.append(mReceiveBuffer, bytesRead)
                notifyScreenUpdate()
            }
            if (msg.what == MSG_PROCESS_EXITED) {
                val exitCode = msg.obj as Int
                cleanupResources(exitCode)
                var exitDescription = "\r\n[Process completed"
                if (exitCode > 0) {
                    exitDescription += " (code $exitCode)"
                } else if (exitCode < 0) {
                    exitDescription += " (signal ${-exitCode})"
                }
                exitDescription += " - press Enter]"
                val bytesToWrite = exitDescription.toByteArray(StandardCharsets.UTF_8)
                mEmulator?.append(bytesToWrite, bytesToWrite.size)
                notifyScreenUpdate()
                mClient?.onSessionFinished(this@TerminalSession)
            }
        }
    }

    companion object {
        private const val MSG_NEW_INPUT = 1
        private const val MSG_PROCESS_EXITED = 4
        private const val LOG_TAG = "TerminalSession"

        private fun dupTerminalFileDescriptor(
            fileDescriptor: Int,
            client: TerminalSessionClient?,
        ): ParcelFileDescriptor? {
            return try {
                // fromFd 对原始 fd 做 dup：返回的 PFD 持有副本，关闭它不会误关原 fd。
                ParcelFileDescriptor.fromFd(fileDescriptor)
            } catch (e: IOException) {
                Logger.logStackTraceWithMessage(client, LOG_TAG, "Error duplicating FileDescriptor", e)
                System.exit(1)
                null
            }
        }
    }
}
