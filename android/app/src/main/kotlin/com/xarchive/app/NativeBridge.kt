package com.xarchive.app

/**
 * 返回键的 JNI 出口，对应 Rust 侧
 * `Java_com_xarchive_app_NativeBridge_onBack`。
 *
 * 返回 true = Rust 已经处理（退回列表），false = 交回系统（退出应用）。
 */
object NativeBridge {
    init {
        // NativeActivity 启动时已经加载过；重复加载是幂等的，这里只是防止单独使用时未加载
        System.loadLibrary("x_archive_native")
    }

    external fun onBack(): Boolean
}
