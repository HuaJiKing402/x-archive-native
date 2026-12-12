package com.xarchive.app

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import java.io.OutputStream
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * 导出用的 SAF 输出流桥。
 *
 * Android 不能写任意路径，只能让用户用 ACTION_CREATE_DOCUMENT 选一个目标文件。
 * 这个流不可 seek —— 正好 XARC 是顺序格式，不需要回头补中央目录。
 * Rust 侧 `JniWriter` 每 64KB 调一次 `write`，最后 `close`，全部在后台线程完成。
 */
object ExportBridge {
    private const val REQUEST_CREATE = 9002
    @Volatile
    private var pickedPath: String? = null
    private var uri: Uri? = null
    private var out: OutputStream? = null

    @JvmStatic
    fun pick(json: Boolean) {
        val activity = MainActivity.current ?: return
        val stamp = SimpleDateFormat("yyyyMMdd-HHmm", Locale.getDefault()).format(Date())
        val ext = if (json) "json" else "xarc"
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = if (json) "application/json" else "application/octet-stream"
            putExtra(Intent.EXTRA_TITLE, "x-likes-$stamp.$ext")
        }
        activity.startActivityForResult(intent, REQUEST_CREATE)
    }

    fun onActivityResult(context: Context, requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != REQUEST_CREATE) return
        if (resultCode != Activity.RESULT_OK) {
            pickedPath = null
            return
        }
        uri = data?.data
        // 给 Rust 显示用：`content://…/document/478` 对用户毫无意义，
        // 拿真实文件名（SAF 的 DISPLAY_NAME），拿不到再退回 URI。
        pickedPath = uri?.let { displayName(context, it) ?: it.toString() }
    }

    /** 查 SAF 的 DISPLAY_NAME（不需要 androidx 的 DocumentFile）。 */
    private fun displayName(context: Context, uri: Uri): String? = try {
        context.contentResolver.query(uri, null, null, null, null)?.use { c ->
            val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (c.moveToFirst() && idx >= 0) c.getString(idx) else null
        }
    } catch (e: Exception) {
        null
    }

    /** Rust 轮询：拿到 URI 后自动清空。 */
    @JvmStatic
    fun takePicked(): String {
        val path = pickedPath
        pickedPath = null
        return path ?: ""
    }

    /** 打开输出流；JniWriter::new 调用。返回 false 表示没拿到可写的文件。 */
    @JvmStatic
    fun begin(): Boolean {
        val target = uri ?: return false
        val resolver = MainActivity.current?.contentResolver ?: return false
        out = try {
            resolver.openOutputStream(target, "w")
        } catch (e: Exception) {
            null
        }
        // 打不开就让 Rust 侧报错，别让后面的 write 全写进空气里
        return out != null
    }

    @JvmStatic
    fun write(bytes: ByteArray) {
        out?.write(bytes)
    }

    @JvmStatic
    fun flush() {
        out?.flush()
    }

    @JvmStatic
    fun close() {
        try {
            out?.flush()
        } catch (_: Exception) {
        }
        try {
            out?.close()
        } catch (_: Exception) {
        }
        out = null
        uri = null
    }
}
