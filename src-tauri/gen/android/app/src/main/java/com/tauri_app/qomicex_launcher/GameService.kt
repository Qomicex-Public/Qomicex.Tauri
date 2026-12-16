package com.tauri_app.qomicex_launcher

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.IBinder
import android.os.RemoteException
import android.util.Log
import android.view.Surface
import com.qomicex.platform.ExecBridge
import com.qomicex.platform.PlatformBridge

/**
 * 运行游戏 JVM 的独立进程服务（android:process=":game"）。
 *
 * JLI_Launch 结束时会调用 libc exit()，在 Tauri 主进程里会析构 WebView；
 * 放到独立进程后进程死亡即游戏结束，主界面与后端不受影响（Pojav 同款语义）。
 */
class GameService : Service() {
    private val channelId = "qomicex_game"
    @Volatile
    private var callbackRef: IGameCallback? = null

    private val binder = object : IGameService.Stub() {
        override fun start(planJson: String, callback: IGameCallback) {
            ensureForeground()
            callbackRef = callback
            Thread({
                val code = PlatformBridge.runJvmInService(planJson) { stream, line ->
                    try {
                        callback.onLog(stream, line)
                    } catch (_: RemoteException) {
                        // 主进程已退出，游戏继续直到自身结束。
                    }
                }
                try {
                    callback.onExit(code)
                } catch (_: RemoteException) {
                }
                callbackRef = null
                stopSelf()
            }, "qomicex-game-jvm").start()
        }

        override fun stop() {
            android.os.Process.killProcess(android.os.Process.myPid())
        }

        override fun setSurface(surface: Surface): Boolean = try {
            ExecBridge.setupBridgeWindow(surface)
            true
        } catch (error: Throwable) {
            Log.e(TAG, "setSurface 失败", error)
            false
        }

        override fun surfaceChanged(width: Int, height: Int) {
            forward("surfaceChanged") { ExecBridge.sendScreenSize(width, height) }
        }

        override fun surfaceDestroyed() {
            forward("surfaceDestroyed") { ExecBridge.releaseBridgeWindow() }
        }

        override fun sendKey(key: Int, scancode: Int, action: Int, mods: Int) {
            forward("sendKey") { ExecBridge.sendKey(key, scancode, action, mods) }
        }

        override fun sendChar(codepoint: Char) {
            forward("sendChar") { ExecBridge.sendChar(codepoint) }
        }

        override fun sendCursorPos(x: Float, y: Float) {
            forward("sendCursorPos") { ExecBridge.sendCursorPos(x, y) }
        }

        override fun sendMouseButton(button: Int, action: Int, mods: Int) {
            forward("sendMouseButton") { ExecBridge.sendMouseButton(button, action, mods) }
        }

        override fun sendScroll(dx: Double, dy: Double) {
            forward("sendScroll") { ExecBridge.sendScroll(dx, dy) }
        }

        override fun setGrabbing(grabbing: Boolean) {
            forward("setGrabbing") { ExecBridge.setGrabbing(grabbing) }
        }

        override fun setWindowAttrib(attrib: Int, value: Int) {
            forward("setWindowAttrib") { ExecBridge.setWindowAttrib(attrib, value) }
        }

        override fun setGamepadButton(button: Int, pressed: Boolean) {
            forward("setGamepadButton") { ExecBridge.setGamepadButton(button, pressed) }
        }

        override fun setGamepadAxis(axis: Int, value: Float) {
            forward("setGamepadAxis") { ExecBridge.setGamepadAxis(axis, value) }
        }

        override fun resetGamepad() {
            forward("resetGamepad") { ExecBridge.resetGamepad() }
        }
    }

    override fun onCreate() {
        super.onCreate()
        val installed = ExecBridge.install(applicationInfo.dataDir)
        if (!installed) {
            Log.e(TAG, "ExecBridge 未加载，输入与 Surface 调用会失败")
            return
        }
        ExecBridge.grabStateListener = { grabbing ->
            try {
                callbackRef?.onGrabStateChanged(grabbing)
            } catch (_: RemoteException) {
            }
        }
        try {
            Log.i(TAG, "ExecBridge getContentScale=${ExecBridge.getContentScale()}")
        } catch (error: Throwable) {
            Log.e(TAG, "ExecBridge getContentScale 失败", error)
        }
    }

    override fun onDestroy() {
        ExecBridge.grabStateListener = null
        callbackRef = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder = binder

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ensureForeground()
        return START_NOT_STICKY
    }

    private inline fun forward(name: String, block: () -> Unit) {
        try {
            block()
        } catch (error: Throwable) {
            Log.e(TAG, "$name 失败", error)
        }
    }

    private fun ensureForeground() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            Log.w(TAG, "POST_NOTIFICATIONS 未授予：前台服务继续运行，但通知不可见")
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(NotificationManager::class.java)
            val channel = NotificationChannel(
                channelId,
                getString(R.string.game_service_channel),
                NotificationManager.IMPORTANCE_LOW,
            )
            manager.createNotificationChannel(channel)
        }
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, channelId)
        } else {
            Notification.Builder(this)
        }
        val notification = builder
            .setContentTitle(getString(R.string.game_service_title))
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setOngoing(true)
            .build()
        startForeground(0x5147, notification)
    }

    private companion object {
        const val TAG = "QomicexGameService"
    }
}
