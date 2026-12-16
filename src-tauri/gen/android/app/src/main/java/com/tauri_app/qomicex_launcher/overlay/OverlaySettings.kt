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

    var virtualControllerEnabled: Boolean
        get() = prefs.getBoolean(KEY_CONTROLLER_ENABLED, true)
        set(value) {
            prefs.edit().putBoolean(KEY_CONTROLLER_ENABLED, value).apply()
            notifyChanged(KEY_CONTROLLER_ENABLED)
        }

    var virtualControllerOpacity: Float
        get() = prefs.getFloat(KEY_CONTROLLER_OPACITY, 0.55f).coerceIn(0.2f, 1f)
        set(value) {
            val clamped = value.coerceIn(0.2f, 1f)
            prefs.edit().putFloat(KEY_CONTROLLER_OPACITY, clamped).apply()
            notifyChanged(KEY_CONTROLLER_OPACITY)
        }

    var virtualControllerScale: Float
        get() = prefs.getFloat(KEY_CONTROLLER_SCALE, 1f).coerceIn(0.6f, 1.4f)
        set(value) {
            val clamped = value.coerceIn(0.6f, 1.4f)
            prefs.edit().putFloat(KEY_CONTROLLER_SCALE, clamped).apply()
            notifyChanged(KEY_CONTROLLER_SCALE)
        }

    var virtualControllerEditMode: Boolean
        get() = prefs.getBoolean(KEY_CONTROLLER_EDIT_MODE, false)
        set(value) {
            prefs.edit().putBoolean(KEY_CONTROLLER_EDIT_MODE, value).apply()
            notifyChanged(KEY_CONTROLLER_EDIT_MODE)
        }

    var virtualControllerLayout: String
        get() = prefs.getString(KEY_CONTROLLER_LAYOUT, "").orEmpty()
        set(value) {
            prefs.edit().putString(KEY_CONTROLLER_LAYOUT, value).apply()
            notifyChanged(KEY_CONTROLLER_LAYOUT)
        }

    var touchLookSensitivity: Float
        get() = prefs.getFloat(KEY_TOUCH_LOOK_SENSITIVITY, 1f).coerceIn(0.2f, 3f)
        set(value) {
            val clamped = value.coerceIn(0.2f, 3f)
            prefs.edit().putFloat(KEY_TOUCH_LOOK_SENSITIVITY, clamped).apply()
            notifyChanged(KEY_TOUCH_LOOK_SENSITIVITY)
        }

    var gamepadCameraSensitivity: Float
        get() = prefs.getFloat(KEY_GAMEPAD_CAMERA_SENSITIVITY, 1f).coerceIn(0.2f, 3f)
        set(value) {
            val clamped = value.coerceIn(0.2f, 3f)
            prefs.edit().putFloat(KEY_GAMEPAD_CAMERA_SENSITIVITY, clamped).apply()
            notifyChanged(KEY_GAMEPAD_CAMERA_SENSITIVITY)
        }

    var menuBallOpacity: Float
        get() = prefs.getFloat(KEY_MENU_BALL_OPACITY, 0.85f).coerceIn(0.3f, 1f)
        set(value) {
            val clamped = value.coerceIn(0.3f, 1f)
            prefs.edit().putFloat(KEY_MENU_BALL_OPACITY, clamped).apply()
            notifyChanged(KEY_MENU_BALL_OPACITY)
        }

    var menuBallResetToken: Int
        get() = prefs.getInt(KEY_MENU_BALL_RESET, 0)
        set(value) {
            prefs.edit().putInt(KEY_MENU_BALL_RESET, value).apply()
            notifyChanged(KEY_MENU_BALL_RESET)
        }

    var showPerformanceFps: Boolean
        get() = prefs.getBoolean(KEY_SHOW_FPS, false)
        set(value) {
            prefs.edit().putBoolean(KEY_SHOW_FPS, value).apply()
            notifyChanged(KEY_SHOW_FPS)
        }

    var showPerformanceMemory: Boolean
        get() = prefs.getBoolean(KEY_SHOW_MEMORY, false)
        set(value) {
            prefs.edit().putBoolean(KEY_SHOW_MEMORY, value).apply()
            notifyChanged(KEY_SHOW_MEMORY)
        }

    var performanceHudX: Float
        get() = prefs.getFloat(KEY_PERF_HUD_X, -1f)
        set(value) {
            prefs.edit().putFloat(KEY_PERF_HUD_X, value).apply()
            notifyChanged(KEY_PERF_HUD_X)
        }

    var performanceHudY: Float
        get() = prefs.getFloat(KEY_PERF_HUD_Y, -1f)
        set(value) {
            prefs.edit().putFloat(KEY_PERF_HUD_Y, value).apply()
            notifyChanged(KEY_PERF_HUD_Y)
        }

    var quickInputs: String
        get() = prefs.getString(KEY_QUICK_INPUTS, "").orEmpty()
        set(value) {
            prefs.edit().putString(KEY_QUICK_INPUTS, value).apply()
            notifyChanged(KEY_QUICK_INPUTS)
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
        const val KEY_CONTROLLER_ENABLED = "virtual_controller_enabled"
        const val KEY_CONTROLLER_OPACITY = "virtual_controller_opacity"
        const val KEY_CONTROLLER_SCALE = "virtual_controller_scale"
        const val KEY_CONTROLLER_EDIT_MODE = "virtual_controller_edit_mode"
        const val KEY_CONTROLLER_LAYOUT = "virtual_controller_layout"
        const val KEY_TOUCH_LOOK_SENSITIVITY = "touch_look_sensitivity"
        const val KEY_GAMEPAD_CAMERA_SENSITIVITY = "gamepad_camera_sensitivity"
        const val KEY_MENU_BALL_OPACITY = "menu_ball_opacity"
        const val KEY_MENU_BALL_RESET = "menu_ball_reset_token"
        const val KEY_SHOW_FPS = "show_performance_fps"
        const val KEY_SHOW_MEMORY = "show_performance_memory"
        const val KEY_PERF_HUD_X = "performance_hud_x"
        const val KEY_PERF_HUD_Y = "performance_hud_y"
        const val KEY_QUICK_INPUTS = "quick_inputs"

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
