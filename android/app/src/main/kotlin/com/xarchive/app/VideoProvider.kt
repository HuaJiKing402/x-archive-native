package com.xarchive.app

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException

/**
 * 把应用私有目录里的视频交给系统播放器读。
 *
 * 视频存在 `<getExternalFilesDir()>/x-likes/<用户名>/status/xxx.mp4`，别的应用没有权限
 * 直接打开，Android 的正规做法是 `content://` + `FLAG_GRANT_READ_URI_PERMISSION`。
 *
 * 注意根目录必须是 `getExternalFilesDir()`，与 Rust 侧 `xarch::android_thumb::files_dir()`
 * 一致——设备上用户就是把库拷到 `/sdcard/Android/data/<pkg>/files/x-likes`，
 * 而 `context.filesDir` 指向内部目录 `/data/user/0/<pkg>/files`，两者不同。
 *
 * 没引 androidx（这份工程连一个第三方依赖都没有），所以自己实现 FileProvider 的最小面：
 * `openFile` + `getType` + 一个只回答名字和长度的 `query`（部分播放器靠它取时长/大小，
 * 直接返回 null 会被当成坏文件）。URI 形式：
 * `content://com.xarchive.app.video/<相对路径，逐段 URL 编码>`。
 */
class VideoProvider : ContentProvider() {
    override fun onCreate(): Boolean = true

    override fun getType(uri: Uri): String = "video/mp4"

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        // 只允许读；写模式一律拒绝，避免被当成任意文件写入点
        if (mode != "r" && mode != "rt") throw FileNotFoundException("只读")
        val file = resolve(uri)
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor? {
        val file = try {
            resolve(uri)
        } catch (e: FileNotFoundException) {
            return null
        }
        val cols = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        val row = cols.map { c ->
            when (c) {
                OpenableColumns.DISPLAY_NAME -> file.name
                OpenableColumns.SIZE -> file.length()
                else -> null
            }
        }
        return MatrixCursor(cols).apply { addRow(row) }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

    override fun update(
        uri: Uri,
        values: ContentValues?,
        selection: String?,
        selectionArgs: Array<out String>?,
    ): Int = 0

    /** URI → 存档目录下的真实文件，顺带做目录穿越校验。 */
    private fun resolve(uri: Uri): File {
        val ctx = context ?: throw FileNotFoundException("没有 context")
        val base = ctx.getExternalFilesDir(null) ?: throw FileNotFoundException("没有外部目录")
        val root = File(base, "x-likes").canonicalFile
        val rel = uri.pathSegments.joinToString(File.separator)
        val file = File(root, rel).canonicalFile
        // 防目录穿越：解析后必须仍在 root 之下
        if (!file.path.startsWith(root.path + File.separator)) {
            throw FileNotFoundException("越界路径")
        }
        if (!file.isFile) throw FileNotFoundException(rel)
        return file
    }
}
