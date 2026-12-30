// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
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
import java.nio.charset.StandardCharsets
import java.util.UUID
import com.example.zhengdao.termcore.BuildConfig as TermCoreBuildConfig
import com.example.zhengdao.zd.compose.TerminalCommandLine

/**
 * 一条终端会话：连接自研 Rust PTY（`ZdPtyJni`）、Rust 仿真器（`TerminalEmulator`）与 UI 回调。
 *
 * 生命周期全部在 Android 主线程推进（[initializeEmulator] / [updateSize] / 收尾回调），
 * 后台仅有三个短生命周期线程：读 PTY、写 PTY、等待子进程退出；它们只通过
 * [ByteQueue] 与主线程交换数据，再经 Handler 投递状态消息。
 *
 * pid 哨兵：0 表示尚未启动，-1 表示已结束，正数才是运行中的子进程。
 */
class TerminalSession(
    private val shellPath: String,
    private val cwd: String,
    private val launchArgs: Array<String>,
    private val launchEnv: Array<String>,
    private val transcriptRows: Int?,
    private var client: TerminalSessionClient?,
    private val hostBinding: HostBinding? = null,
) : TerminalOutput() {

    /**
     * 绑定到自研 Rust 会话宿主（`SessionHostNative`）的一个 pane。
     *
     * 绑定时子进程已由宿主启动：[pid] 是该 pane 的 proot 子进程；读写与退出等待都经宿主
     * 的 `sessionHostRead/Write/Wait`，不再走旧 `ZdPtyJni` 的直接 PTY fd 路径。
     * [onViewport] 把该 pane 视图算出的行列/像素回传给 [SessionManager]，
     * 由后者合并成宿主总尺寸（分屏时上下两块共同决定）。
     */
    class HostBinding(
        val handle: Long,
        val paneId: Int,
        val pid: Int,
        val onViewport: (columns: Int, rows: Int, cellWidth: Int, cellHeight: Int) -> Unit,
    )

    @JvmField
    val mHandle: String = UUID.randomUUID().toString()

    /** 应用层用于标识会话的名字（非终端标题）。 */
    @JvmField
    var mSessionName: String? = null

    private var emulatorRef: TerminalEmulator? = null

    /**
     * OSC 133 `B` 标记时从屏幕当前行光标前缀捕获的提示符文本。
     * 没有 shell 集成（或旧 bash 未发射标记）时为 null，视图层可回退到逐字输入的猜测。
     */
    @Volatile
    var semanticPrompt: String? = null
        private set

    /** OSC 133 `C` 标记时从提示符后提取出来的命令文本（空白/提取失败时为 null）。 */
    @Volatile
    var semanticCommand: String? = null
        private set
    private val ptyToSession = ByteQueue(64 * 1024)
    private val sessionToPty = ByteQueue(4096)

    @Volatile
    private var shellPid = 0
    private var shellExitStatus = 0
    private var terminalFd = 0
    private var terminalFdDup: ParcelFileDescriptor? = null

    /** 启动失败原因（成功时为 null）。 */
    @Volatile
    var startupError: String? = null
        private set

    /** 进程已退出但 PTY 读端未在超时内 EOF 时被强制收尾的次数。 */
    @Volatile
    var forcedEofTimeoutCount: Int = 0
        private set

    // 以下状态只在主线程 Handler 中读写。
    private var processExited = false
    private var readerReachedEof = false
    private var pendingExitCode = 0
    private var finishing = false

    @Volatile
    private var resourcesCleaned = false

    private val mainHandler = SessionHandler()

    val emulator: TerminalEmulator?
        get() = emulatorRef

    val isRunning: Boolean
        get() = synchronized(this) { shellPid > 0 }

    val pid: Int
        get() = shellPid

    /** 宿主 pane ID（未接入宿主时为 0）。 */
    val hostPaneId: Int
        get() = hostBinding?.paneId ?: 0

    val isHostBound: Boolean
        get() = hostBinding != null

    fun getExitStatus(): Int = synchronized(this) { shellExitStatus }

    fun getTitle(): String? = emulatorRef?.title

    fun updateTerminalSessionClient(newClient: TerminalSessionClient?) {
        client = newClient
        emulatorRef?.updateTerminalSessionClient(newClient)
    }

    /** 通知 PTY 新尺寸；首次调用会创建仿真器并启动子进程。 */
    fun updateSize(columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int) {
        val emulator = emulatorRef
        if (emulator == null) {
            initializeEmulator(columns, rows, cellWidthPixels, cellHeightPixels)
            return
        }
        val binding = hostBinding
        if (binding != null) {
            emulator.resize(columns, rows, cellWidthPixels, cellHeightPixels)
            if (!resourcesCleaned) {
                binding.onViewport(columns, rows, cellWidthPixels, cellHeightPixels)
            }
            return
        }
        if (TermCoreBuildConfig.VSEAT_QA) {
            throw IllegalStateException("vseat-qa 构建禁用旧内核 PTY 路径，会话必须绑定虚席宿主")
        }
        if (isRunning && terminalFd > 0) {
            ZdPtyJni.setPtyWindowSize(terminalFd, rows, columns, cellWidthPixels, cellHeightPixels)
        }
        emulator.resize(columns, rows, cellWidthPixels, cellHeightPixels)
    }

    private fun checkMainThread() {
        val main = Looper.getMainLooper() ?: return
        check(Looper.myLooper() === main) {
            "TerminalSession callbacks must run on the main thread (current=${Looper.myLooper()})"
        }
    }

    /** 创建仿真器并启动 shell 子进程、PTY 读写线程与退出等待线程。 */
    fun initializeEmulator(columns: Int, rows: Int, cellWidthPixels: Int, cellHeightPixels: Int) {
        checkMainThread()
        if (resourcesCleaned) {
            Logger.logWarn(client, LOG_TAG, "initializeEmulator called on a finished session")
            return
        }

        var createdEmulator: TerminalEmulator? = null
        var spawnedPid = 0
        try {
            createdEmulator = TerminalEmulator(
                this, columns, rows, cellWidthPixels, cellHeightPixels, transcriptRows, client,
            )
            emulatorRef = createdEmulator

            val binding = hostBinding
            if (binding != null) {
                // 子进程已由虚席/会话宿主启动：这里只接管输出/输入/退出，不再 spawn。
                if (binding.pid <= 0) throw IOException("host pane ${binding.paneId} has invalid pid=${binding.pid}")
                shellPid = binding.pid
                spawnedPid = binding.pid
                client?.setTerminalShellPid(this, spawnedPid)
                startHostReaderThread(binding)
                startHostWriterThread(binding)
                startHostWaiterThread(binding)
                binding.onViewport(columns, rows, cellWidthPixels, cellHeightPixels)
                return
            }
            if (TermCoreBuildConfig.VSEAT_QA) {
                throw IllegalStateException("vseat-qa 构建禁止旧内核 PTY 子进程路径（hostBinding 为空）")
            }

            val pidHolder = IntArray(1)
            val fd = ZdPtyJni.createSubprocess(
                shellPath, cwd, launchArgs, launchEnv, pidHolder,
                rows, columns, cellWidthPixels, cellHeightPixels,
            )
            if (fd < 0) throw IOException("createSubprocess returned fd=$fd")
            terminalFd = fd
            spawnedPid = pidHolder[0]
            if (spawnedPid <= 0) throw IOException("createSubprocess returned pid=$spawnedPid")

            shellPid = spawnedPid
            client?.setTerminalShellPid(this, spawnedPid)

            val dup = duplicateTerminalFd(fd, client)
                ?: throw IOException("Failed to duplicate terminal file descriptor")
            terminalFdDup = dup
            val descriptor: FileDescriptor = dup.fileDescriptor

            startReaderThread(spawnedPid, descriptor)
            startWriterThread(spawnedPid, descriptor)
            startWaiterThread(spawnedPid)
        } catch (e: Exception) {
            rollbackStartup(createdEmulator, spawnedPid, e)
        }
    }

    private fun startReaderThread(pid: Int, descriptor: FileDescriptor) {
        object : Thread("ZdTermReader[$pid]") {
            override fun run() {
                try {
                    val input = FileInputStream(descriptor)
                    val buffer = ByteArray(4096)
                    while (true) {
                        val count = input.read(buffer)
                        if (count == -1) break
                        if (!ptyToSession.write(buffer, 0, count)) break
                        mainHandler.sendEmptyMessage(MSG_NEW_INPUT)
                    }
                } catch (_: Exception) {
                    // 子进程退出或 fd 被关闭导致的读失败：走正常 EOF 收尾。
                } finally {
                    mainHandler.sendEmptyMessage(MSG_INPUT_EOF)
                }
            }
        }.start()
    }

    private fun startWriterThread(pid: Int, descriptor: FileDescriptor) {
        object : Thread("ZdTermWriter[$pid]") {
            override fun run() {
                val buffer = ByteArray(4096)
                try {
                    val output = FileOutputStream(descriptor)
                    while (true) {
                        val count = sessionToPty.read(buffer, true)
                        if (count == -1) return
                        output.write(buffer, 0, count)
                    }
                } catch (_: IOException) {
                    // 对端关闭后写失败：线程自然结束。
                }
            }
        }.start()
    }

    private fun startWaiterThread(pid: Int) {
        object : Thread("ZdTermWaiter[$pid]") {
            override fun run() {
                val exitCode = ZdPtyJni.waitFor(pid)
                mainHandler.sendMessage(mainHandler.obtainMessage(MSG_PROCESS_EXITED, exitCode))
            }
        }.start()
    }

    private fun startHostReaderThread(binding: HostBinding) {
        object : Thread("ZdTermHostReader[${binding.paneId}]") {
            override fun run() {
                try {
                    val buffer = ByteArray(4096)
                    while (!resourcesCleaned) {
                        val count = SessionHostNative.read(binding.handle, binding.paneId, buffer, buffer.size, 200)
                        if (count > 0) {
                            val n = minOf(count, buffer.size)
                            if (!ptyToSession.write(buffer, 0, n)) break
                            mainHandler.sendEmptyMessage(MSG_NEW_INPUT)
                        } else if (count == 0) {
                            continue // 200ms 超时，回到循环头检查清理标志
                        } else {
                            break // -1 EOF / -2 无效或错误：走正常 EOF 收尾
                        }
                    }
                } catch (_: Throwable) {
                    // 宿主销毁 / 管道断开：走正常 EOF 收尾。
                } finally {
                    mainHandler.sendEmptyMessage(MSG_INPUT_EOF)
                }
            }
        }.start()
    }

    private fun startHostWriterThread(binding: HostBinding) {
        object : Thread("ZdTermHostWriter[${binding.paneId}]") {
            override fun run() {
                val buffer = ByteArray(4096)
                try {
                    while (!resourcesCleaned) {
                        val count = sessionToPty.read(buffer, true)
                        if (count <= 0) return
                        // 0 = 队列满背压：保留当前 buffer 余量退避重试，不丢弃、不退出写线程。
                        val result = HostWritePump.pump(
                            buffer = buffer,
                            count = count,
                            isCancelled = { resourcesCleaned },
                            write = { data, offset, length ->
                                SessionHostNative.write(
                                    binding.handle, binding.paneId, data, offset, length,
                                )
                            },
                        )
                        if (result.outcome != HostWritePump.Outcome.COMPLETED) return
                    }
                } catch (_: Throwable) {
                    // 队列关闭或宿主销毁：线程自然结束。
                }
            }
        }.start()
    }

    private fun startHostWaiterThread(binding: HostBinding) {
        object : Thread("ZdTermHostWaiter[${binding.paneId}]") {
            override fun run() {
                val exitCode = SessionHostNative.waitExit(binding.handle, binding.paneId)
                mainHandler.sendMessage(mainHandler.obtainMessage(MSG_PROCESS_EXITED, exitCode))
            }
        }.start()
    }

    private fun duplicateTerminalFd(fd: Int, callback: TerminalSessionClient?): ParcelFileDescriptor? {
        return try {
            // fromFd 会 dup 出新描述符，关闭副本不会误关原始 fd。
            ParcelFileDescriptor.fromFd(fd)
        } catch (e: IOException) {
            Logger.logStackTraceWithMessage(callback, LOG_TAG, "Error duplicating FileDescriptor", e)
            null
        }
    }

    /** 启动失败回滚：终止子进程、关闭资源、销毁仿真器并通知客户端。 */
    internal fun rollbackStartup(createdEmulator: TerminalEmulator?, pid: Int, cause: Exception) {
        startupError = cause.message ?: cause.javaClass.simpleName
        Logger.logStackTraceWithMessage(client, LOG_TAG, "Failed to initialize terminal session", cause)
        mainHandler.removeCallbacksAndMessages(null)
        if (pid > 0 && (!TermCoreBuildConfig.VSEAT_QA || hostBinding == null)) {
            try {
                Os.kill(pid, OsConstants.SIGKILL)
            } catch (_: ErrnoException) {
                // 子进程可能已自行退出。
            }
            if (!TermCoreBuildConfig.VSEAT_QA) {
                Thread({
                    try {
                        ZdPtyJni.waitFor(pid)
                    } catch (_: Throwable) {
                        // 已回收或 JNI 不可用。
                    }
                }, "ZdTermReaper[$pid]").apply {
                    isDaemon = true
                    start()
                }
            }
        }
        cleanupResources(-1)
        createdEmulator?.close()
        emulatorRef = null
        client?.onSessionFinished(this)
    }

    override fun write(data: ByteArray, offset: Int, count: Int) {
        if (shellPid > 0) sessionToPty.write(data, offset, count)
    }

    /** 将 Unicode 码点按 UTF-8 写入（可选前置 ESC，供 Alt 组合键使用）。 */
    fun writeCodePoint(prependEscape: Boolean, codePoint: Int) {
        require(codePoint in 0..0x10FFFF && codePoint !in 0xD800..0xDFFF) {
            "Invalid code point: $codePoint"
        }
        val encoded = String(Character.toChars(codePoint)).toByteArray(StandardCharsets.UTF_8)
        val payload = if (prependEscape) ByteArray(encoded.size + 1).also {
            it[0] = 27
            encoded.copyInto(it, 1)
        } else {
            encoded
        }
        write(payload, 0, payload.size)
    }

    internal fun notifyScreenUpdate() {
        client?.onTextChanged(this)
    }

    fun reset() {
        emulatorRef?.reset()
        notifyScreenUpdate()
    }

    /** 结束运行中的 shell（SIGKILL）；尚未启动或已结束时为空操作。 */
    fun finishIfRunning() {
        if (!isRunning) return
        // 宿主托管的 pane 由 SessionHostNative.destroy/closePane 按进程组回收，这里不能再按 pid 单杀。
        if (hostBinding != null) return
        if (TermCoreBuildConfig.VSEAT_QA) return
        try {
            Os.kill(shellPid, OsConstants.SIGKILL)
        } catch (e: ErrnoException) {
            Logger.logWarn(client, LOG_TAG, "Failed sending SIGKILL: ${e.message}")
        }
    }

    internal fun cleanupResources(exitStatus: Int) {
        if (resourcesCleaned) return
        resourcesCleaned = true
        synchronized(this) {
            shellPid = -1
            shellExitStatus = exitStatus
        }
        sessionToPty.close()
        ptyToSession.close()
        terminalFdDup?.let {
            try {
                it.close()
            } catch (_: IOException) {
                // 关闭路径忽略副本关闭失败，下面仍会关闭原始 fd。
            }
        }
        terminalFdDup = null
        val fd = terminalFd
        terminalFd = 0
        if (fd > 0 && !TermCoreBuildConfig.VSEAT_QA) ZdPtyJni.close(fd)
    }

    /** 测试可观察的输出旁路；生产路径恒为 null，不影响仿真器写入。 */
    internal var outputObserver: ((ByteArray, Int) -> Unit)? = null

    private fun appendToEmulator(buffer: ByteArray, count: Int) {
        emulatorRef?.append(buffer, count)
        outputObserver?.invoke(buffer, count)
    }

    /** 仅单测使用：向 PTY→主线程队列注入一段输出。 */
    internal fun enqueuePtyOutputForTest(bytes: ByteArray): Boolean =
        ptyToSession.write(bytes, 0, bytes.size)

    private fun drainOutputToEmulator(): Int {
        val buffer = mainHandler.receiveBuffer
        var total = 0
        while (true) {
            val count = ptyToSession.read(buffer, false)
            if (count <= 0) break
            appendToEmulator(buffer, count)
            total += count
        }
        return total
    }

    /** “进程退出”和“读线程 EOF”都到达后收尾，保证尾部输出不丢。 */
    internal fun maybeFinishSession() {
        if (resourcesCleaned || finishing) return
        if (!processExited || !readerReachedEof) return
        finishing = true
        mainHandler.removeMessages(MSG_FORCE_FINISH)
        val exitCode = pendingExitCode

        // 先排空释放队列空间，再关闭；关闭后队列仍允许读完残留字节，再排空一次收尾。
        drainOutputToEmulator()
        cleanupResources(exitCode)
        drainOutputToEmulator()

        var notice = "\r\n[Process completed"
        if (exitCode == Int.MIN_VALUE) notice += " (wait failed)"
        else if (exitCode > 0) notice += " (code $exitCode)"
        else if (exitCode < 0) notice += " (signal ${-exitCode})"
        notice += " - press Enter]"
        val bytes = notice.toByteArray(StandardCharsets.UTF_8)
        appendToEmulator(bytes, bytes.size)
        notifyScreenUpdate()
        client?.onSessionFinished(this)
    }

    override fun titleChanged(oldTitle: String?, newTitle: String?) {
        client?.onTitleChanged(this)
    }

    override fun onCopyTextToClipboard(text: String) {
        client?.onCopyTextToClipboard(this, text)
    }

    override fun onPasteTextFromClipboard() {
        client?.onPasteTextFromClipboard(this)
    }

    override fun onBell() {
        client?.onBell(this)
    }

    override fun onColorsChanged() {
        client?.onColorsChanged(this)
    }

    override fun onSemanticMark(mark: Int, exitCode: Int) {
        when (mark) {
            SemanticCommandTracker.MARK_PROMPT_END -> {
                semanticCommand = null
                semanticPrompt = captureSemanticPrompt()
            }
            SemanticCommandTracker.MARK_COMMAND_START -> {
                semanticCommand = extractSemanticCommand()
            }
            else -> {
                semanticCommand = null
            }
        }
        client?.onSemanticMark(this, mark, exitCode)
    }

    private fun captureSemanticPrompt(): String? {
        val em = emulatorRef ?: return null
        if (em.isAlternateBufferActive) return null
        val row = em.cursorRow
        val col = em.cursorCol
        if (row !in 0 until em.mRows || col <= 0) return null
        val snap = em.screen.getRowSnapshot(row)
        val end = snap.findStartOfColumn(col).coerceIn(0, snap.spaceUsed)
        if (end <= 0) return null
        val prefix = String(snap.mText, 0, end)
        return prefix.takeIf { it.isNotBlank() }
    }

    private fun extractSemanticCommand(): String? {
        val em = emulatorRef ?: return null
        if (em.isAlternateBufferActive) return null
        val prompt = semanticPrompt ?: return null
        val rows = ArrayList<String>(em.mRows)
        for (r in 0 until em.mRows) {
            val snap = em.screen.getRowSnapshot(r)
            rows.add(String(snap.mText, 0, snap.spaceUsed.coerceAtMost(snap.mText.size)))
        }
        return TerminalCommandLine.extract(rows, em.cursorRow, prompt)
    }

    /** 读取 shell 当前工作目录；拿不到返回 null。 */
    fun getCwd(): String? {
        val pid = shellPid
        if (pid < 1) return null
        return try {
            val link = "/proc/$pid/cwd/"
            val resolved = File(link).canonicalPath
            val withSlash = if (resolved.endsWith("/")) resolved else "$resolved/"
            if (link != withSlash) resolved else null
        } catch (e: IOException) {
            Logger.logStackTraceWithMessage(client, LOG_TAG, "Error getting current directory", e)
            null
        } catch (e: SecurityException) {
            Logger.logStackTraceWithMessage(client, LOG_TAG, "Error getting current directory", e)
            null
        }
    }

    internal fun onReaderReachedEof() {
        readerReachedEof = true
        maybeFinishSession()
    }

    internal fun onProcessExited(exitCode: Int) {
        processExited = true
        pendingExitCode = exitCode
        if (!readerReachedEof) {
            // 后台进程可能仍占用 PTY 从端，设置兜底超时避免会话永远不结束。
            mainHandler.removeMessages(MSG_FORCE_FINISH)
            mainHandler.sendEmptyMessageDelayed(MSG_FORCE_FINISH, EXIT_EOF_TIMEOUT_MS)
        }
        maybeFinishSession()
    }

    internal fun onForceFinishTimeout() {
        if (readerReachedEof || resourcesCleaned) return
        forcedEofTimeoutCount++
        val pendingBytes = ptyToSession.size()
        Logger.logWarn(
            client,
            LOG_TAG,
            "PTY reader did not reach EOF within ${EXIT_EOF_TIMEOUT_MS}ms; " +
                "forcing session finish (timeoutCount=$forcedEofTimeoutCount, " +
                "pendingBytes=$pendingBytes)",
        )
        readerReachedEof = true
        maybeFinishSession()
    }

    @SuppressLint("HandlerLeak")
    private inner class SessionHandler : Handler(Looper.getMainLooper()) {
        val receiveBuffer = ByteArray(64 * 1024)

        override fun handleMessage(msg: Message) {
            if (resourcesCleaned) return
            if (drainOutputToEmulator() > 0) notifyScreenUpdate()
            when (msg.what) {
                MSG_NEW_INPUT -> Unit
                MSG_INPUT_EOF -> onReaderReachedEof()
                MSG_PROCESS_EXITED -> onProcessExited(msg.obj as Int)
                MSG_FORCE_FINISH -> onForceFinishTimeout()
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
    }
}