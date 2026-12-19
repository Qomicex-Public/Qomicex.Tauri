package com.tauri_app.qomicex_launcher

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.drawable.Icon
import android.os.Build
import android.os.IBinder
import android.os.RemoteException
import android.util.Log
import android.view.Surface
import com.qomicex.platform.ExecBridge
import com.qomicex.platform.PlatformBridge
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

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
            installExitHook(planJson)
            Thread({
                val resolvedPlan = resolveStartPlan(planJson)
                val code = PlatformBridge.runJvmInService(resolvedPlan) { stream, line ->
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
                removeForeground()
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
        removeForeground()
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

    /**
     * 公有游戏目录的 natives 不在 Android 链接器 `classloader-namespace` 的
     * permitted_paths 内，先复制到私有目录再把相关 -D 参数指向该目录；同时把私有
     * exec 目录追加到最后一个 `java.library.path`（java 后出现的 -D 覆盖前者），
     * 让 `System.loadLibrary("pojavexec")` 命中 ExecBridge 已加载的同一文件。
     */
    private fun resolveStartPlan(planJson: String): String {
        return try {
            val plan = JSONObject(planJson)
            val args = plan.optJSONArray("jvmArgs") ?: return planJson
            stagePublicNatives(args)
            val key = "-Djava.library.path="
            val execDir = File(applicationInfo.dataDir, "exec").absolutePath
            var index = -1
            for (i in 0 until args.length()) {
                if (args.optString(i).startsWith(key)) index = i
            }
            if (index < 0) {
                args.put("$key$execDir")
            } else {
                val current = args.optString(index)
                val value = current.substring(key.length)
                if (value.split(':').none { it == execDir }) {
                    args.put(index, if (value.isEmpty()) "$key$execDir" else "$current:$execDir")
                }
            }
            plan.toString()
        } catch (error: Throwable) {
            Log.e(TAG, "解析启动计划失败，保持原 java.library.path", error)
            planJson
        }
    }

    private fun stagePublicNatives(args: JSONArray) {
        val key = "-Djava.library.path="
        var index = -1
        for (i in 0 until args.length()) {
            if (args.optString(i).startsWith(key)) index = i
        }
        if (index < 0) return
        val current = args.optString(index)
        val entries = current.substring(key.length).split(':').filter { it.isNotEmpty() }
        if (entries.none { !isPrivatePath(it) }) return
        val stage = File(applicationInfo.dataDir, "natives")
        stage.deleteRecursively()
        if (!stage.mkdirs()) {
            Log.w(TAG, "无法创建私有 natives 目录: ${stage.absolutePath}")
            return
        }
        val staged = mutableSetOf<String>()
        for (dir in entries) {
            if (isPrivatePath(dir)) continue
            val files = File(dir).listFiles() ?: continue
            for (file in files) {
                if (!file.isFile || file.name.endsWith(".tmp")) continue
                try {
                    file.copyTo(File(stage, file.name), overwrite = true)
                } catch (error: Throwable) {
                    Log.w(TAG, "复制 natives 失败: ${file.absolutePath}", error)
                }
            }
            staged.add(dir)
        }
        if (staged.isEmpty()) {
            stage.deleteRecursively()
            return
        }
        val stagePath = stage.absolutePath
        val rewritten = entries.joinToString(":") { if (it in staged) stagePath else it }
        args.put(index, key + rewritten)
        val prefixes = listOf(
            "-Djna.tmpdir=",
            "-Dorg.lwjgl.system.SharedLibraryExtractPath=",
            "-Dio.netty.native.workdir=",
        )
        for (i in 0 until args.length()) {
            val arg = args.optString(i)
            val prefix = prefixes.firstOrNull { arg.startsWith(it) } ?: continue
            if (arg.substring(prefix.length) in staged) {
                args.put(i, prefix + stagePath)
            }
        }
    }

    private fun isPrivatePath(path: String): Boolean {
        val normalized = path.trimEnd('/')
        val roots = listOf(
            applicationInfo.dataDir.trimEnd('/'),
            "/data/data/$packageName",
            filesDir.absolutePath.trimEnd('/'),
        )
        return roots.any { normalized == it || normalized.startsWith("$it/") }
    }

    private fun installExitHook(planJson: String) {
        val javaHome = try {
            JSONObject(planJson).optString("javaHome")
        } catch (_: Exception) {
            ""
        }
        if (javaHome.isEmpty()) {
            Log.w(TAG, "plan 缺少 javaHome，跳过退出码 hook")
            return
        }
        val exitFile = File(filesDir, EXIT_CODE_FILE)
        val installed = nativeInstallExitHook(javaHome, exitFile.absolutePath)
        if (!installed) {
            Log.w(TAG, "退出码 hook 安装失败，将回退 -1")
        }
    }

    private external fun nativeInstallExitHook(javaHome: String, exitFile: String): Boolean

    private fun notificationPermissionGranted(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun ensureForeground() {
        if (!notificationPermissionGranted()) {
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
        builder
            .setContentTitle(getString(R.string.game_service_title))
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setOngoing(true)
        if (notificationPermissionGranted()) {
            val stopIntent = Intent(this, GameStopReceiver::class.java).setAction(ACTION_STOP)
            val stopPending = PendingIntent.getBroadcast(
                this,
                0,
                stopIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder.addAction(
                Notification.Action.Builder(
                    Icon.createWithResource(this, android.R.drawable.ic_media_pause),
                    getString(R.string.game_service_stop),
                    stopPending,
                ).build(),
            )
        }
        startForeground(NOTIFICATION_ID, builder.build())
    }

    private fun removeForeground() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            stopForeground(STOP_FOREGROUND_REMOVE)
        } else {
            @Suppress("DEPRECATION")
            stopForeground(true)
        }
        getSystemService(NotificationManager::class.java)?.cancel(NOTIFICATION_ID)
    }

    companion object {
        const val ACTION_STOP = "com.tauri_app.qomicex_launcher.action.STOP_GAME"
        const val EXIT_CODE_FILE = "jvm_exit_code"
        private const val NOTIFICATION_ID = 0x5147
        private const val TAG = "QomicexGameService"
    }
}
