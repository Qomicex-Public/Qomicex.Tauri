package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.content.SharedPreferences
import java.util.concurrent.CopyOnWriteArraySet

/** 悬浮层设置的唯一持久化入口，各模块共享同一份 SharedPreferences。 */
class OverlaySettings private constructor(private val prefs: SharedPreferences) {
    private val listeners = CopyOnWriteArraySet<(String) -> Unit>()

    var externalMouseSensitivity: Float
        get() = prefs.getFloat(KEY_MOUSE_SENSITIVITY, 1f).coerceIn(0.2f, 3f)
        set(value) {
            val clamped = value.coerceIn(0.2f, 3f)
            prefs.edit().putFloat(KEY_MOUSE_SENSITIVITY, clamped).apply()
            notifyChanged(KEY_MOUSE_SENSITIVITY)
        }

    var gyroEnabled: Boolean
        get() = prefs.getBoolean(KEY_GYRO_ENABLED, false)
        set(value) {
            prefs.edit().putBoolean(KEY_GYRO_ENABLED, value).apply()
            notifyChanged(KEY_GYRO_ENABLED)
        }

    var gyroSensitivity: Float
        get() = prefs.getFloat(KEY_GYRO_SENSITIVITY, 1f).coerceIn(0.1f, 3f)
        set(value) {
            val clamped = value.coerceIn(0.1f, 3f)
            prefs.edit().putFloat(KEY_GYRO_SENSITIVITY, clamped).apply()
            notifyChanged(KEY_GYRO_SENSITIVITY)
        }

    var gamepadEnabled: Boolean
        get() = prefs.getBoolean(KEY_GAMEPAD_ENABLED, true)
        set(value) {
            prefs.edit().putBoolean(KEY_GAMEPAD_ENABLED, value).apply()
            notifyChanged(KEY_GAMEPAD_ENABLED)
        }

    var gamepadDeadzone: Float
        get() = prefs.getFloat(KEY_GAMEPAD_DEADZONE, 0.15f).coerceIn(0.05f, 0.5f)
        set(value) {
            val clamped = value.coerceIn(0.05f, 0.5f)
            prefs.edit().putFloat(KEY_GAMEPAD_DEADZONE, clamped).apply()
            notifyChanged(KEY_GAMEPAD_DEADZONE)
        }

    fun addListener(listener: (String) -> Unit) {
        listeners.add(listener)
    }

    fun removeListener(listener: (String) -> Unit) {
        listeners.remove(listener)
    }

    private fun notifyChanged(key: String) {
        for (listener in listeners) {
            listener(key)
        }
    }

    companion object {
        const val KEY_MOUSE_SENSITIVITY = "external_mouse_sensitivity"
        const val KEY_GYRO_ENABLED = "gyro_enabled"
        const val KEY_GYRO_SENSITIVITY = "gyro_sensitivity"
        const val KEY_GAMEPAD_ENABLED = "gamepad_enabled"
        const val KEY_GAMEPAD_DEADZONE = "gamepad_deadzone"

        @Volatile
        private var instance: OverlaySettings? = null

        fun get(context: Context): OverlaySettings {
            instance?.let { return it }
            synchronized(this) {
                instance?.let { return it }
                val prefs = context.applicationContext.getSharedPreferences(
                    "qomicex_overlay",
                    Context.MODE_PRIVATE,
                )
                return OverlaySettings(prefs).also { instance = it }
            }
        }
    }
}
