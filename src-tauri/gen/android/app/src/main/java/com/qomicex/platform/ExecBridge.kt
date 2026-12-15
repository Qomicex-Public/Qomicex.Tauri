package com.qomicex.platform

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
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

    @Volatile
    private var appContext: Context? = null

    @JvmStatic
    fun setApplicationContext(context: Context) {
        appContext = context.applicationContext
    }

    @JvmStatic
    fun onGrabStateChanged(grabbing: Boolean) {
        grabStateListener?.invoke(grabbing)
    }

    @JvmStatic
    fun onDirectInputEnable() = Unit

    /** 可选剪贴板 helper：C 侧优先调用，异常或缺失时回退反射。 */
    @JvmStatic
    fun accessAndroidClipboard(action: Int, copy: String?): String? {
        val context = appContext ?: return null
        val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return null
        return try {
            when (action) {
                CLIPBOARD_COPY -> {
                    if (copy != null) {
                        clipboard.setPrimaryClip(ClipData.newPlainText("Qomicex", copy))
                    }
                    null
                }
                CLIPBOARD_PASTE -> {
                    if (!clipboard.hasPrimaryClip()) {
                        ""
                    } else {
                        val item = clipboard.primaryClip?.getItemAt(0)
                        item?.coerceToText(context)?.toString() ?: item?.text?.toString() ?: ""
                    }
                }
                else -> null
            }
        } catch (error: Throwable) {
            Log.w(TAG, "accessAndroidClipboard 失败: action=$action", error)
            null
        }
    }

    private const val CLIPBOARD_COPY = 2000
    private const val CLIPBOARD_PASTE = 2001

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
