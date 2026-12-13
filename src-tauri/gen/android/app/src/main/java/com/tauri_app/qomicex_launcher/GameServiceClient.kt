package com.tauri_app.qomicex_launcher

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import android.os.RemoteException
import androidx.core.content.ContextCompat
import com.qomicex.platform.PlatformBridge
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
                val service = IGameService.Stub.asInterface(binder) ?: return
                services[handle] = service
                val plan = pendingPlans.remove(handle) ?: return
                val callback = object : IGameCallback.Stub() {
                    override fun onLog(stream: Int, line: String) {
                        PlatformBridge.deliverJvmLog(handle, stream, line)
                    }

                    override fun onExit(code: Int) {
                        PlatformBridge.deliverJvmExit(handle, code)
                        unbind(handle)
                    }
                }
                try {
                    service.start(plan, callback)
                } catch (_: RemoteException) {
                    PlatformBridge.deliverJvmExit(handle, -1)
                    unbind(handle)
                }
            }

            override fun onServiceDisconnected(name: ComponentName?) {
                services.remove(handle)
                PlatformBridge.deliverJvmExit(handle, -1)
            }
        }
        bindings[handle] = connection
        val intent = Intent(appContext, GameService::class.java)
        ContextCompat.startForegroundService(appContext, intent)
        appContext.bindService(intent, connection, Context.BIND_AUTO_CREATE)
        return handle
    }

    private fun stop(handle: Long) {
        try {
            services[handle]?.stop()
        } catch (_: RemoteException) {
        }
        unbind(handle)
    }

    private fun unbind(handle: Long) {
        bindings.remove(handle)?.let { connection ->
            try {
                appContext.unbindService(connection)
            } catch (_: IllegalArgumentException) {
            }
        }
        services.remove(handle)
    }
}
