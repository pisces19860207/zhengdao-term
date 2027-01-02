// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.core.content.edit
import com.example.zhengdao.core.AppPrefs
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.zd.terminal.SemanticCommandTracker
import com.example.zhengdao.zd.terminal.SessionHostNative
import com.example.zhengdao.zd.terminal.TerminalCommandTimeline
import com.example.zhengdao.zd.terminal.TerminalSession
import com.example.zhengdao.zd.terminal.TerminalSessionClient
import com.example.zhengdao.zd.terminal.VseatCutover
import java.io.File

/**
 * M2/M3 会话持有者（**全局单会话模型**）：自研 Rust PTY + `zd_vt` 仿真核心 + zd_session 会话宿主
 * 归本进程级对象所有，终端 UI 只是挂上来的视图——UI 关闭 ≠ 会话死。
 *
 * 生命周期：start() 创建会话对象（进程尚未 spawn）→ 视图 attachSession →
 * 首次 updateSize 时 spawn → onEmulatorSet 回调（视图层注入 autocmd）。
 * 进程级语义：proot 是宿主子进程，进程被杀全部消亡——前台服务的
 * 职责是「阻止被杀」；重进 App 时进程活着 → attach 恢复，死了 → 全新启动。
 *
 * ⚠️ 单会话模型的硬约束（用户 2026-10-07 定稿）：
 *   全局**只有一条**会话（由 zd_session 宿主托管），
 *   分屏用宿主 pane（绿点加副屏 / 黄点收屏），**不开第二个独立会话**。
 *   换 Agent = 把这条会话整条 kill 掉再起一条新的——不存在"并存"。
 *   因此本对象只需记一个 [currentAgentId]（这条会话里跑的是谁），
 *   不需要"扫进程判重"那套东西。
 */
object SessionManager {

    private const val PREFS = "zhengdao-session"
    private const val KEY_CURRENT_AGENT = "current_agent"
    private val mainHandler = Handler(Looper.getMainLooper())
    private var appContext: Context? = null

    /**
     * 当前这条会话里跑的是哪个 Agent（null = 只有裸 bash / 不适用）。
     *
     * 为什么需要它：单会话模型下"点同一个 Agent 该 attach 复用、点别的该 kill 重开"
     * 全靠这一个判断。旧实现用"扫 /proc 数同名进程"来判重——那是"多窗口并存"
     * 思路的产物，方向反了（用户 2026-10-07 指出）：进程数只说明"有几个实例"，
     * 而单会话模型根本不允许并存，需要的是"这条会话里是谁"。
     *
     * 持久化到 [PREFS]：App 进程被杀后重启，还要知道上次跑的是谁才能把它接回来。
     */
    @Volatile
    var currentAgentId: String? = null
        private set

    /**
     * 当前会话对象。
     *
     * ⚠️ 2026-10-12 修 ANR 时补 `@Volatile`：这个字段此前只在主线程读写（`start()` 写、
     * `killInternal()` 清），而现在**粘贴写盘走的是后台线程**（见 `TerminalPasteWriter`），
     * 后台线程需要读它取 pty 出口。没有 `@Volatile` 时，后台线程可能长时间读到旧值
     * （表现为"粘贴无声无息、命令没进去"），而且这种漏读在真机上不可复现——属于典型的
     * "只在别的手机上偶尔发生"的静默错误。赋值语义没变，仍是 `private set` 只许主线程写。
     */
    @Volatile
    var session: TerminalSession? = null
        private set
    /**
     * 会话启动时刻（毫秒；0 = 没有会话）。
     *
     * ⚠️ P2-11（第六十批）补 `@Volatile`：写入点全在会话线程/主线程（`start()` 登记、
     * `killInternal()` 与 onSessionFinished 清零），但**读它的不止一个线程**——
     * [com.example.zhengdao.terminal.SessionService] 的 30 秒巡检（`elapsedText()`）跑在
     * 服务自己的线程上。没有 `@Volatile` 时那里可能长期读到 0，通知里「已运行 N 分钟」
     * 就一直是空串（比读到旧值更糟：不是短一截，而是整段消失）。赋值点一个都没动。
     */
    @Volatile
    var startedAtMs: Long = 0L
        private set

    /** 当前会话是否为回退系统 shell（无 Debian 环境）。视图层据此拦下 autocmd 注入。 */
    @Volatile
    var isFallback: Boolean = false

    /** 当前副 pane 的会话（未分屏为 null）。 */
    @Volatile
    var secondarySession: TerminalSession? = null
        private set

    /** 当前获得焦点的宿主 pane ID（主 pane=1；分屏后可为副 pane）。 */
    @Volatile
    var activePaneId: Int = 1
        private set

    /** 分屏状态变化回调（true=出现副 pane，false=副 pane 收起/退出）。 */
    var onSplitChanged: ((Boolean) -> Unit)? = null

    @Volatile
    private var hostHandle: Long = 0L
    private var hostLaunch: HostLaunch? = null
    private val paneViewports = HashMap<Int, PaneViewport>()
    private var lastTotalCols: Int = 80
    private var lastTotalRows: Int = 24
    private var lastCellWidth: Int = 10
    private var lastCellHeight: Int = 20

    private data class HostLaunch(
        val cmd: String,
        val cwd: String,
        val args: Array<String>,
        val env: Array<String>,
    )

    private data class PaneViewport(val cols: Int, val rows: Int, val cellW: Int, val cellH: Int)

    /**
     * 会话结束回调（§B-补-49 🟢4/🟢6，2026-10-14 接线）：由 [client] 的 onSessionFinished
     * 在引擎回调线程 invoke；TerminalActivity 在 onCreate 里赋值（走本钩子通道而非注册
     * TerminalSessionClient——理由见其接线注释）。**勿再让它变成无赋值点的死钩子**，
     * 文本门禁见 TerminalSessionWiringGateTest。
     */
    var onSessionDied: ((Int) -> Unit)? = null
    /** 视图刷新回调（TerminalActivity 设置：termView.onScreenUpdated()） */
    var onViewUpdate: (() -> Unit)? = null
    /** 复制转发（文字选择菜单 ACTION_COPY → 宿主实现写剪贴板） */
    var onCopyText: ((String) -> Unit)? = null
    /** 粘贴请求转发（ACTION_PASTE → 宿主实现读剪贴板写入会话） */
    var onPasteRequest: (() -> Unit)? = null

    /** OSC 133 命令时间线：终端管理面板「命令」页签读取并订阅。 */
    val commandTimeline = TerminalCommandTimeline()

    /** OSC 133 语义标记状态机（按 pane 记命令开始/结束）。 */
    private val semanticTracker = SemanticCommandTracker()

    /** 回到终端页时撤下后台命令完成通知。 */
    fun dismissCommandNotification() {
        appContext?.let { TerminalCommandNotifier.cancel(it) }
    }

    fun init(context: Context) {
        appContext = context.applicationContext
        // 进程重启后恢复"上次跑的是谁"——用户验收第 5 条（杀 App 再开，还是原来那个 Agent）
        // 就靠这一个字段。session 本身恢复不了（proot 是本进程子进程，一起被杀），
        // 所以能不能"回来还是它"，取决于这里读出的名字。
        currentAgentId = appContext
            ?.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            ?.getString(KEY_CURRENT_AGENT, null)
    }

    /**
     * 登记"这条会话里现在是谁"。
     *
     * 传 null = 会话里没有 Agent（裸 bash、用户敲了 exit、宿主要换环境…）。
     * 写盘是刻意的：App 被杀时不会有任何回调，只能靠这份落盘的记录把 Agent 接回来。
     */
    fun setCurrentAgent(agentId: String?) {
        currentAgentId = agentId
        val ctx = appContext ?: return
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit {
            if (agentId.isNullOrBlank()) remove(KEY_CURRENT_AGENT) else putString(KEY_CURRENT_AGENT, agentId)
        }
    }

    fun isAlive(): Boolean = session?.isRunning == true

    /**
     * 会话对象还在（进程已 spawn，或刚创建、即将在首次 updateSize 时 spawn）。
     *
     * 比 [isAlive] 宽一格，因为 `isRunning` 只在子进程 PID > 0 时为真：
     * onNewIntent（复用实例，会立刻走一遍 attach）紧接着 onResume 又走一遍时，
     * 只认 isAlive 会把刚建好的会话当成"没有会话"，于是 kill 掉重来一次——
     * 同一句启动命令被注入两遍、正要启动的 Agent 被自己的第二次启动顶掉。
     */
    fun hasSession(): Boolean = session != null

    /**
     * **只算**启动计划 —— 重活：SHA256 + 拷 assets + `ZhengdaoDirs.adoptDir` 搬 JM 级缓存。
     *
     * §B 顺序 6 / P1-3（2026-10-14）：它原先藏在 [start] 里、随 start 在主线程跑，
     * 冷启动必卡。拆出来是为了让调用方（`TerminalActivity`）能把它丢到**后台线程**。
     *
     * ⚠️ **只有这一段能后台跑**：[start] 里的 `TerminalSession(...)` 会创建
     * 绑主线程 Looper 的 `Handler`（见 `TerminalSession.kt` 的 `SessionHandler`），它要求
     * 当前线程已有 Looper。后台线程没有 `Looper.prepare()` 时创建会抛异常 ⇒
     * **起会话必须回主线程**。
     *
     * 顺序说明：这里算 plan 发生在 [start] 的 `killInternal` **之前**（原先在之后）。
     * 两者互不依赖（plan 只读文件系统状态、kill 只动进程）⇒ 交换无副作用。
     */
    fun prepareLaunchPlan(context: Context): ProotLauncher.LaunchPlan {
        if (VseatCutover.ENABLED) return buildVseatLaunchPlan(context)
        return ProotLauncher.buildLaunchPlan(context)
    }

    /**
     * 生产 release / QA 虚席路径不执行 proot 的 `runtime.prepare_launch`（生产 release
     * 仍保留 libzd_proot.so 但不经它启动会话，也不使用旧 PTY）。这里只检查真实 Debian
     * rootfs 就绪标记：未就绪返回 `isFallback=true` 供页面拉起既有安装流程，但 [start]
     * 会 fail-closed 拒绝启动，绝不回退系统 shell/PTY。
     */
    private fun buildVseatLaunchPlan(context: Context): ProotLauncher.LaunchPlan {
        val ready = File(context.filesDir, "rootfs/.zhengdao-rootfs-ok").isFile
        return ProotLauncher.LaunchPlan("", emptyArray(), emptyArray(), isFallback = !ready)
    }


    /**
     * 虚席路径的 guest 环境准备：调用 Rust `runtime.guest_env_prepare`（与 proot 路径的
     * `runtime.prepare_launch` 共用同一套自愈/脚本注入/`/tmp` 清理实现），回执事件写运行日志。
     * 返回 false = Rust op 不可用或返回错误（调用方 fail-closed）。
     */
    private fun prepareGuestEnvForVseat(context: Context): Boolean {
        val files = context.filesDir
        val payload = "rootfs=" + RuntimeLaunchCodec.hex(File(files, "rootfs").absolutePath) +
            "\nhome=" + RuntimeLaunchCodec.hex(File(files, "home").absolutePath) +
            "\nws_host=" + RuntimeLaunchCodec.hex(Workspace.hostDir(context).absolutePath)
        val raw = CoreNative.op("runtime.guest_env_prepare", payload)
        if (raw == null) {
            RunLog.log("虚席：runtime.guest_env_prepare 不可用或失败（fail-closed）")
            return false
        }
        for (line in raw.lineSequence()) {
            if (line.startsWith("event.log=")) {
                RunLog.log(RuntimeLaunchCodec.unhex(line.removePrefix("event.log=")))
            }
        }
        return true
    }

    private fun startVseat(context: Context): Pair<Long, SessionHostNative.Spawned> {
        val label = if (VseatCutover.QA_SWITCH) "QA" else "生产"
        val files = context.filesDir
        val nativeDir = File(context.applicationInfo.nativeLibraryDir)
        var flags = 4 // fake_root：等价生产 proot -0
        if (Workspace.isShared(context)) flags = flags or 1
        if (ProotLauncher.storageGranted(context)) flags = flags or 2
        val memLimit = AppPrefs.prefs(context).getString("guest_mem_limit_mb", "0")
            ?.toIntOrNull() ?: 0
        val configured = SessionHostNative.configureVseatPlan(
            rootfs = File(files, "rootfs").absolutePath,
            home = File(files, "home").absolutePath,
            workspace = Workspace.hostDir(context).absolutePath,
            storeRoot = ZhengdaoDirs.root(context).absolutePath,
            nativeDir = nativeDir.absolutePath,
            guestCwd = "/root",
            memLimitMb = memLimit,
            flags = flags,
            seatDir = File(files, "zd-vseat").absolutePath,
        )
        if (!configured) {
            RunLog.log("$label：sessionHostConfigureVseatPlan 失败（plan_launch/启动规划拒绝）：${SessionHostNative.lastPlanError ?: "未知错误"}")
            throw IllegalStateException("$label 虚席启动规划失败（plan_launch 未通过，无回退）")
        }
        if (!SessionHostNative.setEngine(SessionHostNative.ENGINE_VSEAT) ||
            SessionHostNative.engine() != SessionHostNative.ENGINE_VSEAT
        ) {
            RunLog.log("$label：切换虚席引擎失败 engine=${SessionHostNative.engine()}")
            throw IllegalStateException("$label 虚席引擎不可用（无回退）")
        }
        val created = SessionHostNative.create(
            "", files.absolutePath, emptyArray(), emptyArray(),
            INITIAL_ROWS, INITIAL_COLS, INITIAL_CELL_W, INITIAL_CELL_H,
        ) ?: run {
            RunLog.log("$label：sessionHostCreate 返回 null（虚席启动失败，无回退）")
            throw IllegalStateException("$label 虚席会话创建失败")
        }
        return created
    }

    /**
     * 起会话。**必须在有 Looper 的线程上（主线程）调用** —— 原因见 [prepareLaunchPlan] 的警告。
     *
     * @param plan 已由 [prepareLaunchPlan] 算好的启动计划（调用方在后台算、本线程用）。
     *   null 则本线程现算（老路径，行为与改动前一致）。
     */
    fun start(context: Context, plan: ProotLauncher.LaunchPlan? = null): ProotLauncher.LaunchPlan {
        // ⚠️ clearAgent=false：start() 的语义是"给**当前** Agent 起一条干净会话"，
        //    调用方（TerminalActivity 的路由）已经把它登记好了，这里不能抹掉。
        killInternal(context, clearAgent = false)
        val hostCwd = context.filesDir.absolutePath
        val p: ProotLauncher.LaunchPlan
        val created: Pair<Long, SessionHostNative.Spawned>
        if (VseatCutover.ENABLED) {
            val label = if (VseatCutover.QA_SWITCH) "QA" else "生产"
            val vseatPlan = plan ?: buildVseatLaunchPlan(context)
            VseatCutover.requireRootfsReady(!vseatPlan.isFallback, label)
            // 虚席路径补齐 proot 路径同款的 guest 环境准备（DNS/时区自愈、profile.d 脚本注入、
            // /tmp 清理、启动横幅提示等；v0.2.8 的虚席路径漏做这一步导致新装环境缺彩色提示符/
            // 命令时间线/启动提示）。与 configureVseatPlan 同在主线程（同为一次性的文件 IO 成本级），
            // 失败 fail-closed 不起会话、不回退。
            if (!prepareGuestEnvForVseat(context)) {
                throw IllegalStateException("$label：guest 环境准备失败（无回退，详情见运行日志）")
            }
            p = ProotLauncher.LaunchPlan("", emptyArray(), emptyArray(), isFallback = false)
            created = startVseat(context)
        } else {
            p = plan ?: ProotLauncher.buildLaunchPlan(context)
            // P0：会话由自研 Rust 宿主（zd_session）托管——主 pane 立即启动 proot→guest bash，
            // 分屏是宿主里的第二个 pane。宿主创建失败直接抛错（fail-closed）。
            created = SessionHostNative.create(
                p.cmd, hostCwd, p.args, p.env,
                INITIAL_ROWS, INITIAL_COLS, INITIAL_CELL_W, INITIAL_CELL_H,
            ) ?: run {
                RunLog.log("会话宿主创建失败（zd_session sessionHostCreate 返回 null）")
                throw IllegalStateException("会话宿主创建失败")
            }
        }
        val handle = created.first
        val spawned = created.second
        hostHandle = handle
        hostLaunch = HostLaunch(p.cmd, hostCwd, p.args, p.env)
        paneViewports.clear()
        lastTotalCols = INITIAL_COLS
        lastTotalRows = INITIAL_ROWS
        lastCellWidth = INITIAL_CELL_W
        lastCellHeight = INITIAL_CELL_H
        activePaneId = spawned.paneId
        val s = TerminalSession(
            p.cmd,                       // 启动命令（仍保留给旧直接 PTY 路径/日志）
            hostCwd,                        // 宿主侧 cwd
            p.args, p.env,
            1000,                           // 回滚行数
            client,
            TerminalSession.HostBinding(handle, spawned.paneId, spawned.pid) { c, r, w, h ->
                onPaneViewport(spawned.paneId, c, r, w, h)
            },
        )
        session = s
        secondarySession = null
        startedAtMs = System.currentTimeMillis()
        isFallback = p.isFallback
        // 2026-12-08：删掉了这里的 `putLong("started_at", …)`。
        // 那份 pref **只写不读**（全仓没有任何 getLong("started_at")），是纯死状态；
        // 而且不能"补一个读回来"——App 进程被杀时 proot 子进程一起死，会话根本不存在，
        // 读回来只会在通知里显示一段"已运行 N 分钟"的假信息。进程内的 [startedAtMs] 才是真源。
        // #10：日志**排在**前台服务之前——startForegroundService 抛异常时，
        // 「会话启动」这条必须已经落盘（以前它排在后面，抛了就什么都没有）。
        RunLog.log(
            if (VseatCutover.ENABLED) {
                val mode = if (VseatCutover.QA_SWITCH) "虚席 QA" else "生产默认虚席 ENGINE_VSEAT"
                "会话启动（$mode：zd_vpath_launch + vseat-host + zd_vt）agent=${currentAgentId ?: "-"} " +
                    "isFallback=false pane=${spawned.paneId} pid=${spawned.pid}"
            } else {
                "会话启动（zd_session 宿主 + zd_vt + zd_pty）agent=${currentAgentId ?: "-"} " +
                    "isFallback=${p.isFallback} pane=${spawned.paneId} pid=${spawned.pid}"
            }
        )
        SessionService.start(context)
        return p
    }

    private fun activeSessionLocked(): TerminalSession? {
        val sec = secondarySession
        return if (activePaneId != 1 && sec != null) sec else session
    }

    /** 当前活动 pane 的会话（主 pane 或聚焦的副 pane）；供粘贴显式定向写入同一会话。 */
    fun activeSession(): TerminalSession? = activeSessionLocked()

    fun write(text: String) {
        val s = activeSessionLocked() ?: return
        val bytes = text.toByteArray(Charsets.UTF_8)
        s.write(bytes, 0, bytes.size)
    }

    fun write(bytes: ByteArray) {
        activeSessionLocked()?.write(bytes, 0, bytes.size)
    }

    /**
     * 手动改主 pane 尺寸（兼容旧调用）。日常尺寸同步由每个 TerminalView 的 updateSize →
     * [onPaneViewport] 自动完成；宿主模式下直接改主 pane 时只作用于单 pane。
     */
    fun resize(cols: Int, rows: Int) {
        if (hostHandle > 0L && secondarySession == null) {
            runCatching { SessionHostNative.resize(hostHandle, cols, rows, lastCellWidth, lastCellHeight) }
            lastTotalCols = cols
            lastTotalRows = rows
            return
        }
        runCatching { session?.updateSize(cols, rows, 0, 0) }
    }

    // ── 自研会话宿主：分屏 / 收屏 / 焦点 / 尺寸合并 ────────────────────────────

    /** 绿点分屏：在宿主内起第二个 pane（同启动命令、独立 PTY），返回副会话；失败返回 null。 */
    fun splitPane(): TerminalSession? {
        val handle = hostHandle
        val launch = hostLaunch
        if (handle <= 0L || launch == null) return null
        if (session == null || secondarySession != null) return null
        val spawned = SessionHostNative.split(handle) ?: return null
        val total = lastTotalRows.coerceAtLeast(2)
        val top = total / 2
        val bottom = total - top
        paneViewports[1] = PaneViewport(lastTotalCols, top, lastCellWidth, lastCellHeight)
        paneViewports[spawned.paneId] = PaneViewport(lastTotalCols, bottom, lastCellWidth, lastCellHeight)
        activePaneId = spawned.paneId
        val second = TerminalSession(
            launch.cmd, launch.cwd, launch.args, launch.env, 1000, client,
            TerminalSession.HostBinding(handle, spawned.paneId, spawned.pid) { c, r, w, h ->
                onPaneViewport(spawned.paneId, c, r, w, h)
            },
        )
        secondarySession = second
        // split_pane 只改了模型几何，主 pane 的 PTY 需要一次 resize 才会收到 SIGWINCH。
        runCatching { SessionHostNative.resize(handle, lastTotalCols, total, lastCellWidth, lastCellHeight) }
        RunLog.log("会话宿主分屏：pane=${spawned.paneId} pid=${spawned.pid}")
        onSplitChanged?.invoke(true)
        return second
    }

    /** 黄点收屏：关掉副 pane（主 pane 不可关），主 pane 恢复整屏尺寸。 */
    fun closeSplitPane(): Boolean {
        val handle = hostHandle
        val sec = secondarySession ?: return false
        if (handle <= 0L) return false
        val paneId = sec.hostPaneId
        val ok = SessionHostNative.closePane(handle, paneId)
        secondarySession = null
        paneViewports.remove(paneId)
        if (activePaneId == paneId) {
            activePaneId = 1
            runCatching { SessionHostNative.focus(handle, 1) }
        }
        val main = paneViewports[1]
        if (main != null) {
            lastTotalCols = main.cols
            lastTotalRows = main.rows
            lastCellWidth = main.cellW
            lastCellHeight = main.cellH
            runCatching {
                SessionHostNative.resize(handle, main.cols, main.rows, main.cellW, main.cellH)
            }
        }
        RunLog.log("会话宿主收屏：pane=$paneId ok=$ok")
        onSplitChanged?.invoke(false)
        return ok
    }

    /** 切换焦点 pane（点击哪块终端就由哪块接收键盘输入）。 */
    fun focusPane(paneId: Int): Boolean {
        val handle = hostHandle
        if (handle <= 0L) return false
        if (paneId != 1 && secondarySession?.hostPaneId != paneId) return false
        val ok = SessionHostNative.focus(handle, paneId)
        if (ok) activePaneId = paneId
        return ok
    }

    /**
     * 某个 pane 的视图尺寸变化：更新该 pane 的仿真器已在 TerminalSession 里完成，这里把
     * 各 pane 的行列合并成宿主总尺寸（单 pane=自身；分屏=上下两块之和，宿主再上下均分）。
     */
    private fun onPaneViewport(paneId: Int, cols: Int, rows: Int, cellW: Int, cellH: Int) {
        val handle = hostHandle
        if (handle <= 0L) return
        if (cols <= 0 || rows <= 0) return
        paneViewports[paneId] = PaneViewport(cols, rows, cellW.coerceAtLeast(0), cellH.coerceAtLeast(0))
        val sec = secondarySession
        val totalRows: Int
        val mainVp = paneViewports[1] ?: return
        if (sec == null) {
            if (paneId != 1) return
            totalRows = rows
        } else {
            val secondVp = paneViewports[sec.hostPaneId] ?: return
            totalRows = mainVp.rows + secondVp.rows
        }
        val totalCols = mainVp.cols
        lastTotalCols = totalCols
        lastTotalRows = totalRows
        lastCellWidth = mainVp.cellW
        lastCellHeight = mainVp.cellH
        runCatching {
            SessionHostNative.resize(handle, totalCols, totalRows, mainVp.cellW, mainVp.cellH)
        }
    }

    private fun destroyHostLocked() {
        val handle = hostHandle
        hostHandle = 0L
        hostLaunch = null
        paneViewports.clear()
        activePaneId = 1
        if (handle > 0L) runCatching { SessionHostNative.destroy(handle) }
    }

    /**
     * 杀掉当前会话（单会话模型里 = 「killCurrentSession」）。
     *
     * 连 Agent 记录一起清掉：调用方的语义都是"这条会话作废了"（换 Agent、重装环境、
     * 用户主动关）——留着名字只会让下次进终端去接一个早就不存在的东西。
     */
    fun kill(context: Context) = killInternal(context, clearAgent = true)

    private fun killInternal(context: Context, clearAgent: Boolean) {
        if (clearAgent) setCurrentAgent(null)
        val s = session
        val sec = secondarySession
        if (s == null && hostHandle <= 0L) {
            // 会话早就没了（比如进程刚重启）——但 Agent 记录该清还是要清，
            // 否则下一次进终端会去"恢复"一个已经不存在的会话。
            if (clearAgent) SessionService.stop(context)
            return
        }
        session = null
        secondarySession = null
        startedAtMs = 0L
        isFallback = false
        semanticTracker.reset()
        commandTimeline.clear()
        // 宿主 Drop 会 kill 全部 pane 的进程组并回收线程；先销毁宿主，再清残留会话对象。
        destroyHostLocked()
        s?.finishIfRunning()
        sec?.finishIfRunning()
        SessionService.stop(context)
        RunLog.log("会话已停止" + if (clearAgent) "（并清空当前 Agent 记录）" else "")
    }

    /**
     * 会话真的结束了才清理；**陈旧的退出回调必须丢掉**。
     *
     * ⚠️ 为什么必须比对"是哪一个会话结束了"，而不是看 [session] 字段现在的值：
     * [killInternal]（换 Agent / 重开终端都走它）会先 finish 掉旧会话、紧接着把**新**
     * 会话装上（[start]），而旧会话的 onSessionFinished 是引擎读线程**稍后**才回来的，
     * 本站的 post 又要等当前主线程消息跑完才执行。两条合起来：这条 runnable 真正跑起来
     * 时，[session] 往往已经是那条**新**会话——而新会话在首次 updateSize（spawn）之前
     * isRunning 也是 false（见 [hasSession] 的注释）。旧写法 `session?.isRunning == false`
     * 于是会把"刚要启动的新会话"当成"刚结束的旧会话"清掉：Agent 记录被抹（下次进终端
     * 接不回来）、前台服务被停（退到后台就可能被杀）、视图收到 [onSessionDied] 做结束处理
     * （重置行缓冲 + 中文结束提示；2026-10-14 🟢4 接线时核对——**本类不关页**，
     * 页面去留由用户自己决定，原文"并关页"是过度承诺）。
     * 加身份比对后，凡是"结束的不是当前这条"一律丢弃，清理只可能发生在当前会话身上。
     */
    private fun onFinished(finished: TerminalSession, code: Int) {
        mainHandler.post {
            val main = session
            val sec = secondarySession
            if (finished !== main && finished !== sec) return@post
            if (finished === sec) {
                // 副 pane 自己退出（例如在里面敲 exit）：收起分屏，主会话不受影响。
                val paneId = finished.hostPaneId
                secondarySession = null
                paneViewports.remove(paneId)
                if (activePaneId == paneId) {
                    activePaneId = 1
                    if (hostHandle > 0L) runCatching { SessionHostNative.focus(hostHandle, 1) }
                }
                val handle = hostHandle
                if (handle > 0L) {
                    runCatching { SessionHostNative.closePane(handle, paneId) }
                    val vp = paneViewports[1]
                    if (vp != null) {
                        lastTotalCols = vp.cols
                        lastTotalRows = vp.rows
                        lastCellWidth = vp.cellW
                        lastCellHeight = vp.cellH
                        runCatching { SessionHostNative.resize(handle, vp.cols, vp.rows, vp.cellW, vp.cellH) }
                    }
                }
                RunLog.log("副 pane 退出 pane=$paneId code=$code")
                semanticTracker.forgetPane(paneId)
                commandTimeline.abandonPane(paneId)
                onSplitChanged?.invoke(false)
                return@post
            }
            if (session !== finished) return@post
            if (!finished.isRunning) {
                session = null
                secondarySession = null
                semanticTracker.reset()
                destroyHostLocked()
                startedAtMs = 0L
                // 会话是「自己结束」的（用户敲了 exit / 宿主 pane 被关闭），
                // 说明那条会话里已经什么都不跑了 —— 清掉记录，下次进终端不该再
                // 拿一个已经退出的 Agent 去"恢复"。注意：App 进程被杀时本回调
                // **不会触发**（进程直接消失），所以"杀 App 再开还是它"仍然成立。
                setCurrentAgent(null)
                appContext?.let {
                    SessionService.stop(it)
                }
                RunLog.log("会话退出 code=$code")
                onSessionDied?.invoke(code)
            }
        }
    }

    // ── TerminalSessionClient：引擎回调桥（视图刷新转发 + 退出处理）──
    private val client = object : TerminalSessionClient {
        override fun onTextChanged(changedSession: TerminalSession) { onViewUpdate?.invoke() }
        override fun onTitleChanged(changedSession: TerminalSession) {}
        override fun onSessionFinished(finishedSession: TerminalSession) {
            val code = runCatching { finishedSession.getExitStatus() }.getOrDefault(-1)
            onFinished(finishedSession, code)
        }
        override fun onCopyTextToClipboard(session: TerminalSession, text: String) {
            onCopyText?.invoke(text)
        }
        override fun onPasteTextFromClipboard(session: TerminalSession?) {
            // 安全加固：guest 程序不得通过终端控制序列触发宿主自动读剪贴板并灌入 stdin。
            // 用户主动粘贴走 UI 按钮/菜单/快捷键（doPaste），不再由终端回调自动触发。
        }
        override fun onBell(session: TerminalSession) {}
        override fun onColorsChanged(session: TerminalSession) {}
        override fun onSemanticMark(session: TerminalSession, mark: Int, exitCode: Int) {
            val paneId = paneIdOf(session)
            when (val event = semanticTracker.onMark(mark, paneId, session.semanticCommand, exitCode)) {
                is SemanticCommandTracker.Event.CommandStarted -> {
                    commandTimeline.start(event.paneId, event.command, event.startedAtMs)
                }
                is SemanticCommandTracker.Event.CommandFinished -> {
                    commandTimeline.finish(
                        event.paneId,
                        event.endedAtMs,
                        event.durationMs,
                        event.exitCode,
                    )
                    appContext?.let { TerminalCommandNotifier.onCommandFinished(it, event) }
                }
                null -> {}
            }
        }
        override fun onTerminalCursorStateChange(state: Boolean) {}
        override fun setTerminalShellPid(session: TerminalSession, pid: Int) {}
        // §B-补-49 🟢4（2026-10-14）：改传 BAR（细竖线，值 2）——用户明确要求"光标细一点"。
        // 原传 0（BLOCK 方块），而 TerminalActivity 的 getTerminalCursorStyle 传 BAR；
        // 但 Activity 的 client 从未注册（见 🟢4 对账）⇒ 实际一直是方块。
        override fun getTerminalCursorStyle(): Int = 2
        override fun logError(tag: String, message: String) { RunLog.log("E: $message") }
        override fun logWarn(tag: String, message: String) { RunLog.log("W: $message") }
        override fun logInfo(tag: String, message: String) {}
        override fun logDebug(tag: String, message: String) {}
        override fun logVerbose(tag: String, message: String) {}
        override fun logStackTraceWithMessage(tag: String, message: String, e: Exception) {
            RunLog.log("E: $message ${e.message}")
        }
        override fun logStackTrace(tag: String, e: Exception) {
            RunLog.log("E: ${e.message}")
        }
    }

    private fun paneIdOf(session: TerminalSession): Int {
        val id = session.hostPaneId
        if (id > 0) return id
        return if (session === secondarySession) 2 else 1
    }

    private const val INITIAL_COLS = 80
    private const val INITIAL_ROWS = 24
    private const val INITIAL_CELL_W = 10
    private const val INITIAL_CELL_H = 20
}
