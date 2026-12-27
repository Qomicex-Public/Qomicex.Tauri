// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
package com.tauri_app.qomicex_launcher

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import org.json.JSONObject
import java.io.File

internal class InstallerJvm(
    private val context: Context,
    val handle: Long,
    private val plan: String,
    private val readExit: () -> Int?,
    private val complete: (Int) -> Unit
) : ServiceConnection {
    private val main = Handler(Looper.getMainLooper())
    private var bound = false
    private var finishing = false
    private var service: IGameService? = null
    private var pid = 0
    private val timeout = Runnable { abort("timeout") }

    fun start() {
        main.post {
            if (finishing) return@post
            val target = JSONObject(plan).getJSONObject("target")
            val args = target.optJSONArray("programArgs")
            val task = if (args?.optString(0) == "--task") args.optString(1) else ""
            Log.i(TAG, "start handle=$handle class=${target.optString("mainClass")} task=$task")
            readExit()
            bound = runCatching {
                context.bindService(Intent(context, GameService::class.java), this, Context.BIND_AUTO_CREATE)
            }.getOrDefault(false)
            if (bound) main.postDelayed(timeout, 30_000) else finish(-1)
        }
    }

    override fun onServiceConnected(name: ComponentName, binder: IBinder) {
        if (finishing || service != null) return
        val remote = IGameService.Stub.asInterface(binder)
        service = remote
        main.removeCallbacks(timeout)
        main.postDelayed(timeout, 10 * 60_000L)
        try {
            pid = remote.gamePid()
            Log.i(TAG, "connected handle=$handle pid=$pid")
            remote.start(plan, object : IGameCallback.Stub() {
                override fun onGrabStateChanged(grabbing: Boolean) = Unit
                override fun onExit(code: Int) { main.post { finish(code) } }
                override fun onLog(stream: Int, line: String) {
                    val error = ERROR_TYPE.find(line)?.groupValues?.get(1) ?: return
                    Log.w(TAG, "handle=$handle error=$error")
                }
            })
        } catch (error: Exception) {
            abort(error.javaClass.simpleName)
        }
    }

    override fun onNullBinding(name: ComponentName) = finish(-1)
    override fun onBindingDied(name: ComponentName) = finish(-1)
    override fun onServiceDisconnected(name: ComponentName) {
        if (!finishing) finish(readExit() ?: -1)
    }

    fun cancel() { main.post { abort("cancel") } }

    private fun abort(reason: String) {
        if (finishing) return
        Log.w(TAG, "abort handle=$handle pid=$pid reason=$reason")
        runCatching { service?.stop() }
        finish(-1)
    }

    private fun finish(code: Int) {
        if (finishing) return
        finishing = true
        main.removeCallbacks(timeout)
        if (bound) context.unbindService(this)
        // onExit 早于 onDestroy，立即唤醒 Rust 会让下一个处理器复用正在退出的 JVM。
        val deadline = SystemClock.elapsedRealtime() + 10_000
        fun awaitDeath() {
            // 解绑后 Binder 代理可能保留过期的存活状态。
            val alive = pid > 0 && File("/proc/$pid").exists()
            if (alive && SystemClock.elapsedRealtime() < deadline) {
                main.postDelayed({ awaitDeath() }, 50)
                return
            }
            val result = if (alive) -1 else code
            Log.i(TAG, "finish handle=$handle pid=$pid code=$result alive=$alive")
            complete(result)
        }
        awaitDeath()
    }

    companion object {
        private const val TAG = "QmlInstallerJvm"
        private val ERROR_TYPE = Regex("""^(?:Caused by: |Exception in thread "[^"]+" )?([\w.$]+(?:Exception|Error))(?::|$)""")
    }
}
