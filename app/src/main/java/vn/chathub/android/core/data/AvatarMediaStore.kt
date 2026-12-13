package vn.chathub.android.core.data

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import java.io.File
import java.io.FileOutputStream
import kotlin.math.max
import kotlin.math.roundToInt

class AvatarMediaStore(private val context: Context) {

    private val avatarsDir: File
        get() = File(context.filesDir, "avatars").apply { if (!exists()) mkdirs() }

    private val mediaDir: File
        get() = File(context.filesDir, "media").apply { if (!exists()) mkdirs() }

    fun saveAvatarFromIcon(threadKey: String, icon: Icon?): String? {
        if (icon == null) return null
        return runCatching {
            val drawable = icon.loadDrawable(context) ?: return null
            val rawBitmap = if (drawable is BitmapDrawable && drawable.bitmap != null) {
                drawable.bitmap
            } else {
                val w = drawable.intrinsicWidth.takeIf { it > 0 } ?: 96
                val h = drawable.intrinsicHeight.takeIf { it > 0 } ?: 96
                Bitmap.createBitmap(w.coerceAtMost(256), h.coerceAtMost(256), Bitmap.Config.ARGB_8888).also { bmp ->
                    val canvas = Canvas(bmp)
                    drawable.setBounds(0, 0, canvas.width, canvas.height)
                    drawable.draw(canvas)
                }
            }
            val scaled = scaleDown(rawBitmap, maxDim = 128)
            val fileName = "${TextNormalizer.sha256Hex(threadKey).take(24)}.webp"
            val target = File(avatarsDir, fileName)
            writeWebp(scaled, target, quality = 82)
            if (scaled !== rawBitmap) scaled.recycle()
            target.absolutePath
        }.getOrNull()
    }

    fun saveImagePreviewFromUri(dedupKey: String, rawUri: String?, mimeType: String?): String? {
        if (rawUri.isNullOrBlank()) return null
        val mime = mimeType?.lowercase().orEmpty()
        if (!mime.startsWith("image/")) return null
        val uri = runCatching { Uri.parse(rawUri) }.getOrNull() ?: return null
        if (uri.scheme != "content") return null

        return runCatching {
            val bytes = context.contentResolver.openInputStream(uri)?.use { input ->
                val buffer = ByteArray(1024 * 16)
                val out = java.io.ByteArrayOutputStream()
                var total = 0
                val maxBytes = 4 * 1024 * 1024 // 4MB safety cap
                while (true) {
                    val read = input.read(buffer)
                    if (read <= 0) break
                    total += read
                    if (total > maxBytes) return null
                    out.write(buffer, 0, read)
                }
                out.toByteArray()
            } ?: return null

            val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return null
            val scaled = scaleDown(decoded, maxDim = 960)
            val target = File(mediaDir, "${dedupKey.take(28)}.webp")
            writeWebp(scaled, target, quality = 80)
            if (scaled !== decoded) scaled.recycle()
            decoded.recycle()
            target.absolutePath
        }.getOrNull()
    }

    fun pruneOrphanFiles(validAvatarPaths: Set<String>, validMediaPaths: Set<String>): Int {
        var removed = 0
        avatarsDir.listFiles()?.forEach { file ->
            if (file.isFile && file.absolutePath !in validAvatarPaths) {
                if (file.delete()) removed++
            }
        }
        mediaDir.listFiles()?.forEach { file ->
            if (file.isFile && file.absolutePath !in validMediaPaths) {
                if (file.delete()) removed++
            }
        }
        return removed
    }

    fun clearAllFiles() {
        avatarsDir.listFiles()?.forEach { it.delete() }
        mediaDir.listFiles()?.forEach { it.delete() }
    }

    private fun scaleDown(src: Bitmap, maxDim: Int): Bitmap {
        val largest = max(src.width, src.height)
        if (largest <= maxDim || src.width <= 0 || src.height <= 0) return src
        val ratio = maxDim.toFloat() / largest.toFloat()
        val w = max(1, (src.width * ratio).roundToInt())
        val h = max(1, (src.height * ratio).roundToInt())
        return Bitmap.createScaledBitmap(src, w, h, true)
    }

    @Suppress("DEPRECATION")
    private fun writeWebp(bitmap: Bitmap, dest: File, quality: Int) {
        val format = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Bitmap.CompressFormat.WEBP_LOSSY
        } else {
            Bitmap.CompressFormat.WEBP
        }
        FileOutputStream(dest).use { fos ->
            bitmap.compress(format, quality, fos)
        }
    }
}
