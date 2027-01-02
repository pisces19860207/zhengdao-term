// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.terminal

import com.example.zhengdao.zdjni.ZdJni

/**
 * 自研 Rust 虚席会话宿主（`zd_vseat` + `zd_sv`，经 `rust/zdjni/src/session_api.rs`）的 Kotlin 薄包装。
 * proot 会话引擎与内核 PTY（`zd_session` / `zd_pty`）已切离，宿主后端恒为虚席。
 *
 * 设计：
 * - 句柄由 Kotlin 持有，所有操作经 [ZdJni.sessionHost*] 进入 Rust；JVM 单测环境不可用时返回 null/false；
 * - 主 pane 固定 ID=1，副 pane 由宿主分配（不复用）；最多两块 pane；
 * - 读写与退出等待都是阻塞 JNI：读线程/写线程应各自在独立线程调用，不要在宿主锁内重入。
 */
object SessionHostNative {

    const val ENGINE_LEGACY = 0
    const val ENGINE_VSEAT = 1

    /** 最近一次 `configureVseatPlan` 的 JNI 异常文本（仅诊断用；成功时清空）。 */
    @Volatile
    var lastPlanError: String? = null
        private set

    data class Spawned(val paneId: Int, val pid: Int)

    /**
     * 配置虚席传输参数（仅由受控测试/候选入口调用）。
     * 本调用不会切换引擎；生产入口统一经 [VseatCutover] 与 `configureVseatPlan` 显式规划，
     * [ENGINE_LEGACY] 回退请求恒被 Rust 侧 fail-closed 拒绝。
     */
    fun configureVseat(
        launcher: String,
        preload: String,
        root: String,
        binds: String,
        hostRoot: String,
        seatFile: String,
    ): Boolean {
        if (!ZdJni.available) return false
        return runCatching {
            ZdJni.sessionHostConfigureVseat(launcher, preload, root, binds, hostRoot, seatFile) == 0
        }.getOrDefault(false)
    }

    /**
     * 生产等价虚席启动规划：由 Rust `zd_vpath_launch::plan_launch` 生成
     * `LaunchPlan` 并保存为虚席 SessionConfig 模板。
     * flags: bit0=ws_shared, bit1=storage_granted, bit2=fake_root。
     */
    fun configureVseatPlan(
        rootfs: String,
        home: String,
        workspace: String,
        storeRoot: String,
        nativeDir: String,
        guestCwd: String,
        memLimitMb: Int,
        flags: Int,
        seatDir: String,
    ): Boolean {
        if (!ZdJni.available) {
            lastPlanError = "ZdJni 不可用"
            return false
        }
        lastPlanError = null
        return runCatching {
            ZdJni.sessionHostConfigureVseatPlan(
                rootfs, home, workspace, storeRoot, nativeDir, guestCwd, memLimitMb, flags, seatDir,
            ) == 0
        }.onFailure {
            lastPlanError = it.message ?: it.javaClass.simpleName
        }.getOrDefault(false)
    }

    /** 显式选择后端引擎：仅 1=虚席（需已配置传输参数/计划）；0（旧 proot+内核 PTY）恒被拒绝。 */
    fun setEngine(engine: Int): Boolean {
        if (!ZdJni.available) return false
        return runCatching { ZdJni.sessionHostSetEngine(engine) == 0 }.getOrDefault(false)
    }

    /** 查询当前后端引擎；JNI 不可用时按唯一生产引擎（虚席）返回。 */
    fun engine(): Int {
        if (!ZdJni.available) return ENGINE_VSEAT
        return runCatching { ZdJni.sessionHostEngine() }.getOrDefault(ENGINE_VSEAT)
    }

    /** 创建宿主并启动主 pane；失败返回 null。 */
    fun create(
        cmd: String,
        cwd: String,
        args: Array<String>,
        env: Array<String>,
        rows: Int,
        columns: Int,
        cellWidth: Int,
        cellHeight: Int,
    ): Pair<Long, Spawned>? {
        if (!ZdJni.available) return null
        val info = IntArray(2)
        return runCatching {
            val handle = ZdJni.sessionHostCreate(
                cmd, cwd, args, env, rows, columns, cellWidth, cellHeight, info,
            )
            if (handle <= 0L) null else handle to Spawned(info[1], info[0])
        }.getOrNull()
    }

    fun split(handle: Long): Spawned? {
        if (!ZdJni.available || handle <= 0L) return null
        val info = IntArray(2)
        return runCatching {
            val id = ZdJni.sessionHostSplit(handle, info)
            if (id <= 0) null else Spawned(info[1], info[0])
        }.getOrNull()
    }

    fun closePane(handle: Long, paneId: Int): Boolean {
        if (!ZdJni.available || handle <= 0L) return false
        return runCatching { ZdJni.sessionHostClosePane(handle, paneId) == 0 }.getOrDefault(false)
    }

    fun focus(handle: Long, paneId: Int): Boolean {
        if (!ZdJni.available || handle <= 0L) return false
        return runCatching { ZdJni.sessionHostFocus(handle, paneId) }.getOrDefault(false)
    }

    fun resize(handle: Long, columns: Int, rows: Int, cellWidth: Int, cellHeight: Int): Int {
        if (!ZdJni.available || handle <= 0L) return -1
        return runCatching {
            ZdJni.sessionHostResize(handle, columns, rows, cellWidth, cellHeight)
        }.getOrDefault(-1)
    }

    /**
     * 向宿主 pane 写入输入字节（虚席后端为非阻塞有界队列）。
     *
     * 返回值契约：
     * - `>0`：本次实际接受的字节数，可小于 [count]；调用方只推进已接受部分，余下继续按序写；
     * - `0`：队列满背压，可重试状态（不是 EOF/错误）；调用方必须保留 `data[offset until offset+count)` 余量、
     *   有界退避后重试，不得退出写线程或丢弃字节；
     * - `<0`（含 JNI 不可用时的 `-1`）：无效 handle / 队列关闭 / 错误，按原语义退出。
     */
    fun write(handle: Long, paneId: Int, data: ByteArray, offset: Int, count: Int): Int {
        if (!ZdJni.available || handle <= 0L || count <= 0) return -1
        return runCatching {
            ZdJni.sessionHostWrite(handle, paneId, data, offset, count)
        }.getOrDefault(-1)
    }

    /** 返回 >0 字节数、0 超时、-1 EOF、-2 无效/错误。 */
    fun read(handle: Long, paneId: Int, out: ByteArray, maxBytes: Int, timeoutMs: Int): Int {
        if (!ZdJni.available || handle <= 0L) return -2
        return runCatching {
            ZdJni.sessionHostRead(handle, paneId, out, maxBytes, timeoutMs)
        }.getOrDefault(-2)
    }

    fun waitExit(handle: Long, paneId: Int): Int {
        if (!ZdJni.available || handle <= 0L) return Int.MIN_VALUE
        return runCatching { ZdJni.sessionHostWait(handle, paneId) }.getOrDefault(Int.MIN_VALUE)
    }

    fun restart(handle: Long, paneId: Int, cmd: String, args: Array<String>): Spawned? {
        if (!ZdJni.available || handle <= 0L) return null
        val info = IntArray(2)
        return runCatching {
            if (ZdJni.sessionHostRestart(handle, paneId, cmd, args, info) == 0) {
                Spawned(info[1], info[0])
            } else {
                null
            }
        }.getOrNull()
    }

    fun activePane(handle: Long): Int {
        if (!ZdJni.available || handle <= 0L) return -1
        return runCatching { ZdJni.sessionHostActivePane(handle) }.getOrDefault(-1)
    }

    fun pid(handle: Long, paneId: Int): Int {
        if (!ZdJni.available || handle <= 0L) return -1
        return runCatching { ZdJni.sessionHostPid(handle, paneId) }.getOrDefault(-1)
    }

    fun destroy(handle: Long) {
        if (!ZdJni.available || handle <= 0L) return
        runCatching { ZdJni.sessionHostDestroy(handle) }
    }
}