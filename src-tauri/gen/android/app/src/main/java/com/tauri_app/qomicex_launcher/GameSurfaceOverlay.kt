package com.tauri_app.qomicex_launcher

import android.app.Activity
import android.graphics.Color
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.os.RemoteException
import android.util.Log
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import com.tauri_app.qomicex_launcher.overlay.GameOverlayHost
import java.lang.ref.WeakReference

/**
 * 主进程侧的全屏游戏覆盖层：Surface 经 AIDL 交给 :game 的 GameService，
 * 触摸与按键经同一通道转发；悬浮球与可注入的悬浮菜单叠在游戏画面之上。
 */
object GameSurfaceOverlay {
    private val main = Handler(Looper.getMainLooper())
    private var activityRef: WeakReference<Activity>? = null
    private var root: FrameLayout? = null
    private var surfaceView: SurfaceView? = null
    private var overlayHost: GameOverlayHost? = null
    private var hiddenChildren = mutableListOf<Pair<View, Int>>()
    private var serviceRef: IGameService? = null
    @Volatile private var windowWidth = 0
    @Volatile private var windowHeight = 0
    @Volatile private var inputErrorLogged = false

    fun install(activity: Activity) {
        activityRef = WeakReference(activity)
    }

    fun show(service: IGameService) {
        val activity = activityRef?.get()
        if (activity == null) {
            Log.w(TAG, "覆盖层未安装或 Activity 已回收，跳过 Surface")
            return
        }
        main.post {
            if (root != null) return@post
            val parent = activity.findViewById<ViewGroup>(android.R.id.content)
            if (parent == null) {
                Log.w(TAG, "找不到 Activity 内容视图，跳过覆盖层")
                return@post
            }
            val container = FrameLayout(activity).apply {
                setBackgroundColor(Color.TRANSPARENT)
            }
            val gameSurface = SurfaceView(activity)
            gameSurface.holder.setFormat(PixelFormat.OPAQUE)
            gameSurface.holder.addCallback(object : SurfaceHolder.Callback {
                override fun surfaceCreated(holder: SurfaceHolder) {
                    call("setSurface") {
                        if (!service.setSurface(holder.surface)) {
                            Log.w(TAG, "GameService.setSurface 返回 false")
                        }
                    }
                }

                override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                    windowWidth = width
                    windowHeight = height
                    call("surfaceChanged") { service.surfaceChanged(width, height) }
                }

                override fun surfaceDestroyed(holder: SurfaceHolder) {
                    windowWidth = 0
                    windowHeight = 0
                    call("surfaceDestroyed") { service.surfaceDestroyed() }
                }
            })
            gameSurface.setOnTouchListener { touched, event ->
                handleTouch(service, touched, event)
            }
            container.addView(
                gameSurface,
                FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )
            val host = GameOverlayHost(activity, container) { releaseGameInput(service) }

            val previous = mutableListOf<Pair<View, Int>>()
            for (index in 0 until parent.childCount) {
                val child = parent.getChildAt(index)
                if (child !== container) {
                    previous.add(child to child.visibility)
                }
            }
            parent.addView(
                container,
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
            for ((child, visibility) in previous) {
                if (visibility != View.GONE) {
                    child.visibility = View.INVISIBLE
                }
            }

            root = container
            surfaceView = gameSurface
            overlayHost = host
            serviceRef = service
            hiddenChildren = previous
            windowWidth = 0
            windowHeight = 0
            inputErrorLogged = false
            Log.i(TAG, "覆盖层已添加")
        }
    }

    fun hide() {
        main.post {
            val container = root ?: return@post
            overlayHost?.destroy()
            overlayHost = null
            (container.parent as? ViewGroup)?.removeView(container)
            for ((child, visibility) in hiddenChildren) {
                child.visibility = visibility
            }
            hiddenChildren.clear()
            root = null
            surfaceView = null
            serviceRef = null
            windowWidth = 0
            windowHeight = 0
            Log.i(TAG, "覆盖层已移除")
        }
    }

    fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val host = overlayHost
        if (host != null && host.handleKeyEvent(event)) return true
        val service = serviceRef ?: return false
        if (root == null) return false
        val key = KeyMapping.glfwKey(event.keyCode) ?: return false
        val action = KeyMapping.glfwAction(event) ?: return false
        val mods = KeyMapping.glfwMods(event)
        sendInput("sendKey") { service.sendKey(key, 0, action, mods) }
        return true
    }

    private fun releaseGameInput(service: IGameService) {
        sendInput("releaseGameInput") {
            for (button in 0..2) {
                service.sendMouseButton(button, KeyMapping.GLFW_RELEASE, 0)
            }
        }
    }

    private fun handleTouch(service: IGameService, touched: View, event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                sendCursorPos(service, touched, event.x, event.y)
                sendInput("sendMouseButton") {
                    service.sendMouseButton(0, KeyMapping.GLFW_PRESS, 0)
                }
            }

            MotionEvent.ACTION_MOVE -> {
                if (event.pointerCount == 1) {
                    sendCursorPos(service, touched, event.x, event.y)
                }
            }

            MotionEvent.ACTION_UP -> {
                sendCursorPos(service, touched, event.x, event.y)
                sendInput("sendMouseButton") {
                    service.sendMouseButton(0, KeyMapping.GLFW_RELEASE, 0)
                }
            }

            MotionEvent.ACTION_CANCEL -> {
                sendInput("sendMouseButton") {
                    service.sendMouseButton(0, KeyMapping.GLFW_RELEASE, 0)
                }
            }
        }
        return true
    }

    private fun sendCursorPos(service: IGameService, touched: View, x: Float, y: Float) {
        val viewWidth = touched.width
        val viewHeight = touched.height
        if (viewWidth <= 0 || viewHeight <= 0) return
        // 与 surfaceChanged 传给 sendScreenSize 的窗口尺寸保持同一坐标系。
        val width = windowWidth.takeIf { it > 0 } ?: viewWidth
        val height = windowHeight.takeIf { it > 0 } ?: viewHeight
        val windowX = x / viewWidth * width
        val windowY = y / viewHeight * height
        sendInput("sendCursorPos") { service.sendCursorPos(windowX, windowY) }
    }

    private fun sendInput(name: String, block: () -> Unit) {
        try {
            block()
        } catch (error: Throwable) {
            if (!inputErrorLogged) {
                inputErrorLogged = true
                Log.e(TAG, "$name 失败（后续输入错误不再重复记录）", error)
            }
        }
    }

    private inline fun call(name: String, block: () -> Unit) {
        try {
            block()
        } catch (error: RemoteException) {
            Log.e(TAG, "$name 失败", error)
            hide()
        } catch (error: Exception) {
            Log.e(TAG, "$name 失败", error)
            hide()
        }
    }

    private const val TAG = "QomicexSurfaceOverlay"
}
