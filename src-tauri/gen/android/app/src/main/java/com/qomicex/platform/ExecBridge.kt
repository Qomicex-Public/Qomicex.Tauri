package com.qomicex.platform

import android.util.Log
import android.view.Surface
import java.io.File

/**
 * libpojavexec.so 的 Kotlin 契约：JNI_OnLoad 按此类的 native 方法注册 ART 侧绑定。
 *
 * 库不在 APK 的 nativeLibraryDir，而是后端安装到应用数据根目录的 `exec/libpojavexec.so`
 * （`ApplicationInfo.dataDir`，不是 `filesDir`），因此必须由 [install] 用绝对路径
 * `System.load`，且要在 :game 启动 JVM 之前完成。
 */
object ExecBridge {
    private const val TAG = "QomicexExecBridge"

    @Volatile
    private var loaded = false

    /** libpojavexec.so 通过反射调用的可选回调，缺失时自身静默跳过。 */
    @Volatile
    var grabStateListener: ((Boolean) -> Unit)? = null

    @JvmStatic
    fun onGrabStateChanged(grabbing: Boolean) {
        grabStateListener?.invoke(grabbing)
    }

    @JvmStatic
    fun onDirectInputEnable() = Unit

    @JvmStatic
    fun install(appDataDir: String): Boolean {
        if (loaded) return true
        synchronized(this) {
            if (loaded) return true
            val path = File(appDataDir, "exec/libpojavexec.so").absolutePath
            if (!File(path).isFile) {
                Log.e(TAG, "ExecBridge 库不存在: $path")
                return false
            }
            return try {
                System.load(path)
                loaded = true
                Log.i(TAG, "ExecBridge 已加载: $path")
                true
            } catch (error: Throwable) {
                Log.e(TAG, "ExecBridge 加载失败: $path", error)
                false
            }
        }
    }

    @JvmStatic
    external fun setupBridgeWindow(surface: Surface?)

    @JvmStatic
    external fun releaseBridgeWindow()

    @JvmStatic
    external fun sendKey(key: Int, scancode: Int, action: Int, mods: Int)

    @JvmStatic
    external fun sendChar(codepoint: Char)

    @JvmStatic
    external fun sendCursorPos(x: Float, y: Float)

    @JvmStatic
    external fun sendCursorEnter(entered: Boolean)

    @JvmStatic
    external fun sendMouseButton(button: Int, action: Int, mods: Int)

    @JvmStatic
    external fun sendScroll(dx: Double, dy: Double)

    @JvmStatic
    external fun sendScreenSize(width: Int, height: Int)

    @JvmStatic
    external fun setGrabbing(grabbing: Boolean)

    @JvmStatic
    external fun setWindowAttrib(attrib: Int, value: Int)

    @JvmStatic
    external fun getContentScale(): Float

    @JvmStatic
    external fun getClipboard(): String?

    @JvmStatic
    external fun setClipboard(text: String?)

    @JvmStatic
    external fun setGamepadButton(button: Int, pressed: Boolean)

    @JvmStatic
    external fun setGamepadAxis(axis: Int, value: Float)

    @JvmStatic
    external fun resetGamepad()
}
