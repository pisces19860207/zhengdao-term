// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.net.Uri
import android.provider.OpenableColumns
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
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
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.terminal.DocBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.security.MessageDigest
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

private const val DOC_PREFS = "zd_doc_prefs"
private const val MAX_SAF_BYTES = 50L * 1024L * 1024L
private const val MAX_RECENT = 50
private const val SD_CARD_ROOT = "/storage/emulated/0"

private fun isUnderDir(root: File, target: File): Boolean = runCatching {
    val r = root.canonicalFile.path
    val p = target.canonicalFile.path
    p == r || p.startsWith(r + File.separator)
}.getOrDefault(false)

private data class RecentDoc(
    val hostPath: String,
    val safUri: String,
    val name: String,
    val page: Int,
    val openedAt: Long = 0L,
) {
    fun sameFile(other: RecentDoc): Boolean =
        if (safUri.isNotEmpty()) safUri == other.safUri
        else other.safUri.isEmpty() && hostPath == other.hostPath
}

private data class EditorSnapshot(
    val docId: String?,
    val rev: Long,
    val pageStart: Int,
    val pageEnd: Int,
    val text: String,
    val localDirty: Boolean,
)

private data class SafMeta(val name: String, val size: Long)

private data class SafCopyResult(val bytes: Long, val sha256: String)

private fun ByteArray.toHexString(): String = joinToString("") { "%02x".format(it) }

private fun loadRecent(prefs: SharedPreferences): List<RecentDoc> {
    val raw = prefs.getString("recent", "").orEmpty()
    if (raw.isEmpty()) return emptyList()
    return runCatching {
        val arr = JSONArray(raw)
        (0 until arr.length()).mapNotNull { i ->
            val o = arr.optJSONObject(i) ?: return@mapNotNull null
            val host = o.optString("host", "")
            val saf = o.optString("safUri", "")
            if (host.isEmpty() && saf.isEmpty()) return@mapNotNull null
            RecentDoc(host, saf, o.optString("name", "文档"), o.optInt("page", 0), o.optLong("openedAt", 0L))
        }
    }.getOrDefault(emptyList())
}

private fun saveRecent(prefs: SharedPreferences, list: List<RecentDoc>) {
    val arr = JSONArray()
    list.forEach { r ->
        arr.put(
            JSONObject()
                .put("host", r.hostPath)
                .put("safUri", r.safUri)
                .put("name", r.name)
                .put("page", r.page)
                .put("openedAt", r.openedAt),
        )
    }
    prefs.edit().putString("recent", arr.toString()).apply()
}

private fun formatBytes(n: Long): String = when {
    n >= 1024L * 1024L -> String.format(Locale.US, "%.1fMB", n / (1024.0 * 1024.0))
    n >= 1024L -> String.format(Locale.US, "%.1fKB", n / 1024.0)
    else -> "${n}B"
}

private fun formatTime(ms: Long): String =
    if (ms <= 0L) "" else SimpleDateFormat("MM-dd HH:mm", Locale.US).format(Date(ms))

private fun startOfDay(ms: Long): Long {
    val cal = Calendar.getInstance()
    cal.timeInMillis = if (ms > 0L) ms else 0L
    cal.set(Calendar.HOUR_OF_DAY, 0)
    cal.set(Calendar.MINUTE, 0)
    cal.set(Calendar.SECOND, 0)
    cal.set(Calendar.MILLISECOND, 0)
    return cal.timeInMillis
}

private fun recentDayLabel(openedAt: Long): String {
    if (openedAt <= 0L) return "更早"
    val day = startOfDay(openedAt)
    val todayCal = Calendar.getInstance().apply { timeInMillis = System.currentTimeMillis(); set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0) }
    val today = todayCal.timeInMillis
    val yesterdayCal = todayCal.clone() as Calendar
    yesterdayCal.add(Calendar.DAY_OF_YEAR, -1)
    val yesterday = yesterdayCal.timeInMillis
    return when (day) {
        today -> "今天"
        yesterday -> "昨天"
        else -> {
            val nowCal = Calendar.getInstance()
            val sameYear = Calendar.getInstance().apply { timeInMillis = day }.get(Calendar.YEAR) == nowCal.get(Calendar.YEAR)
            if (sameYear) SimpleDateFormat("M月d日 EEEE", Locale.CHINA).format(Date(day))
            else SimpleDateFormat("yyyy年M月d日 EEEE", Locale.CHINA).format(Date(day))
        }
    }
}

/** UTF-8 字节偏移（Rust 给出）转成 Compose 文本的 UTF-16 下标。 */
private fun byteToCharIndex(text: String, byteOffset: Int): Int {
    val bytes = text.toByteArray(Charsets.UTF_8)
    val clamped = byteOffset.coerceIn(0, bytes.size)
    return String(bytes, 0, clamped, Charsets.UTF_8).length
}

@Composable
fun DocTab(
    initialHostPath: String? = null,
    onInitialPathHandled: () -> Unit = {},
) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences(DOC_PREFS, Context.MODE_PRIVATE) }
    val scope = rememberCoroutineScope()
    val editorScroll = rememberScrollState()

    // 当前文档与分页状态
    var docId by remember { mutableStateOf<String?>(null) }
    var rev by remember { mutableLongStateOf(0L) }
    var pageIndex by remember { mutableIntStateOf(0) }
    var totalPages by remember { mutableIntStateOf(1) }
    var totalChars by remember { mutableLongStateOf(0L) }
    var totalLines by remember { mutableIntStateOf(1) }
    var totalBytes by remember { mutableLongStateOf(0L) }
    var startLine by remember { mutableIntStateOf(1) }
    var endLine by remember { mutableIntStateOf(1) }
    var pageStart by remember { mutableIntStateOf(0) }
    var pageEnd by remember { mutableIntStateOf(0) }
    var dirtyRust by remember { mutableStateOf(false) }
    var localDirty by remember { mutableStateOf(false) }
    var baseText by remember { mutableStateOf("") }
    var editor by remember { mutableStateOf(TextFieldValue("")) }
    var docName by remember { mutableStateOf("未命名") }
    var hostPath by remember { mutableStateOf("") }
    var safUri by remember { mutableStateOf<String?>(null) }
    var safSize by remember { mutableLongStateOf(-1L) }
    var safFingerprint by remember { mutableStateOf<DocBridge.SafSnapshot?>(null) }
    var showCloseDialog by remember { mutableStateOf(false) }
    var closeAfterSave by remember { mutableStateOf(false) }
    var pageInput by remember { mutableStateOf("1") }
    var fontSp by remember { mutableFloatStateOf(prefs.getFloat("font_size", 15f).coerceIn(10f, 34f)) }

    var message by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var showFiles by remember { mutableStateOf(false) }
    var fileList by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var fileLoading by remember { mutableStateOf(false) }
    var showSdBrowser by remember { mutableStateOf(false) }
    var sdDir by remember { mutableStateOf(File(SD_CARD_ROOT)) }
    var sdEntries by remember { mutableStateOf<List<File>>(emptyList()) }
    var sdLoading by remember { mutableStateOf(false) }
    var sdNotice by remember { mutableStateOf("") }
    var storageGranted by remember { mutableStateOf(ZhengdaoDirs.storageGranted(context)) }
    var recent by remember { mutableStateOf(loadRecent(prefs)) }

    // 查找/替换
    var showFind by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }
    var replaceWith by remember { mutableStateOf("") }
    var ignoreCase by remember { mutableStateOf(false) }
    var matches by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var matchIdx by remember { mutableIntStateOf(-1) }

    // 冲突/外部改动
    var showConflict by remember { mutableStateOf(false) }
    var conflictKind by remember { mutableStateOf("external") }
    var conflictMsg by remember { mutableStateOf("") }

    val latestEditor by rememberUpdatedState(
        EditorSnapshot(docId, rev, pageStart, pageEnd, editor.text, localDirty),
    )

    // ───────────────────────── 通用小工具 ─────────────────────────

    fun persistPosition() {
        prefs.edit()
            .putString("last_host", hostPath)
            .putString("last_saf_uri", safUri ?: "")
            .putString("last_name", docName)
            .putInt("last_page", pageIndex)
            .putInt("last_cursor", editor.selection.start.coerceAtLeast(0))
            .apply()
        if (hostPath.isNotEmpty() || !safUri.isNullOrEmpty()) {
            val entry = RecentDoc(if (safUri != null) "" else hostPath, safUri ?: "", docName, pageIndex, System.currentTimeMillis())
            val merged = listOf(entry) + recent.filter { !it.sameFile(entry) }
            recent = merged.take(MAX_RECENT)
            saveRecent(prefs, recent)
        }
    }

    fun applyPageJson(res: JSONObject, resetEditor: Boolean, cursorAt: Int = 0) {
        rev = res.optLong("rev", rev)
        dirtyRust = res.optBoolean("dirty", false)
        pageIndex = res.optInt("pageIndex", 0)
        totalPages = res.optInt("totalPages", 1).coerceAtLeast(1)
        totalChars = res.optLong("chars", 0L)
        totalLines = res.optInt("lines", 1).coerceAtLeast(1)
        totalBytes = res.optLong("bytes", 0L)
        pageStart = res.optInt("pageStart", 0)
        pageEnd = res.optInt("pageEnd", 0)
        startLine = res.optInt("startLine", 1)
        endLine = res.optInt("endLine", 1)
        val text = res.optString("text", "")
        val p = res.optString("path", "")
        if (p.isNotEmpty()) hostPath = p
        if (safUri == null) {
            docName = res.optString("name", "未命名")
        }
        baseText = text
        if (resetEditor) {
            val sel = cursorAt.coerceIn(0, text.length)
            editor = TextFieldValue(text, selection = TextRange(sel))
            localDirty = false
        } else {
            if (editor.text != text) {
                val sel = editor.selection.start.coerceIn(0, text.length)
                editor = TextFieldValue(text, selection = TextRange(sel))
            }
            localDirty = false
        }
        pageInput = (pageIndex + 1).toString()
        persistPosition()
    }

    fun applyMeta(res: JSONObject) {
        rev = res.optLong("rev", rev)
        dirtyRust = res.optBoolean("dirty", dirtyRust)
        totalChars = res.optLong("chars", totalChars)
        totalLines = res.optInt("lines", totalLines).coerceAtLeast(1)
        totalBytes = res.optLong("bytes", totalBytes)
        totalPages = res.optInt("totalPages", totalPages).coerceAtLeast(1)
        val p = res.optString("path", "")
        if (p.isNotEmpty()) hostPath = p
        if (safUri == null) docName = res.optString("name", docName)
    }

    fun querySafMeta(uri: Uri): SafMeta? = runCatching {
        context.contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
            null,
            null,
            null,
        )?.use { c ->
            if (!c.moveToFirst()) return@use null
            val ni = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            val si = c.getColumnIndex(OpenableColumns.SIZE)
            val name = if (ni >= 0) c.getString(ni) ?: "" else ""
            val size = if (si >= 0 && !c.isNull(si)) c.getLong(si) else -1L
            SafMeta(name, size)
        }
    }.getOrNull()

    fun copyUriToFile(uri: Uri, dest: File): SafCopyResult {
        dest.parentFile?.let { runCatching { it.mkdirs() } }
        val input = context.contentResolver.openInputStream(uri) ?: error("无法打开输入流")
        var total = 0L
        val md = MessageDigest.getInstance("SHA-256")
        input.use { ins ->
            dest.outputStream().use { out ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = ins.read(buf)
                    if (n < 0) break
                    total += n
                    if (total > MAX_SAF_BYTES) error("文件超过 50MB 上限，已拒绝")
                    md.update(buf, 0, n)
                    out.write(buf, 0, n)
                }
                out.flush()
            }
        }
        return SafCopyResult(total, md.digest().toHexString())
    }

    /** 只读流式指纹：不把内容落到私有文件，用于写回前后确认 SAF 当前内容。 */
    fun fingerprintUri(uri: Uri): DocBridge.SafSnapshot? = runCatching {
        val input = context.contentResolver.openInputStream(uri) ?: error("无法打开输入流")
        val md = MessageDigest.getInstance("SHA-256")
        var total = 0L
        input.use { ins ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = ins.read(buf)
                if (n < 0) break
                total += n
                if (total > MAX_SAF_BYTES * 4) error("SAF 内容过大，无法可靠计算指纹")
                md.update(buf, 0, n)
            }
        }
        DocBridge.SafSnapshot(total, md.digest().toHexString())
    }.getOrNull()

    fun sha256OfFile(file: File): String? = runCatching {
        val md = MessageDigest.getInstance("SHA-256")
        FileInputStream(file).use { ins ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = ins.read(buf)
                if (n < 0) break
                md.update(buf, 0, n)
            }
        }
        md.digest().toHexString()
    }.getOrNull()

    fun writeStagingToSaf(uri: Uri, staging: File): Boolean = runCatching {
        val out = context.contentResolver.openOutputStream(uri, "wt") ?: error("无法打开输出流")
        out.use { os ->
            FileInputStream(staging).use { ins ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = ins.read(buf)
                    if (n < 0) break
                    os.write(buf, 0, n)
                }
                os.flush()
            }
        }
    }.isSuccess

    /**
     * 写回 SAF 并在失败时尝试恢复：先按内容指纹判断“其实写完整/确认没改/已从备份恢复”，
     * 三者都无法证实时返回 FAILED_UNKNOWN，绝不能谎称原文件未变。
     */
    suspend fun writeStagingToSafChecked(
        uri: Uri,
        staging: File,
        backup: File,
        preWrite: DocBridge.SafSnapshot?,
    ): DocBridge.SafWriteOutcome {
        val newSha = withContext(Dispatchers.IO) { sha256OfFile(staging) }
        val wrote = withContext(Dispatchers.IO) { writeStagingToSaf(uri, staging) }
        if (wrote) return DocBridge.SafWriteOutcome.OK
        return withContext(Dispatchers.IO) {
            val originalSha = preWrite?.sha256
            val currentSha = fingerprintUri(uri)?.sha256
            var outcome = DocBridge.classifyWriteFailure(newSha, currentSha, originalSha, false)
            if (outcome == DocBridge.SafWriteOutcome.FAILED_UNKNOWN && preWrite != null && backup.isFile) {
                val restored = writeStagingToSaf(uri, backup)
                val verified = restored && fingerprintUri(uri)?.sha256 == originalSha
                outcome = DocBridge.classifyWriteFailure(newSha, currentSha, originalSha, verified)
            }
            outcome
        }
    }

    suspend fun commitPage(): Boolean {
        val id = docId ?: return true
        if (!localDirty) return true
        val body = JSONObject()
            .put("rev", rev)
            .put("start", pageStart)
            .put("end", pageEnd)
            .put("text", editor.text)
            .toString()
        val res = withContext(Dispatchers.IO) { DocBridge.call("doc.patch", id, body) }
        if (!res.optBoolean("ok")) {
            message = res.optString("error", "写入当前页失败")
            return false
        }
        if (res.optString("status", "") == "stale") {
            conflictKind = "stale"
            conflictMsg = "文档在别处被修改（版本已变化），当前页编辑尚未提交。请重新加载后再编辑。"
            showConflict = true
            return false
        }
        applyPageJson(res, resetEditor = false)
        localDirty = false
        return true
    }

    suspend fun openHostPath(
        path: String,
        page: Int,
        newSafUri: String?,
        displayName: String,
        cursorAt: Int = 0,
        newSafFp: DocBridge.SafSnapshot? = null,
    ): Boolean {
        if (path.isEmpty() || !File(path).isFile) {
            message = "文件不存在：$path"
            return false
        }
        val res = withContext(Dispatchers.IO) { DocBridge.call("doc.open", path, page.coerceAtLeast(0).toString()) }
        if (!res.optBoolean("ok")) {
            message = res.optString("error", "打开失败")
            return false
        }
        val old = docId
        val newId = res.optString("docId", "")
        if (old != null && old != newId) {
            withContext(Dispatchers.IO) { DocBridge.call("doc.close", old) }
        }
        docId = newId
        safUri = newSafUri
        safFingerprint = if (newSafUri != null) newSafFp else null
        safSize = if (newSafUri != null) {
            newSafFp?.bytes ?: querySafMeta(Uri.parse(newSafUri))?.size ?: -1L
        } else {
            -1L
        }
        applyPageJson(res, resetEditor = true, cursorAt = cursorAt)
        if (newSafUri != null && displayName.isNotEmpty()) docName = displayName
        persistPosition()
        return true
    }

    suspend fun restoreFromSaf(uri: Uri, displayName: String, page: Int, cursorAt: Int): Boolean {
        val meta = querySafMeta(uri)
        val name = displayName.ifEmpty { meta?.name ?: "" }
        if (name.isNotEmpty() && !DocBridge.isValidDocName(name)) {
            message = "只支持 .txt / .md 文档"
            return false
        }
        if (docId != null && (localDirty || dirtyRust) && !commitPage()) return false
        val staging = DocBridge.stagingFile(context, uri.toString(), name.ifEmpty { "文档.txt" })
        return try {
            val copied = withContext(Dispatchers.IO) { copyUriToFile(uri, staging) }
            if (copied.bytes > MAX_SAF_BYTES) {
                message = "文件超过 50MB 上限，已拒绝"
                return false
            }
            val old = docId
            if (old != null) {
                withContext(Dispatchers.IO) { DocBridge.call("doc.close", old) }
                docId = null
            }
            openHostPath(
                staging.absolutePath,
                page,
                uri.toString(),
                name.ifEmpty { staging.name },
                cursorAt,
                DocBridge.SafSnapshot(copied.bytes, copied.sha256),
            )
        } catch (t: Throwable) {
            message = "读取外部文档失败：${t.message ?: t.javaClass.simpleName}"
            false
        }
    }

    suspend fun loadPageRaw(page: Int) {
        val id = docId ?: return
        val p = withContext(Dispatchers.IO) { DocBridge.call("doc.page", id, page.coerceAtLeast(0).toString()) }
        if (!p.optBoolean("ok")) {
            message = p.optString("error", "翻页失败")
            return
        }
        applyPageJson(p, resetEditor = true)
        runCatching { editorScroll.scrollTo(0) }
    }

    suspend fun goToPage(target: Int) {
        if (docId == null || busy) return
        if (!commitPage()) return
        loadPageRaw(target.coerceIn(0, (totalPages - 1).coerceAtLeast(0)))
    }

    suspend fun refreshFileList() {
        fileLoading = true
        try {
            val roots = DocBridge.listRootsJson(context)
            val res = withContext(Dispatchers.IO) { DocBridge.call("doc.list_host", roots) }
            if (!res.optBoolean("ok")) {
                message = res.optString("error", "扫描文件失败")
                fileList = emptyList()
                return
            }
            val arr = res.optJSONArray("files")
            val out = ArrayList<JSONObject>()
            if (arr != null) {
                for (i in 0 until arr.length()) arr.optJSONObject(i)?.let { out.add(it) }
            }
            fileList = out
        } finally {
            fileLoading = false
        }
    }

    fun openAllFilesAccessSettings() {
        val intent = Intent(
            Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
            Uri.parse("package:${context.packageName}"),
        )
        runCatching { context.startActivity(intent) }.onFailure {
            runCatching { context.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)) }
        }
    }

    LaunchedEffect(showSdBrowser, sdDir, storageGranted) {
        if (!showSdBrowser) return@LaunchedEffect
        if (!storageGranted) {
            sdEntries = emptyList()
            return@LaunchedEffect
        }
        sdLoading = true
        try {
            sdEntries = withContext(Dispatchers.IO) {
                runCatching {
                    val root = File(SD_CARD_ROOT)
                    val cur = if (isUnderDir(root, sdDir)) sdDir else root
                    cur.listFiles()
                        ?.filter { f ->
                            if (f.name.startsWith(".")) return@filter false
                            if (f.isDirectory) isUnderDir(root, f) else f.isFile
                        }
                        ?.sortedWith(compareBy<File> { !it.isDirectory }.thenBy { it.name.lowercase(Locale.ROOT) })
                        ?.take(500)
                        ?: emptyList()
                }.getOrDefault(emptyList())
            }
        } finally {
            sdLoading = false
        }
    }

    suspend fun closeIfCleanThenOpen(
        path: String,
        page: Int,
        newSafUri: String?,
        name: String,
        newSafFp: DocBridge.SafSnapshot? = null,
    ): Boolean {
        if (localDirty || dirtyRust) {
            message = "当前文档有未保存修改，请先保存后再切换文件"
            return false
        }
        val ok = openHostPath(path, page, newSafUri, name, newSafFp = newSafFp)
        if (ok) {
            showFiles = false
            matches = emptyList()
            matchIdx = -1
        }
        return ok
    }

    suspend fun saveDirect(force: Boolean): Boolean {
        val id = docId ?: return false
        if (!commitPage()) return false
        val res = withContext(Dispatchers.IO) {
            DocBridge.call("doc.save", id, if (force) "1" else "0")
        }
        return when (res.optString("status", "")) {
            "saved" -> {
                applyMeta(res)
                dirtyRust = false
                persistPosition()
                message = "已原子保存到 ${res.optString("path", hostPath)}"
                true
            }
            "conflict" -> {
                conflictKind = "external"
                conflictMsg = "磁盘文件已被外部修改（大小或修改时间变化），请选择重新加载或覆盖保存。"
                showConflict = true
                false
            }
            "no_path" -> {
                message = "文档尚未指定磁盘路径"
                false
            }
            else -> {
                message = res.optString("error", "保存失败")
                false
            }
        }
    }

    suspend fun saveSaf(force: Boolean): Boolean {
        val id = docId ?: return false
        val uriStr = safUri ?: return false
        if (!commitPage()) return false
        val uri = Uri.parse(uriStr)
        val backup = DocBridge.safBackupFile(context, uriStr)
        // 写前快照：既用于内容指纹冲突检测，也作为写入中途失败时的恢复源。
        val preWrite = withContext(Dispatchers.IO) {
            runCatching { copyUriToFile(uri, backup) }.getOrNull()?.let {
                DocBridge.SafSnapshot(it.bytes, it.sha256)
            }
        }
        if (!force) {
            val known = safFingerprint
            if (preWrite == null) {
                backup.delete()
                conflictKind = "saf"
                conflictMsg = "无法读取当前外部文档内容，无法确认是否被外部应用修改；请选择重新加载或覆盖写回。"
                showConflict = true
                return false
            }
            if (known == null) {
                backup.delete()
                conflictKind = "saf"
                conflictMsg = "缺少打开时的内容指纹，无法可靠判断外部文档是否被修改；请选择重新加载或覆盖写回。"
                showConflict = true
                return false
            }
            if (known.bytes != preWrite.bytes || known.sha256 != preWrite.sha256) {
                backup.delete()
                conflictKind = "saf"
                conflictMsg = "外部文档内容已被外部应用修改（内容指纹不一致，大小 ${known.bytes} → ${preWrite.bytes}），请选择重新加载或覆盖写回。"
                showConflict = true
                return false
            }
        } else if (preWrite == null) {
            backup.delete()
        }
        // 先把当前文档内容原子落到私有暂存文件，再把暂存文件流式写回 SAF。
        val staged = withContext(Dispatchers.IO) { DocBridge.call("doc.save", id, "1") }
        if (!staged.optBoolean("ok") || staged.optString("status", "") != "saved") {
            backup.delete()
            message = staged.optString("error", "暂存保存失败")
            return false
        }
        applyMeta(staged)
        val staging = File(hostPath)
        val outcome = writeStagingToSafChecked(uri, staging, backup, preWrite)
        if (outcome != DocBridge.SafWriteOutcome.OK) {
            dirtyRust = true
            val keepBackup = outcome == DocBridge.SafWriteOutcome.FAILED_UNKNOWN && backup.isFile
            if (!keepBackup) backup.delete()
            message = DocBridge.safWriteFailureMessage(
                outcome,
                if (keepBackup) backup.absolutePath else "",
            )
            return false
        }
        backup.delete()
        val after = withContext(Dispatchers.IO) { fingerprintUri(uri) }
            ?: DocBridge.SafSnapshot(
                staging.length(),
                withContext(Dispatchers.IO) { sha256OfFile(staging) } ?: "",
            )
        safFingerprint = after
        safSize = after.bytes
        dirtyRust = false
        persistPosition()
        message = "已保存（外部文件）：$docName"
        return true
    }

    suspend fun saveNewDirectDefault(): Boolean {
        val id = docId ?: return false
        if (!commitPage()) return false
        val dir = File(ZhengdaoDirs.PUBLIC_ROOT)
        if (!dir.isDirectory && !dir.mkdirs()) {
            message = "共享目录不可用"
            return false
        }
        val stamp = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())
        var target = File(dir, "未命名-$stamp.txt")
        var n = 1
        while (target.exists()) target = File(dir, "未命名-$stamp-${n++}.txt")
        val res = withContext(Dispatchers.IO) {
            DocBridge.call(
                "doc.save_as",
                id,
                JSONObject().put("path", target.absolutePath).put("overwrite", false).toString(),
            )
        }
        if (!res.optBoolean("ok") || res.optString("status", "") != "saved") {
            message = res.optString("error", "保存失败")
            return false
        }
        safUri = null
        safSize = -1L
        safFingerprint = null
        applyMeta(res)
        docName = target.name
        persistPosition()
        message = "已保存到 ${target.absolutePath}"
        return true
    }

    suspend fun saveAsToSafUri(uri: Uri): Boolean {
        val id = docId ?: return false
        if (!commitPage()) return false
        val meta = querySafMeta(uri)
        val displayName = meta?.name?.takeIf { it.isNotEmpty() } ?: "未命名.txt"
        if (!DocBridge.isValidDocName(displayName)) {
            message = "只支持 .txt / .md 文档，请重新创建并带正确的扩展名"
            return false
        }
        val staging = File(
            DocBridge.stagingDir(context),
            "saf-${System.currentTimeMillis()}-${DocBridge.sanitizeDocName(displayName)}",
        )
        val uriStr = uri.toString()
        val backup = DocBridge.safBackupFile(context, uriStr)
        val preWrite = withContext(Dispatchers.IO) {
            runCatching { copyUriToFile(uri, backup) }.getOrNull()?.let {
                DocBridge.SafSnapshot(it.bytes, it.sha256)
            }
        }
        if (preWrite == null) backup.delete()
        val res = withContext(Dispatchers.IO) {
            DocBridge.call(
                "doc.save_as",
                id,
                JSONObject().put("path", staging.absolutePath).put("overwrite", true).toString(),
            )
        }
        if (!res.optBoolean("ok") || res.optString("status", "") != "saved") {
            backup.delete()
            message = res.optString("error", "另存为失败")
            return false
        }
        val outcome = writeStagingToSafChecked(uri, staging, backup, preWrite)
        if (outcome != DocBridge.SafWriteOutcome.OK) {
            val keepBackup = outcome == DocBridge.SafWriteOutcome.FAILED_UNKNOWN && backup.isFile
            if (!keepBackup) backup.delete()
            message = DocBridge.safWriteFailureMessage(
                outcome,
                if (keepBackup) backup.absolutePath else "",
            )
            return false
        }
        backup.delete()
        val after = withContext(Dispatchers.IO) { fingerprintUri(uri) }
            ?: DocBridge.SafSnapshot(
                staging.length(),
                withContext(Dispatchers.IO) { sha256OfFile(staging) } ?: "",
            )
        safUri = uriStr
        safFingerprint = after
        safSize = after.bytes
        applyMeta(res)
        hostPath = staging.absolutePath
        docName = displayName
        dirtyRust = false
        persistPosition()
        message = "已另存为：$displayName"
        return true
    }

    suspend fun doCloseDocument() {
        val id = docId ?: return
        withContext(Dispatchers.IO) { DocBridge.call("doc.close", id) }
        docId = null
        safUri = null
        safSize = -1L
        safFingerprint = null
        hostPath = ""
        docName = "未命名"
        baseText = ""
        editor = TextFieldValue("")
        localDirty = false
        dirtyRust = false
        message = "已关闭文档"
    }

    suspend fun jumpToMatch(index: Int) {
        val m = matches.getOrNull(index) ?: return
        matchIdx = index
        val targetPage = m.optInt("pageIndex", 0)
        if (targetPage != pageIndex) {
            loadPageRaw(targetPage)
            if (targetPage != pageIndex) return
        }
        val text = editor.text
        val localStart = m.optInt("startByte", 0) - pageStart
        val localEnd = m.optInt("endByte", 0) - pageStart
        val s = byteToCharIndex(text, localStart.coerceAtLeast(0))
        val e = byteToCharIndex(text, localEnd.coerceAtLeast(0)).coerceAtLeast(s)
        editor = TextFieldValue(text, selection = TextRange(s.coerceIn(0, text.length), e.coerceIn(0, text.length)))
        baseText = text
        localDirty = false
        message = "第 ${index + 1}/${matches.size} 处 · 第 ${m.optInt("line", 0)} 行第 ${m.optInt("column", 0)} 列 · 第 ${pageIndex + 1}/${totalPages} 页"
    }

    suspend fun performSearch(fromByte: Int = 0, jump: Boolean = true): JSONObject? {
        val id = docId ?: return null
        if (query.isEmpty()) {
            message = "请输入要查找的内容"
            return null
        }
        if (!commitPage()) return null
        val body = JSONObject()
            .put("query", query)
            .put("caseSensitive", !ignoreCase)
            .put("max", 500)
            .put("fromByte", fromByte.coerceAtLeast(0))
            .toString()
        val res = withContext(Dispatchers.IO) { DocBridge.call("doc.search", id, body) }
        if (!res.optBoolean("ok")) {
            message = res.optString("error", "查找失败")
            return null
        }
        val arr = res.optJSONArray("matches")
        val list = ArrayList<JSONObject>()
        if (arr != null) {
            for (i in 0 until arr.length()) arr.optJSONObject(i)?.let { list.add(it) }
        }
        matches = list
        matchIdx = if (list.isEmpty()) -1 else 0
        if (list.isEmpty()) {
            message = "未找到“$query”"
            return res
        }
        if (jump) jumpToMatch(0)
        return res
    }

    suspend fun findNext(delta: Int) {
        if (matches.isEmpty()) {
            performSearch(0, true)
            return
        }
        val n = matches.size
        val next = ((matchIdx + delta) % n + n) % n
        jumpToMatch(next)
    }

    suspend fun replaceOne() {
        val id = docId ?: return
        if (query.isEmpty()) return
        if (!commitPage()) return
        val from = matches.getOrNull(matchIdx)?.optInt("startByte", 0) ?: 0
        val body = JSONObject()
            .put("query", query)
            .put("replacement", replaceWith)
            .put("caseSensitive", !ignoreCase)
            .put("fromByte", from.coerceAtLeast(0))
            .toString()
        val res = withContext(Dispatchers.IO) { DocBridge.call("doc.replace_one", id, body) }
        if (!res.optBoolean("ok")) {
            message = res.optString("error", "替换失败")
            return
        }
        val replaced = res.optInt("replaced", 0)
        if (replaced == 0) {
            message = "没有可替换的命中"
            return
        }
        applyPageJson(res, resetEditor = true)
        val res2 = performSearch(pageStart, true)
        message = if (res2 != null && matches.isNotEmpty()) {
            "已替换 1 处 · 还有 ${matches.size} 处（从当前页起）"
        } else {
            "已替换 1 处"
        }
    }

    suspend fun replaceAll() {
        val id = docId ?: return
        if (query.isEmpty()) return
        if (!commitPage()) return
        val body = JSONObject()
            .put("query", query)
            .put("replacement", replaceWith)
            .put("caseSensitive", !ignoreCase)
            .toString()
        val res = withContext(Dispatchers.IO) { DocBridge.call("doc.replace_all", id, body) }
        if (!res.optBoolean("ok")) {
            message = res.optString("error", "全部替换失败")
            return
        }
        val replaced = res.optInt("replaced", 0)
        if (replaced == 0) {
            message = "没有可替换的命中"
            return
        }
        matches = emptyList()
        matchIdx = -1
        applyPageJson(res, resetEditor = true)
        message = "已全部替换 $replaced 处（暂未写盘，请保存）"
    }

    suspend fun reloadFromDisk(
        safUriStr: String?,
        urlBefore: String?,
    ): Boolean {
        val id = docId ?: return false
        if (safUriStr != null) {
            val uri = Uri.parse(safUriStr)
            val staging = File(hostPath)
            if (staging.absolutePath.isEmpty()) {
                message = "缺少暂存路径"
                return false
            }
            try {
                val copied = withContext(Dispatchers.IO) { copyUriToFile(uri, staging) }
                safFingerprint = DocBridge.SafSnapshot(copied.bytes, copied.sha256)
                safSize = copied.bytes
            } catch (t: Throwable) {
                message = "重新读取外部文档失败：${t.message ?: t.javaClass.simpleName}"
                return false
            }
        }
        val p = withContext(Dispatchers.IO) { DocBridge.call("doc.reload", id) }
        if (!p.optBoolean("ok")) {
            message = p.optString("error", "重新加载失败")
            return false
        }
        applyPageJson(p, resetEditor = true)
        if (safUriStr != null) {
            safSize = safFingerprint?.bytes ?: querySafMeta(Uri.parse(safUriStr))?.size ?: -1L
        }
        message = "已重新加载磁盘内容"
        return true
    }

    suspend fun handlePendingOpen(pending: JSONObject) {
        val path = pending.optString("hostPath", "")
        val page = pending.optInt("pageIndex", 0)
        if (path.isEmpty()) return
        if (localDirty || dirtyRust) {
            message = "Agent 请求打开 ${File(path).name}，当前文档有未保存修改，已保留当前文档"
            return
        }
        if (openHostPath(path, page, null, "")) {
            showFiles = false
            message = "已按 Agent 请求打开 ${File(path).name} · 第 ${pageIndex + 1}/${totalPages} 页"
        }
    }

    suspend fun pollOnce() {
        if (busy) return
        val id = docId
        if (id == null) {
            val pending = withContext(Dispatchers.IO) { DocBridge.call("doc.take_open_request") }
            if (pending.optBoolean("pending", false)) handlePendingOpen(pending)
            return
        }
        val pending = withContext(Dispatchers.IO) { DocBridge.call("doc.take_open_request") }
        if (pending.optBoolean("pending", false)) {
            handlePendingOpen(pending)
            return
        }
        val chk = withContext(Dispatchers.IO) { DocBridge.call("doc.check", id) }
        if (!chk.optBoolean("ok")) return
        val diskChanged = chk.optBoolean("changed", false)
        val newRev = chk.optLong("rev", rev)
        if (newRev != rev) {
            if (!localDirty) {
                val p = withContext(Dispatchers.IO) { DocBridge.call("doc.page", id, pageIndex.toString()) }
                if (p.optBoolean("ok")) {
                    applyPageJson(p, resetEditor = true)
                    message = "文档已被 Agent 更新"
                }
            } else {
                conflictKind = "stale"
                conflictMsg = "文档已被 Agent 或其他会话修改，当前页有未提交编辑。"
                showConflict = true
            }
        } else if (diskChanged) {
            if (!showConflict) {
                conflictKind = "external"
                conflictMsg = "磁盘文件已被外部修改（大小或修改时间变化），请选择重新加载或覆盖保存。"
                showConflict = true
            }
        }
    }

    suspend fun handleConflictReload() {
        showConflict = false
        val saf = safUri
        reloadFromDisk(saf, null)
    }

    suspend fun handleConflictOverwrite() {
        showConflict = false
        if (safUri != null || hostPath.startsWith(DocBridge.stagingDir(context).absolutePath)) {
            saveSaf(true)
        } else {
            saveDirect(true)
        }
    }

    // ───────────────────────── 导出回调（SAF 仅作补充入口）─────────────────────────

    val createLauncher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri != null) {
            scope.launch {
                busy = true
                try {
                    runCatching {
                        context.contentResolver.takePersistableUriPermission(
                            uri,
                            Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                        )
                    }
                    val ok = saveAsToSafUri(uri)
                    val shouldClose = ok && closeAfterSave
                    closeAfterSave = false
                    if (shouldClose) {
                        doCloseDocument()
                    }
                } catch (t: Throwable) {
                    message = "导出失败：${t.message ?: t.javaClass.simpleName}"
                } finally {
                    busy = false
                }
            }
        }
    }

    // ───────────────────────── 生命周期与后台轮询 ─────────────────────────

    LaunchedEffect(Unit) {
        runCatching { DocBridge.start(context) }
        recent = loadRecent(prefs)
        if (!initialHostPath.isNullOrBlank()) {
            runCatching { openHostPath(initialHostPath, 0, null, "", 0) }
            recent = loadRecent(prefs)
            onInitialPathHandled()
            return@LaunchedEffect
        }
        val saf = prefs.getString("last_saf_uri", "").orEmpty()
        val last = prefs.getString("last_host", "").orEmpty()
        val page = prefs.getInt("last_page", 0)
        val name = prefs.getString("last_name", "").orEmpty()
        val cursor = prefs.getInt("last_cursor", 0)
        var restored = false
        if (saf.isNotEmpty()) {
            restored = runCatching { restoreFromSaf(Uri.parse(saf), name, page, cursor) }.getOrDefault(false)
        }
        if (!restored && last.isNotEmpty()) {
            runCatching { openHostPath(last, page, null, "", cursor) }
        }
        if (!restored && docId == null && recent.isEmpty()) {
            // 初始化完成后不打扰用户；文件列表由按钮主动打开。
        }
    }

    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> {
                    storageGranted = ZhengdaoDirs.storageGranted(context)
                    runCatching { DocBridge.start(context) }
                    scope.launch { pollOnce() }
                }
                Lifecycle.Event.ON_PAUSE, Lifecycle.Event.ON_STOP -> scope.launch {
                    commitPage()
                    persistPosition()
                }
                else -> {}
            }
        }
        owner.lifecycle.addObserver(obs)
        onDispose {
            owner.lifecycle.removeObserver(obs)
            val snap = latestEditor
            if (snap.docId != null && snap.localDirty) {
                runCatching {
                    DocBridge.call(
                        "doc.patch",
                        snap.docId,
                        JSONObject()
                            .put("rev", snap.rev)
                            .put("start", snap.pageStart)
                            .put("end", snap.pageEnd)
                            .put("text", snap.text)
                            .toString(),
                    )
                }
            }
        }
    }

    // 编辑停顿 700ms 后自动提交当前页增量 patch（保持 Rust 侧 rev/状态新鲜）。
    LaunchedEffect(editor.text, localDirty, docId, rev, pageStart, pageEnd) {
        if (localDirty && docId != null) {
            delay(700)
            if (localDirty && !busy) commitPage()
        }
    }

    // Agent `zd doc open` / 外部文件改动轮询。
    LaunchedEffect(Unit) {
        while (true) {
            delay(1500)
            runCatching { pollOnce() }
        }
    }

    // ───────────────────────── 界面 ─────────────────────────

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DocButton("新建", onClick = {
                if (busy) return@DocButton
                scope.launch {
                    if (localDirty || dirtyRust) {
                        message = "当前文档有未保存修改，请先保存"
                        return@launch
                    }
                    busy = true
                    try {
                        val res = withContext(Dispatchers.IO) { DocBridge.call("doc.create") }
                        if (!res.optBoolean("ok")) {
                            message = res.optString("error", "新建失败")
                            return@launch
                        }
                        val old = docId
                        val newId = res.optString("docId", "")
                        if (old != null && old != newId) {
                            withContext(Dispatchers.IO) { DocBridge.call("doc.close", old) }
                        }
                        docId = newId
                        safUri = null
                        safSize = -1L
                        safFingerprint = null
                        hostPath = ""
                        docName = "未命名"
                        matches = emptyList()
                        matchIdx = -1
                        applyPageJson(res, resetEditor = true)
                        docName = "未命名"
                        message = "已新建空白文档"
                    } finally {
                        busy = false
                    }
                }
            })
            DocButton("打开文件", onClick = {
                if (busy) return@DocButton
                scope.launch {
                    busy = true
                    try {
                        refreshFileList()
                        showFiles = true
                    } finally {
                        busy = false
                    }
                }
            })
            DocButton("SD 卡", onClick = {
                if (busy) return@DocButton
                sdNotice = ""
                sdDir = File(SD_CARD_ROOT)
                showSdBrowser = true
            })
            DocButton("保存", enabled = docId != null && !busy, onClick = {
                if (busy) return@DocButton
                scope.launch {
                    busy = true
                    try {
                        when {
                            docId == null -> {}
                            safUri != null -> saveSaf(false)
                            hostPath.isNotEmpty() -> saveDirect(false)
                            ZhengdaoDirs.storageGranted(context) -> {
                                if (!saveNewDirectDefault()) {
                                    if (message.contains("共享目录不可用")) {
                                        closeAfterSave = false
                                        createLauncher.launch("未命名.txt")
                                    }
                                }
                            }
                            else -> {
                                closeAfterSave = false
                                createLauncher.launch("未命名.txt")
                            }
                        }
                    } finally {
                        busy = false
                    }
                }
            })
            DocButton("另存为", enabled = docId != null && !busy, onClick = {
                if (busy) return@DocButton
                closeAfterSave = false
                createLauncher.launch(if (hostPath.isNotEmpty()) docName else "未命名.txt")
            })
            if (docId != null) {
                DocButton("关闭", enabled = !busy, onClick = {
                    if (busy) return@DocButton
                    scope.launch {
                        if (localDirty || dirtyRust) {
                        showCloseDialog = true
                        return@launch
                    }
                    busy = true
                    try {
                        doCloseDocument()
                    } finally {
                        busy = false
                    }
                    }
                })
            }
        }

        if (!message.isEmpty()) {
            Text(
                text = message,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }

        if (docId == null) {
            DocHome(
                recent = recent,
                onOpenRecent = { r ->
                    if (busy) return@DocHome
                    scope.launch {
                        busy = true
                        try {
                            if (r.safUri.isNotEmpty()) {
                                runCatching { restoreFromSaf(Uri.parse(r.safUri), r.name, r.page, 0) }
                            } else if (r.hostPath.isNotEmpty()) {
                                openHostPath(r.hostPath, r.page, null, "")
                            }
                        } finally {
                            busy = false
                        }
                    }
                },
                onDeleteRecent = { r ->
                    recent = recent.filterNot { it.sameFile(r) }
                    saveRecent(prefs, recent)
                    // 如果删掉的是上次自动恢复的文档，也清掉 last_*，避免下次启动又自动打开它。
                    val lastSaf = prefs.getString("last_saf_uri", "").orEmpty()
                    val lastHost = prefs.getString("last_host", "").orEmpty()
                    val wasLast = if (r.safUri.isNotEmpty()) lastSaf == r.safUri
                        else lastSaf.isEmpty() && lastHost == r.hostPath
                    if (wasLast) {
                        prefs.edit()
                            .remove("last_host")
                            .remove("last_saf_uri")
                            .remove("last_name")
                            .remove("last_page")
                            .remove("last_cursor")
                            .apply()
                    }
                },
                onOpenFiles = {
                    if (busy) return@DocHome
                    scope.launch {
                        busy = true
                        try {
                            refreshFileList()
                            showFiles = true
                        } finally {
                            busy = false
                        }
                    }
                },
                onNew = {
                    if (busy) return@DocHome
                    scope.launch {
                        busy = true
                        try {
                            val res = withContext(Dispatchers.IO) { DocBridge.call("doc.create") }
                            if (res.optBoolean("ok")) {
                                docId = res.optString("docId", "")
                                safUri = null
                                safSize = -1L
                                safFingerprint = null
                                hostPath = ""
                                docName = "未命名"
                                applyPageJson(res, resetEditor = true)
                                docName = "未命名"
                            } else {
                                message = res.optString("error", "新建失败")
                            }
                        } finally {
                            busy = false
                        }
                    }
                },
            )
        } else {
            // 文件名与保存状态
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = docName + if (dirtyRust || localDirty) " *" else "",
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    text = if (dirtyRust || localDirty) "未保存" else "已保存",
                    style = MaterialTheme.typography.labelSmall,
                    color = if (dirtyRust || localDirty) MaterialTheme.colorScheme.error
                    else MaterialTheme.colorScheme.primary,
                )
                if (safUri != null) {
                    Text("外部文件", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }

            // 翻页 / 字号 / 查找工具栏
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                DocButton("上一页", enabled = !busy && pageIndex > 0, onClick = {
                    scope.launch {
                        if (busy) return@launch
                        busy = true
                        try {
                            goToPage(pageIndex - 1)
                        } finally {
                            busy = false
                        }
                    }
                })
                Text(
                    text = "${pageIndex + 1}/$totalPages",
                    style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.padding(horizontal = 2.dp),
                )
                DocButton("下一页", enabled = !busy && pageIndex < totalPages - 1, onClick = {
                    scope.launch {
                        if (busy) return@launch
                        busy = true
                        try {
                            goToPage(pageIndex + 1)
                        } finally {
                            busy = false
                        }
                    }
                })
                Surface(
                    shape = RoundedCornerShape(8.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                ) {
                    BasicTextField(
                        value = pageInput,
                        onValueChange = { v -> pageInput = v.filter { it.isDigit() }.take(6) },
                        singleLine = true,
                        textStyle = TextStyle(
                            color = MaterialTheme.colorScheme.onSurface,
                            fontSize = 13.sp,
                        ),
                        modifier = Modifier
                            .width(52.dp)
                            .padding(horizontal = 8.dp, vertical = 7.dp),
                    )
                }
                DocButton("跳转", enabled = !busy, onClick = {
                    val target = pageInput.toIntOrNull() ?: return@DocButton
                    scope.launch {
                        if (busy) return@launch
                        busy = true
                        try {
                            goToPage(target - 1)
                        } finally {
                            busy = false
                        }
                    }
                })
                DocButton("A-", enabled = fontSp > 10f, onClick = {
                    fontSp = (fontSp - 1f).coerceAtLeast(10f)
                    prefs.edit().putFloat("font_size", fontSp).apply()
                })
                DocButton("A+", enabled = fontSp < 34f, onClick = {
                    fontSp = (fontSp + 1f).coerceAtMost(34f)
                    prefs.edit().putFloat("font_size", fontSp).apply()
                })
                DocButton(if (showFind) "收起查找" else "查找/替换", onClick = { showFind = !showFind })
            }

            if (showFind) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(10.dp))
                        .padding(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        OutlinedTextField(
                            value = query,
                            onValueChange = { query = it },
                            label = { Text("查找") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                        OutlinedTextField(
                            value = replaceWith,
                            onValueChange = { replaceWith = it },
                            label = { Text("替换为") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Row(
                        modifier = Modifier.horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        DocButton(if (ignoreCase) "Aa 忽略大小写:开" else "Aa 忽略大小写:关", onClick = { ignoreCase = !ignoreCase })
                        DocButton("查找", enabled = !busy, onClick = {
                            scope.launch {
                                if (busy) return@launch
                                busy = true
                                try {
                                    performSearch(0, true)
                                } finally {
                                    busy = false
                                }
                            }
                        })
                        DocButton("上一处", enabled = !busy && matches.isNotEmpty(), onClick = {
                            scope.launch {
                                if (busy) return@launch
                                busy = true
                                try {
                                    findNext(-1)
                                } finally {
                                    busy = false
                                }
                            }
                        })
                        DocButton("下一处", enabled = !busy && matches.isNotEmpty(), onClick = {
                            scope.launch {
                                if (busy) return@launch
                                busy = true
                                try {
                                    findNext(1)
                                } finally {
                                    busy = false
                                }
                            }
                        })
                        DocButton("替换", enabled = !busy, onClick = {
                            scope.launch {
                                if (busy) return@launch
                                busy = true
                                try {
                                    replaceOne()
                                } finally {
                                    busy = false
                                }
                            }
                        })
                        DocButton("全部替换", enabled = !busy, onClick = {
                            scope.launch {
                                if (busy) return@launch
                                busy = true
                                try {
                                    replaceAll()
                                } finally {
                                    busy = false
                                }
                            }
                        })
                        if (matches.isNotEmpty()) {
                            Text(
                                text = "命中 ${matches.size} 处" + if (matchIdx >= 0) " · 当前 ${matchIdx + 1}" else "",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            // 当前页编辑器：只把当前页 slice 交给 Compose，全文与分页都在 Rust。
            Surface(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                shape = RoundedCornerShape(12.dp),
                color = MaterialTheme.colorScheme.surface,
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                tonalElevation = 1.dp,
            ) {
                BasicTextField(
                    value = editor,
                    onValueChange = { nv ->
                        editor = nv
                        localDirty = nv.text != baseText
                    },
                    textStyle = TextStyle(
                        color = MaterialTheme.colorScheme.onSurface,
                        fontSize = fontSp.sp,
                        lineHeight = (fontSp * 1.6f).sp,
                        fontFamily = FontFamily.Default,
                    ),
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(editorScroll)
                        .padding(10.dp),
                )
            }

            // 状态栏：页码/总页数、行、字数/字节、UTF-8、保存状态
            Text(
                text = "第 ${pageIndex + 1}/$totalPages 页 · 第 $startLine–$endLine 行 / 共 $totalLines 行 · " +
                    "$totalChars 字 · ${formatBytes(totalBytes)}（$totalBytes B）· UTF-8 · " +
                    (if (dirtyRust || localDirty) "未保存" else "已保存"),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }

    if (showFiles) {
        Dialog(onDismissRequest = { showFiles = false }) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = MaterialTheme.colorScheme.surface,
                tonalElevation = 6.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            "打开文档（.txt / .md）",
                            style = MaterialTheme.typography.titleMedium,
                            modifier = Modifier.weight(1f),
                        )
                        ZdCompactButton(
                            text = "关闭",
                            onClick = { showFiles = false },
                            small = true,
                            height = 30.dp,
                        )
                    }
                    if (storageGranted) {
                        Text(
                            "默认共享目录：${ZhengdaoDirs.PUBLIC_ROOT}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        Text(
                            "未授予所有文件访问权限：仅显示工作区/私有目录；授权后可在 App 内直接浏览 SD 卡。",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (fileLoading) {
                        Text("正在扫描…", style = MaterialTheme.typography.bodySmall)
                    } else if (fileList.isEmpty()) {
                        Text(
                            "没有找到 .txt / .md 文件",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        LazyColumn(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(max = 430.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            items(fileList) { item ->
                                val name = item.optString("name", "文档")
                                val host = item.optString("host", "")
                                val guest = item.optString("guest", "")
                                val size = item.optLong("size", 0L)
                                val mtime = item.optLong("mtimeMs", 0L)
                                val label = item.optString("label", "")
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .background(
                                            MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f),
                                            RoundedCornerShape(8.dp),
                                        )
                                        .clickable {
                                            if (busy) return@clickable
                                            scope.launch {
                                                busy = true
                                                try {
                                                    if (closeIfCleanThenOpen(host, 0, null, "")) {
                                                        message = "已打开：$name"
                                                    }
                                                } finally {
                                                    busy = false
                                                }
                                            }
                                        }
                                        .padding(horizontal = 10.dp, vertical = 8.dp),
                                    verticalArrangement = Arrangement.spacedBy(2.dp),
                                ) {
                                    Text(
                                        name,
                                        style = MaterialTheme.typography.bodyMedium,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        "$label · $guest · ${formatBytes(size)}" +
                                            (if (mtime > 0) " · ${formatTime(mtime)}" else ""),
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (showSdBrowser) {
        Dialog(onDismissRequest = { showSdBrowser = false }) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = MaterialTheme.colorScheme.surface,
                tonalElevation = 6.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            "SD 卡（App 内浏览）",
                            style = MaterialTheme.typography.titleMedium,
                            modifier = Modifier.weight(1f),
                        )
                        ZdCompactButton(
                            text = "关闭",
                            onClick = { showSdBrowser = false },
                            small = true,
                            height = 30.dp,
                        )
                    }
                    if (!storageGranted) {
                        Text(
                            "需要「所有文件访问权限」才能在 App 内浏览 SD 卡；授权后回来即可打开 .txt / .md。",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Button(
                            onClick = { openAllFilesAccessSettings() },
                            modifier = Modifier.fillMaxWidth().height(36.dp),
                            shape = RoundedCornerShape(10.dp),
                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 0.dp),
                        ) { Text("去授权", fontSize = 12.sp) }
                    } else {
                        val sdRoot = File(SD_CARD_ROOT)
                        val relative = runCatching {
                            sdDir.canonicalFile.relativeTo(sdRoot.canonicalFile).path
                        }.getOrNull().orEmpty()
                        val displayPath = if (relative.isEmpty() || relative == ".") {
                            "/sdcard"
                        } else {
                            "/sdcard/" + relative.replace('\\', '/')
                        }
                        Text(
                            displayPath,
                            color = MaterialTheme.colorScheme.primary,
                            style = MaterialTheme.typography.labelMedium,
                            fontFamily = FontFamily.Monospace,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            OutlinedButton(
                                onClick = {
                                    val root = File(SD_CARD_ROOT)
                                    val parent = sdDir.parentFile
                                    if (parent != null && isUnderDir(root, parent)) sdDir = parent
                                },
                                enabled = runCatching {
                                    isUnderDir(sdRoot, sdDir) &&
                                        sdDir.canonicalFile.path != sdRoot.canonicalFile.path
                                }.getOrDefault(false),
                                modifier = Modifier.weight(1f).height(36.dp),
                                shape = RoundedCornerShape(10.dp),
                                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                            ) { Text("上级", fontSize = 12.sp) }
                            OutlinedButton(
                                onClick = { sdDir = File(ZhengdaoDirs.PUBLIC_ROOT) },
                                modifier = Modifier.weight(1.4f).height(36.dp),
                                shape = RoundedCornerShape(10.dp),
                                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                            ) { Text("Download/证道", fontSize = 12.sp) }
                        }
                        if (sdNotice.isNotEmpty()) {
                            Text(
                                sdNotice,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.primary,
                            )
                        }
                        if (sdLoading) {
                            Text("正在读取…", style = MaterialTheme.typography.bodySmall)
                        } else if (sdEntries.isEmpty()) {
                            Text(
                                "这个目录为空或不可读",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        } else {
                            LazyColumn(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(max = 430.dp),
                                verticalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                items(sdEntries) { f ->
                                    val isDir = f.isDirectory
                                    val supported = !isDir && DocBridge.isValidDocName(f.name)
                                    Column(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .background(
                                                MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f),
                                                RoundedCornerShape(8.dp),
                                            )
                                            .clickable {
                                                if (isDir) {
                                                    sdNotice = ""
                                                    sdDir = f
                                                } else if (!DocBridge.isValidDocName(f.name)) {
                                                    sdNotice = "这里只打开 .txt / .md；其他文件可在「文件/服务」打开或导出"
                                                } else if (!busy) {
                                                    scope.launch {
                                                        busy = true
                                                        try {
                                                            if (closeIfCleanThenOpen(
                                                                    f.absolutePath,
                                                                    0,
                                                                    null,
                                                                    "",
                                                                )
                                                            ) {
                                                                showSdBrowser = false
                                                                sdNotice = ""
                                                                message = "已打开：${f.name}"
                                                            } else {
                                                                sdNotice = message.ifEmpty { "打开失败" }
                                                            }
                                                        } finally {
                                                            busy = false
                                                        }
                                                    }
                                                }
                                            }
                                            .padding(horizontal = 10.dp, vertical = 8.dp),
                                        verticalArrangement = Arrangement.spacedBy(2.dp),
                                    ) {
                                        Text(
                                            (if (isDir) "📁 " else "📄 ") + f.name + (if (isDir) "/" else ""),
                                            style = MaterialTheme.typography.bodyMedium,
                                            color = if (!isDir && !supported) {
                                                MaterialTheme.colorScheme.onSurfaceVariant
                                            } else {
                                                MaterialTheme.colorScheme.onSurface
                                            },
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        if (!isDir) {
                                            Text(
                                                (if (supported) "${formatBytes(f.length())} · 可打开"
                                                else "${formatBytes(f.length())} · 仅支持导出"),
                                                style = MaterialTheme.typography.labelSmall,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                        Text(
                            "点目录进入；点 .txt / .md 直接在 App 内阅读和编辑。",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }

    if (showCloseDialog) {
        AlertDialog(
            onDismissRequest = { showCloseDialog = false },
            title = { Text("关闭文档") },
            text = { Text("当前文档还有未保存修改，请选择保存、放弃或取消。放弃会丢弃尚未写入文件的修改。") },
            confirmButton = {
                ZdCompactButton(
                    text = "保存",
                    primary = true,
                    onClick = {
                        if (busy) return@ZdCompactButton
                        showCloseDialog = false
                        scope.launch {
                            busy = true
                            try {
                                val ok = when {
                                    safUri != null -> saveSaf(false)
                                    hostPath.isNotEmpty() -> saveDirect(false)
                                    ZhengdaoDirs.storageGranted(context) -> saveNewDirectDefault()
                                    else -> {
                                        closeAfterSave = true
                                        createLauncher.launch("未命名.txt")
                                        false
                                    }
                                }
                                if (ok && !localDirty && !dirtyRust) {
                                    doCloseDocument()
                                }
                            } finally {
                                busy = false
                            }
                        }
                    },
                )
            },
            dismissButton = {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    ZdCompactButton(
                        text = "放弃",
                        danger = true,
                        onClick = {
                            if (busy) return@ZdCompactButton
                            showCloseDialog = false
                            scope.launch {
                                busy = true
                                try {
                                    doCloseDocument()
                                } finally {
                                    busy = false
                                }
                            }
                        },
                    )
                    ZdCompactButton(text = "取消", onClick = { showCloseDialog = false })
                }
            },
        )
    }

    if (showConflict) {
        AlertDialog(
            onDismissRequest = { showConflict = false },
            title = { Text(if (conflictKind == "stale") "文档版本已变化" else "外部修改冲突") },
            text = { Text(conflictMsg) },
            confirmButton = {
                ZdCompactButton(
                    text = "重新加载",
                    primary = true,
                    onClick = {
                        scope.launch {
                            busy = true
                            try {
                                handleConflictReload()
                            } finally {
                                busy = false
                            }
                        }
                    },
                )
            },
            dismissButton = {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (conflictKind != "stale") {
                        ZdCompactButton(
                            text = "覆盖保存",
                            danger = true,
                            onClick = {
                                scope.launch {
                                    busy = true
                                    try {
                                        handleConflictOverwrite()
                                    } finally {
                                        busy = false
                                    }
                                }
                            },
                        )
                    }
                    ZdCompactButton(text = "取消", onClick = { showConflict = false })
                }
            },
        )
    }
}

@Composable
private fun DocButton(
    text: String,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    OutlinedButton(
        onClick = onClick,
        enabled = enabled,
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 2.dp),
        modifier = Modifier.heightIn(min = 32.dp),
        shape = RoundedCornerShape(10.dp),
    ) {
        Text(text, fontSize = 12.sp, maxLines = 1)
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DocHome(
    recent: List<RecentDoc>,
    onOpenRecent: (RecentDoc) -> Unit,
    onDeleteRecent: (RecentDoc) -> Unit,
    onOpenFiles: () -> Unit,
    onNew: () -> Unit,
) {
    var pendingDelete by remember { mutableStateOf<RecentDoc?>(null) }
    pendingDelete?.let { doomed ->
        AlertDialog(
            onDismissRequest = { pendingDelete = null },
            title = { Text("删除最近打开记录") },
            text = { Text("从最近打开列表中移除「${doomed.name}」？不会删除磁盘上的文件。") },
            confirmButton = {
                ZdCompactButton(
                    text = "删除",
                    primary = true,
                    danger = true,
                    onClick = {
                        onDeleteRecent(doomed)
                        pendingDelete = null
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(text = "取消", onClick = { pendingDelete = null })
            },
        )
    }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Surface(
            shape = RoundedCornerShape(12.dp),
            color = MaterialTheme.colorScheme.surface,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier.padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text("证道文档", style = MaterialTheme.typography.titleMedium)
                Text(
                    "txt / md 分页阅读与编辑：全文和分页由 Rust TextDocument 持有，只把当前页交给界面；" +
                        "翻页/保存/查找替换通过增量接口，支持 20MB 小说级文件（上限 50MB）。",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ZdCompactButton(text = "新建文档", onClick = onNew, primary = true)
                    ZdCompactButton(text = "浏览文件", onClick = onOpenFiles)
                }
                Text(
                    "guest 内可用 `zd doc list/read/search/replace/open/save/status` 读写同一批文档。",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (recent.isNotEmpty()) {
            Text("最近打开", style = MaterialTheme.typography.titleSmall)
            val grouped = recent.groupBy { recentDayLabel(it.openedAt) }
            grouped.forEach { (dayLabel, items) ->
                Text(
                    dayLabel,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary,
                )
                items.forEach { r ->
                    Surface(
                        shape = RoundedCornerShape(8.dp),
                        color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f),
                        modifier = Modifier
                            .fillMaxWidth()
                            .combinedClickable(
                                onClick = { onOpenRecent(r) },
                                onLongClick = { pendingDelete = r },
                            ),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(2.dp),
                            ) {
                                Text(r.name, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(
                                    (if (r.safUri.isNotEmpty()) "外部文件" else r.hostPath) + " · 第 ${r.page + 1} 页" +
                                        if (r.openedAt > 0L) " · " + formatTime(r.openedAt) else "",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            ZdCompactButton(
                                text = "删除",
                                onClick = { pendingDelete = r },
                                danger = true,
                                small = true,
                                height = 28.dp,
                            )
                        }
                    }
                }
            }
        }
        Spacer(Modifier.heightIn(min = 4.dp))
    }
}