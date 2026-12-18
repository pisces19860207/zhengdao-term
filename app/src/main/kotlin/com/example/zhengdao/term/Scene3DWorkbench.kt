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
import androidx.compose.foundation.gestures.detectTapGestures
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
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import org.json.JSONObject

private const val SCENE_W = 480
private const val SCENE_H = 640
/// 预览刷新下限间隔：GPU 回读 + JNI 传递较贵，拖动时约 12 fps 足够看清。
private const val MIN_RENDER_INTERVAL_MS = 80L
/// 单个模型文件导入上限，与 Rust 侧 glTF 预算是同一口径（64 MB）。
private const val MAX_IMPORT_BYTES = 64L * 1024 * 1024
/// 定妆图视角：正面 / 右侧 / 背面 / 左侧，统一俯仰与缩放，四张能互相对齐。
private val TURNAROUND_VIEWS = listOf("front" to 0f, "right" to 90f, "back" to 180f, "left" to 270f)
private const val TURNAROUND_PITCH = 4f
private const val TURNAROUND_ZOOM = 1.02f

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
                notice = "正在导入模型…"
                // 导入四步：拷临时文件（边拷边计数，超限即断）→ 校验像不像 glTF → 原子改名 →
                // 任何一步失败都清掉临时文件，绝不留半截 .glb 在模型库里。
                val outcome = withContext(Dispatchers.IO) {
                    runCatching {
                        val rawName = displayName(context, uri) ?: "model-${System.currentTimeMillis()}.glb"
                        val name = if (rawName.endsWith(".glb", true) || rawName.endsWith(".gltf", true)) {
                            rawName
                        } else {
                            "$rawName.glb"
                        }
                        val dest = uniqueFile(modelDir(), name)
                        val tmp = File(dest.parentFile, ".${dest.name}.part")
                        val bytes = try {
                            context.contentResolver.openInputStream(uri)?.use { input ->
                                tmp.outputStream().use { output ->
                                    copyModelStream(input, output, MAX_IMPORT_BYTES)
                                }
                            } ?: throw IOException("无法读取所选文件")
                        } catch (t: Throwable) {
                            tmp.delete()
                            throw t
                        }
                        try {
                            if (!looksLikeGltf(tmp)) throw IOException("格式初检未过：文件开头既不是 glTF 也不是 JSON（语义校验在加载时由 3D 核心完成）")
                            if (!tmp.renameTo(dest)) throw IOException("落盘失败（临时文件改名未成功）")
                        } catch (t: Throwable) {
                            tmp.delete()
                            throw t
                        }
                        ImportResult(dest, bytes)
                    }
                }
                val saved = outcome.getOrNull()
                if (saved != null) {
                    kind = "model"
                    modelPath = saved.file.absolutePath
                    notice = buildString {
                        append("已导入 ${saved.file.name}（${saved.bytes / 1024} KB，已存到 /root/3d/）")
                        if (saved.file.name.endsWith(".gltf", true)) {
                            append("；注意：.gltf 引用外部 .bin 时不会随选带入，建议改用单文件 .glb")
                        }
                    }
                    scanTick++
                } else {
                    notice = "导入模型失败：${outcome.exceptionOrNull()?.message ?: "未知原因"}"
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
            // 定妆四视图进行中：暂停预览刷新，避免两个任务抢同一场景导致参数漂移。
            if (renderer.isExclusive()) return@collect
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
                }
                .pointerInput(Unit) {
                    // 双击复位：转乱之后有个固定的回位手势，不必退出再进。
                    detectTapGestures(onDoubleTap = {
                        yaw = 18f
                        pitch = 8f
                        zoom = 1.0f
                    })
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
                text = "拖动旋转 · 双指缩放 · 双击复位",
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
                text = "还没有模型文件。点「导入 GLB」选择模型（单文件 .glb 最省事，最大 64 MB），或让终端里的 Agent 把 .glb 放到 /root/3d/ 后点刷新。",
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
                    // 只接受渲染器在锁内拷出的稳定帧；UI 状态里的位图可能正被下一帧改写。
                    val current = renderer.snapshot()
                    if (current == null) {
                        notice = "还没有渲染出画面"
                    } else {
                        scope.launch {
                            val prefix = if (kind == "model") "model" else "human"
                            val name = "$prefix-${SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())}.png"
                            val saved = withContext(Dispatchers.IO) {
                                runCatching {
                                    val dest = uniqueFile(modelDir(), name)
                                    val tmp = File(dest.parentFile, ".${dest.name}.part")
                                    try {
                                        compressPng(current, tmp)
                                        if (!tmp.renameTo(dest)) throw IOException("落盘失败")
                                    } catch (t: Throwable) {
                                        tmp.delete()
                                        throw t
                                    }
                                    dest
                                }
                            }
                            notice = if (saved.isSuccess) {
                                "截图已保存：/root/3d/${saved.getOrThrow().name}"
                            } else {
                                "截图保存失败：${saved.exceptionOrNull()?.message}"
                            }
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
                        notice = "正在生成定妆四视图…"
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
                            // 生成期间锁住预览渲染：否则用户中途改服装/肤色会把场景换掉，
                            // 后面的视角就拍到另一套角色，四视图不再成套。
                            renderer.beginExclusive()
                            try {
                                runCatching {
                                    val staged = mutableListOf<Pair<File, File>>()
                                    val committed = mutableListOf<File>()
                                    try {
                                        for ((label, y) in TURNAROUND_VIEWS) {
                                            val r = renderer.render(RenderRequest(scene, y, TURNAROUND_PITCH, TURNAROUND_ZOOM))
                                            val bmp = r.bitmap ?: error("$label 视角渲染失败：${r.error ?: "没有画面"}")
                                            val dest = uniqueFile(modelDir(), "turnaround-$stamp-$label.png")
                                            val tmp = File(dest.parentFile, ".${dest.name}.part")
                                            compressPng(bmp, tmp)
                                            staged.add(tmp to dest)
                                        }
                                        // 参数存档：以后拿这组数值就能复现同一套定妆图。
                                        val meta = JSONObject().apply {
                                            put("created", stamp)
                                            put("kind", kind)
                                            put("model_path", modelPath)
                                            put("outfit", outfit)
                                            put("skin_argb", SKIN_COLORS[skinIndex])
                                            put("cloth_argb", CLOTH_COLORS[clothIndex])
                                            put("height", heightScale.toDouble())
                                            put("build", buildScale.toDouble())
                                            put("style", style)
                                            put("views", TURNAROUND_VIEWS.joinToString(",") { it.first })
                                            put("yaw_deg", TURNAROUND_VIEWS.joinToString(",") { it.second.toString() })
                                            put("pitch_deg", TURNAROUND_PITCH.toDouble())
                                            put("zoom", TURNAROUND_ZOOM.toDouble())
                                            put("scene_px", "${SCENE_W}x${SCENE_H}")
                                        }
                                        val metaDest = uniqueFile(modelDir(), "turnaround-$stamp.json")
                                        val metaTmp = File(metaDest.parentFile, ".${metaDest.name}.part")
                                        metaTmp.writeText(meta.toString(2))
                                        if (metaTmp.length() <= 0L) throw IOException("参数存档写入为空")
                                        staged.add(metaTmp to metaDest)
                                        // 五份产物全部落成临时文件后再统一改名；
                                        // 任一改名失败就把已改名的正式文件一起删掉，绝不留半套。
                                        for ((tmp, dest) in staged) {
                                            if (!tmp.renameTo(dest)) throw IOException("落盘失败：${dest.name}")
                                            committed.add(dest)
                                        }
                                        committed.map { it.name }
                                    } catch (t: Throwable) {
                                        staged.forEach { (tmp, _) -> tmp.delete() }
                                        committed.forEach { it.delete() }
                                        throw t
                                    }
                                }
                            } finally {
                                renderer.endExclusive()
                            }
                        }
                        val names = saved.getOrNull()
                        notice = if (names != null) {
                            "定妆四视图已保存到 /root/3d/：${names.joinToString("、")}"
                        } else {
                            "定妆四视图保存失败：${saved.exceptionOrNull()?.message ?: "渲染未完成"}"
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
            ) { Text("定妆四视图", fontSize = 12.sp) }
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

/// 把位图压成 PNG 落到指定文件：`Bitmap.compress` 失败只体现在返回值上，
/// 所以这里必须检查 Boolean 与落地字节数，空文件/失败一律抛错，别把坏图当成功。
private fun compressPng(bmp: Bitmap, dest: File) {
    val ok = runCatching { dest.outputStream().use { out -> bmp.compress(Bitmap.CompressFormat.PNG, 100, out) } }
        .getOrDefault(false)
    if (!ok) {
        dest.delete()
        throw IOException("PNG 压缩失败：${dest.name}")
    }
    if (dest.length() <= 0L) {
        dest.delete()
        throw IOException("PNG 落盘为空：${dest.name}")
    }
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

private data class ImportResult(val file: File, val bytes: Long)

/// 边拷边计数：超过上限立刻中断，避免把超大文件整块写进内部存储。
private fun copyModelStream(input: InputStream, output: OutputStream, limit: Long): Long {
    val buf = ByteArray(64 * 1024)
    var total = 0L
    while (true) {
        val n = input.read(buf)
        if (n < 0) break
        total += n
        if (total > limit) throw IOException("文件超过 ${limit / (1024 * 1024)} MB 上限，已中断导入")
        output.write(buf, 0, n)
    }
    if (total == 0L) throw IOException("所选文件为空")
    return total
}

/// 只看开头：GLB 以 "glTF" 起头，.gltf 是 JSON（跳过空白后以 '{' 起头）。
private fun looksLikeGltf(file: File): Boolean {
    val head = ByteArray(16)
    val n = file.inputStream().use { it.read(head) }
    if (n <= 0) return false
    if (n >= 4 && head[0] == 'g'.code.toByte() && head[1] == 'l'.code.toByte() &&
        head[2] == 'T'.code.toByte() && head[3] == 'F'.code.toByte()
    ) {
        return true
    }
    val first = (0 until n).map { head[it].toInt().toChar() }.firstOrNull { !it.isWhitespace() }
    return first == '{'
}

private class Scene3DRenderer(private val width: Int, private val height: Int) {
    private var handle = 0L
    private var lastKey: SceneKey? = null

    // 三块帧缓冲轮流写。给 UI 的仍是写入中的那块（不做每帧 copy，省 1.2MB 分配），
    // 安全性靠窗口差：写回同一块需要 3 × 80ms ≈ 240ms，而 Compose 读取像素只占一帧绘制（≤16ms），
    // 因此正常刷新下不会被踩。若真机压测仍见撕裂，再改成"交付不可变帧快照"而不是继续加缓冲数。
    private val frames = arrayOfNulls<Bitmap>(3)
    private var frameIdx = 0
    private val lock = Any()

    // 定妆四视图独占标记：期间预览渲染循环让路，保证五份产物来自同一套角色参数。
    @Volatile
    private var exclusive = false

    fun beginExclusive() {
        exclusive = true
    }

    fun endExclusive() {
        exclusive = false
    }

    fun isExclusive(): Boolean = exclusive

    fun render(req: RenderRequest): RenderResult = synchronized(lock) {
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
            val bmp = nextFrame()
            bmp.copyPixelsFromBuffer(ByteBuffer.wrap(bytes))
            RenderResult(bmp, null, info)
        } catch (t: Throwable) {
            RenderResult(null, "生成预览位图失败: ${t.message}", info)
        }
    }

    private fun nextFrame(): Bitmap {
        val slot = frameIdx
        frameIdx = (frameIdx + 1) % frames.size
        return frames[slot] ?: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also {
            frames[slot] = it
        }
    }

    /// 导出/存截图用：在渲染锁内拷一份最近写完的帧，拿到的不会是被改写到一半的画面。
    fun snapshot(): Bitmap? = synchronized(lock) {
        val slot = (frameIdx + frames.size - 1) % frames.size
        frames[slot]?.copy(Bitmap.Config.ARGB_8888, false)
    }

    fun close() = synchronized(lock) {
        exclusive = false
        if (handle != 0L) {
            ZdJni.nativeSceneDestroy(handle)
            handle = 0L
            lastKey = null
        }
        frames.fill(null)
    }
}