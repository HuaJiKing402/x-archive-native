package com.xarchive.app

import android.app.NativeActivity
import android.content.Intent
import android.os.Bundle

/**
 * 只为一件事存在：接管系统返回键。
 *
 * NativeActivity 默认把返回键交给系统，直接 finish 掉整个 Activity；但我们的界面是
 * 「列表 → 详情」两层，退到列表页之前不该退出应用。Rust 侧（back.rs）每帧记录当前是否
 * 在根页面，这里问一句就知道该消费还是放行。
 *
 * 顺带记一个静态实例，供 `Insets` 读窗口的 `WindowInsets`（系统状态栏 / 手势条高度），
 * 以及 `ImportBridge` 启动 SAF 文件选择器。
 */
class MainActivity : NativeActivity() {
    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        if (NativeBridge.onBack()) return
        super.onBackPressed()
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        ImportBridge.onActivityResult(this, requestCode, resultCode, data)
        ExportBridge.onActivityResult(this, requestCode, resultCode, data)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        current = this
    }

    override fun onDestroy() {
        if (current === this) current = null
        super.onDestroy()
    }

    companion object {
        /** 只给 `Insets` 用；Activity 销毁时置空，避免泄漏。 */
        @JvmStatic
        var current: MainActivity? = null
            private set
    }
}
