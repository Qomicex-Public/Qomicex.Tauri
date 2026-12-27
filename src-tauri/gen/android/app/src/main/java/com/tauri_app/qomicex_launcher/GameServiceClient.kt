package com.tauri_app.qomicex_launcher

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import android.os.DeadObjectException
import android.os.Build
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
    @Volatile private var processor: InstallerJvm? = null

    fun install(context: Context) {
        appContext = context.applicationContext
        PlatformBridge.jvmServiceLauncher = { plan -> launch(plan) }
        PlatformBridge.jvmServiceStopper = { handle -> stop(handle) }
    }

    @Synchronized
    private fun launch(planJson: String): Long {
        val handle = nextHandle.getAndIncrement()
        val plan = org.json.JSONObject(planJson)
        val task = AndroidRuntimeLayout.isProcessor(
            plan.isNull("cwd"), plan.optJSONObject("target")?.optString("type"), plan.optJSONArray("jvmArgs")?.length()
        )
        // 两种任务共享 :game 的进程和退出码文件，不能同时绑定。
        if (processor != null || (task && bindings.isNotEmpty())) {
            deliverExitOnce(handle, -1)
            return handle
        }
        if (task) {
            val job = InstallerJvm(appContext, handle, planJson, ::readNativeExitCode) { code ->
                processor = null
                PlatformBridge.deliverJvmExit(handle, code)
            }
            processor = job
            job.start()
            return handle
        }
        pendingPlans[handle] = planJson
        emitLog(handle, "[android-client] 启动游戏服务 handle=$handle planBytes=${planJson.length}")
        val connection = object : ServiceConnection {
            private var pid = 0
            private var startedAt = 0L

            override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
                emitLog(handle, "[android-client] GameService 已连接 handle=$handle binder=${binder != null}")
                val service = IGameService.Stub.asInterface(binder)
                val plan = pendingPlans.remove(handle)
                // 无 binder 或 plan 已被消费：必须给出终态，否则 Rust 侧 wait() 永远阻塞。
                if (service == null || plan == null) {
                    emitLog(handle, "[android-client] 服务连接异常 service=${service != null} plan=${plan != null}")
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
                        emitLog(handle, "[android-client] onExit code=$code")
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
                    pid = service.gamePid()
                    startedAt = System.currentTimeMillis()
                    service.start(plan, callback)
                } catch (error: RemoteException) {
                    emitLog(handle, "[android-client] service.start 抛出 RemoteException: $error")
                    deliverExitOnce(handle, -1)
                    unbind(handle)
                    return
                }
                val args = org.json.JSONObject(plan).optJSONArray("jvmArgs")
                GameSurfaceOverlay.show(service, args != null &&
                    AndroidRuntimeLayout.usesSdl(List(args.length()) { args.optString(it) }))
            }

            override fun onServiceDisconnected(name: ComponentName?) {
                // stop 与断开回调可能并发，只有移除服务的一方消费退出码。
                if (services.remove(handle) == null) return
                emitLog(handle, "[android-client] GameService 进程断开（可能崩溃/被杀）")
                GameSurfaceOverlay.hide()
                val nativeCode = readNativeExitCode()
                emitLog(handle, "[android-client] 断开时读取退出码: ${nativeCode ?: "<缺失>"}")
                // 连接还挂着时 BIND_AUTO_CREATE 会让系统按连接重建服务，形成每秒一次的重启循环。
                unbind(handle)
                if (nativeCode != null || pid <= 0 || Build.VERSION.SDK_INT < 30) {
                    deliverExitOnce(handle, nativeCode ?: -1)
                } else {
                    resolveProcessExit(handle, pid, startedAt)
                }
            }
        }
        bindings[handle] = connection
        File(appContext.filesDir, GameService.EXIT_CODE_FILE).delete()
        val intent = Intent(appContext, GameService::class.java)
        ContextCompat.startForegroundService(appContext, intent)
        // bindService 失败时 onServiceConnected 永不触发，这里必须给出终态。
        if (!appContext.bindService(intent, connection, Context.BIND_AUTO_CREATE)) {
            emitLog(handle, "[android-client] bindService 失败")
            deliverExitOnce(handle, -1)
            pendingPlans.remove(handle)
            unbind(handle)
        }
        return handle
    }

    private fun emitLog(handle: Long, line: String) {
        GameLogBuffer.append(line)
        GameLogBuffer.notifyListeners()
        try {
            PlatformBridge.deliverJvmLog(handle, 1, line)
        } catch (_: Throwable) {
        }
    }

    fun hasActiveGames(): Boolean = bindings.isNotEmpty()

    fun stopActiveGames() {
        for (handle in bindings.keys.toList()) {
            PlatformBridge.stopJvm(handle)
        }
    }

    private fun stop(handle: Long) {
        processor?.takeIf { it.handle == handle }?.let { it.cancel(); return }
        emitLog(handle, "[android-client] 请求停止游戏 handle=$handle")
        val service = services[handle]
        if (service == null && pendingPlans.remove(handle) == null) return
        GameSurfaceOverlay.hide()
        try {
            service?.stop()
        } catch (_: DeadObjectException) {
            // 服务在同步 stop 调用返回前结束自身进程。
        } catch (error: RemoteException) {
            emitLog(handle, "[android-client] 停止游戏抛 RemoteException: $error")
        }
        if (service != null && !services.remove(handle, service)) return
        val code = if (service == null) 0 else readNativeExitCode() ?: -1
        emitLog(handle, "[android-client] 主动停止 handle=$handle code=$code")
        deliverExitOnce(handle, code)
        unbind(handle)
    }

    @android.annotation.TargetApi(30)
    private fun resolveProcessExit(handle: Long, pid: Int, startedAt: Long) {
        // Android may publish the exit record after the Binder disconnect callback.
        kotlin.concurrent.thread(name = "game-exit-$pid") {
            val code = runCatching {
                val manager = appContext.getSystemService(ActivityManager::class.java)
                repeat(12) { attempt ->
                    if (attempt > 0) Thread.sleep(100)
                    val info = manager.getHistoricalProcessExitReasons(appContext.packageName, pid, 1)
                        .firstOrNull { it.pid == pid && it.timestamp >= startedAt &&
                            it.processName == "${appContext.packageName}:game" }
                    if (info != null && info.reason != ApplicationExitInfo.REASON_UNKNOWN) {
                        emitLog(handle, "[android-client] pid=$pid reason=${info.reason} status=${info.status}")
                        return@runCatching if (info.reason == ApplicationExitInfo.REASON_EXIT_SELF) info.status else -1
                    }
                }
                -1
            }.getOrDefault(-1)
            deliverExitOnce(handle, code)
        }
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
