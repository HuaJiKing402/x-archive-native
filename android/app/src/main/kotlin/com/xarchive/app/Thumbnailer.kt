package com.xarchive.app

import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import java.io.File

/**
 * Rust 侧通过 JNI 调用的抽帧入口。
 *
 * 为什么放在 Kotlin：`MediaMetadataRetriever` 是系统 API，用它取帧只需要几行；
 * 若在 Rust 里跨 JNI 传 Bitmap 再转字节，拷贝和生命周期都更麻烦，收益为零。
 * Rust 只负责「给我路径和时间点，落一张 JPEG 到磁盘，告诉我成不成」。
 *
 * 约定：
 * - 只接受**本地文件绝对路径**。content:// URI 需要走 ContentResolver，首版不涉及。
 * - 输出目录不存在会自动创建；失败一律返回 false，异常不外抛（跨 JNI 抛异常很难处理）。
 * - 失败时不写半截文件：先写临时文件再改名，避免缩略图管线读到损坏的 JPEG。
 */
object Thumbnailer {
    @JvmStatic
    fun frame(path: String, outPath: String, timeUs: Long, maxEdge: Int): Boolean {
        val retriever = MediaMetadataRetriever()
        var raw: Bitmap? = null
        var scaled: Bitmap? = null
        return try {
            retriever.setDataSource(path)
            // 先取 1 秒处（避开黑场淡入），拿不到再退回第 0 帧
            raw = retriever.getFrameAtTime(timeUs, MediaMetadataRetriever.OPTION_CLOSEST_SYNC)
                ?: retriever.getFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC)
                ?: return false
            scaled = scale(raw, maxEdge)
            val out = File(outPath)
            out.parentFile?.mkdirs()
            val tmp = File(out.parentFile, out.name + ".part")
            tmp.outputStream().use { stream ->
                scaled.compress(Bitmap.CompressFormat.JPEG, 82, stream)
            }
            if (!tmp.renameTo(out)) {
                out.delete()
                if (!tmp.renameTo(out)) return false
            }
            out.length() > 1024
        } catch (_: Throwable) {
            false
        } finally {
            if (scaled !== raw) scaled?.recycle()
            raw?.recycle()
            runCatching { retriever.release() }
        }
    }

    /** 按最长边等比缩放；已经很小的图原样返回。 */
    private fun scale(src: Bitmap, maxEdge: Int): Bitmap {
        if (maxEdge <= 0) return src
        val w = src.width
        val h = src.height
        val longest = maxOf(w, h)
        if (longest <= maxEdge) return src
        val ratio = maxEdge.toFloat() / longest
        val nw = (w * ratio).toInt().coerceAtLeast(1)
        val nh = (h * ratio).toInt().coerceAtLeast(1)
        return Bitmap.createScaledBitmap(src, nw, nh, true)
    }
}
