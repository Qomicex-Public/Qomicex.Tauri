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
import java.lang.ref.WeakReference

/**
 * 主进程侧的全屏 SurfaceView 覆盖层：Surface 只经 AIDL 交给 :game 的 GameService，
 * 由平台 EGL 桥消费；触摸与按键经同一通道转发。
 */
object GameSurfaceOverlay {
    private val main = Handler(Looper.getMainLooper())
    private var activityRef: WeakReference<Activity>? = null
    private var view: SurfaceView? = null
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
            if (view != null) return@post
            val surfaceView = SurfaceView(activity)
            surfaceView.setZOrderOnTop(false)
            surfaceView.setBackgroundColor(Color.BLACK)
            surfaceView.holder.setFormat(PixelFormat.OPAQUE)
            surfaceView.holder.addCallback(object : SurfaceHolder.Callback {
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
            surfaceView.setOnTouchListener { touched, event ->
                handleTouch(service, touched, event)
            }
            val parent = activity.findViewById<ViewGroup>(android.R.id.content)
            if (parent == null) {
                Log.w(TAG, "找不到 Activity 内容视图，跳过覆盖层")
                return@post
            }
            parent.addView(
                surfaceView,
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
            view = surfaceView
            serviceRef = service
            inputErrorLogged = false
            Log.i(TAG, "覆盖层已添加")
        }
    }

    fun hide() {
        main.post {
            val surfaceView = view ?: return@post
            view = null
            serviceRef = null
            windowWidth = 0
            windowHeight = 0
            (surfaceView.parent as? ViewGroup)?.removeView(surfaceView)
            Log.i(TAG, "覆盖层已移除")
        }
    }

    fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val service = serviceRef ?: return false
        if (view == null) return false
        val key = KeyMapping.glfwKey(event.keyCode) ?: return false
        val action = KeyMapping.glfwAction(event) ?: return false
        val mods = KeyMapping.glfwMods(event)
        sendInput("sendKey") { service.sendKey(key, 0, action, mods) }
        return true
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
