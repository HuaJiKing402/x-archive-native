package com.xarchive.app

import android.content.Intent
import android.net.Uri
import java.io.File

/**
 * 用系统播放器打开本地视频。
 *
 * 应用内不做解码（见 PLAYBACK.md），详情页点「播放」时 Rust 通过 JNI 调这里。
 *
 * 参数是**相对存档根目录**的路径（`用户名/status/xxx.mp4`），不是绝对路径：
 * Rust 侧的存档根目录来自 `getExternalFilesDir()`（见 `xarch::android_thumb::files_dir`），
 * 而这里的 `filesDir` 是**内部**私有目录 `/data/user/0/<pkg>/files`，两者根本不是一个地方。
 * 早期版本用 `filesDir` 拼前缀校验，于是每个视频都被判成「越界」而静默失败。
 * 现在两边各自用 `getExternalFilesDir()` 算根、只传相对路径，路径字符串不必一致。
 */
object OpenBridge {
    /** authority 与 AndroidManifest 里 `<provider>` 的保持一致。 */
    private const val AUTHORITY = "com.xarchive.app.video"

    /**
     * @return `null` 表示已交给系统播放器；否则是失败原因（界面会直接显示这句话，
     *         以前只写日志，用户点了没反应也没提示）。
     */
    @JvmStatic
    fun openVideo(rel: String): String? {
        val activity = MainActivity.current ?: return "界面还没就绪，请稍后重试"
        val base = activity.getExternalFilesDir(null) ?: return "取不到应用存储目录"
        val root = File(base, "x-likes")

        val target =
            try {
                File(root, rel).canonicalFile
            } catch (e: Exception) {
                return "路径解析失败"
            }
        // 权限边界：只放行存档目录里的文件，否则等于开了个任意文件读取口
        val rootPath = try {
            root.canonicalPath
        } catch (e: Exception) {
            return "路径解析失败"
        }
        if (!target.path.startsWith(rootPath + File.separator)) return "路径越界"
        if (!target.isFile) return "文件不在本地"

        val encoded = rel.split('/')
            .filter { it.isNotEmpty() }
            .joinToString("/") { Uri.encode(it) }
        val uri = Uri.parse("content://$AUTHORITY/$encoded")

        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "video/mp4")
            // 文件在私有目录里，别的应用读不到，必须临时授权给被拉起的播放器
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        return try {
            activity.startActivity(intent)
            null
        } catch (e: Exception) {
            // 常见于没有任何应用声明能处理 video/mp4，或 MANAGE 权限被厂商限制
            "打不开系统播放器（${e.javaClass.simpleName}）"
        }
    }
}
