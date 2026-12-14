package com.tauri_app.qomicex_launcher

import android.app.Activity
import android.graphics.Color
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.os.RemoteException
import android.util.Log
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewGroup
import java.lang.ref.WeakReference

/**
 * 主进程侧的全屏 SurfaceView 覆盖层：Surface 只经 AIDL 交给 :game 的 GameService，
 * 由平台 EGL 桥消费。本阶段不接管输入，返回键仍由 Activity 处理。
 */
object GameSurfaceOverlay {
    private val main = Handler(Looper.getMainLooper())
    private var activityRef: WeakReference<Activity>? = null
    private var view: SurfaceView? = null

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
                    call("surfaceChanged") { service.surfaceChanged(width, height) }
                }

                override fun surfaceDestroyed(holder: SurfaceHolder) {
                    call("surfaceDestroyed") { service.surfaceDestroyed() }
                }
            })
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
            Log.i(TAG, "覆盖层已添加")
        }
    }

    fun hide() {
        main.post {
            val surfaceView = view ?: return@post
            view = null
            (surfaceView.parent as? ViewGroup)?.removeView(surfaceView)
            Log.i(TAG, "覆盖层已移除")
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
