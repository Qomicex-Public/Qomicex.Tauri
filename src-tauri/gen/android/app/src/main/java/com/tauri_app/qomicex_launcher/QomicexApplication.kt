package com.tauri_app.qomicex_launcher

import android.app.Application
import android.os.Build
import com.qomicex.platform.ExecBridge
import com.qomicex.platform.PlatformBridge
import com.tauri_app.qomicex_launcher.overlay.DebugOverlayModule
import com.tauri_app.qomicex_launcher.overlay.ExternalInputModule
import com.tauri_app.qomicex_launcher.overlay.GameActionsModule
import com.tauri_app.qomicex_launcher.overlay.GestureModule
import com.tauri_app.qomicex_launcher.overlay.GamepadModule
import com.tauri_app.qomicex_launcher.overlay.GyroModule
import com.tauri_app.qomicex_launcher.overlay.LogModule
import com.tauri_app.qomicex_launcher.overlay.MultiplayerModule
import com.tauri_app.qomicex_launcher.overlay.OverlayModuleRegistry
import com.tauri_app.qomicex_launcher.overlay.QuickInputModule
import com.tauri_app.qomicex_launcher.overlay.UiModule
import com.tauri_app.qomicex_launcher.overlay.VirtualControllerModule
import java.io.File

/**
 * Tauri 初始化之前把应用 Context 交给平台层（目录、选择器、MulticastLock 都依赖它）。
 * :game 进程同样会执行 onCreate，但只有主进程安装 JVM 服务客户端。
 */
class QomicexApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        // 与 src-tauri/Cargo.toml 的 [lib] name 一致；Tauri 在 Activity 创建时也会加载同名库，
        // System.loadLibrary 对同一库是幂等的。这里必须提前加载，否则 nativeInitialize 无符号。
        System.loadLibrary("qomicex_launcher_lib")
        PlatformBridge.init(this)
        // 主进程与 :game 进程都要尽早加载，确保 JNI_OnLoad 在启动 JVM 之前绑定 ExecBridge。
        ExecBridge.setApplicationContext(this)
        ExecBridge.install(applicationInfo.dataDir)
        if (currentProcessName() == packageName) {
            UpdateInstaller.init(this)
            GameServiceClient.install(this)
            if (BuildConfig.DEBUG) {
                OverlayModuleRegistry.register(DebugOverlayModule(getString(R.string.overlay_debug_title)))
            }
            OverlayModuleRegistry.register(GameActionsModule(this))
            OverlayModuleRegistry.register(VirtualControllerModule(this))
            OverlayModuleRegistry.register(GestureModule(this))
            OverlayModuleRegistry.register(ExternalInputModule(this))
            OverlayModuleRegistry.register(GamepadModule(this))
            OverlayModuleRegistry.register(GyroModule(this))
            OverlayModuleRegistry.register(UiModule(this))
            OverlayModuleRegistry.register(LogModule(this))
            OverlayModuleRegistry.register(QuickInputModule(this))
            OverlayModuleRegistry.register(MultiplayerModule(this))
        }
    }

    private fun currentProcessName(): String {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            return Application.getProcessName()
        }
        return try {
            File("/proc/self/cmdline").readText().trim('\u0000', '\n')
        } catch (_: Exception) {
            packageName
        }
    }
}
