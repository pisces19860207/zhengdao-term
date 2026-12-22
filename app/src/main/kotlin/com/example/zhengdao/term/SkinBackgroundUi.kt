// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import com.example.zhengdao.terminal.TerminalBackgroundSpec
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.max

private object SkinImageCache {
    private val cache = object : LruCache<String, Bitmap>(24 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }

    fun get(name: String, bucket: Int): Bitmap? = cache.get("$name@$bucket")

    fun put(name: String, bucket: Int, bitmap: Bitmap) {
        cache.put("$name@$bucket", bitmap)
    }
}

private fun decodeSkinBitmap(path: String, maxDimensionPx: Int): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(path, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    var sample = 1
    while (max(bounds.outWidth / sample, bounds.outHeight / sample) > maxDimensionPx) {
        sample *= 2
    }
    val options = BitmapFactory.Options().apply {
        inSampleSize = sample
        inPreferredConfig = Bitmap.Config.ARGB_8888
    }
    return runCatching { BitmapFactory.decodeFile(path, options) }.getOrNull()
}

@Composable
internal fun rememberSkinImage(imageName: String?, maxDimensionPx: Int): ImageBitmap? {
    val context = LocalContext.current
    val bucket = when {
        maxDimensionPx > 720 -> 1600
        maxDimensionPx > 320 -> 720
        else -> 320
    }
    val state = produceState<ImageBitmap?>(
        initialValue = imageName?.let { SkinImageCache.get(it, bucket)?.asImageBitmap() },
        key1 = imageName,
        key2 = bucket,
    ) {
        if (imageName.isNullOrBlank()) {
            value = null
            return@produceState
        }
        val cached = SkinImageCache.get(imageName, bucket)
        if (cached != null) {
            value = cached.asImageBitmap()
            return@produceState
        }
        value = null
        val loaded = withContext(Dispatchers.IO) {
            val file = SkinBackgrounds.fileFor(context, imageName) ?: return@withContext null
            decodeSkinBitmap(file.absolutePath, bucket)
        }
        if (loaded != null) {
            SkinImageCache.put(imageName, bucket, loaded)
            value = loaded.asImageBitmap()
        }
    }
    return state.value
}

/**
 * 终端背景图表面：底色 → 照片（裁切铺满）→ 底色遮罩 → 内容。
 * 没图或解码失败时退回纯底色，不影响壳页与终端正常使用。
 */
@Composable
internal fun TerminalBackgroundSurface(
    imageName: String?,
    scrim: Float,
    backgroundColor: Color,
    modifier: Modifier = Modifier,
    maxDimensionPx: Int = 1600,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(modifier = modifier.background(backgroundColor)) {
        if (!imageName.isNullOrBlank()) {
            val bitmap = rememberSkinImage(imageName, maxDimensionPx)
            if (bitmap != null) {
                Image(
                    bitmap = bitmap,
                    contentDescription = null,
                    modifier = Modifier.matchParentSize(),
                    contentScale = ContentScale.Crop,
                )
                val alpha = scrim.coerceIn(0f, TerminalBackgroundSpec.MAX_SCRIM)
                if (alpha > 0f) {
                    Box(
                        modifier = Modifier
                            .matchParentSize()
                            .background(backgroundColor.copy(alpha = alpha)),
                    )
                }
            }
        }
        content()
    }
}