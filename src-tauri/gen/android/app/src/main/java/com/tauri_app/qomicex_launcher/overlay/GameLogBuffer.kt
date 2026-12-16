package com.tauri_app.qomicex_launcher.overlay

import java.util.ArrayDeque
import java.util.concurrent.CopyOnWriteArraySet

/** 主进程收到的游戏日志环形缓冲，供悬浮菜单日志模块读取。 */
object GameLogBuffer {
    private const val MAX_LINES = 2000
    private val lines = ArrayDeque<String>(MAX_LINES)
    private val listeners = CopyOnWriteArraySet<() -> Unit>()

    @Synchronized
    fun append(line: String) {
        if (lines.size >= MAX_LINES) {
            lines.removeFirst()
        }
        lines.addLast(line)
    }

    @Synchronized
    fun snapshot(): String = lines.joinToString("\n")

    @Synchronized
    fun lineCount(): Int = lines.size

    fun addListener(listener: () -> Unit) {
        listeners.add(listener)
    }

    fun removeListener(listener: () -> Unit) {
        listeners.remove(listener)
    }

    fun notifyListeners() {
        for (listener in listeners) {
            listener()
        }
    }

    @Synchronized
    fun clear() {
        lines.clear()
    }
}
