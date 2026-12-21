// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import android.content.Context
import android.os.Process
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.rust.CoreNative
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * T14 文档页签的 Kotlin 薄桥。
 *
 * 真正的文档状态、分页、查找替换、原子保存、guest `zd` 的 UDS 服务都在 Rust `docbridge`；
 * 这里只负责：
 * - App 启动时把宿主目录/UID 交给 Rust 启动 `filesDir/home/.zhengdao/zd.sock`；
 * - 把 `CoreNative.opResult("doc.*")` 的内层 JSON 解析成 [JSONObject]；
 * - 给文档页签提供可浏览的 `.txt` / `.md` 根目录列表；SAF 流式拷贝由 UI 层做。
 */
object DocBridge {
    private const val TAG = "DocBridge"

    @Volatile
    var started: Boolean = false
        private set

    @Volatile
    var lastError: String? = null
        private set

    /** 进程启动时调用一次；失败只记 RunLog，不阻断终端/工作台。 */
    fun start(context: Context): Boolean {
        if (started) return true
        val home = File(context.filesDir, "home").apply { runCatching { mkdirs() } }
        val rootfs = File(context.filesDir, "rootfs")
        val workspace = ZhengdaoDirs.hostDir(context)
        val store = ZhengdaoDirs.root(context)
        val cfg = JSONObject()
            .put("uid", Process.myUid().toLong())
            .put("rootfs", rootfs.absolutePath)
            .put("home", home.absolutePath)
            .put("workspace", workspace.absolutePath)
            .put("store", store.absolutePath)
            .put("shared", ZhengdaoDirs.storageGranted(context))
        val r = CoreNative.opResult("doc.bridge_start", cfg.toString())
        started = r.ok
        lastError = r.error
        if (!r.ok) {
            runCatching { RunLog.log("$TAG: 文档桥启动失败：${r.error ?: "未知错误"}") }
        }
        return r.ok
    }

    /** 调 Rust `doc.*`，返回内层 JSON；任何 JNI/解析失败都折叠成 `{ok:false,error}`。 */
    fun call(op: String, a: String? = null, b: String? = null): JSONObject {
        val r = CoreNative.opResult(op, a, b)
        if (!r.ok) {
            return JSONObject().put("ok", false).put("error", r.error ?: "Rust 调用失败")
        }
        return runCatching { JSONObject(r.value) }.getOrElse {
            JSONObject().put("ok", false).put("error", "Rust 文档接口返回了非法 JSON")
        }
    }

    /** 文档页签文件列表的默认根目录（只返回存在/可创建的目录）。 */
    fun listRootsJson(context: Context): String {
        val arr = JSONArray()
        fun add(host: File, label: String, guest: String) {
            if (!host.isAbsolute) return
            runCatching { host.mkdirs() }
            if (host.isDirectory) {
                arr.put(
                    JSONObject()
                        .put("host", host.absolutePath)
                        .put("label", label)
                        .put("guest", guest),
                )
            }
        }
        // 共享 Download/证道：只有拿到所有文件访问权限才可列；否则不放进根目录。
        if (ZhengdaoDirs.storageGranted(context)) {
            add(File(ZhengdaoDirs.PUBLIC_ROOT), "共享 Download/证道", "/sdcard/Download/证道")
        }
        add(ZhengdaoDirs.hostDir(context), "工作区", "/workspace")
        add(
            File(context.filesDir, "home/.zhengdao"),
            "私有 .zhengdao",
            "/root/.zhengdao",
        )
        return JSONObject().put("roots", arr).toString()
    }

    /** SAF 流式落盘的私有暂存目录（只存临时副本，真正的文档模型在 Rust）。 */
    fun stagingDir(context: Context): File =
        File(context.cacheDir, "zd-doc").apply { runCatching { mkdirs() } }

    fun stagingFile(context: Context, displayName: String): File {
        val safe = sanitizeDocName(displayName)
        return File(stagingDir(context), safe)
    }

    fun sanitizeDocName(raw: String): String {
        val base = raw.substringAfterLast('/').substringAfterLast('\\').trim()
        val cleaned = buildString {
            for (c in base) {
                if (c == '\u0000' || c == '/' || c == '\\' || c < ' ') continue
                append(c)
            }
        }.ifEmpty { "文档.txt" }
        val lower = cleaned.lowercase()
        return if (lower.endsWith(".txt") || lower.endsWith(".md")) cleaned else "$cleaned.txt"
    }

    fun isValidDocName(name: String): Boolean {
        val lower = name.lowercase()
        return lower.endsWith(".txt") || lower.endsWith(".md")
    }
}