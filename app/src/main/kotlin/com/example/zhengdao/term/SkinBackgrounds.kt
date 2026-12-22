// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileOutputStream
import java.util.UUID
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * 皮肤终端背景图存储：只保存在 App 私有目录，按皮肤引用的文件名关联，不进入皮肤 JSON。
 *
 * - 选图后压缩成最长边 1600px 的 JPEG，控制体积；
 * - 每次选图生成新文件名，编辑时覆盖/取消不会破坏原图；
 * - 保存/删除/取消后调用 [prune]，清掉没有被任何自定义皮肤引用的图片。
 */
object SkinBackgrounds {

    private const val DIR_NAME = "skin-backgrounds"
    private const val MAX_DIMENSION = 1600
    private const val JPEG_QUALITY = 86
    private val SAFE_NAME = Regex("[A-Za-z0-9][A-Za-z0-9._-]{0,127}")

    private fun dir(context: Context): File =
        File(context.filesDir, DIR_NAME).also { if (!it.exists()) it.mkdirs() }

    private fun isSafeName(name: String): Boolean =
        SAFE_NAME.matches(name) && !name.contains("..")

    /** 按文件名解析私有目录里的图片；名字不合法或文件不存在时返回 null。 */
    fun fileFor(context: Context, name: String?): File? {
        if (name.isNullOrBlank() || !isSafeName(name)) return null
        return File(dir(context), name).takeIf { it.isFile }
    }

    /** 从相册 Uri 读取、纠正 EXIF 方向、压缩并保存为新的私有图片，返回文件名。 */
    fun importFromUri(context: Context, uri: Uri): String? {
        val resolver = context.contentResolver
        // 系统安全图库的授权 Uri 可能只允许读取一次，先一次读进内存再解析。
        val bytes = runCatching {
            resolver.openInputStream(uri)?.use { it.readBytes() }
        }.getOrNull() ?: return null
        if (bytes.isEmpty()) return null

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeStream(ByteArrayInputStream(bytes), null, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null

        var sample = 1
        while (max(bounds.outWidth / sample, bounds.outHeight / sample) > MAX_DIMENSION) {
            sample *= 2
        }
        val options = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        val raw = runCatching {
            BitmapFactory.decodeStream(ByteArrayInputStream(bytes), null, options)
        }.getOrNull() ?: return null

        var bitmap = applyExifOrientation(bytes, raw)
        bitmap = scaleDown(bitmap)

        val folder = dir(context)
        val name = newName("jpg")
        val temp = File(folder, "$name.tmp")
        val target = File(folder, name)
        var written = false
        try {
            FileOutputStream(temp).use { out ->
                written = bitmap.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, out)
            }
        } catch (_: Exception) {
            written = false
        } finally {
            bitmap.recycle()
        }
        if (!written) {
            temp.delete()
            return null
        }
        if (!temp.renameTo(target)) {
            temp.delete()
            return null
        }
        return name
    }

    /** 复制一份背景图用于复制皮肤；返回新文件名，源皮肤没有图时返回 null。 */
    fun copyToNew(context: Context, sourceName: String?): String? {
        val source = fileFor(context, sourceName) ?: return null
        val extension = source.extension.takeIf { it.isNotBlank() } ?: "jpg"
        val name = newName(extension)
        val target = File(dir(context), name)
        return runCatching {
            source.copyTo(target, overwrite = false)
            name
        }.getOrNull()
    }

    /** 删除私有目录里没有被任何已保存皮肤引用的图片（含中断留下的临时文件）。 */
    fun prune(context: Context, referenced: Collection<String?>) {
        val keep = referenced.filterNotNull().filter(::isSafeName).toSet()
        dir(context).listFiles()?.forEach { file ->
            if (file.isFile && file.name !in keep) file.delete()
        }
    }

    private fun newName(extension: String): String {
        val token = UUID.randomUUID().toString().replace("-", "").take(8)
        return "bg_${System.currentTimeMillis().toString(36)}_$token.$extension"
    }

    private fun scaleDown(source: Bitmap): Bitmap {
        val longest = max(source.width, source.height)
        if (longest <= MAX_DIMENSION) return source
        val ratio = MAX_DIMENSION.toFloat() / longest
        val width = (source.width * ratio).roundToInt().coerceAtLeast(1)
        val height = (source.height * ratio).roundToInt().coerceAtLeast(1)
        val scaled = Bitmap.createScaledBitmap(source, width, height, true)
        if (scaled !== source) source.recycle()
        return scaled
    }

    private fun applyExifOrientation(bytes: ByteArray, source: Bitmap): Bitmap {
        val orientation = runCatching {
            ExifInterface(ByteArrayInputStream(bytes)).getAttributeInt(
                ExifInterface.TAG_ORIENTATION,
                ExifInterface.ORIENTATION_NORMAL,
            )
        }.getOrNull() ?: ExifInterface.ORIENTATION_NORMAL

        val matrix = Matrix()
        when (orientation) {
            ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
            ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
            ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
            ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
            ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
            ExifInterface.ORIENTATION_TRANSPOSE -> {
                matrix.postRotate(90f)
                matrix.postScale(-1f, 1f)
            }
            ExifInterface.ORIENTATION_TRANSVERSE -> {
                matrix.postRotate(270f)
                matrix.postScale(-1f, 1f)
            }
            else -> return source
        }
        return runCatching {
            val rotated = Bitmap.createBitmap(source, 0, 0, source.width, source.height, matrix, true)
            if (rotated !== source) source.recycle()
            rotated
        }.getOrDefault(source)
    }
}