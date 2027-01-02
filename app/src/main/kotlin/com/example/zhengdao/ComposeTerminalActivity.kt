// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao

import android.app.AlertDialog
import android.app.ComponentCaller
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.annotation.SuppressLint
import android.view.KeyEvent
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.TextUnit
import androidx.core.view.WindowCompat
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.rootfs.EnvUpdatePolicy
import com.example.zhengdao.rootfs.RootfsDownloader
import com.example.zhengdao.rootfs.RootfsIndexFetcher
import com.example.zhengdao.rootfs.RootfsInstaller
import com.example.zhengdao.rootfs.RootfsMarker
import com.example.zhengdao.term.R
import com.example.zhengdao.terminal.AppSkin
import com.example.zhengdao.terminal.EdgeSwipeTracker
import com.example.zhengdao.terminal.KnowledgeBaseHints
import com.example.zhengdao.terminal.NetWatch
import com.example.zhengdao.terminal.ProotLauncher
import com.example.zhengdao.terminal.SessionManager
import com.example.zhengdao.terminal.ShellTokens
import com.example.zhengdao.terminal.TerminalBackgroundSpec
import com.example.zhengdao.terminal.TerminalCopyHistory
import com.example.zhengdao.terminal.TerminalLinkPolicy
import com.example.zhengdao.terminal.TerminalScrollbackSearch
import com.example.zhengdao.terminal.TerminalPasteWriter
import com.example.zhengdao.terminal.TerminalPrefs
import com.example.zhengdao.terminal.deriveTerminalRequest
import com.example.zhengdao.terminal.downloadPercentBucket
import com.example.zhengdao.ui.AgentRepository
import com.example.zhengdao.term.AppThemes
import com.example.zhengdao.term.SkinStore
import com.example.zhengdao.term.TerminalBackgroundSurface
import com.example.zhengdao.term.TerminalManagerPanel
import com.example.zhengdao.term.ZdCompactButton
import com.example.zhengdao.ui.AppState
import com.example.zhengdao.ui.InstallProgress
import com.example.zhengdao.util.HumanizeError
import com.example.zhengdao.zd.compose.TerminalView
import com.example.zhengdao.zd.compose.TerminalViewState
import com.example.zhengdao.zd.compose.TerminalZoom
import java.io.File
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Compose 视图层终端页（2026-12-17 起；2026-12-18 起界面完全对齐旧 TerminalActivity）。
 *
 * 页面只做"宿主组装"：白边黑卡窗口、米色工具栏与红黄绿三灯、居中标题、复制/粘贴、
 * 状态横幅、Compose 终端区（[TerminalView]）、底部浅色两排快捷键条。会话仍由
 * [SessionManager] 进程级持有；终端渲染/输入/选区/滚动全部走 `zd/compose` 的新实现。
 */
class ComposeTerminalActivity : ComponentActivity() {

    private lateinit var state: TerminalViewState

    private val pasteExecutor: ExecutorService = Executors.newSingleThreadExecutor { r ->
        Thread(r, "zd-compose-paste").apply { isDaemon = true }
    }
    private val pasteWriter by lazy { TerminalPasteWriter(pasteExecutor) }

    private var overlayOpen = false

    private val mainHandler = Handler(Looper.getMainLooper())
    private val screenUpdateQueued = AtomicBoolean(false)
    private val screenUpdateRunnable = Runnable {
        screenUpdateQueued.set(false)
        if (!isDestroyed) {
            state.onScreenUpdated()
            if (splitActive.value) splitState.value?.onScreenUpdated()
        }
    }

    // 与旧 TerminalActivity 共用 SessionManager 的全局回调：用固定实例注册，销毁时按身份清除，
    // 避免误清掉旧页 / 或因并存页面覆盖而丢回调。
    private val viewUpdateCallback: () -> Unit = { scheduleScreenUpdate() }
    private val sessionDiedCallback: (Int) -> Unit = { code ->
        mainHandler.post {
            if (isDestroyed) return@post
            splitActive.value = false
            paneCount = 1
            state.onScreenUpdated()
            splitState.value?.onScreenUpdated()
            android.util.Log.i("TerminalSession", "session finished code=$code")
            Toast.makeText(
                this,
                "这一屏的会话已经结束了。命令在后台跑完了，下次进来就是新的一屏。",
                Toast.LENGTH_LONG,
            ).show()
        }
    }
    private val copyTextCallback: (String) -> Unit = { text ->
        // 安全加固：OSC 52 写剪贴板必须经用户确认，不能由 guest 静默覆盖系统剪贴板。
        mainHandler.post {
            if (isDestroyed || text.isEmpty()) return@post
            pendingClipboardWrite.value = text
        }
    }

    private fun commitClipboardWrite(text: String) {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("zhengdao-term", text))
        TerminalCopyHistory.add(this, text)
        Toast.makeText(
            this,
            resources.getQuantityString(R.plurals.term_copied_chars, text.length, text.length),
            Toast.LENGTH_SHORT,
        ).show()
    }
    private val pasteRequestCallback: () -> Unit = {
        mainHandler.post { if (!isDestroyed && !isFinishing) doPaste() }
    }
    private val splitChangedCallback: (Boolean) -> Unit = { active ->
        mainHandler.post {
            if (isDestroyed) return@post
            if (active) {
                val sec = SessionManager.secondarySession
                if (sec != null) {
                    val ss = ensureSplitState()
                    if (ss.session !== sec) ss.attachSession(sec)
                    splitActive.value = true
                    paneCount = 2
                }
            } else {
                splitActive.value = false
                paneCount = 1
            }
        }
    }

    /** 副 pane 的视图状态：与主 pane 同一套度量/提示/链接处理，但不注入 autocmd。 */
    private fun ensureSplitState(): TerminalViewState {
        splitState.value?.let { return it }
        val density = resources.displayMetrics.density
        val ss = TerminalViewState(
            context = applicationContext,
            textSizePx = (SkinStore.effectiveSizeDp(this) * density).toInt(),
            typeface = TerminalPrefs.typeface(this),
            lineHeightMultiplier = SkinStore.effectiveLineHeightMultiplier(this),
        )
        ss.onNotice = { message -> Toast.makeText(this, message, Toast.LENGTH_SHORT).show() }
        ss.onCopied = { text ->
            Toast.makeText(
                this,
                resources.getQuantityString(R.plurals.term_copied_chars, text.length, text.length),
                Toast.LENGTH_SHORT,
            ).show()
        }
        ss.onOpenLink = { uri -> openLink(uri) }
        splitState.value = ss
        return ss
    }

    private fun activeViewState(): TerminalViewState? {
        if (!::state.isInitialized) return null
        val ss = splitState.value
        return if (SessionManager.activePaneId != 1 && ss != null && splitActive.value) ss else state
    }

    // 界面外观状态（与旧 Activity 的 View 属性一一对应）。
    private val canvasBg = mutableIntStateOf(0xFF1C1B18.toInt())
    private val canvasImage = mutableStateOf<String?>(null)
    private val canvasScrim = mutableFloatStateOf(TerminalBackgroundSpec.DEFAULT_SCRIM)
    private val appScheme = mutableStateOf<AppSkin>(com.example.zhengdao.terminal.Skins.systemLight)
    private val insetDp = mutableIntStateOf(TerminalPrefs.DEFAULT_INSET_DP)
    private val verticalInsetDp = mutableIntStateOf(4)
    private val fallback = mutableStateOf(false)
    private val bannerTextState = mutableStateOf<String?>(null)
    private val splitActive = mutableStateOf(false)
    private val splitState = mutableStateOf<TerminalViewState?>(null)
    private var paneCount = -1

    // ── 宿主流程状态（原先在 TerminalActivity，随视图层替换一并迁入） ──
    private var fallbackActive = false
    private var pendingAutocmd: String? = null
    private var pendingAgentId: String? = null
    private var pendingPrefill: String? = null
    private var routed = false
    private var envUpdatePending = false
    private val sessionStartGate = com.example.zhengdao.terminal.SessionStartGate()
    private val installPromptShown = AtomicBoolean(false)
    private val autoInstallTried = AtomicBoolean(false)
    private val installing = AtomicBoolean(false)
    private val trustedLinkHosts = mutableSetOf<String>()
    private val pendingLinkConfirm = mutableStateOf<String?>(null)
    private val pendingClipboardWrite = mutableStateOf<String?>(null)
    private val netWatch = NetWatch()
    private var netProbeScheduled = false
    private val netProbeRunnable = Runnable {
        netProbeScheduled = false
        probeNetwork()
        scheduleNetProbe()
    }
    private val edgeSwipe = EdgeSwipeTracker()

    private fun installSessionCallbacks() {
        SessionManager.onViewUpdate = viewUpdateCallback
        SessionManager.onSessionDied = sessionDiedCallback
        SessionManager.onCopyText = copyTextCallback
        SessionManager.onPasteRequest = pasteRequestCallback
        SessionManager.onSplitChanged = splitChangedCallback
    }

    private fun scheduleScreenUpdate() {
        if (screenUpdateQueued.compareAndSet(false, true)) {
            mainHandler.post(screenUpdateRunnable)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        // 顶部状态栏/底部导航栏都铺在白色外框上，使用深色系统图标（与旧终端页的白色
        // 4dp 外框一致，不再让 App 的黑底压住状态栏）。
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.light(
                android.graphics.Color.TRANSPARENT,
                android.graphics.Color.TRANSPARENT,
            ),
            navigationBarStyle = SystemBarStyle.light(
                android.graphics.Color.TRANSPARENT,
                android.graphics.Color.TRANSPARENT,
            ),
        )
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = true
            isAppearanceLightNavigationBars = true
        }
        RunLog.init(
            applicationContext,
            legacyLogsDir = { com.example.zhengdao.core.ZhengdaoDirs.logsDir(it) },
            adoptFile = com.example.zhengdao.core.ZhengdaoDirs::adoptFile,
        )
        SessionManager.init(applicationContext)
        if (savedInstanceState == null) {
            readRequestFromIntent(intent)
            envUpdatePending = intent.getBooleanExtra(EXTRA_CHECK_ENV_UPDATE, false)
        }

        applyTerminalAppearance()
        installEdgeSwipeToClose()
        bannerTextState.value = InstallProgress.state.value?.text

        val density = resources.displayMetrics.density
        state = TerminalViewState(
            context = applicationContext,
            textSizePx = (SkinStore.effectiveSizeDp(this) * density).toInt(),
            typeface = TerminalPrefs.typeface(this),
            lineHeightMultiplier = SkinStore.effectiveLineHeightMultiplier(this),
        )
        state.onNotice = { message -> Toast.makeText(this, message, Toast.LENGTH_SHORT).show() }
        state.onCopied = { text ->
            Toast.makeText(
                this,
                resources.getQuantityString(R.plurals.term_copied_chars, text.length, text.length),
                Toast.LENGTH_SHORT,
            ).show()
        }
        state.onOpenLink = { uri -> openLink(uri) }
        state.onEmulatorSet = {
            // 进程 spawn 完成后注入待执行命令/预填，并起网络探针。
            mainHandler.post {
                if (!fallbackActive) startNetWatch()
                injectPendingAutocmd()
                injectPendingPrefill()
            }
        }

        // 已有会话：立刻挂上，避免白屏一帧。
        SessionManager.session?.let { state.attachSession(it) }
        fallbackActive = SessionManager.isFallback
        fallback.value = fallbackActive

        setContent {
            val scheme = appScheme.value
            val systemDark = isSystemInDarkTheme()
            LaunchedEffect(scheme, systemDark) { applyTerminalAppearance() }
            MaterialTheme(
                colorScheme = AppThemes.colorScheme(scheme, systemDark),
                typography = AppThemes.typography(),
                shapes = AppThemes.shapes(),
            ) {
                ComposeTerminalScreen(
                    state = state,
                    shell = scheme.shell,
                    canvasBg = canvasBg.intValue,
                    terminalBackgroundImage = canvasImage.value,
                    terminalBackgroundScrim = canvasScrim.floatValue,
                    insetDp = insetDp.intValue,
                    verticalInsetDp = verticalInsetDp.intValue,
                    isFallback = fallback.value,
                    distroLabel = runCatching {
                        com.example.zhengdao.rootfs.RootfsMarker.read(File(filesDir, "rootfs"))
                            ?.distro?.removePrefix("debian-")
                    }.getOrNull()?.takeIf { it.isNotBlank() } ?: "13.8",
                    bannerText = bannerTextState.value,
                    onDismissBanner = { bannerTextState.value = null },
                    onClose = { finish() },
                    onCopy = ::copyVisibleScreen,
                    onPaste = ::doPaste,
                    onSplit = ::splitPane,
                    onCloseSplit = ::closePane,
                    onZoom = ::handlePinchZoom,
                    onOverlayChanged = { overlayOpen = it },
                    splitState = if (splitActive.value) splitState.value else null,
                    onPaneFocused = { uiPane ->
                        mainHandler.post {
                            val hostPane = if (uiPane == 1) {
                                1
                            } else {
                                SessionManager.secondarySession?.hostPaneId ?: -1
                            }
                            if (hostPane > 0) SessionManager.focusPane(hostPane)
                        }
                    },
                )
                pendingLinkConfirm.value?.let { url ->
                    ExternalLinkConfirmDialog(
                        url = url,
                        onConfirm = ::confirmPendingLink,
                        onDismiss = { pendingLinkConfirm.value = null },
                    )
                }
                pendingClipboardWrite.value?.let { text ->
                    ClipboardWriteConfirmDialog(
                        text = text,
                        onConfirm = {
                            pendingClipboardWrite.value = null
                            commitClipboardWrite(text)
                        },
                        onDismiss = { pendingClipboardWrite.value = null },
                    )
                }
            }
        }
    }

    private fun isSystemDark(): Boolean =
        (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
            Configuration.UI_MODE_NIGHT_YES

    private fun applyTerminalAppearance() {
        val systemDark = isSystemDark()
        val scheme = SkinStore.effective(this, systemDark)
        appScheme.value = scheme
        TerminalPrefs.writePalette(scheme)
        SessionManager.session?.emulator?.mColors?.reset()
        SessionManager.secondarySession?.emulator?.mColors?.reset()
        canvasBg.intValue = scheme.terminal.background
        val background = scheme.terminalBackground.sanitized()
        canvasImage.value = background.imageName
        canvasScrim.floatValue = background.scrim
        insetDp.intValue = TerminalPrefs.insetDp(this)
        verticalInsetDp.intValue = SkinStore.effectiveVerticalInsetDp(this)
        val lightBars = AppThemes.isLight(scheme, systemDark)
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = lightBars
            isAppearanceLightNavigationBars = lightBars
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        applyTerminalAppearance()
        if (::state.isInitialized) state.onScreenUpdated()
        splitState.value?.onScreenUpdated()
    }

    override fun onResume() {
        super.onResume()
        SessionManager.dismissCommandNotification()
        installSessionCallbacks()
        if (envUpdatePending) {
            envUpdatePending = false
            checkEnvUpdate()
        } else {
            ensureStartedAndAttach()
        }
        startNetWatch()
        val staleFailures = netWatch.failureCount
        if (staleFailures > 0) {
            netWatch.resetFailures()
            RunLog.log("终端：失败计数已清零（重新进入终端，旧账 $staleFailures 次）")
        }
        fallbackActive = SessionManager.isFallback
        fallback.value = fallbackActive
        applyTerminalAppearance()
        state.onScreenUpdated()
        val density = resources.displayMetrics.density
        state.updateMetrics(
            textSizePx = (SkinStore.effectiveSizeDp(this) * density).toInt(),
            typeface = TerminalPrefs.typeface(this),
            lineHeightMultiplier = SkinStore.effectiveLineHeightMultiplier(this),
        )
        val sec = SessionManager.secondarySession
        if (sec != null) {
            val ss = ensureSplitState()
            if (ss.session !== sec) ss.attachSession(sec)
            ss.updateMetrics(
                textSizePx = (SkinStore.effectiveSizeDp(this) * density).toInt(),
                typeface = TerminalPrefs.typeface(this),
                lineHeightMultiplier = SkinStore.effectiveLineHeightMultiplier(this),
            )
            ss.onScreenUpdated()
            splitActive.value = true
            paneCount = 2
        } else {
            splitActive.value = false
            if (SessionManager.hasSession()) paneCount = 1
        }
    }

    override fun onPause() {
        stopNetWatch()
        mainHandler.removeCallbacks(screenUpdateRunnable)
        screenUpdateQueued.set(false)
        super.onPause()
    }

    override fun onNewIntent(intent: Intent, caller: ComponentCaller) {
        super.onNewIntent(intent, caller)
        setIntent(intent)
        readRequestFromIntent(intent)
        routed = false
        if (envUpdatePending) {
            envUpdatePending = false
            checkEnvUpdate()
        } else {
            ensureStartedAndAttach()
        }
    }

    override fun dispatchTouchEvent(ev: android.view.MotionEvent): Boolean {
        val density = resources.displayMetrics.density
        val edge = EDGE_SWIPE_WIDTH_DP * density
        val trigger = EDGE_SWIPE_TRIGGER_DP * density
        val slop = EDGE_SWIPE_SLOP_DP * density
        when (ev.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> edgeSwipe.onDown(ev.x, ev.y, edge)
            android.view.MotionEvent.ACTION_MOVE,
            android.view.MotionEvent.ACTION_UP -> {
                val up = ev.actionMasked == android.view.MotionEvent.ACTION_UP
                val hit = edgeSwipe.onDrag(ev.x, ev.y, trigger, slop) {
                    ::state.isInitialized && state.selection != null
                }
                if (hit) finish()
                if (up) edgeSwipe.onUp()
            }
            android.view.MotionEvent.ACTION_CANCEL -> edgeSwipe.onCancel()
        }
        return super.dispatchTouchEvent(ev)
    }

    // RestrictedApi 定向豁免（不放宽全局 lint 门禁）：androidx.core 的
    // ComponentActivity.dispatchKeyEvent 标了 @RestrictTo(LIBRARY_GROUP_PREFIX)，
    // 但它是带 @CallSuper 的框架回调，应用层覆写是合法用法（覆写 + super 调用
    // 均被 lint 误报）；此处只豁免本函数，其余 RestrictedApi 用法仍会被拦截。
    @SuppressLint("RestrictedApi")
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        // 终端内的搜索/历史/确认弹窗打开时，键盘事件交给 Compose 文本控件，不再被终端拦截。
        if (overlayOpen) return super.dispatchKeyEvent(event)
        // 硬件键盘在隐藏输入框尚未获得焦点时也能发送特殊键/组合键；返回 false 的可打印键继续交给 Compose/IME。
        if (event.action == KeyEvent.ACTION_DOWN) {
            val target = activeViewState()
            if (target != null && target.handleHardwareKeyDown(event.keyCode, event.metaState, event.unicodeChar)) {
                return true
            }
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onDestroy() {
        mainHandler.removeCallbacksAndMessages(null)
        if (SessionManager.onViewUpdate === viewUpdateCallback) SessionManager.onViewUpdate = null
        if (SessionManager.onSessionDied === sessionDiedCallback) SessionManager.onSessionDied = null
        if (SessionManager.onCopyText === copyTextCallback) SessionManager.onCopyText = null
        if (SessionManager.onPasteRequest === pasteRequestCallback) SessionManager.onPasteRequest = null
        if (SessionManager.onSplitChanged === splitChangedCallback) SessionManager.onSplitChanged = null
        stopNetWatch()
        pasteExecutor.shutdownNow()
        KnowledgeBaseHints.reset()
        super.onDestroy()
    }

    private fun openLink(uri: String): Boolean {
        val verdict = TerminalLinkPolicy.classify(uri, trustedLinkHosts)
        return when (verdict) {
            TerminalLinkPolicy.Verdict.REJECT -> {
                Toast.makeText(this, getString(R.string.term_link_blocked), Toast.LENGTH_SHORT).show()
                true
            }
            TerminalLinkPolicy.Verdict.CONFIRM,
            TerminalLinkPolicy.Verdict.OPEN_SYSTEM -> {
                pendingLinkConfirm.value = uri
                true
            }
            TerminalLinkPolicy.Verdict.OPEN_IN_APP -> {
                openTrustedLink(uri, verdict)
                true
            }
        }
    }

    private fun confirmPendingLink() {
        val uri = pendingLinkConfirm.value ?: return
        pendingLinkConfirm.value = null
        val verdict = TerminalLinkPolicy.classify(uri, trustedLinkHosts)
        openTrustedLink(uri, verdict)
    }

    private fun openTrustedLink(uri: String, verdict: TerminalLinkPolicy.Verdict) {
        val ok = when (verdict) {
            TerminalLinkPolicy.Verdict.OPEN_IN_APP,
            TerminalLinkPolicy.Verdict.CONFIRM -> ExternalLinkOpener.openWeb(this, uri).also { opened ->
                if (opened) ExternalLinkOpener.rememberHost(trustedLinkHosts, uri)
            }
            TerminalLinkPolicy.Verdict.OPEN_SYSTEM -> ExternalLinkOpener.openSystem(this, uri)
            TerminalLinkPolicy.Verdict.REJECT -> false
        }
        if (!ok) {
            val msg = if (verdict == TerminalLinkPolicy.Verdict.REJECT) {
                getString(R.string.term_link_blocked)
            } else {
                "无法打开链接"
            }
            Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
        }
    }

    /** 顶部「复制」：整屏可见区快拷（与旧 TerminalActivity 的 btn_copy_top 同口径）。 */
    private fun copyVisibleScreen() {
        val text = runCatching { state.visibleText() }.getOrNull()?.trimEnd()
        if (text.isNullOrEmpty()) {
            Toast.makeText(this, getString(R.string.term_nothing_to_copy), Toast.LENGTH_SHORT).show()
            return
        }
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("terminal", text))
        TerminalCopyHistory.add(this, text)
        Toast.makeText(
            this,
            resources.getQuantityString(R.plurals.term_copied_screen, text.length, text.length),
            Toast.LENGTH_SHORT,
        ).show()
    }

    /** 绿点：在自研 Rust 会话宿主里上下分屏（最多两块，每块独立 PTY、独立 bash）。 */
    private fun splitPane() {
        when {
            SessionManager.secondarySession != null || paneCount >= 2 -> Toast.makeText(
                this,
                "已经是上下两块了（手机屏幕小，最多两块）",
                Toast.LENGTH_SHORT,
            ).show()
            !SessionManager.hasSession() -> Toast.makeText(
                this,
                "会话还没起来，稍等一下再分屏",
                Toast.LENGTH_SHORT,
            ).show()
            else -> {
                val created = runCatching { SessionManager.splitPane() }.getOrNull()
                if (created == null) {
                    Toast.makeText(this, "分屏失败（详情见 设置 → 运行日志）", Toast.LENGTH_SHORT).show()
                } else {
                    // attach 由 SessionManager.onSplitChanged 回调统一完成，这里只同步本地计数。
                    paneCount = 2
                    Toast.makeText(this, "已分成上下两块", Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    /** 黄点：收起副 pane（宿主 closePane，主 pane 不受影响）。 */
    private fun closePane() {
        when {
            SessionManager.secondarySession == null && paneCount <= 1 ->
                Toast.makeText(this, "只剩一块，不用关", Toast.LENGTH_SHORT).show()
            else -> {
                val ok = runCatching { SessionManager.closeSplitPane() }.getOrDefault(false)
                paneCount = if (SessionManager.secondarySession == null) 1 else 2
                if (!ok) Toast.makeText(this, "收屏失败（详情见 设置 → 运行日志）", Toast.LENGTH_SHORT).show()
            }
        }
    }

    /** 双指捏合切字号档位（与旧 TerminalActivity.onScale 同口径），返回新的累计缩放因子。 */
    private fun handlePinchZoom(accumulatedScale: Float): Float {
        val result = TerminalZoom.apply(
            accumulatedScale = accumulatedScale,
            currentSizeDp = SkinStore.effectiveSizeDp(this),
            options = TerminalPrefs.SIZE_OPTIONS,
            defaultSizeDp = TerminalPrefs.DEFAULT_SIZE_DP,
        )
        if (result.changed) {
            TerminalPrefs.saveSize(this, result.sizeDp)
            val density = resources.displayMetrics.density
            state.updateMetrics(
                textSizePx = (result.sizeDp * density).toInt(),
                typeface = TerminalPrefs.typeface(this),
                lineHeightMultiplier = SkinStore.effectiveLineHeightMultiplier(this),
            )
            splitState.value?.updateMetrics(
                textSizePx = (result.sizeDp * density).toInt(),
                typeface = TerminalPrefs.typeface(this),
                lineHeightMultiplier = SkinStore.effectiveLineHeightMultiplier(this),
            )
            Toast.makeText(this, "字号 ${result.sizeDp}", Toast.LENGTH_SHORT).show()
        }
        return result.accumulatedScale
    }

    /** 粘贴：按当前活动 pane 的终端模式准备载荷后，走后台单线程通道分块写入，避免主线程被 pty 背压卡死。 */
    private fun doPaste() {
        val text = state.readClipboardText()
        if (text.isEmpty()) {
            Toast.makeText(this, getString(R.string.term_clipboard_empty), Toast.LENGTH_SHORT).show()
            return
        }
        val target = SessionManager.activeSession()
        if (target == null || !target.isRunning) {
            Toast.makeText(this, getString(R.string.term_session_not_ready), Toast.LENGTH_SHORT).show()
            return
        }
        val targetState = when {
            target === SessionManager.session -> state
            else -> splitState.value?.takeIf { it.session === target }
        }
        val payload = targetState?.emulator?.preparePaste(text)
        if (payload == null) {
            Toast.makeText(this, getString(R.string.term_session_not_ready), Toast.LENGTH_SHORT).show()
            return
        }
        Toast.makeText(
            this,
            resources.getQuantityString(R.plurals.term_pasting, text.length, text.length),
            Toast.LENGTH_SHORT,
        ).show()
        pasteWriter.submit(
            text = payload,
            isSessionAlive = { target.isRunning },
            writeChunk = { chunk ->
                val bytes = chunk.toByteArray(Charsets.UTF_8)
                target.write(bytes, 0, bytes.size)
            },
        ) { result ->
            runOnUiThread {
                result
                    .onSuccess {
                        Toast.makeText(
                            this,
                            resources.getQuantityString(R.plurals.term_pasted, text.length, text.length),
                            Toast.LENGTH_SHORT,
                        ).show()
                    }
                    .onFailure {
                        Toast.makeText(
                            this,
                            getString(R.string.term_paste_failed, it.message.orEmpty()),
                            Toast.LENGTH_SHORT,
                        ).show()
                    }
            }
        }
        KnowledgeBaseHints.onUserText(text)
    }

    // ───────────────────────── 宿主流程（从旧 TerminalActivity 迁入） ─────────────────────────

    private fun readRequestFromIntent(intent: Intent?) {
        if (intent?.getBooleanExtra(EXTRA_CHECK_ENV_UPDATE, false) == true) envUpdatePending = true
        val request = deriveTerminalRequest(
            autocmdRaw = intent?.getStringExtra("autocmd"),
            agentIdRaw = intent?.getStringExtra("agent_id"),
        )
        pendingAutocmd = request.cmd
        pendingAgentId = request.agentId
        pendingPrefill = intent?.getStringExtra(EXTRA_TERMINAL_PREFILL)
    }

    private fun routeSessionIfNeeded() {
        if (routed) return
        routed = true
        val cmd = pendingAutocmd
        val agentId = pendingAgentId
        val action = com.example.zhengdao.terminal.SessionRouter.decide(
            requestHasCommand = cmd != null,
            requestAgentId = agentId,
            requestIsLaunch = agentId != null && cmd?.trim() == launchCmdOf(agentId),
            currentAgentId = SessionManager.currentAgentId,
            hasSession = SessionManager.hasSession(),
        )
        when (action) {
            com.example.zhengdao.terminal.SessionRouter.Action.KEEP_SESSION ->
                RunLog.log("路由：本次只打开终端（无命令）→ 会话原样保留")

            com.example.zhengdao.terminal.SessionRouter.Action.ATTACH_CURRENT -> {
                pendingAutocmd = null
                val name = runCatching {
                    AppState.agents(this).firstOrNull { it.id == agentId }?.name
                }.getOrNull() ?: agentId.orEmpty()
                RunLog.log("路由：$agentId 就是当前会话 → attach 复用，不重启")
                Toast.makeText(this, "$name 已在运行，已切回原来那个（不重启）", Toast.LENGTH_LONG).show()
            }

            com.example.zhengdao.terminal.SessionRouter.Action.REPLACE_SESSION -> {
                val old = SessionManager.currentAgentId
                if (SessionManager.hasSession() || old != null) {
                    RunLog.log("路由：kill 旧会话（agent=${old ?: "-"}）→ 起新的（agent=${agentId ?: "-"}）")
                }
                SessionManager.kill(this)
                SessionManager.setCurrentAgent(agentId)
            }
        }
    }

    private fun ensureStartedAndAttach() {
        SessionManager.onViewUpdate = viewUpdateCallback
        routeSessionIfNeeded()
        if (!SessionManager.hasSession()) {
            if (pendingAutocmd == null) SessionManager.setCurrentAgent(null)
            startSessionOffMainThread()
            return
        }
        fallbackActive = SessionManager.isFallback
        fallback.value = fallbackActive
        attachStateToSession()
    }

    private fun startSessionOffMainThread() {
        if (!sessionStartGate.tryEnter()) return
        Thread({
            runCatching { RootfsInstaller.cleanupPartial(this) }
                .onFailure { t -> RunLog.log("启动残局清理失败：${t.javaClass.simpleName}: ${t.message}") }
            val plan = try {
                SessionManager.prepareLaunchPlan(this)
            } catch (t: Throwable) {
                RunLog.log("冷启动：buildLaunchPlan 失败 ${t.javaClass.simpleName}: ${t.message}")
                null
            }
            runOnUiThread {
                sessionStartGate.exit()
                if (isFinishing || isDestroyed) return@runOnUiThread
                if (plan == null) {
                    Toast.makeText(this, "启动失败：环境准备没完成（详情见 设置 → 运行日志）", Toast.LENGTH_LONG).show()
                    return@runOnUiThread
                }
                if (plan.isFallback && com.example.zhengdao.zd.terminal.VseatCutover.ENABLED) {
                    // 生产默认/QA 虚席：未装 Debian 时不回退系统 shell/PTY，只拉起既有安装引导。
                    fallbackActive = true
                    fallback.value = true
                    promptInstallOnce()
                    return@runOnUiThread
                }
                val started = try {
                    SessionManager.start(this, plan)
                } catch (t: Throwable) {
                    RunLog.log("冷启动：SessionManager.start 失败 ${t.javaClass.simpleName}: ${t.message}")
                    null
                }
                if (started == null) {
                    Toast.makeText(this, "启动失败：会话没起来（详情见 设置 → 运行日志）", Toast.LENGTH_LONG).show()
                    return@runOnUiThread
                }
                fallbackActive = started.isFallback
                fallback.value = started.isFallback
                paneCount = 1
                if (fallbackActive) promptInstallOnce()
                attachStateToSession()
            }
        }, "zd-session-start").apply { isDaemon = true }.start()
    }

    private fun attachStateToSession() {
        SessionManager.session?.let { if (state.session !== it) state.attachSession(it) }
        val sec = SessionManager.secondarySession
        if (sec != null) {
            val ss = ensureSplitState()
            if (ss.session !== sec) ss.attachSession(sec)
            splitActive.value = true
            paneCount = 2
        } else {
            splitActive.value = false
            paneCount = 1
        }
        if (!fallbackActive) {
            injectPendingAutocmd()
            injectPendingPrefill()
        }
    }

    private fun launchCmdOf(agentId: String?): String? {
        if (agentId.isNullOrBlank()) return null
        return runCatching {
            AppState.agents(this).firstOrNull { it.id == agentId }?.launchCmd?.trim()
        }.getOrNull()
    }

    private fun injectPendingAutocmd() {
        if (fallbackActive) return
        val cmd = pendingAutocmd ?: return
        val session = SessionManager.session
        if (session == null || !session.isRunning) {
            RunLog.log("注入启动命令：会话未就绪，保留待重试")
            return
        }
        val ok = runCatching { SessionManager.write("$cmd\n".toByteArray(Charsets.UTF_8)) }
            .onFailure { RunLog.log("注入启动命令失败，保留待重试：${it.message}") }
            .isSuccess
        if (!ok) return
        pendingAutocmd = null
        val aid = pendingAgentId
        if (aid != null && cmd.trim() != launchCmdOf(aid)) AgentRepository.markInstalling(this, aid)
    }

    private fun injectPendingPrefill() {
        if (fallbackActive) return
        val cmd = pendingPrefill ?: return
        if (!isSafeTerminalPrefillCommand(cmd)) {
            pendingPrefill = null
            return
        }
        val session = SessionManager.session
        if (session == null || !session.isRunning) return
        if (!runCatching { SessionManager.write(cmd.toByteArray(Charsets.UTF_8)) }.isSuccess) return
        pendingPrefill = null
    }

    private fun startNetWatch() {
        if (fallbackActive || netProbeScheduled) return
        netProbeScheduled = true
        mainHandler.post(netProbeRunnable)
    }

    private fun stopNetWatch() {
        netProbeScheduled = false
        mainHandler.removeCallbacks(netProbeRunnable)
    }

    private fun scheduleNetProbe() {
        if (netProbeScheduled) return
        netProbeScheduled = true
        mainHandler.postDelayed(netProbeRunnable, NetWatch.PROBE_INTERVAL_MS)
    }

    private fun probeNetwork() {
        Thread {
            val ok = try {
                val c = java.net.URL("https://registry.npmjs.org/-/ping").openConnection()
                    as java.net.HttpURLConnection
                c.connectTimeout = 5000
                c.readTimeout = 5000
                val r = c.responseCode in 200..299
                runCatching { c.inputStream.close() }
                r
            } catch (_: Throwable) {
                false
            }
            runOnUiThread { applyNetProbe(ok) }
        }.apply { isDaemon = true; name = "zd-net-probe" }.start()
    }

    private fun applyNetProbe(ok: Boolean) {
        val flipped = netWatch.observe(ok)
        if (netWatch.observations == 1 || flipped) {
            RunLog.log(if (ok) "网络探针：可达" else "网络探针：registry.npmjs.org 不通")
        }
        if (!netWatch.online) {
            if (InstallProgress.state.value == null) showBanner(getString(R.string.term_no_network))
        } else {
            dismissNetworkBanner()
        }
    }

    private fun dismissNetworkBanner() {
        if (bannerTextState.value == getString(R.string.term_no_network)) bannerTextState.value = null
    }

    private fun showBanner(text: String) {
        mainHandler.post { bannerTextState.value = text }
    }

    private fun promptInstallOnce() {
        if (com.example.zhengdao.rootfs.RootfsMarker.read(File(filesDir, "rootfs")) != null) {
            RunLog.log("环境标记在（已装），但会话回退到系统 shell：不自动重装")
            return
        }
        if (installing.get()) return
        val local = findLocalArchive()
        if (local != null) {
            if (!autoInstallTried.compareAndSet(false, true)) return
            val mb = local.length() / (1024 * 1024)
            installStatus(getString(R.string.term_local_cache_installing, mb))
            startInstallFromFile(local)
            return
        }
        if (!installPromptShown.compareAndSet(false, true)) return
        mainHandler.post {
            val msg = if (!ProotLauncher.storageGranted(this)) {
                getString(R.string.term_first_run_need_grant)
            } else {
                getString(R.string.term_first_run)
            }
            AlertDialog.Builder(this)
                .setTitle(getString(R.string.term_install_title))
                .setMessage(msg)
                .setPositiveButton(getString(R.string.term_start_download)) { _, _ ->
                    startInstall(ProotLauncher.DEFAULT_ROOTFS_URL)
                }
                .setNeutralButton(getString(R.string.term_pick_file)) { _, _ ->
                    try {
                        startActivityForResult(
                            Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                                addCategory(Intent.CATEGORY_OPENABLE)
                                type = "*${'/'}*"
                            }, 2001,
                        )
                    } catch (t: Throwable) {
                        RunLog.log("打开文件选择器失败（忽略）：${t.message}")
                    }
                }
                .setNegativeButton(getString(R.string.common_later), null)
                .show()
        }
    }

    private fun findLocalArchive(): File? {
        if (!ProotLauncher.storageGranted(this)) return null
        return com.example.zhengdao.rootfs.RootfsCache.findLocalArchive(
            this,
            preferredName = ProotLauncher.DEFAULT_ROOTFS_URL.substringAfterLast('/'),
        )
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == 2001 && resultCode == RESULT_OK) {
            val uri = data?.data ?: return
            runCatching {
                contentResolver.takePersistableUriPermission(
                    uri, Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }.onFailure { RunLog.log("持久化 URI 权限失败（忽略，本次安装继续）：${it.message}") }
            installFromSafUri(uri)
        }
    }

    private fun installStatus(text: String, percent: Int = -1) {
        com.example.zhengdao.ui.InstallFlow.update(this, text, percent)
        showBanner(text)
    }

    private fun installFailed(text: String) {
        com.example.zhengdao.ui.InstallFlow.fail(this, text)
        showBanner(text)
        mainHandler.post { Toast.makeText(this, text, Toast.LENGTH_LONG).show() }
    }

    private fun installFailed(t: Throwable) {
        RunLog.log("安装失败（原文）：${t.javaClass.simpleName}: ${t.message}")
        installFailed("安装失败：${HumanizeError.title(t, resources)}（详情见 设置 → 运行日志）")
    }

    private fun finishInstall(text: String) {
        com.example.zhengdao.ui.InstallFlow.finish(this, text)
        showBanner(text)
    }

    private fun claimInstallSlot(): Boolean {
        if (RootfsInstaller.isInstalling()) {
            mainHandler.post { Toast.makeText(this, "已有安装/更新任务在跑，等它结束后再试", Toast.LENGTH_LONG).show() }
            return false
        }
        return installing.compareAndSet(false, true)
    }

    private fun installFromSafUri(uri: android.net.Uri) {
        if (!claimInstallSlot()) return
        val appContext = applicationContext
        Thread({
            try {
                com.example.zhengdao.ui.InstallFlow.start(appContext, "从本地文件安装环境", fromLocal = true)
                installStatus("从本地文件安装…")
                val archive = File(
                    com.example.zhengdao.rootfs.RootfsCache.dir(appContext),
                    ProotLauncher.DEFAULT_ROOTFS_URL.substringAfterLast('/'),
                )
                val staging = File(archive.parentFile, archive.name + ".saf.part")
                staging.delete()
                try {
                    contentResolver.openInputStream(uri)?.use { input ->
                        staging.outputStream().use { input.copyTo(it) }
                    } ?: throw IllegalStateException("无法读取所选文件")
                    installStatus("本地包读取完成（${staging.length() / (1024 * 1024)} MB），开始校验")
                    // SAF 自选包没有同目录边车可读；只认验签索引或本机上次装成的记录（sidecar 传空）。
                    // 用临时文件校验并只在校验通过后替换正式缓存名，拒绝时不动原有缓存包。
                    installGatedLocalArchive(
                        appContext,
                        staging,
                        sidecar = null,
                        sidecarText = null,
                        localName = archive.name,
                        promoteTo = archive,
                    )
                } finally {
                    staging.delete()
                }
            } catch (t: Throwable) {
                installFailed(t)
            } finally {
                installing.set(false)
            }
        }, "zd-install-saf").apply { isDaemon = true }.start()
    }

    private fun rememberedArchiveSha(ctx: Context): String? =
        com.example.zhengdao.rootfs.RootfsMarker.rememberedArchiveSha(ctx.filesDir)

    private fun startInstallFromFile(local: File) {
        if (!claimInstallSlot()) return
        val appContext = applicationContext
        Thread({
            try {
                com.example.zhengdao.ui.InstallFlow.start(appContext, "使用本地缓存包安装（不联网下载）", fromLocal = true)
                val cacheCopy = File(com.example.zhengdao.rootfs.RootfsCache.dir(appContext), local.name)
                val archive = if (local.canonicalPath == cacheCopy.canonicalPath) local else run {
                    if (!cacheCopy.isFile || cacheCopy.length() != local.length()) {
                        installStatus("复制本地安装包到缓存（约 1 分钟）…")
                        local.copyTo(cacheCopy, overwrite = true)
                    }
                    cacheCopy
                }
                val sidecar = listOf(
                    File(archive.parentFile, archive.name + ".sha256"),
                    File(local.parentFile, local.name + ".sha256"),
                ).firstOrNull { it.isFile }
                val sidecarText = sidecar?.let { f ->
                    runCatching { f.readText() }.getOrNull()?.trim()?.takeIf { it.isNotEmpty() }
                }
                installGatedLocalArchive(appContext, archive, sidecar, sidecarText)
            } catch (t: Throwable) {
                installFailed(t)
            } finally {
                installing.set(false)
            }
        }, "zd-install-cache").apply { isDaemon = true }.start()
    }

    /**
     * 本地缓存包 / SAF 自选包的统一信任门：先过 [IndexTrust.gateForLocal]
     * （验签索引 / 同名 .sha256 / 本机上次装成的 sha 三者之一），再逐字节核对期望 SHA-256，
     * 通过后才带 expectedSha 交给 [RootfsInstaller.install]。无校验值一律拒绝。
     */
    private fun installGatedLocalArchive(
        appContext: Context,
        archive: File,
        sidecar: File?,
        sidecarText: String?,
        localName: String = archive.name,
        promoteTo: File? = null,
    ) {
        val localGate = com.example.zhengdao.rootfs.IndexTrust.gateForLocal(
            result = RootfsIndexFetcher.fetch(),
            localName = localName,
            localSize = archive.length(),
            sidecar = sidecarText,
            remembered = rememberedArchiveSha(appContext),
        )
        if (localGate is com.example.zhengdao.rootfs.InstallGate.Deny) {
            installFailed("${localGate.title}：${localGate.hint}")
            return
        }
        val allow = localGate as com.example.zhengdao.rootfs.InstallGate.Allow
        val idx = allow.index
        allow.note?.let {
            RunLog.log("本地包安装：$it")
            installStatus(it)
        }
        val candidates = listOf(allow.sha256 to allow.source) + allow.alternates
        val verified = candidates.firstOrNull { (sha, _) ->
            runCatching { RootfsDownloader.verifySha256(archive, sha) }.isSuccess
        }
        if (verified == null) {
            val tried = candidates.joinToString("、") { it.second }
            installFailed("安装包校验失败：试过「$tried」共 ${candidates.size} 个校验值，没有一个与这个包对得上。请重新下载安装包后重试。")
            return
        }
        val expectedSha = verified.first
        installStatus("SHA256 校验通过（来源：${verified.second}）")
        if (verified.second == "索引" && sidecar != null && sidecarText != null &&
            !sidecarText.equals(expectedSha, ignoreCase = true)
        ) {
            runCatching { sidecar.writeText("$expectedSha\n") }
        }
        installStatus("开始解压（约需几分钟，请勿离开）")
        var installArchive = archive
        if (promoteTo != null && promoteTo.canonicalPath != archive.canonicalPath) {
            promoteTo.parentFile?.mkdirs()
            if (promoteTo.exists()) promoteTo.delete()
            if (!archive.renameTo(promoteTo)) {
                archive.copyTo(promoteTo, overwrite = true)
                archive.delete()
            }
            installArchive = promoteTo
        }
        val envToWrite = RootfsInstaller.envForMarker(idx?.env, idx?.sha256, expectedSha)
        RootfsInstaller.ensureFreeSpace(appContext, installArchive.length())
        RootfsInstaller.install(appContext, installArchive, envToWrite, expectedSha) { }
        com.example.zhengdao.rootfs.RootfsCache.pruneKeep(appContext)
        com.example.zhengdao.ui.RootfsState.markInstalled()
        finishInstall("安装完成！安装包已保留在缓存（重装免下载）")
        relaunchDebian()
    }

    private fun startInstall(url: String) {
        if (!claimInstallSlot()) return
        val appContext = applicationContext
        Thread({
            try {
                com.example.zhengdao.ui.InstallFlow.start(appContext, "联网下载运行环境包", fromLocal = false)
                installStatus("开始下载运行环境（断点续传）…")
                val archive = com.example.zhengdao.rootfs.RootfsCache.archiveFor(appContext, url)
                val gate = com.example.zhengdao.rootfs.IndexTrust.gateForDownload(RootfsIndexFetcher.fetch())
                if (gate is com.example.zhengdao.rootfs.InstallGate.Deny) {
                    installFailed("${gate.title}：${gate.hint}")
                    return@Thread
                }
                val allow = gate as com.example.zhengdao.rootfs.InstallGate.Allow
                val idx = allow.index
                if (idx != null) {
                    val updated = com.example.zhengdao.rootfs.RootfsDelta.tryUpdateFromIndex(
                        context = appContext,
                        index = idx,
                        onStatus = { text, percent -> installStatus(text, percent) },
                    )
                    if (updated) {
                        runCatching { com.example.zhengdao.rootfs.RootfsCache.pruneKeep(appContext) }
                        com.example.zhengdao.ui.RootfsState.markInstalled()
                        finishInstall("增量更新完成！")
                        relaunchDebian()
                        return@Thread
                    }
                }
                val expectedSha = allow.sha256
                var needDownload = true
                if (archive.isFile) {
                    runCatching {
                        RootfsDownloader.verifySha256(archive, expectedSha)
                        needDownload = false
                        installStatus("检测到已下载的完整安装包，跳过下载")
                    }
                }
                if (needDownload) {
                    var lastPercent = -1L
                    RootfsDownloader.download(
                        urls = RootfsDownloader.withMirrorFallback(url),
                        dest = archive,
                        shaUrls = emptyList(),
                    ) { done, total ->
                        if (total > 0) {
                            val percent = downloadPercentBucket(done, total)
                            if (percent != lastPercent) {
                                lastPercent = percent
                                installStatus(
                                    "下载中 $percent%（${done / (1024 * 1024)}/${total / (1024 * 1024)} MB）",
                                    percent.toInt(),
                                )
                            }
                        }
                    }
                    if (RootfsInstaller.needsPreExtractVerify(
                            com.example.zhengdao.rust.CoreNative.isRustAvailable(),
                        )
                    ) {
                        RootfsDownloader.verifySha256(archive, expectedSha)
                        installStatus("SHA256 校验通过（来源：${allow.source}）")
                    } else {
                        installStatus("下载完成，完整性随解包流式校验（来源：${allow.source}）")
                    }
                } else {
                    installStatus("检测到已下载的完整安装包，跳过下载")
                }
                installStatus("开始解压（约需几分钟，请勿离开）")
                val envToWrite = RootfsInstaller.envForMarker(idx?.env, idx?.sha256, expectedSha)
                RootfsInstaller.ensureFreeSpace(appContext, archive.length())
                RootfsInstaller.install(appContext, archive, envToWrite, expectedSha) { }
                com.example.zhengdao.rootfs.RootfsCache.pruneKeep(appContext)
                com.example.zhengdao.ui.RootfsState.markInstalled()
                finishInstall("安装完成！安装包已保留在缓存（重装免下载）")
                relaunchDebian()
            } catch (t: Throwable) {
                installFailed(t)
                if (RootfsMarker.read(File(filesDir, "rootfs")) != null) {
                    mainHandler.post { if (!isFinishing && !isDestroyed) ensureStartedAndAttach() }
                }
            } finally {
                installing.set(false)
            }
        }, "zd-install-download").apply { isDaemon = true }.start()
    }

    /** 设置页「检查环境更新」：先对比已装 env 与签名索引；无更新/检查失败都保持当前终端，有更新先确认。 */
    private fun checkEnvUpdate() {
        if (RootfsInstaller.isInstalling()) {
            Toast.makeText(this, "已有安装/更新任务在跑，等它结束后再试", Toast.LENGTH_LONG).show()
            ensureStartedAndAttach()
            return
        }
        // 索引抓取/验签在后台线程，先把现有终端亮出来，避免用户盯着「会话准备中…」以为卡死。
        ensureStartedAndAttach()
        Toast.makeText(this, "正在检查环境更新…", Toast.LENGTH_SHORT).show()
        Thread({
            val rootfsDir = File(filesDir, "rootfs")
            val plan = EnvUpdatePolicy.checkUpdate(rootfsDir)
            val marker = plan.marker
            val decision = plan.decision
            runOnUiThread {
                if (isFinishing || isDestroyed) return@runOnUiThread
                when (decision) {
                    is EnvUpdatePolicy.Decision.UpToDate -> {
                        if (decision.backfillEnv != null && marker != null) {
                            runCatching {
                                RootfsMarker.write(
                                    rootfsDir,
                                    marker.distro ?: decision.distro,
                                    decision.backfillEnv,
                                    marker.installedAt ?: RootfsMarker.nowIso(),
                                    marker.archiveSha256,
                                )
                            }.onFailure {
                                RunLog.log("检查环境更新：补写 env 指纹失败：${it.message}")
                            }
                        }
                        Toast.makeText(this, "当前环境已是最新（${decision.distro}）", Toast.LENGTH_LONG).show()
                        ensureStartedAndAttach()
                    }
                    is EnvUpdatePolicy.Decision.Unavailable -> {
                        RunLog.log(decision.log)
                        Toast.makeText(this, decision.message, Toast.LENGTH_LONG).show()
                        ensureStartedAndAttach()
                    }
                    is EnvUpdatePolicy.Decision.UpdateAvailable -> showEnvUpdateDialog(decision)
                }
            }
        }, "zd-check-update").apply { isDaemon = true }.start()
    }

    private fun showEnvUpdateDialog(update: EnvUpdatePolicy.Decision.UpdateAvailable) {
        RunLog.log(
            "检查环境更新：发现 ${update.distro}（installed=${update.installedEnv ?: "未记录"} " +
                "latest=${update.latestEnv} delta=${update.canUseDelta} legacy=${update.legacyMarker}）",
        )
        AlertDialog.Builder(this)
            .setTitle("发现环境更新")
            .setMessage(EnvUpdatePolicy.dialogMessage(update))
            .setPositiveButton("立即更新") { _, _ ->
                if (RootfsInstaller.isInstalling()) {
                    Toast.makeText(this, "已有安装/更新任务在跑，等它结束后再试", Toast.LENGTH_LONG).show()
                    ensureStartedAndAttach()
                } else {
                    SessionManager.kill(this)
                    startInstall(ProotLauncher.DEFAULT_ROOTFS_URL)
                }
            }
            .setNegativeButton("暂不更新") { _, _ -> ensureStartedAndAttach() }
            .setOnCancelListener { ensureStartedAndAttach() }
            .show()
    }

    private fun relaunchDebian() {
        SessionManager.kill(this)
        mainHandler.post {
            Toast.makeText(this, "正在切换到 Debian 13.8 (bash)…", Toast.LENGTH_SHORT).show()
            ensureStartedAndAttach()
        }
    }

    private fun installEdgeSwipeToClose() {
        val root = window.decorView
        root.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> applyEdgeExclusion(root) }
        root.post { applyEdgeExclusion(root) }
    }

    private fun applyEdgeExclusion(view: android.view.View) {
        runCatching {
            val h = view.height
            if (h > 0) {
                val w = (EDGE_SWIPE_WIDTH_DP * resources.displayMetrics.density).toInt()
                view.systemGestureExclusionRects = listOf(android.graphics.Rect(0, 0, w, h))
            }
        }
        Unit
    }
}

private const val EDGE_SWIPE_WIDTH_DP = 56f
private const val EDGE_SWIPE_TRIGGER_DP = 40f
private const val EDGE_SWIPE_SLOP_DP = 80f
private const val EXTRA_TERMINAL_PREFILL = "prefill_cmd"
internal const val EXTRA_CHECK_ENV_UPDATE = "check_env_update"

private const val TRAFFIC_LIGHTS_HELP =
    "● 红点：关掉这个页面（命令还在后台跑，回来接着用）\n" +
        "● 绿点：上下分成两块（上面敲命令，下面看输出）\n" +
        "● 黄点：收回一块，合回一屏\n" +
        "← 屏幕最左边往右滑：一样是关掉这个页面\n" +
        "\n" +
        "关于「一个终端」：整个 App 只有这一条会话（由自研会话宿主托管）。\n" +
        "· 点同一个 Agent：切回原来那个，不重启——聊到一半的上下文还在；\n" +
        "· 点别的 Agent / 点安装：这条会话整条换掉，不会两份东西并存；\n" +
        "· 分屏（绿点）是同一会话里分上下两块，不是开第二个会话。\n" +
        "环境还没装好时只有红点能用。\n" +
        "\n" +
        "想再看一次说明：长按任意一个圆点。"

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ComposeTerminalScreen(
    state: TerminalViewState,
    shell: ShellTokens,
    canvasBg: Int,
    terminalBackgroundImage: String?,
    terminalBackgroundScrim: Float,
    insetDp: Int,
    verticalInsetDp: Int,
    isFallback: Boolean,
    distroLabel: String,
    bannerText: String?,
    onDismissBanner: () -> Unit,
    onClose: () -> Unit,
    onCopy: () -> Unit,
    onPaste: () -> Unit,
    onSplit: () -> Unit,
    onCloseSplit: () -> Unit,
    onZoom: (Float) -> Float,
    onOverlayChanged: (Boolean) -> Unit,
    splitState: TerminalViewState? = null,
    onPaneFocused: (Int) -> Unit = {},
) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    var showTrafficHelp by remember { mutableStateOf(false) }
    var showSearch by remember { mutableStateOf(false) }
    var searchQuery by remember { mutableStateOf("") }
    var searchHits by remember { mutableStateOf<List<TerminalScrollbackSearch.Hit>>(emptyList()) }
    var searchTruncated by remember { mutableStateOf(false) }
    var searchDone by remember { mutableStateOf(false) }
    var showHistory by remember { mutableStateOf(false) }
    var historyItems by remember { mutableStateOf(TerminalCopyHistory.list(context)) }
    var managerOpen by remember { mutableStateOf(false) }
    val focusManager = androidx.compose.ui.platform.LocalFocusManager.current
    BackHandler(enabled = managerOpen) { managerOpen = false }
    LaunchedEffect(managerOpen) {
        if (managerOpen) {
            focusManager.clearFocus(force = true)
            val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as? android.view.inputmethod.InputMethodManager
            val act = context as? android.app.Activity
            imm?.hideSoftInputFromWindow(act?.window?.decorView?.windowToken, 0)
        }
    }

    val pendingDanger = state.pendingDangerousCommand
    LaunchedEffect(showSearch, showHistory, pendingDanger) {
        onOverlayChanged(showSearch || showHistory || pendingDanger != null)
    }
    if (pendingDanger != null && !managerOpen) {
        AlertDialog(
            onDismissRequest = { state.cancelDangerousCommand() },
            shape = MaterialTheme.shapes.large,
            containerColor = Color(shell.dialogContainer),
            tonalElevation = 0.dp,
            titleContentColor = Color(shell.onDialog),
            textContentColor = Color(shell.onDialog),
            icon = {
                Box(
                    modifier = Modifier
                        .size(40.dp)
                        .background(colors.errorContainer, CircleShape),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = "!",
                        color = colors.onErrorContainer,
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.Bold,
                    )
                }
            },
            title = {
                Text(
                    text = "危险命令提示",
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.Bold,
                )
            },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(
                        text = "检测到高风险命令：",
                        style = MaterialTheme.typography.bodyMedium,
                        color = Color(shell.onDialog),
                    )
                    Surface(
                        shape = RoundedCornerShape(10.dp),
                        color = Color(shell.dialogCancel),
                        border = BorderStroke(1.dp, Color(shell.dialogOutline)),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            text = pendingDanger,
                            color = Color(shell.onDialog),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            lineHeight = 18.sp,
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                        )
                    }
                    Text(
                        text = state.pendingDangerousReason ?: "可能造成数据丢失",
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = Color(shell.onDialog),
                    )
                    Text(
                        text = "这是按命令文本做的粗略提示，不是完整的命令解析器（脚本、别名、变量拼接可能绕过）。确定要执行吗？",
                        style = MaterialTheme.typography.bodySmall,
                        color = Color(shell.onDialogMuted),
                    )
                }
            },
            confirmButton = {
                ZdCompactButton(
                    text = "仍然执行",
                    primary = true,
                    danger = true,
                    containerColor = Color(shell.dialogAction),
                    contentColor = Color(shell.onDialogAction),
                    onClick = { state.confirmDangerousCommand() },
                )
            },
            dismissButton = {
                ZdCompactButton(
                    text = "取消",
                    containerColor = Color(shell.dialogCancel),
                    contentColor = Color(shell.onDialogCancel),
                    borderColor = Color(shell.dialogOutline),
                    onClick = { state.cancelDangerousCommand() },
                )
            },
        )
    }

    if (showHistory) {
        AlertDialog(
            onDismissRequest = { showHistory = false },
            shape = MaterialTheme.shapes.large,
            containerColor = Color(shell.dialogContainer),
            tonalElevation = 0.dp,
            titleContentColor = Color(shell.onDialog),
            textContentColor = Color(shell.onDialogMuted),
            title = { Text("复制历史") },
            text = {
                Column {
                    if (historyItems.isEmpty()) {
                        Text("还没有复制记录（在终端里选中文字复制，或点顶部「复制」）")
                    } else {
                        historyItems.take(8).forEach { item ->
                            Text(
                                text = item.lineSequence().firstOrNull().orEmpty().take(80),
                                color = colors.primary,
                                fontSize = 13.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable {
                                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                        cm.setPrimaryClip(ClipData.newPlainText("zhengdao-term", item))
                                        Toast.makeText(context, "已复制", Toast.LENGTH_SHORT).show()
                                        showHistory = false
                                    }
                                    .padding(vertical = 8.dp),
                            )
                        }
                        ZdCompactButton(
                            text = "清空历史",
                            small = true,
                            contentColor = Color(shell.dialogAction),
                            borderColor = Color(shell.dialogAction).copy(alpha = 0.55f),
                            modifier = Modifier.padding(top = 6.dp),
                            onClick = {
                                TerminalCopyHistory.clear(context)
                                historyItems = emptyList()
                            },
                        )
                    }
                }
            },
            confirmButton = {
                ZdCompactButton(
                    text = "关闭",
                    contentColor = Color(shell.onDialog),
                    borderColor = Color(shell.dialogOutline),
                    onClick = { showHistory = false },
                )
            },
        )
    }
    LaunchedEffect(Unit) {
        if (!TerminalPrefs.dotsHintShown(context)) {
            showTrafficHelp = true
            TerminalPrefs.markDotsHintShown(context)
        }
    }
    if (showTrafficHelp) {
        AlertDialog(
            onDismissRequest = { showTrafficHelp = false },
            shape = MaterialTheme.shapes.large,
            containerColor = Color(shell.dialogContainer),
            tonalElevation = 0.dp,
            titleContentColor = Color(shell.onDialog),
            textContentColor = Color(shell.onDialogMuted),
            title = { Text("顶部三个圆点") },
            text = { Text(TRAFFIC_LIGHTS_HELP) },
            confirmButton = {
                ZdCompactButton(
                    text = "知道了",
                    primary = true,
                    onClick = { showTrafficHelp = false },
                )
            },
        )
    }

    val title = if (isFallback) "证道 - 系统 shell" else "证道 - Debian $distroLabel"
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.background)
            .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.ime))
            .padding(6.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(colors.background),
        ) {
            // ── 顶栏：红黄绿三灯 + 居中标题 + 管家/复制胶囊（2026-12-21 改版：加大触控区、统一圆角） ──
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(52.dp)
                    .background(colors.surface)
                    .padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TrafficDot(Color(0xFFFF5F57), onClick = onClose) { showTrafficHelp = true }
                TrafficDot(Color(0xFFFFBC2E), onClick = onCloseSplit) { showTrafficHelp = true }
                TrafficDot(Color(0xFF28C840), onClick = onSplit) { showTrafficHelp = true }
                Spacer(Modifier.width(4.dp))
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .padding(end = 4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    // Debian 与回退系统 shell 共用同一个居中标题槽和字阶，避免切换环境时字号/位置跳动。
                    Text(
                        text = title,
                        color = colors.onSurface,
                        style = MaterialTheme.typography.titleSmall,
                        fontSize = 18.sp,
                        lineHeight = 24.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                TerminalBarAction(
                    label = stringResource(R.string.manager_text),
                    active = managerOpen,
                    onClick = { managerOpen = !managerOpen },
                )
                Spacer(Modifier.width(4.dp))
                TerminalBarAction(
                    label = stringResource(R.string.copy_text),
                    active = false,
                    onClick = onCopy,
                    onLongClick = {
                        historyItems = TerminalCopyHistory.list(context)
                        showHistory = true
                    },
                )
            }

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(colors.outlineVariant),
            )

            // ── 状态横幅（安装/网络提示，默认没有内容时不占位） ──
            if (bannerText != null) {
                Surface(
                    color = colors.secondaryContainer,
                    shape = RoundedCornerShape(10.dp),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 8.dp, vertical = 5.dp)
                        .clickable { onDismissBanner() },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = bannerText,
                            color = colors.onSecondaryContainer,
                            style = MaterialTheme.typography.bodySmall,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = "×",
                            color = colors.onSecondaryContainer,
                            fontSize = 15.sp,
                        )
                    }
                }
            }

            // ── 终端画布区（留白写在容器上，与旧页 canvas_host 同口径） ──
            val hasTerminalPhoto = !terminalBackgroundImage.isNullOrBlank()
            TerminalBackgroundSurface(
                imageName = terminalBackgroundImage,
                scrim = terminalBackgroundScrim,
                backgroundColor = Color(canvasBg),
                maxDimensionPx = 1600,
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(horizontal = insetDp.dp, vertical = verticalInsetDp.dp),
                ) {
                    Column(modifier = Modifier.fillMaxSize()) {
                        TerminalView(
                            state = state,
                            modifier = Modifier.weight(1f).fillMaxWidth(),
                            copyLabel = stringResource(R.string.copy_text),
                            pasteLabel = stringResource(R.string.paste_text),
                            cancelLabel = stringResource(R.string.common_cancel),
                            onPasteRequest = onPaste,
                            onZoom = onZoom,
                            onFocused = { onPaneFocused(1) },
                            transparentBackground = hasTerminalPhoto,
                        )
                        if (splitState != null) {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(1.dp)
                                    .background(colors.outlineVariant),
                            )
                            TerminalView(
                                state = splitState,
                                modifier = Modifier.weight(1f).fillMaxWidth(),
                                copyLabel = stringResource(R.string.copy_text),
                                pasteLabel = stringResource(R.string.paste_text),
                                cancelLabel = stringResource(R.string.common_cancel),
                                onPasteRequest = onPaste,
                                onZoom = onZoom,
                                onFocused = { onPaneFocused(2) },
                                transparentBackground = hasTerminalPhoto,
                            )
                        }
                    }
                    if (state.emulator == null) {
                        Text(
                            text = stringResource(R.string.term_compose_starting),
                            color = colors.onSurfaceVariant,
                            fontSize = 13.sp,
                            modifier = Modifier.align(Alignment.Center),
                        )
                    }
                    if (!showSearch) {
                        Box(
                            modifier = Modifier
                                .align(Alignment.BottomEnd)
                                .padding(8.dp)
                                .size(38.dp)
                                .background(colors.surface, CircleShape)
                                .border(1.dp, colors.outlineVariant, CircleShape)
                                .clickable { showSearch = true },
                            contentAlignment = Alignment.Center,
                        ) {
                            Text("查", color = colors.onSurfaceVariant, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                        }
                    }
                    if (showSearch) {
                        Surface(
                            shape = RoundedCornerShape(14.dp),
                            color = colors.surface,
                            tonalElevation = 4.dp,
                            modifier = Modifier
                                .align(Alignment.TopCenter)
                                .fillMaxWidth()
                                .padding(4.dp),
                        ) {
                            Column(
                                modifier = Modifier.padding(10.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Surface(
                                        shape = RoundedCornerShape(10.dp),
                                        color = colors.surfaceVariant,
                                        modifier = Modifier.weight(1f),
                                    ) {
                                        Box(modifier = Modifier.padding(horizontal = 10.dp, vertical = 9.dp)) {
                                            if (searchQuery.isEmpty()) {
                                                Text("搜索回滚内容…", color = colors.onSurfaceVariant, fontSize = 13.sp)
                                            }
                                            BasicTextField(
                                                value = searchQuery,
                                                onValueChange = { searchQuery = it; searchDone = false },
                                                singleLine = true,
                                                textStyle = TextStyle(color = colors.onSurface, fontSize = 13.sp),
                                                cursorBrush = SolidColor(colors.primary),
                                                modifier = Modifier.fillMaxWidth(),
                                            )
                                        }
                                    }
                                    Surface(
                                        shape = RoundedCornerShape(10.dp),
                                        color = colors.primary,
                                        modifier = Modifier.clickable {
                                            val hits = TerminalScrollbackSearch.search(state.transcriptText(), searchQuery, 51)
                                            searchTruncated = hits.size > 50
                                            searchHits = hits.take(5)
                                            searchDone = true
                                        },
                                    ) {
                                        Text(
                                            text = "搜索",
                                            color = colors.onPrimary,
                                            fontSize = 12.sp,
                                            fontWeight = FontWeight.SemiBold,
                                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 9.dp),
                                        )
                                    }
                                    Surface(
                                        shape = RoundedCornerShape(10.dp),
                                        color = colors.surfaceVariant,
                                        modifier = Modifier.clickable {
                                            historyItems = TerminalCopyHistory.list(context)
                                            showHistory = true
                                        },
                                    ) {
                                        Text(
                                            text = "历史",
                                            color = colors.onSurfaceVariant,
                                            fontSize = 12.sp,
                                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 9.dp),
                                        )
                                    }
                                    Text(
                                        text = "关闭",
                                        color = colors.onSurfaceVariant,
                                        fontSize = 12.sp,
                                        modifier = Modifier
                                            .clickable {
                                                showSearch = false
                                                searchHits = emptyList()
                                            }
                                            .padding(horizontal = 4.dp, vertical = 9.dp),
                                    )
                                }
                                if (searchDone && searchHits.isEmpty() && searchQuery.isNotBlank()) {
                                    Text("没有找到匹配的行", color = colors.onSurfaceVariant, fontSize = 11.sp)
                                }
                                if (searchHits.isNotEmpty()) {
                                    searchHits.forEach { hit ->
                                        Surface(
                                            shape = RoundedCornerShape(8.dp),
                                            color = colors.surfaceVariant,
                                            modifier = Modifier.fillMaxWidth(),
                                        ) {
                                            Text(
                                                text = "${hit.lineNo}: ${hit.text.trim()}",
                                                color = colors.onSurface,
                                                fontSize = 11.sp,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                                modifier = Modifier
                                                    .fillMaxWidth()
                                                    .clickable {
                                                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                                        cm.setPrimaryClip(ClipData.newPlainText("zhengdao-term", hit.text))
                                                        TerminalCopyHistory.add(context, hit.text)
                                                        Toast.makeText(context, "已复制第 ${hit.lineNo} 行", Toast.LENGTH_SHORT).show()
                                                        showSearch = false
                                                    }
                                                    .padding(horizontal = 8.dp, vertical = 7.dp),
                                            )
                                        }
                                    }
                                    if (searchTruncated) {
                                        Text("只显示前 5 条命中（最多扫描 50 条）", color = colors.onSurfaceVariant, fontSize = 10.sp)
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ── 快捷键条：两排圆角按键，触控高度 48dp；选中态用主色容器，^C 用错误色容器 ──
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(colors.surface),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(1.dp)
                        .background(colors.outlineVariant),
                )
                Column(modifier = Modifier.padding(vertical = 5.dp)) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(48.dp)
                        .padding(horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ComposeKey(
                        label = stringResource(R.string.term_key_esc),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_ESCAPE) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_tab),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_TAB) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_ctrl),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                        active = state.stickyCtrl,
                        onClick = { state.stickyCtrl = !state.stickyCtrl },
                    )
                    ComposeKey(
                        label = stringResource(R.string.term_key_shift),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                        active = state.stickyShift,
                        onClick = { state.stickyShift = !state.stickyShift },
                    )
                    ComposeKey(
                        label = stringResource(R.string.term_key_interrupt),
                        modifier = Modifier.weight(1f),
                        danger = true,
                        onClick = { state.sendInterrupt() },
                    )
                }
                Spacer(Modifier.height(4.dp))
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(48.dp)
                        .padding(horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ComposeKey(
                        label = stringResource(R.string.term_key_up),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_DPAD_UP) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_down),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_DPAD_DOWN) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_left),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_DPAD_LEFT) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_right),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_DPAD_RIGHT) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_pgup),
                        modifier = Modifier.weight(1.35f).padding(end = 3.dp),
                        fontSize = 8.sp,
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_PAGE_UP) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_pgdn),
                        modifier = Modifier.weight(1.35f).padding(end = 3.dp),
                        fontSize = 8.sp,
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_PAGE_DOWN) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_home),
                        modifier = Modifier.weight(1.35f).padding(end = 3.dp),
                        fontSize = 8.sp,
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_MOVE_HOME) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_end),
                        modifier = Modifier.weight(1.15f).padding(end = 3.dp),
                        fontSize = 9.sp,
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_MOVE_END) }
                    ComposeKey(
                        label = stringResource(R.string.term_key_pipe),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("|") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_minus),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("-") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_slash),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("/") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_del),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                        fontSize = 9.sp,
                    ) { state.sendKeyBarSpecialKey(KeyEvent.KEYCODE_FORWARD_DEL) }
                }
                }
            }
        }
        // 全屏管理面板覆盖顶栏以下的整个终端区域（保留顶栏的「管家」按钮可再次点击收起）。
        if (managerOpen) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(top = 53.dp)
                    .background(colors.background),
            ) {
                TerminalManagerPanel(onClose = { managerOpen = false })
            }
        }
    }
}

/** 顶栏文字胶囊：与圆点同一行，但触控面积和视觉边界更明确。 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TerminalBarAction(
    label: String,
    active: Boolean,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)? = null,
) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(10.dp)
    val bg = if (active) colors.primaryContainer else colors.surfaceVariant
    val fg = if (active) colors.onPrimaryContainer else colors.onSurface
    val click = if (onLongClick != null) {
        Modifier.combinedClickable(onClick = onClick, onLongClick = onLongClick)
    } else {
        Modifier.clickable(onClick = onClick)
    }
    Box(
        modifier = Modifier
            .height(40.dp)
            .background(bg, shape)
            .then(click)
            .padding(horizontal = 10.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = fg,
            style = MaterialTheme.typography.labelMedium,
            fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
            maxLines = 1,
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TrafficDot(
    color: Color,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
) {
    Box(
        modifier = Modifier
            .size(30.dp)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .size(11.dp)
                .background(color, CircleShape),
        )
    }
}

@Composable
private fun ComposeKey(
    label: String,
    modifier: Modifier = Modifier,
    active: Boolean = false,
    danger: Boolean = false,
    fontSize: TextUnit = 11.sp,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(10.dp)
    val bg = when {
        danger -> colors.errorContainer
        active -> colors.primaryContainer
        pressed -> colors.primaryContainer
        else -> colors.surfaceVariant
    }
    val borderColor = when {
        danger -> colors.error.copy(alpha = 0.35f)
        active -> colors.primary
        else -> colors.outlineVariant
    }
    val fg = when {
        danger -> colors.onErrorContainer
        active -> colors.onPrimaryContainer
        else -> colors.onSurface
    }
    Box(
        modifier = modifier
            .height(44.dp)
            .border(if (active) 1.dp else 0.7.dp, borderColor, shape)
            .background(bg, shape)
            .clickable(
                interactionSource = interaction,
                indication = null,
                onClick = onClick,
            )
            .padding(horizontal = 2.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = fg,
            fontSize = if (danger) 12.sp else fontSize,
            fontWeight = if (danger || active) FontWeight.Bold else FontWeight.Medium,
            maxLines = 1,
        )
    }
}