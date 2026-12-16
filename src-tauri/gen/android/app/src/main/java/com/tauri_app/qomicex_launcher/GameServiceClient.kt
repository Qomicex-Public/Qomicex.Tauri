package com.tauri_app.qomicex_launcher

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import android.os.RemoteException
import androidx.core.content.ContextCompat
import com.qomicex.platform.PlatformBridge
import com.tauri_app.qomicex_launcher.overlay.GameLogBuffer
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

/**
 * 主进程侧的服务客户端：把 PlatformBridge 的 startJvm/stopJvm 接到
 * :game 进程的 GameService，并把日志/退出经 AIDL 回填给 Rust 的等待状态。
 */
object GameServiceClient {
    private lateinit var appContext: Context
    private val nextHandle = AtomicLong(1)
    private val bindings = ConcurrentHashMap<Long, ServiceConnection>()
    private val services = ConcurrentHashMap<Long, IGameService>()
    private val pendingPlans = ConcurrentHashMap<Long, String>()
    private val endedHandles = ConcurrentHashMap.newKeySet<Long>()

    fun install(context: Context) {
        appContext = context.applicationContext
        PlatformBridge.jvmServiceLauncher = { plan -> launch(plan) }
        PlatformBridge.jvmServiceStopper = { handle -> stop(handle) }
    }

    private fun launch(planJson: String): Long {
        val handle = nextHandle.getAndIncrement()
        pendingPlans[handle] = planJson
        val connection = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
                val service = IGameService.Stub.asInterface(binder)
                val plan = pendingPlans.remove(handle)
                // 无 binder 或 plan 已被消费：必须给出终态，否则 Rust 侧 wait() 永远阻塞。
                if (service == null || plan == null) {
                    deliverExitOnce(handle, -1)
                    unbind(handle)
                    return
                }
                services[handle] = service
                val callback = object : IGameCallback.Stub() {
                    override fun onLog(stream: Int, line: String) {
                        GameLogBuffer.append(line)
                        GameLogBuffer.notifyListeners()
                        PlatformBridge.deliverJvmLog(handle, stream, line)
                    }

                    override fun onExit(code: Int) {
                        GameSurfaceOverlay.hide()
                        readNativeExitCode()?.let { File(appContext.filesDir, GameService.EXIT_CODE_FILE).delete() }
                        deliverExitOnce(handle, code)
                        unbind(handle)
                    }

                    override fun onGrabStateChanged(grabbing: Boolean) {
                        GameSurfaceOverlay.onGrabStateChanged(grabbing)
                    }
                }
                try {
                    service.start(plan, callback)
                } catch (_: RemoteException) {
                    deliverExitOnce(handle, -1)
                    unbind(handle)
                    return
                }
                GameSurfaceOverlay.show(service)
            }

            override fun onServiceDisconnected(name: ComponentName?) {
                GameSurfaceOverlay.hide()
                services.remove(handle)
                deliverExitOnce(handle, readNativeExitCode() ?: -1)
                // 连接还挂着时 BIND_AUTO_CREATE 会让系统按连接重建服务，形成每秒一次的重启循环。
                unbind(handle)
            }
        }
        bindings[handle] = connection
        File(appContext.filesDir, GameService.EXIT_CODE_FILE).delete()
        val intent = Intent(appContext, GameService::class.java)
        ContextCompat.startForegroundService(appContext, intent)
        // bindService 失败时 onServiceConnected 永不触发，这里必须给出终态。
        if (!appContext.bindService(intent, connection, Context.BIND_AUTO_CREATE)) {
            deliverExitOnce(handle, -1)
            pendingPlans.remove(handle)
            unbind(handle)
        }
        return handle
    }

    fun stopActiveGames() {
        for (handle in bindings.keys.toList()) {
            PlatformBridge.stopJvm(handle)
        }
    }

    private fun stop(handle: Long) {
        GameSurfaceOverlay.hide()
        try {
            services[handle]?.stop()
        } catch (_: RemoteException) {
        }
        // :game 被 kill 后既不回调 onExit 也不会触发 onServiceDisconnected（此处随后 unbind），
        // 必须在 unbind 前补终态，否则 Rust 侧 wait() 永远阻塞。
        deliverExitOnce(handle, -1)
        unbind(handle)
    }

    private fun readNativeExitCode(): Int? {
        val file = File(appContext.filesDir, GameService.EXIT_CODE_FILE)
        if (!file.isFile) return null
        return try {
            val code = file.readText().trim().toIntOrNull()
            file.delete()
            code
        } catch (_: Exception) {
            null
        }
    }

    private fun deliverExitOnce(handle: Long, code: Int) {
        if (endedHandles.add(handle)) {
            PlatformBridge.deliverJvmExit(handle, code)
        }
    }

    private fun unbind(handle: Long) {
        pendingPlans.remove(handle)
        bindings.remove(handle)?.let { connection ->
            try {
                appContext.unbindService(connection)
            } catch (_: IllegalArgumentException) {
            }
        }
        services.remove(handle)
    }
}
