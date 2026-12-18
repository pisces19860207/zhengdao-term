// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.zhengdao.zdjni.ZdJni
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteBuffer
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import org.json.JSONObject

private const val SCENE_W = 480
private const val SCENE_H = 640
/// 预览刷新下限间隔：GPU 回读 + JNI 传递较贵，拖动时约 12 fps 足够看清。
private const val MIN_RENDER_INTERVAL_MS = 80L

private val SKIN_COLORS = intArrayOf(
    0xFFF1C7A8.toInt(),
    0xFFE6B08A.toInt(),
    0xFFC68B62.toInt(),
    0xFF8D5A3B.toInt(),
)

private val CLOTH_COLORS = intArrayOf(
    0xFF3B82F6.toInt(),
    0xFFEF4444.toInt(),
    0xFF22C55E.toInt(),
    0xFFF59E0B.toInt(),
    0xFF111827.toInt(),
    0xFFF5F5F5.toInt(),
)

private val OUTFITS = listOf("运动装", "夹克长裤", "卫衣休闲", "素体")

private data class SceneKey(
    val kind: String,
    val modelPath: String,
    val outfit: Int,
    val skin: Int,
    val cloth: Int,
    val height: Float,
    val build: Float,
    // 0 = 经典低模；1 = 写实高模（Loop 2 次 + 高密度皮肤细节 + hair cards + PBR/SSS/眼睛/ACES/FXAA）；2 = 写实 LOD（Loop 1 次，低端机用）。
    val style: Int,
)

private data class RenderResult(
    val bitmap: Bitmap?,
    val error: String?,
    val info: String?,
)

private data class RenderRequest(
    val scene: SceneKey,
    val yaw: Float,
    val pitch: Float,
    val zoom: Float,
)

/**
 * 3D 工作台：Rust `wgpu` 离屏渲染（第一方数学 + 第一方极简 GLB 解析）+ Compose 交互。
 * - 内置程序化 3D 人体：4 套服装、6 种衣色、4 种肤色、身高/体型调节；
 * - GLB/glTF 模型查看：可从 `/root/3d/`（终端 Agent 可直接写入）或 SAF 导入；
 * - 真机不需要 Vulkan 之外的能力；渲染失败时给出明确提示，不崩溃。
 */
@Composable
internal fun Scene3DWorkbench() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val renderer = remember { Scene3DRenderer(SCENE_W, SCENE_H) }
    DisposableEffect(Unit) {
        onDispose { renderer.close() }
    }

    var kind by remember { mutableStateOf("human") }
    var outfit by remember { mutableIntStateOf(2) }
    var skinIndex by remember { mutableIntStateOf(0) }
    var clothIndex by remember { mutableIntStateOf(0) }
    var heightScale by remember { mutableStateOf(1.0f) }
    var buildScale by remember { mutableStateOf(1.0f) }
    var style by remember { mutableIntStateOf(1) }
    var modelPath by remember { mutableStateOf("") }
    var yaw by remember { mutableStateOf(18f) }
    var pitch by remember { mutableStateOf(8f) }
    var zoom by remember { mutableStateOf(1.0f) }
    var bitmap by remember { mutableStateOf<Bitmap?>(null) }
    // 预览用 ImageBitmap：底层 Bitmap 复用同一块内存，每帧换成新的 ImageBitmap 包装以触发重绘，
    // 避免拖动旋转时每帧新分配 480×640×4 ≈ 1.2MB 的位图。
    var preview by remember { mutableStateOf<ImageBitmap?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var notice by remember { mutableStateOf<String?>(null) }
    var renderInfo by remember { mutableStateOf<String?>(null) }
    var files by remember { mutableStateOf<List<File>>(emptyList()) }
    var scanTick by remember { mutableIntStateOf(0) }

    fun modelDir(): File = File(context.filesDir, "home/3d").apply { mkdirs() }

    LaunchedEffect(scanTick) {
        files = withContext(Dispatchers.IO) {
            modelDir().listFiles { f ->
                f.isFile && (f.name.endsWith(".glb", true) || f.name.endsWith(".gltf", true))
            }?.sortedByDescending { it.lastModified() } ?: emptyList()
        }
    }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            scope.launch {
                val saved = withContext(Dispatchers.IO) {
                    runCatching {
                        val rawName = displayName(context, uri) ?: "model-${System.currentTimeMillis()}.glb"
                        val name = if (rawName.endsWith(".glb", true) || rawName.endsWith(".gltf", true)) {
                            rawName
                        } else {
                            "$rawName.glb"
                        }
                        val dest = uniqueFile(modelDir(), name)
                        context.contentResolver.openInputStream(uri)?.use { input ->
                            dest.outputStream().use { output -> input.copyTo(output) }
                        } ?: error("无法读取所选文件")
                        dest
                    }.getOrNull()
                }
                if (saved != null) {
                    kind = "model"
                    modelPath = saved.absolutePath
                    notice = "已导入 ${saved.name}（已存到 /root/3d/）"
                    scanTick++
                } else {
                    notice = "导入模型失败"
                }
            }
        }
    }

    LaunchedEffect(Unit) {
        var lastRenderAt = 0L
        snapshotFlow {
            RenderRequest(
                scene = SceneKey(
                    kind = kind,
                    modelPath = modelPath,
                    outfit = outfit,
                    skin = SKIN_COLORS[skinIndex],
                    cloth = CLOTH_COLORS[clothIndex],
                    height = heightScale,
                    build = buildScale,
                    style = style,
                ),
                yaw = yaw,
                pitch = pitch,
                zoom = zoom,
            )
        }.conflate().collect { req ->
            // 拖动时限制到约 12 fps：GPU 回读 + JNI 传输不便宜，中间帧交给 conflate 丢弃。
            val since = System.currentTimeMillis() - lastRenderAt
            if (since in 0 until MIN_RENDER_INTERVAL_MS) delay(MIN_RENDER_INTERVAL_MS - since)
            val result = withContext(Dispatchers.Default) { renderer.render(req) }
            lastRenderAt = System.currentTimeMillis()
            result.bitmap?.let { bmp ->
                bitmap = bmp
                preview = bmp.asImageBitmap()
                error = null
            }
            result.error?.let { error = it }
            renderInfo = result.info
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "3D 工作台",
                color = MaterialTheme.colorScheme.onBackground,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = {
                kind = "human"
                modelPath = ""
                error = null
                notice = null
            }) { Text("人体模式", fontSize = 13.sp) }
            TextButton(onClick = {
                picker.launch(arrayOf("model/gltf-binary", "model/gltf+json", "*/*"))
            }) { Text("导入 GLB", fontSize = 13.sp) }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(410.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(Color(0xFF070A12))
                .pointerInput(Unit) {
                    detectTransformGestures { _, pan, zoomChange, _ ->
                        yaw += pan.x * 0.35f
                        pitch = (pitch - pan.y * 0.25f).coerceIn(-40f, 60f)
                        zoom = (zoom * zoomChange).coerceIn(0.55f, 2.4f)
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            val shown = preview
            if (shown != null) {
                Image(
                    bitmap = shown,
                    contentDescription = "3D 预览",
                    modifier = Modifier.fillMaxSize(),
                    contentScale = ContentScale.Fit,
                )
            } else {
                Text(
                    text = error ?: "正在初始化 3D 渲染…",
                    color = if (error != null) Color(0xFFFF8A80) else MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 12.sp,
                    modifier = Modifier.padding(16.dp),
                )
            }
            if (error != null && shown != null) {
                Text(
                    text = error ?: "",
                    color = Color(0xFFFF8A80),
                    fontSize = 11.sp,
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(8.dp)
                        .background(Color(0xAA1A1A22), RoundedCornerShape(6.dp))
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                )
            }
            Text(
                text = "拖动旋转 · 双指缩放",
                color = Color(0x88FFFFFF),
                fontSize = 10.sp,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = 6.dp),
            )
        }

        if (kind == "model") {
            Text(
                text = "当前模型：${File(modelPath).name.ifBlank { modelPath.ifBlank { "未选择" } }}",
                color = MaterialTheme.colorScheme.primary,
                fontSize = 12.sp,
                modifier = Modifier.padding(top = 8.dp),
            )
        }

        if (kind == "human") {
            formatRenderInfo(renderInfo)?.let {
                Text(
                    text = it,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 10.sp,
                    modifier = Modifier.padding(top = 6.dp),
                )
            }
            SectionLabel("渲染（可切换对比 / 低端机 LOD）")
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                listOf(1 to "写实高模", 2 to "写实 LOD", 0 to "经典低模").forEach { (idx, label) ->
                    val selected = style == idx
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(6.dp))
                            .background(
                                if (selected) MaterialTheme.colorScheme.primaryContainer
                                else MaterialTheme.colorScheme.surfaceVariant
                            )
                            .clickable { style = idx }
                            .padding(vertical = 7.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = label,
                            color = if (selected) MaterialTheme.colorScheme.primary
                            else MaterialTheme.colorScheme.onSurfaceVariant,
                            fontSize = 12.sp,
                        )
                    }
                }
            }
            SectionLabel("服装")
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                OUTFITS.forEachIndexed { idx, label ->
                    val selected = outfit == idx
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(6.dp))
                            .background(
                                if (selected) MaterialTheme.colorScheme.primaryContainer
                                else MaterialTheme.colorScheme.surfaceVariant
                            )
                            .clickable { outfit = idx }
                            .padding(vertical = 7.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = label,
                            color = if (selected) MaterialTheme.colorScheme.primary
                            else MaterialTheme.colorScheme.onSurfaceVariant,
                            fontSize = 12.sp,
                        )
                    }
                }
            }

            SectionLabel("肤色")
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SKIN_COLORS.forEachIndexed { idx, argb ->
                    Swatch(argb, selected = skinIndex == idx, onClick = { skinIndex = idx })
                }
            }

            SectionLabel("衣色")
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                CLOTH_COLORS.forEachIndexed { idx, argb ->
                    Swatch(argb, selected = clothIndex == idx, onClick = { clothIndex = idx })
                }
            }

            SectionLabel("体型")
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                OutlinedButton(onClick = { heightScale = (heightScale - 0.05f).coerceAtLeast(0.8f) }) {
                    Text("身高 -", fontSize = 12.sp)
                }
                Text(
                    text = String.format(Locale.US, "%.2fx", heightScale),
                    color = MaterialTheme.colorScheme.onSurface,
                    fontSize = 12.sp,
                    modifier = Modifier.weight(1f),
                )
                OutlinedButton(onClick = { heightScale = (heightScale + 0.05f).coerceAtMost(1.25f) }) {
                    Text("身高 +", fontSize = 12.sp)
                }
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                OutlinedButton(onClick = { buildScale = (buildScale - 0.05f).coerceAtLeast(0.75f) }) {
                    Text("体型 -", fontSize = 12.sp)
                }
                Text(
                    text = String.format(Locale.US, "%.2fx", buildScale),
                    color = MaterialTheme.colorScheme.onSurface,
                    fontSize = 12.sp,
                    modifier = Modifier.weight(1f),
                )
                OutlinedButton(onClick = { buildScale = (buildScale + 0.05f).coerceAtMost(1.35f) }) {
                    Text("体型 +", fontSize = 12.sp)
                }
            }
        } else {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(
                    onClick = {
                        yaw = 18f
                        pitch = 8f
                        zoom = 1.0f
                    },
                    modifier = Modifier.weight(1f),
                ) { Text("重置视角", fontSize = 12.sp) }
                OutlinedButton(
                    onClick = {
                        kind = "human"
                        modelPath = ""
                        error = null
                        notice = null
                    },
                    modifier = Modifier.weight(1f),
                ) { Text("返回人体", fontSize = 12.sp) }
            }
        }

        SectionLabel("模型库（/root/3d，终端 Agent 可直接写入 .glb）")
        if (files.isEmpty()) {
            Text(
                text = "还没有模型文件。点「导入 GLB」选择模型，或让终端里的 Agent 把 .glb 放到 /root/3d/ 后点刷新。",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 11.sp,
            )
        }
        files.take(8).forEach { file ->
            val selected = kind == "model" && modelPath == file.absolutePath
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 3.dp)
                    .clip(RoundedCornerShape(6.dp))
                    .background(
                        if (selected) MaterialTheme.colorScheme.primaryContainer
                        else MaterialTheme.colorScheme.surfaceVariant
                    )
                    .clickable {
                        kind = "model"
                        modelPath = file.absolutePath
                        error = null
                        notice = null
                    }
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = file.name,
                    color = MaterialTheme.colorScheme.onSurface,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    text = "${file.length() / 1024} KB",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 10.sp,
                )
            }
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(onClick = { scanTick++ }, modifier = Modifier.weight(1f)) {
                Text("刷新模型库", fontSize = 12.sp)
            }
            OutlinedButton(
                onClick = {
                    val current = bitmap
                    if (current == null) {
                        notice = "还没有渲染出画面"
                    } else {
                        scope.launch {
                            val prefix = if (kind == "model") "model" else "human"
                            val name = "$prefix-${SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())}.png"
                            val saved = withContext(Dispatchers.IO) {
                                runCatching {
                                    val dest = uniqueFile(modelDir(), name)
                                    dest.outputStream().use { out -> current.compress(Bitmap.CompressFormat.PNG, 100, out) }
                                    dest
                                }.getOrNull()
                            }
                            notice = if (saved != null) "截图已保存：/root/3d/${saved.name}" else "截图保存失败"
                        }
                    }
                },
                modifier = Modifier.weight(1f),
            ) { Text("保存截图", fontSize = 12.sp) }
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = {
                    scope.launch {
                        notice = "正在生成定妆三视图…"
                        val scene = SceneKey(
                            kind = kind,
                            modelPath = modelPath,
                            outfit = outfit,
                            skin = SKIN_COLORS[skinIndex],
                            cloth = CLOTH_COLORS[clothIndex],
                            height = heightScale,
                            build = buildScale,
                            style = style,
                        )
                        val stamp = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())
                        val saved = withContext(Dispatchers.Default) {
                            runCatching {
                                val out = mutableListOf<String>()
                                for ((label, y) in listOf("front" to 0f, "side" to 90f, "back" to 180f)) {
                                    val r = renderer.render(RenderRequest(scene, y, 4f, 1.02f))
                                    val bmp = r.bitmap ?: return@runCatching out
                                    val dest = uniqueFile(modelDir(), "turnaround-$stamp-$label.png")
                                    dest.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
                                    out.add(dest.name)
                                }
                                out
                            }.getOrDefault(emptyList())
                        }
                        notice = if (saved.size == 3) {
                            "定妆三视图已保存到 /root/3d/：${saved.joinToString("、")}"
                        } else {
                            "定妆三视图保存失败"
                        }
                        // 三视图渲染会覆盖复用的帧缓冲，这里按用户当前视角补一帧回来。
                        val restore = withContext(Dispatchers.Default) {
                            renderer.render(RenderRequest(scene, yaw, pitch, zoom))
                        }
                        restore.bitmap?.let {
                            bitmap = it
                            preview = it.asImageBitmap()
                        }
                        scanTick++
                    }
                },
                modifier = Modifier.weight(1f),
            ) { Text("定妆三视图", fontSize = 12.sp) }
        }

        notice?.let {
            Text(
                text = it,
                color = MaterialTheme.colorScheme.primary,
                fontSize = 11.sp,
                modifier = Modifier.padding(top = 6.dp),
            )
        }
        Text(
            text = "3D 核心：Rust wgpu + 第一方数学与 GLB 解析；写实模式自研 Loop 细分、XPBD 布料、Cook-Torrance PBR + 程序化 IBL + 阴影、双叶高光与皮肤 SSS、毛孔/血色噪声法线、角膜反光与虹膜层次、hair cards、ACES 色调映射与 FXAA（无外部模型/贴图）。高模 / LOD 可切换；Agent 可用脚本生成 GLB 放进 /root/3d/，这里刷新即可加载。",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 10.sp,
            modifier = Modifier.padding(top = 8.dp, bottom = 24.dp),
        )
    }
}

@Composable
private fun SectionLabel(text: String) {
    Text(
        text = text,
        color = MaterialTheme.colorScheme.primary,
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = Modifier.padding(top = 12.dp, bottom = 6.dp),
    )
}

@Composable
private fun Swatch(argb: Int, selected: Boolean, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .size(34.dp)
            .clip(CircleShape)
            .background(Color(argb))
            .border(
                width = if (selected) 2.dp else 1.dp,
                color = if (selected) MaterialTheme.colorScheme.primary else Color(0x44FFFFFF),
                shape = CircleShape,
            )
            .clickable(onClick = onClick),
    )
}

private fun displayName(context: Context, uri: Uri): String? {
    return runCatching {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        }
    }.getOrNull()?.takeIf { it.isNotBlank() }
}

private fun uniqueFile(dir: File, name: String): File {
    var candidate = File(dir, name)
    if (!candidate.exists()) return candidate
    val dot = name.lastIndexOf('.')
    val stem = if (dot > 0) name.substring(0, dot) else name
    val ext = if (dot > 0) name.substring(dot) else ""
    var i = 1
    while (candidate.exists()) {
        candidate = File(dir, "$stem-$i$ext")
        i++
    }
    return candidate
}

private fun formatRenderInfo(json: String?): String? {
    if (json.isNullOrBlank()) return null
    return runCatching {
        val o = JSONObject(json)
        if (!o.optBoolean("ok", false)) return null
        String.format(
            Locale.US,
            "顶点 %d · 三角面 %d · 构建 %.1f ms · 渲染 %.1f ms",
            o.optInt("vertices"), o.optInt("triangles"),
            o.optDouble("build_ms", 0.0), o.optDouble("render_ms", 0.0),
        )
    }.getOrNull()
}

private class Scene3DRenderer(private val width: Int, private val height: Int) {
    private var handle = 0L
    private var lastKey: SceneKey? = null

    private var frameBmp: Bitmap? = null

    @Synchronized
    fun render(req: RenderRequest): RenderResult {
        if (!ZdJni.available) return RenderResult(null, "3D 渲染组件未加载（libzd_jni.so 不可用）", null)
        val s = req.scene
        if (handle == 0L) {
            handle = ZdJni.nativeSceneCreate(
                width, height, s.kind, s.modelPath, s.outfit, s.skin, s.cloth,
                s.height, s.build, s.style,
            )
            if (handle == 0L) {
                return RenderResult(
                    null,
                    ZdJni.nativeSceneLastError()?.takeIf { it.isNotBlank() } ?: "3D 初始化失败",
                    null,
                )
            }
            lastKey = s
        } else if (lastKey != s) {
            val ok = ZdJni.nativeSceneUpdate(
                handle, s.kind, s.modelPath, s.outfit, s.skin, s.cloth,
                s.height, s.build, s.style,
            )
            if (ok != 1) {
                return RenderResult(
                    null,
                    ZdJni.nativeSceneLastError()?.takeIf { it.isNotBlank() } ?: "场景更新失败",
                    null,
                )
            }
            lastKey = s
        }
        val bytes = ZdJni.nativeSceneRender(handle, req.yaw, req.pitch, req.zoom)
            ?: return RenderResult(
                null,
                ZdJni.nativeSceneLastError()?.takeIf { it.isNotBlank() } ?: "3D 渲染失败",
                null,
            )
        if (bytes.size != width * height * 4) {
            return RenderResult(null, "渲染帧大小异常（${bytes.size}）", null)
        }
        val info = ZdJni.nativeSceneInfo(handle)
        return try {
            // 复用同一块 Bitmap 内存，避免拖动时反复分配 1.2MB 位图。
            val bmp = frameBmp ?: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also { frameBmp = it }
            bmp.copyPixelsFromBuffer(ByteBuffer.wrap(bytes))
            RenderResult(bmp, null, info)
        } catch (t: Throwable) {
            RenderResult(null, "生成预览位图失败: ${t.message}", info)
        }
    }

    @Synchronized
    fun close() {
        if (handle != 0L) {
            ZdJni.nativeSceneDestroy(handle)
            handle = 0L
            lastKey = null
        }
    }
}