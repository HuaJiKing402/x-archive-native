package com.xarchive.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import java.io.File
import java.io.FileOutputStream

/**
 * 导入用的系统文件选择器（SAF）。
 *
 * NativeActivity 没有 View 层，Rust 侧通过 JNI 调 `pick()`；用户选完文件后
 * MainActivity 把 onActivityResult 转给这里，内容被复制到应用私有 cache，
 * Rust 每帧调 `takePicked()` 拿路径并进入读取流程。
 *
 * 复制而不是长期持有 URI 权限：导入是一次性动作，用完即走，不扩大权限面。
 */
object ImportBridge {
    private const val REQUEST_PICK = 4321
    private const val REQUEST_PICK_ARCHIVE = 4322
    @Volatile
    private var pickedPath: String? = null

    @JvmStatic
    fun pick() {
        val activity = MainActivity.current ?: return
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/json"
        }
        activity.startActivityForResult(intent, REQUEST_PICK)
    }

    /** 选择 xarc 归档；和 JSON 共用 takePicked() 的结果通道。 */
    @JvmStatic
    fun pickArchive() {
        val activity = MainActivity.current ?: return
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
        }
        activity.startActivityForResult(intent, REQUEST_PICK_ARCHIVE)
    }

    fun onActivityResult(context: Context, requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != REQUEST_PICK && requestCode != REQUEST_PICK_ARCHIVE) return
        if (resultCode != android.app.Activity.RESULT_OK) return
        val uri: Uri = data?.data ?: return
        val dir = File(context.filesDir, "cache").apply { mkdirs() }
        val suffix = if (requestCode == REQUEST_PICK_ARCHIVE) ".xarc" else ".json"
        val dst = File(dir, "import-${System.currentTimeMillis()}$suffix")
        try {
            context.contentResolver.openInputStream(uri)?.use { input ->
                FileOutputStream(dst).use { input.copyTo(it) }
            } ?: return
            pickedPath = dst.absolutePath
        } catch (e: Exception) {
            pickedPath = null
        }
    }

    /** Rust 侧轮询：拿到路径后自动清空，避免重复读取。 */
    @JvmStatic
    fun takePicked(): String {
        val path = pickedPath
        pickedPath = null
        return path ?: ""
    }
}
