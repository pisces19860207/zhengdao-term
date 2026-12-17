// 本文件原为 Termux terminal-emulator（Apache-2.0，v0.119.0-beta.3）衍生文件；已由证道项目改写为 Kotlin
// 并保留全部补丁（isRunning 判据 mShellPid > 0、fd dup 等）。修改点见 PROVENANCE.md §3。
package com.example.zhengdao.zd.terminal

import android.annotation.SuppressLint
import android.os.Handler
import android.os.Looper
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

    /** 启动/运行失败原因（成功时为 null），供日志与界面排查。 */
    @Volatile
    var startupError: String? = null
        private set

    /** 退出排空状态：只在主线程 Handler 里读写。 */
    private var mProcessExited = false
    private var mInputReaderDone = false
    private var mPendingExitCode = 0
    private var mFinishing = false
    @Volatile
    private var mCleanedUp = false

    /** 进程已退出但 PTY reader 未在 2 秒内 EOF，被强制收尾的次数（诊断用）。 */
    @Volatile
    var forcedEofTimeoutCount: Int = 0
        private set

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
            // 进程已退出时 fd 已关闭，只重排仿真器，不再向 PTY 发 ioctl。
            if (isRunning && mTerminalFileDescriptor > 0) {
                ZdPtyJni.setPtyWindowSize(mTerminalFileDescriptor, rows, columns, cellWidthPixels, cellHeightPixels)
            }
            mEmulator!!.resize(columns, rows, cellWidthPixels, cellHeightPixels)
        }
    }

    /** 与 TerminalEmulator 口径一致：回调/仿真/启动都在主线程（JVM 单测 main looper 为空时跳过）。 */
    private fun requireMainThread() {
        val main = Looper.getMainLooper() ?: return
        check(Looper.myLooper() === main) {
            "TerminalSession callbacks must run on the main thread (current=${Looper.myLooper()})"
        }
    }

    /** 设置仿真器尺寸并启动终端仿真（首次 spawn 子进程与读写/等待线程）。 */
    fun initializeEmulator(columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int) {
        requireMainThread()
        if (mCleanedUp) {
            Logger.logWarn(mClient, LOG_TAG, "initializeEmulator called on a finished session")
            return
        }
        var emulator: TerminalEmulator? = null
        var terminalFd = -1
        var pid = 0
        try {
            emulator = TerminalEmulator(
                this, columns, rows, cellWidthPixels, cellHeightPixels, mTranscriptRows, mClient,
            )
            mEmulator = emulator

            val processId = IntArray(1)
            terminalFd = ZdPtyJni.createSubprocess(
                mShellPath, mCwd, mArgs, mEnv, processId,
                rows, columns, cellWidthPixels, cellHeightPixels,
            )
            if (terminalFd >= 0) mTerminalFileDescriptor = terminalFd
            if (terminalFd < 0) throw IOException("createSubprocess returned fd=$terminalFd")
            pid = processId[0]
            if (pid <= 0) throw IOException("createSubprocess returned pid=$pid")

            mShellPid = pid
            mClient?.setTerminalShellPid(this, pid)

            val dup = dupTerminalFileDescriptor(terminalFd, mClient)
                ?: throw IOException("Failed to duplicate terminal file descriptor")
            mTerminalFdDup = dup
            val terminalFileDescriptorWrapped: FileDescriptor = dup.fileDescriptor

            object : Thread("TermSessionInputReader[pid=$pid]") {
                override fun run() {
                    try {
                        val termIn = FileInputStream(terminalFileDescriptorWrapped)
                        val buffer = ByteArray(4096)
                        while (true) {
                            val read = termIn.read(buffer)
                            if (read == -1) break
                            if (!mProcessToTerminalIOQueue.write(buffer, 0, read)) break
                            mMainThreadHandler.sendEmptyMessage(MSG_NEW_INPUT)
                        }
                    } catch (e: Exception) {
                        // 进程退出/句柄关闭导致的读失败：正常收尾，交给主线程排空。
                    } finally {
                        mMainThreadHandler.sendEmptyMessage(MSG_INPUT_EOF)
                    }
                }
            }.start()

            object : Thread("TermSessionOutputWriter[pid=$pid]") {
                override fun run() {
                    val buffer = ByteArray(4096)
                    try {
                        val termOut = FileOutputStream(terminalFileDescriptorWrapped)
                        while (true) {
                            val bytesToWrite = mTerminalToProcessIOQueue.read(buffer, true)
                            if (bytesToWrite == -1) return
                            termOut.write(buffer, 0, bytesToWrite)
                        }
                    } catch (e: IOException) {
                        // Ignore.
                    }
                }
            }.start()

            object : Thread("TermSessionWaiter[pid=$pid]") {
                override fun run() {
                    val processExitCode = ZdPtyJni.waitFor(pid)
                    mMainThreadHandler.sendMessage(
                        mMainThreadHandler.obtainMessage(MSG_PROCESS_EXITED, processExitCode),
                    )
                }
            }.start()
        } catch (e: Exception) {
            rollbackStartup(emulator, pid, e)
        }
    }

    /** 启动失败回滚：杀子进程、关 dup/fd/队列、销毁仿真器，不再 System.exit。 */
    private fun rollbackStartup(emulator: TerminalEmulator?, pid: Int, cause: Exception) {
        startupError = cause.message ?: cause.javaClass.simpleName
        Logger.logStackTraceWithMessage(mClient, LOG_TAG, "Failed to initialize terminal session", cause)
        mMainThreadHandler.removeCallbacksAndMessages(null)
        if (pid > 0) {
            try {
                Os.kill(pid, OsConstants.SIGKILL)
            } catch (ignored: ErrnoException) {
                // 进程可能已经自行退出。
            }
            // 回收被 SIGKILL 的子进程，避免留下 zombie；在独立线程 waitpid，不阻塞主线程。
            // 若正常等待线程已启动，重复 waitpid 最多得到 ECHILD，不会影响另一线程。
            Thread(object : Runnable {
                override fun run() {
                    try {
                        ZdPtyJni.waitFor(pid)
                    } catch (ignored: Throwable) {
                        // 已回收或 JNI 不可用：无需再处理。
                    }
                }
            }, "TermSessionReaper[pid=$pid]").apply {
                isDaemon = true
                start()
            }
        }
        cleanupResources(-1)
        emulator?.close()
        mEmulator = null
        mClient?.onSessionFinished(this)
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
        if (mCleanedUp) return
        mCleanedUp = true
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
        val fd = mTerminalFileDescriptor
        mTerminalFileDescriptor = 0
        if (fd > 0) ZdPtyJni.close(fd)
    }

    /** 主线程排空当前队列里所有可见输出，返回累计字节数。 */
    private fun drainProcessOutput(): Int {
        var total = 0
        while (true) {
            val n = mProcessToTerminalIOQueue.read(mMainThreadHandler.mReceiveBuffer, false)
            if (n <= 0) break
            mEmulator?.append(mMainThreadHandler.mReceiveBuffer, n)
            total += n
        }
        return total
    }

    /** 等待“进程退出 + 读线程 EOF”两个条件都满足后再收尾，避免丢尾部输出。 */
    internal fun maybeFinishSession() {
        if (mCleanedUp || mFinishing) return
        if (!mProcessExited || !mInputReaderDone) return
        mFinishing = true
        mMainThreadHandler.removeMessages(MSG_FORCE_FINISH)
        val exitCode = mPendingExitCode
        // 先排空一次释放队列空间，再 close：ByteQueue.close 会与正在进行的 write 串行，
        // 关闭后残留字节仍可读，因此 close 后再排空一次可收齐“关闭瞬间刚写入”的数据。
        drainProcessOutput()
        cleanupResources(exitCode)
        drainProcessOutput()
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
        mClient?.onSessionFinished(this)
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
    inner class MainThreadHandler : Handler(Looper.getMainLooper()) {
        val mReceiveBuffer = ByteArray(64 * 1024)
        override fun handleMessage(msg: Message) {
            if (mCleanedUp) return
            if (drainProcessOutput() > 0) notifyScreenUpdate()
            when (msg.what) {
                MSG_NEW_INPUT -> Unit
                MSG_INPUT_EOF -> {
                    mInputReaderDone = true
                    maybeFinishSession()
                }
                MSG_PROCESS_EXITED -> {
                    mProcessExited = true
                    mPendingExitCode = msg.obj as Int
                    if (!mInputReaderDone) {
                        // 正常情况下读线程很快 EOF；仅当后台子进程仍占着 PTY 从端时兜底。
                        removeMessages(MSG_FORCE_FINISH)
                        sendEmptyMessageDelayed(MSG_FORCE_FINISH, EXIT_EOF_TIMEOUT_MS)
                    }
                    maybeFinishSession()
                }
                MSG_FORCE_FINISH -> {
                    if (!mInputReaderDone) {
                        forcedEofTimeoutCount++
                        val pendingBytes = mProcessToTerminalIOQueue.size()
                        Logger.logWarn(
                            mClient,
                            LOG_TAG,
                            "PTY reader did not reach EOF within ${EXIT_EOF_TIMEOUT_MS}ms; " +
                                "forcing session finish (timeoutCount=$forcedEofTimeoutCount, " +
                                "pendingBytes=$pendingBytes)",
                        )
                        mInputReaderDone = true
                        maybeFinishSession()
                    }
                }
            }
        }
    }

    companion object {
        private const val MSG_NEW_INPUT = 1
        private const val MSG_INPUT_EOF = 2
        private const val MSG_PROCESS_EXITED = 4
        private const val MSG_FORCE_FINISH = 5
        private const val EXIT_EOF_TIMEOUT_MS = 2_000L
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
                null
            }
        }
    }
}
