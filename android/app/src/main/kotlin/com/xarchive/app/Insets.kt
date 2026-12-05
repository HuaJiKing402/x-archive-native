package com.xarchive.app

import android.os.Build
import android.view.WindowInsets

/**
 * 系统栏安全区的 JNI 出口，对应 Rust 侧
 * `xarch::android_thumb::system_bars_px()`。
 *
 * 为什么需要：NativeActivity 的窗口铺满整屏（edge-to-edge），系统状态栏、手势条会
 * 盖在我们的界面上。egui 拿不到这层信息，只能问一次系统再自己让出空间。
 *
 * 返回 `intArrayOf(left, top, right, bottom)`，单位像素；拿不到时返回全 0。
 */
object Insets {
    @JvmStatic
    fun systemBars(): IntArray {
        val activity = MainActivity.current ?: return IntArray(4)
        val decor = activity.window?.decorView ?: return IntArray(4)

        // API 30+：直接取 systemBars 的 insets
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val insets = decor.rootWindowInsets?.getInsets(WindowInsets.Type.systemBars())
            if (insets != null) {
                return intArrayOf(insets.left, insets.top, insets.right, insets.bottom)
            }
        }

        // API 26~29：走老的 systemWindowInset* 字段
        @Suppress("DEPRECATION")
        val legacy = decor.rootWindowInsets
        @Suppress("DEPRECATION")
        if (legacy != null) {
            @Suppress("DEPRECATION")
            return intArrayOf(
                legacy.systemWindowInsetLeft,
                legacy.systemWindowInsetTop,
                legacy.systemWindowInsetRight,
                legacy.systemWindowInsetBottom,
            )
        }

        // 最后兜底：只按资源里的状态栏高度给个顶部留白，至少不挡住内容
        val res = activity.resources
        val id = res.getIdentifier("status_bar_height", "dimen", "android")
        val top = if (id > 0) res.getDimensionPixelSize(id) else 0
        return intArrayOf(0, top, 0, 0)
    }
}
