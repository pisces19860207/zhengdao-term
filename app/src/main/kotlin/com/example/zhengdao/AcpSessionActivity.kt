// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Bundle
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.util.Base64
import android.util.LruCache
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.term.AppThemes
import com.example.zhengdao.term.R
import com.example.zhengdao.term.SkinStore
import com.example.zhengdao.term.skinTextureBackground
import com.example.zhengdao.terminal.AcpNative
import com.example.zhengdao.terminal.VseatBinaries
import com.example.zhengdao.terminal.ProotLaunchRules
import com.example.zhengdao.terminal.ProotLauncher
import com.example.zhengdao.terminal.TerminalLinkPolicy
import com.example.zhengdao.terminal.TerminalPrefs
import com.example.zhengdao.terminal.Workspace
import com.example.zhengdao.ui.AgentRepository
import com.example.zhengdao.ui.AppState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.InputStream

/**
 * P4 ACP 原生会话页：全程 Compose + Rust stdio JSON-RPC，不用 WebView/端口。
 * 进程、协议、fs/terminal 能力、媒体表、登录状态均由 `rust/core/src/acpsession.rs`、
 * `acpfs.rs`、`acpterm.rs` 负责，Kotlin 只做薄桥与界面。
 */
class AcpSessionActivity : ComponentActivity() {
    private var nativeHandle: Long = 0L
    private val resumeTick = mutableIntStateOf(0)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val appId = intent.getStringExtra("app_id")?.takeIf { it.isNotBlank() }
        val label = intent.getStringExtra("app_label")?.takeIf { it.isNotBlank() }
        setContent {
            AcpSessionTheme {
                AcpSessionScreen(
                    initialAppId = appId,
                    initialLabel = label,
                    resumeTick = resumeTick.intValue,
                    onHandle = { nativeHandle = it },
                    onBack = { finish() },
                )
            }
        }
    }

    override fun onResume() {
        super.onResume()
        resumeTick.intValue = resumeTick.intValue + 1
    }

    override fun onDestroy() {
        if (nativeHandle != 0L) {
            val h = nativeHandle
            nativeHandle = 0L
            runCatching { AcpNative.stop(h) }
            runCatching { AcpNative.release(h) }
        }
        super.onDestroy()
    }
}

@Composable
private fun AcpSessionTheme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val systemDark = isSystemInDarkTheme()
    val skin = SkinStore.effective(context, systemDark)
    MaterialTheme(
        colorScheme = AppThemes.colorScheme(skin, systemDark),
        typography = AppThemes.typography(),
        shapes = AppThemes.shapes(),
        content = {
            Surface(
                modifier = Modifier.fillMaxSize(),
                color = MaterialTheme.colorScheme.background,
            ) {
                Box(modifier = Modifier.fillMaxSize().skinTextureBackground(skin)) {
                    content()
                }
            }
        },
    )
}

private sealed interface ChatEntry {
    data class User(val text: String, val attachmentNames: List<String> = emptyList()) : ChatEntry
    data class Assistant(
        val text: String,
        val streaming: Boolean,
        val media: List<AcpNative.ContentItem> = emptyList(),
    ) : ChatEntry

    data class Thought(val text: String) : ChatEntry
    data class Tool(
        val id: String,
        val title: String,
        val status: String,
        val kind: String,
        val locations: List<AcpNative.Location> = emptyList(),
        val rawInput: String = "",
        val rawOutput: String = "",
        val content: List<AcpNative.ContentItem> = emptyList(),
    ) : ChatEntry

    data class Plan(val entries: List<AcpNative.PlanEntry>) : ChatEntry
    data class Media(val item: AcpNative.ContentItem) : ChatEntry
    data class System(val text: String, val error: Boolean = false) : ChatEntry
}

private data class PendingAttachment(
    val kind: String,
    val guestPath: String,
    val name: String,
    val mime: String,
    val size: Long,
    val previewUri: Uri? = null,
)

private data class FilePreviewState(
    val path: String,
    val line: Int?,
    val loading: Boolean = true,
    val content: String? = null,
    val error: String? = null,
)

private object AcpMediaCache {
    private val cache = LruCache<String, Bitmap>(16 * 1024) // KB

    init {
        cache.resize(16 * 1024)
    }

    fun get(key: String): Bitmap? = cache.get(key)

    fun put(key: String, bmp: Bitmap) {
        cache.put(key, bmp)
    }
}

private fun jsonEscape(s: String): String {
    val out = StringBuilder(s.length + 8)
    for (ch in s) {
        when (ch) {
            '"' -> out.append("\\\"")
            '\\' -> out.append("\\\\")
            '\n' -> out.append("\\n")
            '\r' -> out.append("\\r")
            '\t' -> out.append("\\t")
            else -> if (ch.code < 0x20) out.append(String.format("\\u%04x", ch.code)) else out.append(ch)
        }
    }
    return out.toString()
}

private fun jsonStringField(raw: String, key: String): String? {
    val m = Regex("\"${Regex.escape(key)}\"\\s*:\\s*\"((?:\\\\.|[^\"\\\\])*)\"").find(raw) ?: return null
    val s = m.groupValues[1]
    val out = StringBuilder(s.length)
    var i = 0
    while (i < s.length) {
        val c = s[i]
        if (c == '\\' && i + 1 < s.length) {
            when (val n = s[i + 1]) {
                'n' -> out.append('\n')
                'r' -> out.append('\r')
                't' -> out.append('\t')
                '"' -> out.append('"')
                '\\' -> out.append('\\')
                else -> out.append(n)
            }
            i += 2
        } else {
            out.append(c)
            i++
        }
    }
    return out.toString()
}

private fun jsonBoolField(raw: String, key: String): Boolean =
    Regex("\"${Regex.escape(key)}\"\\s*:\\s*true").containsMatchIn(raw)

private fun tuiCommandFor(appId: String): String = when (appId) {
    "claude-code", "claude-code-acp" -> "claude"
    "codex", "codex-acp" -> "codex --no-daemon"
    "antigravity" -> "agy"
    "codebuddy" -> "codebuddy"
    "kimi" -> "kimi"
    "qwen" -> "qwen"
    "gemini" -> "gemini"
    "dsh" -> "dsh"
    else -> appId
}

private fun loginTerminalCommandFor(appId: String): String? = when (appId) {
    "codex-acp" -> "codex login"
    "antigravity" -> "agy acp --login"
    "claude-code-acp" -> "claude"
    "gemini" -> "gemini"
    else -> null
}

private fun loginGuideFor(appId: String): String = when (appId) {
    "codex-acp" -> "Codex 使用 ChatGPT 账号 OAuth（浏览器或设备码）或 OpenAI API Key。首次 OAuth 会跳一次系统浏览器，完成后回到本页会自动确认。"
    "antigravity" -> "AGY 使用 Google OAuth（个人/企业）或 Gemini API Key。OAuth 首次在浏览器完成；也可在终端执行 agy acp --login 后回到本页点「我已登录，继续」。"
    "claude-code-acp" -> "Claude Code 使用 Anthropic API Key，或按 Agent 提示完成登录。"
    "gemini" -> "Gemini 使用 Google OAuth 或 Gemini API Key。"
    "kimi" -> "Kimi 使用 Moonshot API Key 或设备码登录。"
    "qwen" -> "Qwen 使用 OpenAI 兼容 API Key 或 Qwen OAuth。"
    "codebuddy" -> "CodeBuddy 按 Agent 声明的方式登录（API Key / 设备码 / 浏览器）。"
    "dsh" -> "DSH 按 Agent 声明的方式登录。"
    else -> "按 Agent 支持的登录方式完成认证；状态只写入 ~/.zhengdao/acp-login-$appId.json（权限 0600）。"
}

private fun extractUrls(text: String): List<String> =
    Regex("""https?://[^\s"'<>）)】\]]+""").findAll(text).map { it.value.trimEnd('.', ',', ';') }.distinct().toList()

private fun inferMimeFromName(name: String): String {
    val ext = name.substringAfterLast('.', "").lowercase()
    return when (ext) {
        "png" -> "image/png"
        "jpg", "jpeg" -> "image/jpeg"
        "webp" -> "image/webp"
        "gif" -> "image/gif"
        "bmp" -> "image/bmp"
        "mp3" -> "audio/mpeg"
        "wav" -> "audio/wav"
        "m4a" -> "audio/mp4"
        "ogg" -> "audio/ogg"
        "flac" -> "audio/flac"
        "txt", "log" -> "text/plain"
        "md" -> "text/markdown"
        "json" -> "application/json"
        "csv" -> "text/csv"
        "html", "htm" -> "text/html"
        "xml" -> "application/xml"
        "pdf" -> "application/pdf"
        "doc" -> "application/msword"
        "docx" -> "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        "xls" -> "application/vnd.ms-excel"
        "xlsx" -> "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        "ppt" -> "application/vnd.ms-powerpoint"
        "pptx" -> "application/vnd.openxmlformats-officedocument.presentationml.presentation"
        "zip" -> "application/zip"
        "apk" -> "application/vnd.android.package-archive"
        else -> "application/octet-stream"
    }
}

private fun formatBytes(n: Long): String = when {
    n >= 1024L * 1024L -> String.format("%.1f MB", n / 1024.0 / 1024.0)
    n >= 1024L -> String.format("%.1f KB", n / 1024.0)
    else -> "$n B"
}

private fun sanitizeAttachmentName(raw: String): String {
    val base = raw.substringAfterLast('/').substringAfterLast('\\').ifBlank { "attachment" }
    val cleaned = base.map { c ->
        if (c.isLetterOrDigit() || c == '.' || c == '_' || c == '-') c else '_'
    }.joinToString("")
    val trimmed = cleaned.trim('.').ifBlank { "attachment" }
    return if (trimmed.length <= 80) trimmed else trimmed.take(60) + "_" + trimmed.takeLast(16)
}

private fun queryDisplayName(context: Context, uri: Uri): String {
    runCatching {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0) {
                    val name = c.getString(idx)
                    if (!name.isNullOrBlank()) return name
                }
            }
        }
    }
    return uri.lastPathSegment?.substringAfterLast('/')?.ifBlank { null } ?: "attachment"
}

private fun openUriStream(context: Context, uri: Uri): InputStream? {
    if (uri.scheme == "file") {
        val p = uri.path ?: return null
        return runCatching { File(p).inputStream() }.getOrNull()
    }
    return runCatching { context.contentResolver.openInputStream(uri) }.getOrNull()
}

private fun decodeUriBitmap(context: Context, uri: Uri, maxDim: Int): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    openUriStream(context, uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    var sample = 1
    while (bounds.outWidth / sample > maxDim * 2 || bounds.outHeight / sample > maxDim * 2) sample *= 2
    val opts = BitmapFactory.Options().apply { inSampleSize = sample }
    val raw = openUriStream(context, uri)?.use { BitmapFactory.decodeStream(it, null, opts) } ?: return null
    return downscaleBitmap(raw, maxDim)
}

private fun downscaleBitmap(src: Bitmap, maxDim: Int): Bitmap {
    val w = src.width
    val h = src.height
    if (w <= maxDim && h <= maxDim) return src
    val scale = maxDim.toFloat() / maxOf(w, h).toFloat()
    val nw = maxOf(1, (w * scale).toInt())
    val nh = maxOf(1, (h * scale).toInt())
    val scaled = Bitmap.createScaledBitmap(src, nw, nh, true)
    if (scaled !== src) src.recycle()
    return scaled
}

private fun hostPathToGuest(
    path: String,
    home: File,
    rootfs: File,
    wsHost: File?,
    storeRoot: File?,
    sharedAllowed: Boolean,
): String? {
    val norm = path.replace('\\', '/')
    fun under(base: File, guest: String): String? {
        val b = base.absolutePath.replace('\\', '/').trimEnd('/')
        if (norm == b) return guest
        if (norm.startsWith("$b/")) return guest + "/" + norm.removePrefix("$b/")
        return null
    }
    if (sharedAllowed) {
        for (prefix in listOf("/storage/emulated/0", "/sdcard")) {
            if (norm == prefix) return "/sdcard"
            if (norm.startsWith("$prefix/")) return "/sdcard/" + norm.removePrefix("$prefix/")
        }
    }
    under(home, "/root")?.let { return it }
    wsHost?.let { under(it, "/workspace") }?.let { return it }
    storeRoot?.let { under(it, "/opt/zhengdao") }?.let { return it }
    under(rootfs, "")?.let { g -> return if (g.isBlank()) "/" else g }
    return null
}

private fun buildAttachment(
    context: Context,
    uri: Uri,
    home: File,
    rootfs: File,
    wsHost: File?,
    storeRoot: File?,
    sharedAllowed: Boolean,
    seq: Int,
): PendingAttachment? {
    val name = queryDisplayName(context, uri)
    val mimeFromResolver = runCatching { context.contentResolver.getType(uri) }.getOrNull()
    val mime = mimeFromResolver?.takeIf { it.isNotBlank() && it != "application/octet-stream" }
        ?: inferMimeFromName(name)
    val kind = when {
        mime.startsWith("image/") -> "image"
        mime.startsWith("audio/") -> "audio"
        else -> "file"
    }
    fun result(guestPath: String, size: Long, preview: Uri?): PendingAttachment? {
        if (guestPath.any { it.code < 0x20 || it == '\t' }) return null
        return PendingAttachment(kind, guestPath, name, mime, size, preview)
    }
    // 1) 共享存储 SAF 文档：用户已授予 All Files 访问且共享模式开启时，直接用 guest /sdcard 路径。
    val authority = uri.authority ?: ""
    val isSharedDocProvider = authority == "com.android.externalstorage.documents" ||
        authority == "com.android.providers.downloads.documents" ||
        authority == "com.android.providers.media.documents"
    if (sharedAllowed && isSharedDocProvider) {
        val docId = runCatching { DocumentsContract.getDocumentId(uri) }.getOrNull()
        val rel = when {
            docId == null -> null
            docId.startsWith("primary:") -> docId.removePrefix("primary:")
            docId.startsWith("raw:/storage/emulated/0/") -> docId.removePrefix("raw:/storage/emulated/0/")
            docId.startsWith("msd:") -> docId.removePrefix("msd:").takeIf { it.contains('/') }
            docId.startsWith("downloads:") -> docId.removePrefix("downloads:").takeIf { it.contains('/') }
            else -> null
        }
        if (rel != null && !rel.startsWith("Android/")) {
            val host = File("/storage/emulated/0", rel)
            if (host.isFile && host.canRead()) {
                val guestPath = "/sdcard/" + rel.replace('\\', '/')
                result(guestPath, host.length(), Uri.fromFile(host))?.let { return it }
            }
        }
        // 下载/媒体提供者可能只给数值 id（如 msd:123）：按显示名回退到共享 Downloads 目录。
        if (docId != null && (authority == "com.android.providers.downloads.documents" || authority == "com.android.providers.media.documents") && !name.contains('/')) {
            val host = File("/storage/emulated/0/Download", name)
            if (host.isFile && host.canRead()) {
                result("/sdcard/Download/$name", host.length(), Uri.fromFile(host))?.let { return it }
            }
        }
    }
    // 2) file:// 直接映射到 guest 视图。
    if (uri.scheme == "file") {
        val p = uri.path
        if (p != null) {
            val host = File(p)
            if (host.isFile && host.canRead()) {
                val guest = hostPathToGuest(p, home, rootfs, wsHost, storeRoot, sharedAllowed)
                if (guest != null) result(guest, host.length(), uri)?.let { return it }
            }
        }
    }
    // 3) 其它 SAF / content://：复制到 ~/.zhengdao/acp-attachments（guest /root/.zhengdao/acp-attachments）。
    val dir = File(home, ".zhengdao/acp-attachments")
    if (!dir.isDirectory && !dir.mkdirs()) return null
    val safeName = sanitizeAttachmentName(name)
    val outName = "att-${System.currentTimeMillis()}-$seq-$safeName"
    val outFile = File(dir, outName)
    val maxBytes = 64L * 1024L * 1024L
    var total = 0L
    try {
        val input = openUriStream(context, uri) ?: return null
        input.use { ins ->
            outFile.outputStream().use { outs ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = ins.read(buf)
                    if (n <= 0) break
                    total += n
                    if (total > maxBytes) {
                        outFile.delete()
                        return null
                    }
                    outs.write(buf, 0, n)
                }
            }
        }
    } catch (_: Throwable) {
        runCatching { outFile.delete() }
        return null
    }
    if (!outFile.isFile) return null
    val guestPath = "/root/.zhengdao/acp-attachments/$outName"
    return result(guestPath, outFile.length(), Uri.fromFile(outFile))
}

@Composable
private fun AcpSessionScreen(
    initialAppId: String?,
    initialLabel: String?,
    resumeTick: Int,
    onHandle: (Long) -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val home = remember { AgentRepository.homeDir(context) }
    val rootfs = remember { AgentRepository.rootfsDir(context) }
    var chosenAppId by remember { mutableStateOf(initialAppId) }
    var chosenLabel by remember { mutableStateOf(initialLabel) }

    fun openTerminal(cmd: String, agentId: String? = null) {
        val intent = Intent(context, ComposeTerminalActivity::class.java).apply {
            putExtra("autocmd", cmd)
            if (agentId != null) putExtra("agent_id", agentId)
        }
        context.startActivity(intent)
    }

    if (chosenAppId == null) {
        AcpChooser(
            rootfs = rootfs,
            home = home,
            onBack = onBack,
            onPick = { entry ->
                chosenAppId = entry.id
                chosenLabel = entry.label
            },
            onOpenTerminal = { cmd, agentId -> openTerminal(cmd, agentId) },
        )
    } else {
        AcpSessionView(
            appId = chosenAppId!!,
            label = chosenLabel ?: chosenAppId!!,
            rootfs = rootfs,
            home = home,
            resumeTick = resumeTick,
            onHandle = onHandle,
            onBack = onBack,
            onSwitchAgent = {
                chosenAppId = null
                chosenLabel = null
            },
            onOpenTerminal = { openTerminal(tuiCommandFor(chosenAppId!!)) },
            onOpenLoginTerminal = { cmd -> openTerminal(cmd) },
        )
    }
}

@Composable
private fun AcpChooser(
    rootfs: File,
    home: File,
    onBack: () -> Unit,
    onPick: (AcpNative.RegistryEntry) -> Unit,
    onOpenTerminal: (String, String?) -> Unit,
) {
    val context = LocalContext.current
    BackHandler { onBack() }
    var entries by remember { mutableStateOf<List<AcpNative.RegistryEntry>?>(null) }
    var refresh by remember { mutableIntStateOf(0) }
    LaunchedEffect(refresh) {
        entries = withContext(Dispatchers.IO) { AcpNative.registry(rootfs, home) }
    }
    val agents = remember(refresh) {
        runCatching { AppState.agents(context).filter { it.installed } }.getOrDefault(emptyList())
    }
    val acpAgentIds = entries.orEmpty().flatMap { it.agentIds }.toSet()
    val tuiOnly = agents.filter { it.id !in acpAgentIds }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.statusBars)
            .windowInsetsPadding(WindowInsets.navigationBars)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onBack) { Text("返回") }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "ACP 原生会话",
                    color = MaterialTheme.colorScheme.onBackground,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = "Rust 直连子进程 stdio JSON-RPC；不用 WebView、不监听端口。",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                )
            }
            TextButton(onClick = { refresh++ }) { Text("刷新") }
        }

        if (entries == null) {
            Text(
                text = if (com.example.zhengdao.rust.CoreNative.isRustAvailable()) {
                    "正在读取 ACP 入口注册表…"
                } else {
                    "Rust 核心不可用：ACP 会话已按 fail-closed 停用。"
                },
                color = if (com.example.zhengdao.rust.CoreNative.isRustAvailable()) {
                    MaterialTheme.colorScheme.onSurfaceVariant
                } else {
                    MaterialTheme.colorScheme.error
                },
                fontSize = 12.sp,
            )
        } else {
            entries!!.forEach { entry ->
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                    color = MaterialTheme.colorScheme.surface,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = entry.label,
                                color = MaterialTheme.colorScheme.onSurface,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = entry.cmd,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                fontSize = 11.sp,
                            )
                            val oauthNote = when (entry.id) {
                                "codex-acp" -> "登录：ChatGPT OAuth / OpenAI API Key"
                                "antigravity" -> "登录：Google OAuth（agy acp --login）/ Gemini API Key"
                                "claude-code-acp" -> "登录：Anthropic API Key / 终端登录"
                                else -> ""
                            }
                            if (oauthNote.isNotBlank()) {
                                Text(
                                    text = oauthNote,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    fontSize = 10.sp,
                                )
                            }
                        }
                        if (entry.installed) {
                            Text(
                                text = "已安装",
                                color = MaterialTheme.colorScheme.primary,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(end = 8.dp),
                            )
                            Button(onClick = { onPick(entry) }) { Text("开始会话") }
                        } else {
                            Text(
                                text = "未安装",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(end = 8.dp),
                            )
                            OutlinedButton(onClick = {}, enabled = false) { Text("不可用") }
                        }
                    }
                }
            }
        }

        Surface(
            shape = RoundedCornerShape(12.dp),
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            color = MaterialTheme.colorScheme.surfaceVariant,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    text = "ACP 入口说明",
                    color = MaterialTheme.colorScheme.onSurface,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                )
                Text(
                    text = "• 会话直接启动 guest 内的 ACP 程序（固定 --acp / acp 参数），不经过 shell、不用 WebView。\n" +
                        "• OAuth 登录主要用于 Codex（codex-acp）与 AGY（antigravity）；其余入口用 API Key 或按 Agent 提示登录。\n" +
                        "• 未安装的入口按对应 Agent 官方安装渠道或后续签名发布的 agents.json 渠道安装；没有 ACP 接口的 Agent 可用下方终端 TUI 兜底。",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                    lineHeight = 16.sp,
                )
            }
        }

        if (tuiOnly.isNotEmpty()) {
            Text(
                text = "无 ACP 接口的 Agent（终端 TUI 兜底）",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                modifier = Modifier.padding(top = 6.dp),
            )
            tuiOnly.forEach { agent ->
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                    color = MaterialTheme.colorScheme.surface,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = agent.name,
                                color = MaterialTheme.colorScheme.onSurface,
                                fontSize = 14.sp,
                            )
                            Text(
                                text = "终端 TUI：${agent.launchCmd}",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                fontSize = 11.sp,
                            )
                        }
                        OutlinedButton(onClick = { onOpenTerminal(agent.launchCmd, agent.id) }) {
                            Text("终端 TUI")
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(20.dp))
    }
}

@Composable
private fun AcpSessionView(
    appId: String,
    label: String,
    rootfs: File,
    home: File,
    resumeTick: Int,
    onHandle: (Long) -> Unit,
    onBack: () -> Unit,
    onSwitchAgent: () -> Unit,
    onOpenTerminal: () -> Unit,
    onOpenLoginTerminal: (String) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var entry by remember { mutableStateOf<AcpNative.RegistryEntry?>(null) }
    var handle by remember { mutableStateOf(0L) }
    var status by remember { mutableStateOf("准备中…") }
    var fatal by remember { mutableStateOf<String?>(null) }
    var ready by remember { mutableStateOf(false) }
    var running by remember { mutableStateOf(false) }
    var input by remember { mutableStateOf("") }
    var agentName by remember { mutableStateOf(label) }
    var authMethods by remember { mutableStateOf<List<AcpNative.AuthMethod>>(emptyList()) }
    var promptImage by remember { mutableStateOf(false) }
    var promptAudio by remember { mutableStateOf(false) }
    var promptEmbedded by remember { mutableStateOf(false) }
    var showLogin by remember { mutableStateOf(false) }
    var loginRaw by remember { mutableStateOf("{}") }
    var loginBusy by remember { mutableStateOf(false) }
    var loginNotice by remember { mutableStateOf<String?>(null) }
    var apiKeyInput by remember { mutableStateOf("") }
    var deviceCodeInput by remember { mutableStateOf("") }
    var savedApiKey by remember { mutableStateOf("") }
    var savedDeviceCode by remember { mutableStateOf("") }
    var savedMethod by remember { mutableStateOf("") }
    var authenticated by remember { mutableStateOf(false) }
    var oauthOpened by remember { mutableStateOf(false) }
    var activeAuthMethodId by remember { mutableStateOf("") }

    val availableCommands = remember { mutableStateListOf<AcpNative.AvailableCommand>() }
    var modes by remember { mutableStateOf<List<AcpNative.ModeOption>>(emptyList()) }
    var currentModeId by remember { mutableStateOf("") }
    var configOptions by remember { mutableStateOf<List<AcpNative.ConfigOption>>(emptyList()) }
    val pendingAttachments = remember { mutableStateListOf<PendingAttachment>() }
    var pendingPreview by remember { mutableStateOf<PendingAttachment?>(null) }
    var filePreview by remember { mutableStateOf<FilePreviewState?>(null) }
    val trustedLinkHosts = remember { mutableSetOf<String>() }
    var pendingLinkConfirm by remember { mutableStateOf<String?>(null) }

    val chat = remember { mutableStateListOf<ChatEntry>() }
    val pendingPermissions = remember { mutableStateListOf<AcpNative.Event.PermissionRequest>() }
    val listState = rememberLazyListState()

    val wsHost = remember { runCatching { Workspace.hostDir(context) }.getOrNull() }
    // ACP 会话默认落在已挂载的 /workspace；没有工作区时退回 /root。
    val acpCwd = if (wsHost != null) "/workspace" else "/root"
    val storeRoot = remember { runCatching { ZhengdaoDirs.root(context) }.getOrNull() }
    val sharedAllowed = remember {
        runCatching {
            ProotLaunchRules.sharedStorageAllowed(ProotLauncher.storageGranted(context), Workspace.isShared(context))
        }.getOrDefault(false)
    }

    val attachmentPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) {
            scope.launch {
                val added = withContext(Dispatchers.IO) {
                    uris.mapIndexedNotNull { idx, uri ->
                        buildAttachment(context, uri, home, rootfs, wsHost, storeRoot, sharedAllowed, idx)
                    }
                }
                val room = (8 - pendingAttachments.size).coerceAtLeast(0)
                added.take(room).forEach { pendingAttachments += it }
                if (uris.size > room || added.size < uris.size) {
                    Toast.makeText(context, "部分附件无法读取、过大或超过 8 个上限", Toast.LENGTH_LONG).show()
                }
            }
        }
    }

    BackHandler { onBack() }

    fun stopStreaming() {
        for (i in chat.indices) {
            val item = chat[i]
            if (item is ChatEntry.Assistant && item.streaming) {
                chat[i] = item.copy(streaming = false)
            }
        }
    }

    fun persistLogin(method: String, apiKey: String, oauth: Boolean, auth: Boolean = false, deviceCode: String = "") {
        savedMethod = method
        if (apiKey.isNotEmpty()) savedApiKey = apiKey
        if (deviceCode.isNotEmpty()) savedDeviceCode = deviceCode
        if (oauth) oauthOpened = true
        val payload = buildString {
            append("{\"method\":\"").append(jsonEscape(method)).append('"')
            if (savedApiKey.isNotBlank()) append(",\"apiKey\":\"").append(jsonEscape(savedApiKey)).append('"')
            if (savedDeviceCode.isNotBlank()) append(",\"deviceCode\":\"").append(jsonEscape(savedDeviceCode)).append('"')
            if (oauthOpened) append(",\"oauthOpened\":true")
            if (auth) append(",\"authenticated\":true")
            append(",\"updatedAt\":").append(System.currentTimeMillis()).append('}')
        }
        loginRaw = payload
        scope.launch(Dispatchers.IO) { AcpNative.loginSet(home, appId, payload) }
    }

    fun openUrl(url: String, confirmed: Boolean = false) {
        val verdict = TerminalLinkPolicy.classify(url, trustedLinkHosts)
        when (verdict) {
            TerminalLinkPolicy.Verdict.REJECT -> {
                Toast.makeText(context, context.getString(R.string.term_link_blocked), Toast.LENGTH_SHORT).show()
            }
            TerminalLinkPolicy.Verdict.CONFIRM,
            TerminalLinkPolicy.Verdict.OPEN_SYSTEM -> {
                if (!confirmed) {
                    pendingLinkConfirm = url
                } else {
                    val ok = if (verdict == TerminalLinkPolicy.Verdict.OPEN_SYSTEM) {
                        ExternalLinkOpener.openSystem(context, url)
                    } else {
                        ExternalLinkOpener.openWeb(context, url).also { opened ->
                            if (opened) ExternalLinkOpener.rememberHost(trustedLinkHosts, url)
                        }
                    }
                    if (!ok) Toast.makeText(context, "无法打开链接", Toast.LENGTH_SHORT).show()
                }
            }
            TerminalLinkPolicy.Verdict.OPEN_IN_APP -> {
                val ok = ExternalLinkOpener.openWeb(context, url).also { opened ->
                    if (opened) ExternalLinkOpener.rememberHost(trustedLinkHosts, url)
                }
                if (!ok) Toast.makeText(context, "无法打开链接", Toast.LENGTH_SHORT).show()
            }
        }
    }

    LaunchedEffect(Unit) {
        val reg = withContext(Dispatchers.IO) { AcpNative.registry(rootfs, home) }
        val found = reg?.firstOrNull { it.id == appId }
        entry = found
        if (reg == null) {
            fatal = "原生核心不可用，ACP 会话已按 fail-closed 停用。"
            status = "不可用"
            return@LaunchedEffect
        }
        if (found == null) {
            fatal = "未在 ACP 注册表中找到入口：$appId"
            status = "不可知入口"
            return@LaunchedEffect
        }
        if (!found.installed) {
            fatal = "未检测到 ${found.cmd}。请先在终端安装该 ACP Agent，或改用终端 TUI。"
            status = "未安装"
            return@LaunchedEffect
        }
        val launcher = VseatBinaries.launcherSo(context)
        if (!launcher.isFile || !rootfs.isDirectory) {
            fatal = "运行环境未装好（虚径启动器或 rootfs 缺失）。"
            status = "环境不可用"
            return@LaunchedEffect
        }
        val h = withContext(Dispatchers.IO) {
            AcpNative.start(
                launcherBin = launcher,
                rootfs = rootfs,
                home = home,
                appId = appId,
                cwd = acpCwd,
                workspaceHost = wsHost?.absolutePath,
                storeRoot = storeRoot?.absolutePath,
                sharedStorage = sharedAllowed,
            )
        }
        if (h == null) {
            fatal = "启动 ACP 进程失败（请检查 Rust 核心与 rootfs）。"
            status = "启动失败"
            return@LaunchedEffect
        }
        handle = h
        onHandle(h)
        val rawLogin = withContext(Dispatchers.IO) { AcpNative.loginGet(home, appId) } ?: "{}"
        loginRaw = rawLogin
        savedApiKey = jsonStringField(rawLogin, "apiKey") ?: ""
        savedDeviceCode = jsonStringField(rawLogin, "deviceCode") ?: ""
        savedMethod = jsonStringField(rawLogin, "method") ?: ""
        authenticated = jsonBoolField(rawLogin, "authenticated")
        oauthOpened = jsonBoolField(rawLogin, "oauthOpened")
        if (!AcpNative.initialize(h)) {
            fatal = "发送 initialize 失败。"
            status = "初始化失败"
            return@LaunchedEffect
        }
        status = "正在初始化…"
    }

    // 轮询事件循环：只在拿到句柄后启动；退出/释放时取消。
    LaunchedEffect(handle) {
        val h = handle
        if (h <= 0L) return@LaunchedEffect
        var activeAssistant = -1
        var activeThought = -1
        while (isActive && handle == h) {
            val ev = withContext(Dispatchers.IO) { AcpNative.poll(h) }
            if (ev != null) {
                when (ev) {
                    is AcpNative.Event.Init -> {
                        agentName = ev.agentName.ifBlank { label }
                        authMethods = ev.authMethods
                        promptImage = ev.promptImage
                        promptAudio = ev.promptAudio
                        promptEmbedded = ev.promptEmbeddedContext
                        status = "正在创建会话…"
                        if (ev.authMethods.isNotEmpty() && !authenticated) {
                            showLogin = true
                            loginNotice = loginGuideFor(appId)
                        }
                        if (!AcpNative.newSession(h, acpCwd)) {
                            fatal = "发送 session/new 失败。"
                            status = "创建会话失败"
                        }
                    }
                    is AcpNative.Event.SessionReady -> {
                        ready = true
                        status = "会话已就绪"
                        if (chat.isEmpty()) {
                            val caps = buildList {
                                if (promptImage) add("图片")
                                if (promptAudio) add("音频")
                                if (promptEmbedded) add("嵌入文本")
                            }.joinToString("/").ifBlank { "基础文本" }
                            chat += ChatEntry.System("已连接 $agentName · session ${ev.sessionId.take(12)}… · 输入能力：$caps")
                        }
                    }
                    is AcpNative.Event.MessageChunk -> {
                        if (activeAssistant in chat.indices && chat[activeAssistant] is ChatEntry.Assistant) {
                            val old = chat[activeAssistant] as ChatEntry.Assistant
                            chat[activeAssistant] = old.copy(text = old.text + ev.text)
                        } else {
                            activeAssistant = chat.size
                            chat += ChatEntry.Assistant(ev.text, true)
                        }
                        activeThought = -1
                    }
                    is AcpNative.Event.Media -> {
                        if (ev.item is AcpNative.ContentItem.Text) {
                            // 规范上非文本 content 才走 media；容错处理纯文本。
                            val text = (ev.item as AcpNative.ContentItem.Text).text
                            if (activeAssistant in chat.indices && chat[activeAssistant] is ChatEntry.Assistant) {
                                val old = chat[activeAssistant] as ChatEntry.Assistant
                                chat[activeAssistant] = old.copy(text = old.text + text)
                            } else {
                                activeAssistant = chat.size
                                chat += ChatEntry.Assistant(text, true)
                            }
                        } else {
                            if (activeAssistant in chat.indices && chat[activeAssistant] is ChatEntry.Assistant) {
                                val old = chat[activeAssistant] as ChatEntry.Assistant
                                chat[activeAssistant] = old.copy(media = old.media + ev.item)
                            } else {
                                chat += ChatEntry.Media(ev.item)
                            }
                        }
                    }
                    is AcpNative.Event.ThoughtChunk -> {
                        stopStreaming()
                        if (activeThought in chat.indices && chat[activeThought] is ChatEntry.Thought) {
                            val old = chat[activeThought] as ChatEntry.Thought
                            chat[activeThought] = old.copy(text = old.text + ev.text)
                        } else {
                            activeThought = chat.size
                            chat += ChatEntry.Thought(ev.text)
                        }
                        activeAssistant = -1
                    }
                    is AcpNative.Event.ToolCall -> {
                        stopStreaming()
                        activeAssistant = -1
                        activeThought = -1
                        val idx = chat.indexOfFirst { it is ChatEntry.Tool && it.id == ev.id }
                        val item = ChatEntry.Tool(
                            id = ev.id,
                            title = ev.title,
                            status = ev.status,
                            kind = ev.kind,
                            locations = ev.locations,
                            rawInput = ev.rawInput,
                            rawOutput = ev.rawOutput,
                            content = ev.content,
                        )
                        if (idx >= 0) chat[idx] = item else chat += item
                    }
                    is AcpNative.Event.ToolUpdate -> {
                        stopStreaming()
                        activeAssistant = -1
                        activeThought = -1
                        val idx = chat.indexOfFirst { it is ChatEntry.Tool && it.id == ev.id }
                        if (idx >= 0) {
                            val old = chat[idx] as ChatEntry.Tool
                            chat[idx] = old.copy(
                                title = ev.title.ifBlank { old.title },
                                status = ev.status.ifBlank { old.status },
                                kind = ev.kind.ifBlank { old.kind },
                                locations = if (ev.locations.isNotEmpty()) ev.locations else old.locations,
                                rawInput = ev.rawInput.ifBlank { old.rawInput },
                                rawOutput = ev.rawOutput.ifBlank { old.rawOutput },
                                content = if (ev.content.isNotEmpty()) ev.content else old.content,
                            )
                        } else {
                            chat += ChatEntry.Tool(
                                id = ev.id,
                                title = ev.title.ifBlank { "工具调用" },
                                status = ev.status.ifBlank { "pending" },
                                kind = ev.kind,
                                locations = ev.locations,
                                rawInput = ev.rawInput,
                                rawOutput = ev.rawOutput,
                                content = ev.content,
                            )
                        }
                    }
                    is AcpNative.Event.Plan -> {
                        stopStreaming()
                        val idx = chat.indexOfLast { it is ChatEntry.Plan }
                        val item = ChatEntry.Plan(ev.entries)
                        if (idx >= 0) chat[idx] = item else chat += item
                    }
                    is AcpNative.Event.Commands -> {
                        availableCommands.clear()
                        availableCommands.addAll(ev.commands)
                    }
                    is AcpNative.Event.Modes -> {
                        modes = ev.modes
                        currentModeId = ev.currentModeId
                    }
                    is AcpNative.Event.ModeCurrent -> {
                        currentModeId = ev.modeId
                    }
                    is AcpNative.Event.ConfigClear -> {
                        configOptions = emptyList()
                    }
                    is AcpNative.Event.ConfigItem -> {
                        configOptions = configOptions.filterNot { it.id == ev.option.id } + ev.option
                    }
                    is AcpNative.Event.ConfigValue -> {
                        configOptions = configOptions.map { opt ->
                            if (opt.id == ev.configId) opt.copy(currentValue = ev.value) else opt
                        }
                    }
                    is AcpNative.Event.PermissionRequest -> {
                        pendingPermissions += ev
                    }
                    is AcpNative.Event.Done -> {
                        stopStreaming()
                        activeAssistant = -1
                        activeThought = -1
                        running = false
                        status = "会话已就绪"
                    }
                    is AcpNative.Event.AuthOk -> {
                        authenticated = true
                        loginBusy = false
                        loginNotice = "认证成功"
                        showLogin = false
                        val method = savedMethod.ifBlank { activeAuthMethodId.ifBlank { "acp" } }
                        persistLogin(method, "", oauth = oauthOpened, auth = true, deviceCode = savedDeviceCode)
                        status = if (ready) "会话已就绪" else "认证成功，正在创建会话…"
                        if (!ready) {
                            if (!AcpNative.newSession(h, acpCwd)) {
                                fatal = "认证成功但发送 session/new 失败。"
                                status = "创建会话失败"
                            }
                        }
                    }
                    is AcpNative.Event.Failure -> {
                        if (ev.phase == "authenticate") {
                            loginBusy = false
                            loginNotice = "认证失败：${ev.message}"
                        } else if (ev.phase == "initialize") {
                            fatal = "Agent 返回错误（initialize）：${ev.message}"
                            status = "初始化失败"
                        } else if (ev.phase == "session/new") {
                            if (authMethods.isNotEmpty() && !authenticated) {
                                showLogin = true
                                loginNotice = "需要先完成登录：${ev.message}"
                                status = "等待登录"
                            } else {
                                fatal = "Agent 返回错误（session/new）：${ev.message}"
                                status = "初始化失败"
                            }
                        } else {
                            if (ev.phase == "session/prompt") {
                                stopStreaming()
                                running = false
                                activeAssistant = -1
                                activeThought = -1
                                status = "会话已就绪"
                            }
                            chat += ChatEntry.System("${ev.phase}：${ev.message}", error = true)
                        }
                    }
                    is AcpNative.Event.Stderr -> {
                        if (ev.text.isNotBlank()) {
                            chat += ChatEntry.System("stderr：${ev.text.take(400)}", error = true)
                        }
                    }
                    is AcpNative.Event.Exited -> {
                        stopStreaming()
                        activeAssistant = -1
                        activeThought = -1
                        fatal = "Agent 进程已退出（退出码 ${ev.code}）。"
                        status = "进程已退出"
                        ready = false
                        running = false
                    }
                    is AcpNative.Event.Info -> Unit
                }
                if (ev is AcpNative.Event.Exited) break
            }
            delay(60)
        }
    }

    // 从浏览器/终端返回本页：如之前点了 OAuth 且尚未认证，自动再确认一次。
    var lastResumeTick by remember { mutableStateOf(resumeTick) }
    LaunchedEffect(resumeTick) {
        if (resumeTick > lastResumeTick) {
            lastResumeTick = resumeTick
            if (oauthOpened && !authenticated && handle > 0L && savedMethod.isNotBlank() && authMethods.isNotEmpty()) {
                loginBusy = true
                loginNotice = "已回到页面，正在向 Agent 确认登录状态…"
                val ok = withContext(Dispatchers.IO) { AcpNative.authenticate(handle, savedMethod) }
                if (!ok) {
                    loginBusy = false
                    loginNotice = "自动确认登录失败；如尚未完成请重新打开浏览器或点「我已登录，继续」。"
                }
            }
        }
    }

    // 文件位置预览加载
    LaunchedEffect(filePreview?.path, filePreview?.line) {
        val req = filePreview ?: return@LaunchedEffect
        if (!req.loading) return@LaunchedEffect
        val content = withContext(Dispatchers.IO) {
            AcpNative.readTextPreview(handle, req.path, req.line, 80)
        }
        if (filePreview?.path == req.path && filePreview?.line == req.line) {
            filePreview = if (content != null) {
                req.copy(loading = false, content = content)
            } else {
                req.copy(loading = false, error = "无法预览：路径不在允许视图或文件不可读")
            }
        }
    }

    LaunchedEffect(chat.size) {
        if (chat.isNotEmpty()) {
            runCatching { listState.animateScrollToItem(chat.size - 1) }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .windowInsetsPadding(WindowInsets.statusBars)
            .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime)),
    ) {
        // 顶栏
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = onBack) { Text("返回") }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = agentName,
                    color = MaterialTheme.colorScheme.onBackground,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                )
                Text(
                    text = status,
                    color = if (fatal != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                    maxLines = 1,
                )
            }
            if (authMethods.isNotEmpty()) {
                TextButton(onClick = { showLogin = true }) {
                    Text(if (authenticated) "已登录" else "登录")
                }
            }
            TextButton(onClick = onSwitchAgent) { Text("切换") }
            TextButton(onClick = onOpenTerminal) { Text("TUI") }
        }

        // 模式 / 配置切换条
        if (modes.isNotEmpty() || configOptions.isNotEmpty()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 10.dp, vertical = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (modes.isNotEmpty()) {
                    val currentName = modes.firstOrNull { it.id == currentModeId }?.name ?: currentModeId.ifBlank { "默认" }
                    ModePicker(
                        label = "模式：$currentName",
                        modes = modes,
                        onPick = { modeId ->
                            val h = handle
                            if (h > 0L) {
                                scope.launch(Dispatchers.IO) {
                                    val ok = AcpNative.setMode(h, modeId)
                                    if (!ok) {
                                        withContext(Dispatchers.Main) {
                                            chat += ChatEntry.System("切换模式失败：$modeId", error = true)
                                        }
                                    }
                                }
                            }
                        },
                    )
                }
                configOptions.forEach { opt ->
                    ConfigPicker(
                        option = opt,
                        onPick = { value ->
                            val h = handle
                            if (h > 0L) {
                                scope.launch(Dispatchers.IO) {
                                    val ok = AcpNative.setConfigOption(h, opt.id, value)
                                    if (!ok) {
                                        withContext(Dispatchers.Main) {
                                            chat += ChatEntry.System("设置 ${opt.name} 失败：$value", error = true)
                                        }
                                    }
                                }
                            }
                        },
                    )
                }
            }
        }

        fatal?.let { msg ->
            Surface(
                color = MaterialTheme.colorScheme.errorContainer,
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 4.dp),
            ) {
                Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(msg, color = MaterialTheme.colorScheme.onErrorContainer, fontSize = 12.sp)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = onSwitchAgent) { Text("选择其他入口") }
                        OutlinedButton(onClick = onOpenTerminal) { Text("终端 TUI 兜底") }
                    }
                }
            }
        }

        // 消息流
        LazyColumn(
            state = listState,
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .padding(horizontal = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(chat) { item ->
                when (item) {
                    is ChatEntry.User -> Bubble(text = item.text, user = true, attachmentNames = item.attachmentNames)
                    is ChatEntry.Assistant -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (item.text.isNotEmpty() || item.media.isEmpty()) {
                            Bubble(
                                text = item.text + if (item.streaming) "▍" else "",
                                user = false,
                            )
                        }
                        item.media.forEach { media ->
                            ContentItemView(
                                handle = handle,
                                item = media,
                                onPreviewLocation = { path, line -> filePreview = FilePreviewState(path, line) },
                                onOpenUrl = { url -> openUrl(url) },
                            )
                        }
                    }
                    is ChatEntry.Thought -> CollapsibleCard(
                        title = "思考过程",
                        body = item.text,
                        accent = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    is ChatEntry.Tool -> ToolCallCard(
                        handle = handle,
                        item = item,
                        onPreviewLocation = { path, line -> filePreview = FilePreviewState(path, line) },
                        onOpenUrl = { url -> openUrl(url) },
                    )
                    is ChatEntry.Plan -> PlanCard(item.entries)
                    is ChatEntry.Media -> ContentItemView(
                        handle = handle,
                        item = item.item,
                        onPreviewLocation = { path, line -> filePreview = FilePreviewState(path, line) },
                        onOpenUrl = { url -> openUrl(url) },
                    )
                    is ChatEntry.System -> Text(
                        text = item.text,
                        color = if (item.error) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 11.sp,
                        modifier = Modifier.padding(horizontal = 4.dp),
                    )
                }
            }
        }

        // 斜杠命令补全
        val slashQuery = if (input.startsWith("/")) input.drop(1) else ""
        val commandSuggestions = if (
            input.startsWith("/") && !slashQuery.contains(' ') && !slashQuery.contains('\n') &&
            availableCommands.isNotEmpty()
        ) {
            availableCommands.filter { it.name.startsWith(slashQuery, ignoreCase = true) }.take(6)
        } else {
            emptyList()
        }
        if (commandSuggestions.isNotEmpty() && ready && fatal == null) {
            Surface(
                shape = RoundedCornerShape(10.dp),
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                color = MaterialTheme.colorScheme.surface,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 10.dp),
            ) {
                Column(modifier = Modifier.padding(vertical = 4.dp)) {
                    commandSuggestions.forEach { cmd ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { input = "/${cmd.name} " }
                                .padding(horizontal = 10.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = "/${cmd.name}" + if (cmd.inputHint.isNotBlank()) "  ${cmd.inputHint}" else "",
                                    color = MaterialTheme.colorScheme.primary,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.Medium,
                                )
                                if (cmd.description.isNotBlank()) {
                                    Text(cmd.description, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                        }
                    }
                }
            }
        }

        // 待发附件条
        if (pendingAttachments.isNotEmpty()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 10.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                pendingAttachments.forEachIndexed { idx, att ->
                    Surface(
                        shape = RoundedCornerShape(10.dp),
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                        color = MaterialTheme.colorScheme.surfaceVariant,
                        modifier = Modifier.clickable {
                            if (att.kind == "image" && att.previewUri != null) pendingPreview = att
                        },
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 6.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            if (att.kind == "image" && att.previewUri != null) {
                                UriThumbnail(uri = att.previewUri, modifier = Modifier.size(44.dp))
                            }
                            Column(modifier = Modifier.width(110.dp)) {
                                Text(att.name, fontSize = 11.sp, maxLines = 1)
                                Text(
                                    text = when (att.kind) {
                                        "image" -> "图片 · ${formatBytes(att.size)}"
                                        "audio" -> "音频 · ${formatBytes(att.size)}"
                                        else -> "文件 · ${formatBytes(att.size)}"
                                    },
                                    fontSize = 10.sp,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                )
                            }
                            TextButton(onClick = {
                                if (idx in pendingAttachments.indices) pendingAttachments.removeAt(idx)
                            }) { Text("×", fontSize = 14.sp) }
                        }
                    }
                }
            }
        }

        // 输入栏
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            OutlinedButton(
                onClick = { attachmentPicker.launch(arrayOf("*/*")) },
                enabled = ready && fatal == null,
            ) { Text("附件") }
            OutlinedTextField(
                value = input,
                onValueChange = { input = it },
                modifier = Modifier.weight(1f),
                enabled = ready && fatal == null,
                placeholder = { Text(if (ready) "输入消息，/ 查看命令…" else "等待会话就绪") },
                maxLines = 4,
            )
            if (running) {
                OutlinedButton(
                    onClick = {
                        val h = handle
                        if (h > 0L) {
                            scope.launch(Dispatchers.IO) { AcpNative.cancelPrompt(h) }
                            status = "正在取消当前回合…"
                        }
                    },
                ) { Text("停止") }
            } else {
                Button(
                    onClick = {
                        val h = handle
                        val text = input.trim()
                        val atts = pendingAttachments.toList()
                        if (h <= 0L || !ready || (text.isEmpty() && atts.isEmpty())) return@Button
                        val promptAtts = atts.map {
                            AcpNative.PromptAttachment(it.kind, it.guestPath, it.name, it.mime, it.size)
                        }
                        if (AcpNative.prompt(h, text, promptAtts)) {
                            chat += ChatEntry.User(text, atts.map { it.name })
                            input = ""
                            pendingAttachments.clear()
                            running = true
                            status = "思考中…"
                        } else {
                            chat += ChatEntry.System("发送失败（会话未就绪或消息被拒绝）", error = true)
                        }
                    },
                    enabled = ready && fatal == null && (input.isNotBlank() || pendingAttachments.isNotEmpty()),
                ) { Text("发送") }
            }
        }
    }

    // 图片输入预览
    pendingPreview?.let { att ->
        val uri = att.previewUri
        AlertDialog(
            onDismissRequest = { pendingPreview = null },
            title = { Text(att.name, maxLines = 1) },
            text = {
                if (uri != null) {
                    UriImage(uri = uri, modifier = Modifier.fillMaxWidth().height(280.dp))
                } else {
                    Text("无可用预览")
                }
            },
            confirmButton = { TextButton(onClick = { pendingPreview = null }) { Text("关闭") } },
        )
    }

    // 文件位置预览弹窗
    filePreview?.let { req ->
        AlertDialog(
            onDismissRequest = { filePreview = null },
            title = {
                Text(
                    text = req.path + (req.line?.let { " · 第 $it 行" } ?: ""),
                    fontSize = 13.sp,
                    maxLines = 2,
                )
            },
            text = {
                Column(
                    modifier = Modifier
                        .height(340.dp)
                        .verticalScroll(rememberScrollState()),
                ) {
                    when {
                        req.loading -> Text("正在读取…", fontSize = 12.sp)
                        req.error != null -> Text(req.error, fontSize = 12.sp, color = MaterialTheme.colorScheme.error)
                        else -> Text(
                            text = req.content?.ifEmpty { "（空）" } ?: "",
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                            lineHeight = 15.sp,
                        )
                    }
                }
            },
            confirmButton = { TextButton(onClick = { filePreview = null }) { Text("关闭") } },
        )
    }

    // 权限确认弹窗（一次只显示队首）
    pendingPermissions.firstOrNull()?.let { req ->
        AlertDialog(
            onDismissRequest = { /* 权限请求必须明确选择或取消 */ },
            title = { Text("允许工具调用？") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(req.title.ifBlank { "Agent 请求执行工具" }, fontWeight = FontWeight.Medium)
                    if (req.kind.isNotBlank()) Text("类型：${req.kind}", fontSize = 12.sp)
                    if (req.toolCallId.isNotBlank()) Text("调用：${req.toolCallId}", fontSize = 11.sp)
                }
            },
            confirmButton = {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    req.options.forEach { opt ->
                        val label = opt.name.ifBlank { opt.optionId }
                        if (opt.kind.startsWith("reject") || opt.optionId.contains("deny", true)) {
                            OutlinedButton(onClick = {
                                val h = handle
                                if (h > 0L) {
                                    scope.launch(Dispatchers.IO) {
                                        AcpNative.permission(h, req.requestId, opt.optionId)
                                    }
                                }
                                pendingPermissions.removeAt(0)
                            }) { Text(label) }
                        } else {
                            Button(onClick = {
                                val h = handle
                                if (h > 0L) {
                                    scope.launch(Dispatchers.IO) {
                                        AcpNative.permission(h, req.requestId, opt.optionId)
                                    }
                                }
                                pendingPermissions.removeAt(0)
                            }) { Text(label) }
                        }
                    }
                }
            },
            dismissButton = {
                TextButton(onClick = {
                    val h = handle
                    if (h > 0L) {
                        scope.launch(Dispatchers.IO) {
                            AcpNative.permission(h, req.requestId, null)
                        }
                    }
                    pendingPermissions.removeAt(0)
                }) { Text("拒绝/取消") }
            },
        )
    }

    // 登录引导弹窗：API Key / 设备码（含第一方二维码）/ OAuth（浏览器+自动返回）
    if (showLogin) {
        AlertDialog(
            onDismissRequest = { if (!loginBusy) showLogin = false },
            title = { Text("登录 $agentName") },
            text = {
                Column(
                    modifier = Modifier
                        .height(420.dp)
                        .verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = if (authenticated) "已完成认证；可关闭此窗口继续对话。" else loginGuideFor(appId),
                        fontSize = 11.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    val termLogin = loginTerminalCommandFor(appId)
                    if (termLogin != null) {
                        OutlinedButton(onClick = { onOpenLoginTerminal(termLogin) }) {
                            Text("在终端完成登录（$termLogin）")
                        }
                    }
                    Text(
                        text = "输入能力：图片=${if (promptImage) "开" else "关"} · 音频=${if (promptAudio) "开" else "关"} · 嵌入文本=${if (promptEmbedded) "开" else "关"}",
                        fontSize = 10.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (authMethods.isEmpty()) {
                        Text("该 Agent 未声明登录方式，可直接发送消息。", fontSize = 12.sp)
                    }
                    authMethods.forEach { m ->
                        val fp = (m.id + " " + m.name + " " + m.description).lowercase()
                        val isApi = fp.contains("api") || fp.contains("key")
                        val isDevice = fp.contains("device") || fp.contains("qr") || fp.contains("verification") ||
                            fp.contains("callback") || fp.contains("elicitation")
                        val isOAuth = fp.contains("oauth") || fp.contains("browser") || fp.contains("chat-gpt") ||
                            fp.contains("google") || fp.contains("login")
                        val urls = extractUrls(m.url + " " + m.description)
                        val link = m.url.ifBlank { urls.firstOrNull().orEmpty() }
                        Surface(
                            shape = RoundedCornerShape(10.dp),
                            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                            color = MaterialTheme.colorScheme.surface,
                        ) {
                            Column(
                                modifier = Modifier.padding(10.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(
                                    text = m.name.ifBlank { m.id },
                                    fontWeight = FontWeight.Medium,
                                    fontSize = 14.sp,
                                )
                                Text(
                                    text = "方法 id：${m.id}",
                                    fontSize = 10.sp,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                if (m.description.isNotBlank()) {
                                    Text(m.description, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                                when {
                                    isApi -> {
                                        Text("API Key 方式", fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                                        OutlinedTextField(
                                            value = if (apiKeyInput.isNotEmpty()) apiKeyInput else savedApiKey,
                                            onValueChange = { apiKeyInput = it },
                                            label = { Text("API Key") },
                                            singleLine = true,
                                            modifier = Modifier.fillMaxWidth(),
                                        )
                                        Button(
                                            enabled = !loginBusy && (apiKeyInput.ifBlank { savedApiKey }).isNotBlank(),
                                            onClick = {
                                                val key = apiKeyInput.ifBlank { savedApiKey }.trim()
                                                loginBusy = true
                                                loginNotice = null
                                                activeAuthMethodId = m.id
                                                persistLogin(m.id, key, oauthOpened, auth = false)
                                                val h = handle
                                                if (h <= 0L || !AcpNative.authenticate(h, m.id)) {
                                                    loginBusy = false
                                                    loginNotice = "发送认证请求失败（请确认已保存 Key 后重试）"
                                                }
                                            },
                                        ) { Text("保存 Key 并认证") }
                                    }
                                    isDevice -> {
                                        Text("设备码 / 二维码认证", fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                                        if (link.isNotBlank()) {
                                            QrBlock(link)
                                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                                OutlinedButton(onClick = {
                                                    persistLogin(m.id, "", oauth = false)
                                                    openUrl(link)
                                                }) { Text("打开验证链接") }
                                            }
                                        } else {
                                            Text(
                                                "该方式未附带验证链接：点击「开始认证」后，按 Agent 在下方或终端输出的设备码/链接，在浏览器中输入代码或扫码。",
                                                fontSize = 11.sp,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            )
                                        }
                                        OutlinedTextField(
                                            value = if (deviceCodeInput.isNotEmpty()) deviceCodeInput else savedDeviceCode,
                                            onValueChange = { deviceCodeInput = it },
                                            label = { Text("设备码 / 回调信息（可选）") },
                                            singleLine = true,
                                            modifier = Modifier.fillMaxWidth(),
                                        )
                                        Column(
                                            verticalArrangement = Arrangement.spacedBy(6.dp),
                                            modifier = Modifier.fillMaxWidth(),
                                        ) {
                                            Button(
                                                enabled = !loginBusy,
                                                onClick = {
                                                    loginBusy = true
                                                    loginNotice = null
                                                    activeAuthMethodId = m.id
                                                    persistLogin(m.id, "", oauth = false, deviceCode = deviceCodeInput.trim())
                                                    val h = handle
                                                    if (h <= 0L || !AcpNative.authenticate(h, m.id)) {
                                                        loginBusy = false
                                                        loginNotice = "发送认证请求失败"
                                                    }
                                                },
                                                modifier = Modifier.fillMaxWidth(),
                                            ) { Text("开始认证 / 提交设备码", maxLines = 1) }
                                            OutlinedButton(
                                                enabled = !loginBusy,
                                                onClick = {
                                                    loginBusy = true
                                                    loginNotice = null
                                                    activeAuthMethodId = m.id
                                                    persistLogin(m.id, "", oauth = false, deviceCode = deviceCodeInput.trim())
                                                    val h = handle
                                                    if (h <= 0L || !AcpNative.authenticate(h, m.id)) {
                                                        loginBusy = false
                                                        loginNotice = "发送确认认证失败"
                                                    }
                                                },
                                                modifier = Modifier.fillMaxWidth(),
                                            ) { Text("我已完成，继续", maxLines = 1) }
                                        }
                                    }
                                    isOAuth -> {
                                        Text("OAuth 浏览器登录", fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                                        Text(
                                            "首次 OAuth 会跳一次系统浏览器，完成授权后返回本页会自动向 Agent 确认。",
                                            fontSize = 11.sp,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                        if (link.isNotBlank()) {
                                            QrBlock(link)
                                        }
                                        Column(
                                            verticalArrangement = Arrangement.spacedBy(6.dp),
                                            modifier = Modifier.fillMaxWidth(),
                                        ) {
                                            if (link.isNotBlank()) {
                                                Button(
                                                    enabled = !loginBusy,
                                                    onClick = {
                                                        activeAuthMethodId = m.id
                                                        persistLogin(m.id, "", oauth = true, auth = false)
                                                        openUrl(link)
                                                    },
                                                    modifier = Modifier.fillMaxWidth(),
                                                ) { Text(if (oauthOpened) "再次打开浏览器" else "打开浏览器 OAuth", maxLines = 1) }
                                            }
                                            OutlinedButton(
                                                enabled = !loginBusy,
                                                onClick = {
                                                    loginBusy = true
                                                    loginNotice = null
                                                    activeAuthMethodId = m.id
                                                    persistLogin(m.id, "", oauth = true, auth = false)
                                                    val h = handle
                                                    if (h <= 0L || !AcpNative.authenticate(h, m.id)) {
                                                        loginBusy = false
                                                        loginNotice = "发送认证请求失败"
                                                    }
                                                },
                                                modifier = Modifier.fillMaxWidth(),
                                            ) { Text("我已登录，继续", maxLines = 1) }
                                        }
                                        if (link.isBlank()) {
                                            Text(
                                                "该 Agent 未在 authMethods 里提供浏览器地址：点击「我已登录，继续」由 Agent 自行拉起 OAuth，或到终端执行登录命令。",
                                                fontSize = 11.sp,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            )
                                        }
                                    }
                                    else -> {
                                        Text("其它登录方式", fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                                        Text(
                                            "先点「开始认证」，按 Agent 返回的提示（浏览器/设备码/终端）完成；完成后回到本页确认。",
                                            fontSize = 11.sp,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                            if (link.isNotBlank()) {
                                                OutlinedButton(onClick = { openUrl(link) }) { Text("打开登录页") }
                                            }
                                            Button(
                                                enabled = !loginBusy,
                                                onClick = {
                                                    loginBusy = true
                                                    loginNotice = null
                                                    activeAuthMethodId = m.id
                                                    persistLogin(m.id, "", oauth = false, auth = false)
                                                    val h = handle
                                                    if (h <= 0L || !AcpNative.authenticate(h, m.id)) {
                                                        loginBusy = false
                                                        loginNotice = "发送认证请求失败"
                                                    }
                                                },
                                            ) { Text("开始认证") }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    loginNotice?.let { msg ->
                        Text(
                            text = msg,
                            fontSize = 12.sp,
                            color = if (msg.contains("失败")) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                        )
                    }
                    if (loginBusy) {
                        Text("等待 Agent 响应认证…", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showLogin = false }, enabled = !loginBusy) { Text("关闭") }
            },
        )
    }

    pendingLinkConfirm?.let { url ->
        ExternalLinkConfirmDialog(
            url = url,
            onConfirm = {
                pendingLinkConfirm = null
                openUrl(url, confirmed = true)
            },
            onDismiss = { pendingLinkConfirm = null },
        )
    }
}

@Composable
private fun ModePicker(label: String, modes: List<AcpNative.ModeOption>, onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { open = true }) { Text(label, fontSize = 11.sp, maxLines = 1) }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            modes.forEach { mode ->
                DropdownMenuItem(
                    text = {
                        Column {
                            Text(mode.name.ifBlank { mode.id }, fontSize = 13.sp)
                            if (mode.description.isNotBlank()) {
                                Text(mode.description, fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    },
                    onClick = {
                        open = false
                        onPick(mode.id)
                    },
                )
            }
        }
    }
}

@Composable
private fun ConfigPicker(option: AcpNative.ConfigOption, onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val currentLabel = option.choices.firstOrNull { it.value == option.currentValue }?.name
        ?: option.currentValue.ifBlank { "未设置" }
    val title = "${option.name.ifBlank { option.id }}：$currentLabel"
    if (option.choices.isEmpty()) {
        Surface(
            shape = RoundedCornerShape(8.dp),
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            color = MaterialTheme.colorScheme.surface,
        ) {
            Text(
                text = title,
                fontSize = 11.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                maxLines = 1,
            )
        }
        return
    }
    Box {
        OutlinedButton(onClick = { open = true }) { Text(title, fontSize = 11.sp, maxLines = 1) }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            option.choices.forEach { choice ->
                DropdownMenuItem(
                    text = {
                        Column {
                            Text(choice.name.ifBlank { choice.value }, fontSize = 13.sp)
                            if (choice.description.isNotBlank()) {
                                Text(choice.description, fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    },
                    onClick = {
                        open = false
                        onPick(choice.value)
                    },
                )
            }
        }
    }
}

@Composable
private fun PlanCard(entries: List<AcpNative.PlanEntry>) {
    Surface(
        shape = RoundedCornerShape(10.dp),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        color = MaterialTheme.colorScheme.surface,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = "计划待办（${entries.size}）",
                color = MaterialTheme.colorScheme.primary,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
            )
            if (entries.isEmpty()) {
                Text("（计划为空）", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            entries.forEach { e ->
                val (icon, color) = when (e.status) {
                    "completed" -> "✓" to Color(0xFF2E7D32)
                    "in_progress" -> "●" to MaterialTheme.colorScheme.primary
                    else -> "○" to MaterialTheme.colorScheme.onSurfaceVariant
                }
                Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(icon, color = color, fontSize = 13.sp)
                    Column(modifier = Modifier.weight(1f)) {
                        Text(e.content, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurface)
                        if (e.priority.isNotBlank() || e.status.isNotBlank()) {
                            Text(
                                text = "优先级 ${e.priority.ifBlank { "-" }} · ${e.status.ifBlank { "-" }}",
                                fontSize = 10.sp,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ToolCallCard(
    handle: Long,
    item: ChatEntry.Tool,
    onPreviewLocation: (String, Int?) -> Unit,
    onOpenUrl: (String) -> Unit,
) {
    var expanded by remember(item.id) { mutableStateOf(true) }
    var showRawInput by remember(item.id) { mutableStateOf(false) }
    var showRawOutput by remember(item.id) { mutableStateOf(false) }
    Surface(
        shape = RoundedCornerShape(10.dp),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        color = MaterialTheme.colorScheme.surface,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { expanded = !expanded },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "工具 · ${item.title} · ${item.status.ifBlank { "pending" }}",
                    color = MaterialTheme.colorScheme.primary,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.weight(1f),
                    maxLines = 2,
                )
                Text(
                    text = if (expanded) "收起" else "展开",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                )
            }
            if (expanded) {
                if (item.kind.isNotBlank()) {
                    Text("类型：${item.kind}", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (item.locations.isNotEmpty()) {
                    Row(
                        modifier = Modifier.horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        item.locations.forEach { loc ->
                            val label = loc.path + (loc.line?.let { ":$it" } ?: "")
                            Surface(
                                shape = RoundedCornerShape(6.dp),
                                color = MaterialTheme.colorScheme.secondaryContainer,
                                modifier = Modifier.clickable { onPreviewLocation(loc.path, loc.line) },
                            ) {
                                Text(
                                    text = label,
                                    fontSize = 10.sp,
                                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                                    modifier = Modifier.padding(horizontal = 6.dp, vertical = 3.dp),
                                )
                            }
                        }
                    }
                }
                if (item.content.isNotEmpty()) {
                    item.content.forEach { c ->
                        ContentItemView(
                            handle = handle,
                            item = c,
                            onPreviewLocation = onPreviewLocation,
                            onOpenUrl = onOpenUrl,
                        )
                    }
                }
                if (item.content.isEmpty() && item.locations.isEmpty()) {
                    Text("（暂无更多内容）", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (item.rawInput.isNotBlank()) {
                    CollapsibleToggle(
                        title = "rawInput",
                        body = item.rawInput,
                        expanded = showRawInput,
                        onToggle = { showRawInput = !showRawInput },
                    )
                }
                if (item.rawOutput.isNotBlank()) {
                    CollapsibleToggle(
                        title = "rawOutput",
                        body = item.rawOutput,
                        expanded = showRawOutput,
                        onToggle = { showRawOutput = !showRawOutput },
                    )
                }
            }
        }
    }
}

@Composable
private fun CollapsibleToggle(title: String, body: String, expanded: Boolean, onToggle: () -> Unit) {
    Surface(
        shape = RoundedCornerShape(8.dp),
        color = MaterialTheme.colorScheme.surfaceVariant,
        modifier = Modifier
            .fillMaxWidth()
            .clickable { onToggle() },
    ) {
        Column(modifier = Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = title,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.weight(1f),
                )
                Text(if (expanded) "收起" else "展开", fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (expanded) {
                Text(
                    text = body,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 10.sp,
                    lineHeight = 14.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun ContentItemView(
    handle: Long,
    item: AcpNative.ContentItem,
    onPreviewLocation: (String, Int?) -> Unit,
    onOpenUrl: (String) -> Unit,
) {
    when (item) {
        is AcpNative.ContentItem.Text -> {
            if (item.text.isNotEmpty()) {
                Text(
                    text = item.text,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    lineHeight = 15.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        is AcpNative.ContentItem.Diff -> DiffView(item)
        is AcpNative.ContentItem.Terminal -> TerminalOutputView(handle, item.terminalId)
        is AcpNative.ContentItem.Image -> Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            AcpMediaImageView(handle, item.mediaId, item.mime, item.size)
            Text("图片 · ${item.mime} · ${formatBytes(item.size)}", fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        is AcpNative.ContentItem.Audio -> Surface(
            shape = RoundedCornerShape(8.dp),
            color = MaterialTheme.colorScheme.surfaceVariant,
        ) {
            Text(
                text = "🔊 音频 · ${item.mime} · ${formatBytes(item.size)}",
                fontSize = 11.sp,
                modifier = Modifier.padding(8.dp),
            )
        }
        is AcpNative.ContentItem.ResourceLink -> {
            val guestPath = item.uri.removePrefix("file://")
            Surface(
                shape = RoundedCornerShape(8.dp),
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                color = MaterialTheme.colorScheme.surfaceVariant,
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable {
                        when {
                            item.uri.startsWith("file://") && guestPath.startsWith("/") -> onPreviewLocation(guestPath, null)
                            else -> onOpenUrl(item.uri)
                        }
                    },
            ) {
                Column(modifier = Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text("📄 ${item.name.ifBlank { "资源" }}", fontSize = 12.sp, fontWeight = FontWeight.Medium)
                    Text(
                        text = listOfNotNull(
                            item.mime.takeIf { it.isNotBlank() },
                            item.size?.let { formatBytes(it) },
                            item.description.takeIf { it.isNotBlank() },
                        ).joinToString(" · ").ifBlank { item.uri },
                        fontSize = 10.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(item.uri, fontSize = 10.sp, color = MaterialTheme.colorScheme.primary, maxLines = 2)
                }
            }
        }
        is AcpNative.ContentItem.ResourceText -> CollapsibleCard(
            title = "资源文本 · ${item.uri}",
            body = item.text,
            accent = MaterialTheme.colorScheme.primary,
        )
        is AcpNative.ContentItem.ResourceBlob -> {
            if (item.mime.startsWith("image/")) {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    AcpMediaImageView(handle, item.mediaId, item.mime, item.size)
                    Text("资源图片 · ${item.mime} · ${formatBytes(item.size)}", fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            } else {
                Surface(
                    shape = RoundedCornerShape(8.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant,
                ) {
                    Text(
                        text = "📎 二进制资源 · ${item.mime} · ${formatBytes(item.size)}",
                        fontSize = 11.sp,
                        modifier = Modifier.padding(8.dp),
                    )
                }
            }
        }
        is AcpNative.ContentItem.Unknown -> Text(
            text = "未识别内容类型：${item.type}",
            fontSize = 11.sp,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun DiffView(item: AcpNative.ContentItem.Diff) {
    Surface(
        shape = RoundedCornerShape(8.dp),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        color = MaterialTheme.colorScheme.surfaceVariant,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = "diff · ${item.path.ifBlank { "（未知文件）" }}",
                fontSize = 11.sp,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colorScheme.onSurface,
            )
            val oldLines = item.oldText.trimEnd('\n').split('\n').let { if (item.oldText.isEmpty()) emptyList() else it }
            val newLines = item.newText.trimEnd('\n').split('\n').let { if (item.newText.isEmpty()) emptyList() else it }
            oldLines.forEach { line ->
                Text(
                    text = "- $line",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 10.sp,
                    lineHeight = 14.sp,
                    color = MaterialTheme.colorScheme.onErrorContainer,
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.45f))
                        .padding(horizontal = 4.dp),
                )
            }
            newLines.forEach { line ->
                Text(
                    text = "+ $line",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 10.sp,
                    lineHeight = 14.sp,
                    color = Color(0xFF1B5E20),
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(Color(0xFF2E7D32).copy(alpha = 0.18f))
                        .padding(horizontal = 4.dp),
                )
            }
            if (oldLines.isEmpty() && newLines.isEmpty()) {
                Text("（空 diff）", fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun TerminalOutputView(handle: Long, terminalId: String) {
    var snap by remember(terminalId) { mutableStateOf<AcpNative.TerminalSnapshot?>(null) }
    LaunchedEffect(handle, terminalId) {
        if (terminalId.isBlank()) return@LaunchedEffect
        var misses = 0
        while (isActive) {
            val s = withContext(Dispatchers.IO) { AcpNative.termRead(handle, terminalId) }
            if (s != null) {
                snap = s
                misses = 0
                if (s.exitCode != null) break
            } else {
                misses++
                if (misses >= 4) break
            }
            delay(250)
        }
    }
    Surface(
        shape = RoundedCornerShape(8.dp),
        color = MaterialTheme.colorScheme.surfaceVariant,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            val s = snap
            Text(
                text = "终端 · $terminalId" + when {
                    s == null -> " · 等待输出…"
                    s.exitCode != null -> " · 退出码 ${s.exitCode}" + if (s.truncated) " · 输出已截断" else ""
                    else -> " · 运行中" + if (s.truncated) " · 输出已截断" else ""
                },
                fontSize = 10.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                text = s?.output?.ifEmpty { "（暂无输出）" } ?: "（暂无输出）",
                fontFamily = FontFamily.Monospace,
                fontSize = 10.sp,
                lineHeight = 14.sp,
                color = MaterialTheme.colorScheme.onSurface,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(120.dp)
                    .verticalScroll(rememberScrollState()),
            )
        }
    }
}

@Composable
private fun AcpMediaImageView(handle: Long, mediaId: String, mime: String, size: Long) {
    val cacheKey = "$handle:$mediaId:$mime"
    var bitmap by remember(cacheKey) { mutableStateOf(AcpMediaCache.get(cacheKey)) }
    var failed by remember(cacheKey) { mutableStateOf(false) }
    LaunchedEffect(cacheKey) {
        if (bitmap == null && mediaId.isNotBlank()) {
            val bmp = withContext(Dispatchers.IO) {
                AcpMediaCache.get(cacheKey) ?: run {
                    val b64 = AcpNative.mediaGet(handle, mediaId)
                    if (b64.isNullOrBlank()) return@run null
                    val bytes = runCatching { Base64.decode(b64, Base64.DEFAULT) }.getOrNull() ?: return@run null
                    val raw = runCatching { BitmapFactory.decodeByteArray(bytes, 0, bytes.size) }.getOrNull()
                        ?: return@run null
                    val scaled = downscaleBitmap(raw, 1024)
                    AcpMediaCache.put(cacheKey, scaled)
                    scaled
                }
            }
            bitmap = bmp
            failed = bmp == null
        }
    }
    val bmp = bitmap
    if (bmp != null) {
        Image(
            bitmap = bmp.asImageBitmap(),
            contentDescription = "图片资源 $mime",
            contentScale = ContentScale.Fit,
            modifier = Modifier
                .fillMaxWidth()
                .height(180.dp)
                .clip(RoundedCornerShape(8.dp)),
        )
    } else {
        Surface(
            shape = RoundedCornerShape(8.dp),
            color = MaterialTheme.colorScheme.surfaceVariant,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(
                text = if (failed) "🖼 图片无法解码 · $mime · ${formatBytes(size)}" else "🖼 正在加载图片 · $mime · ${formatBytes(size)}",
                fontSize = 11.sp,
                modifier = Modifier.padding(8.dp),
            )
        }
    }
}

@Composable
private fun UriThumbnail(uri: Uri, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    var bmp by remember(uri) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(uri) {
        bmp = withContext(Dispatchers.IO) { decodeUriBitmap(context, uri, 128) }
    }
    val b = bmp
    if (b != null) {
        Image(
            bitmap = b.asImageBitmap(),
            contentDescription = "附件缩略图",
            contentScale = ContentScale.Crop,
            modifier = modifier.clip(RoundedCornerShape(6.dp)),
        )
    } else {
        Box(
            modifier = modifier
                .clip(RoundedCornerShape(6.dp))
                .background(MaterialTheme.colorScheme.surfaceVariant),
            contentAlignment = Alignment.Center,
        ) { Text("图", fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant) }
    }
}

@Composable
private fun UriImage(uri: Uri, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    var bmp by remember(uri) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(uri) {
        bmp = withContext(Dispatchers.IO) { decodeUriBitmap(context, uri, 1024) }
    }
    val b = bmp
    if (b != null) {
        Image(
            bitmap = b.asImageBitmap(),
            contentDescription = "图片预览",
            contentScale = ContentScale.Fit,
            modifier = modifier,
        )
    } else {
        Box(modifier = modifier, contentAlignment = Alignment.Center) {
            Text("正在加载图片…", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun QrBlock(url: String) {
    val bitmap = remember(url) { AcpQr.renderBitmap(url, 480) }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        if (bitmap != null) {
            Image(
                bitmap = bitmap.asImageBitmap(),
                contentDescription = "登录链接二维码",
                contentScale = ContentScale.Fit,
                modifier = Modifier
                    .size(168.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(Color.White),
            )
        } else {
            Text(
                text = "链接过长，无法生成二维码；请点击下方按钮打开登录链接。",
                fontSize = 10.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Text(url, fontSize = 10.sp, color = MaterialTheme.colorScheme.primary, maxLines = 3)
    }
}

@Composable
private fun Bubble(text: String, user: Boolean, attachmentNames: List<String> = emptyList()) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = if (user) Arrangement.End else Arrangement.Start,
    ) {
        Surface(
            shape = RoundedCornerShape(12.dp),
            color = if (user) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceVariant,
            modifier = Modifier.fillMaxWidth(0.88f),
        ) {
            Column(modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                if (text.isNotEmpty()) {
                    Text(
                        text = text,
                        fontSize = 13.sp,
                        color = if (user) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (attachmentNames.isNotEmpty()) {
                    Text(
                        text = "📎 " + attachmentNames.joinToString("、"),
                        fontSize = 11.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = if (text.isNotEmpty()) 4.dp else 0.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun CollapsibleCard(title: String, body: String, accent: Color) {
    var expanded by remember { mutableStateOf(false) }
    Surface(
        shape = RoundedCornerShape(10.dp),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        color = MaterialTheme.colorScheme.surface,
        modifier = Modifier
            .fillMaxWidth()
            .clickable { expanded = !expanded },
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = title,
                    color = accent,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.weight(1f),
                    maxLines = 2,
                )
                Text(
                    text = if (expanded) "收起" else "展开",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                )
            }
            if (expanded) {
                Text(
                    text = body,
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}