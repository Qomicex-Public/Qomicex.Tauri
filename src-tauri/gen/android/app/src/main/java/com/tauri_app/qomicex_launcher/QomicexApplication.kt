package com.tauri_app.qomicex_launcher

import android.app.Application
import com.qomicex.platform.PlatformBridge

/**
 * Tauri 初始化之前把应用 Context 交给平台层（目录、选择器、MulticastLock 都依赖它）。
 */
class QomicexApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        // 与 src-tauri/Cargo.toml 的 [lib] name 一致；Tauri 在 Activity 创建时也会加载同名库，
        // System.loadLibrary 对同一库是幂等的。这里必须提前加载，否则 nativeInitialize 无符号。
        System.loadLibrary("qomicex_launcher_lib")
        PlatformBridge.init(this)
    }
}
