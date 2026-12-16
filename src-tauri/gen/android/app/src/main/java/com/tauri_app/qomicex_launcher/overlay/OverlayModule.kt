package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View

/** 悬浮菜单模块与宿主的唯一交互面。 */
interface OverlayModuleHost {
    fun closeMenu()
    fun releaseGameInput()
    fun showMessage(message: String)
    fun returnToLauncher()
    fun stopGame()
    fun sendQuickInput(text: String)
}

/** 悬浮菜单内容模块；菜单壳按 order/id 排序后自动生成导航页。 */
interface OverlayModule {
    val id: String
    val title: String
    val order: Int get() = 100

    fun createView(context: Context, host: OverlayModuleHost): View
    fun onShow() {}
    fun onHide() {}
    fun onDestroy() {}
}

object OverlayModuleRegistry {
    private val modules = LinkedHashMap<String, OverlayModule>()

    @Synchronized
    fun register(module: OverlayModule) {
        modules[module.id] = module
    }

    @Synchronized
    fun unregister(id: String) {
        modules.remove(id)
    }

    @Synchronized
    fun modules(): List<OverlayModule> = modules.values.sortedWith(compareBy({ it.order }, { it.id }))

    @Synchronized
    fun clear() {
        modules.clear()
    }
}
