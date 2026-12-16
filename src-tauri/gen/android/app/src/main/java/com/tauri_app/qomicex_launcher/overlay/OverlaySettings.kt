package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.content.SharedPreferences
import java.util.concurrent.CopyOnWriteArraySet

enum class TouchGestureMode(val wire: String) {
    STANDARD("standard"),
    BUILD("build");

    companion object {
        fun fromWire(value: String?): TouchGestureMode =
            entries.firstOrNull { it.wire == value } ?: STANDARD
    }
}

enum class MouseControlMode(val wire: String) {
    CLICK("click"),
    DRAG("drag");

    companion object {
        fun fromWire(value: String?): MouseControlMode =
            entries.firstOrNull { it.wire == value } ?: CLICK
    }
}

enum class HapticStrength(val wire: String) {
    LIGHT("light"),
    MEDIUM("medium"),
    STRONG("strong");

    companion object {
        fun fromWire(value: String?): HapticStrength =
            entries.firstOrNull { it.wire == value } ?: MEDIUM
    }
}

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

    var gestureEnabled: Boolean
        get() = prefs.getBoolean(KEY_GESTURE_ENABLED, true)
        set(value) {
            prefs.edit().putBoolean(KEY_GESTURE_ENABLED, value).apply()
            notifyChanged(KEY_GESTURE_ENABLED)
        }

    var gestureMode: TouchGestureMode
        get() = TouchGestureMode.fromWire(prefs.getString(KEY_GESTURE_MODE, TouchGestureMode.STANDARD.wire))
        set(value) {
            prefs.edit().putString(KEY_GESTURE_MODE, value.wire).apply()
            notifyChanged(KEY_GESTURE_MODE)
        }

    var disableBedrockGestures: Boolean
        get() = prefs.getBoolean(KEY_DISABLE_BEDROCK_GESTURES, false)
        set(value) {
            prefs.edit().putBoolean(KEY_DISABLE_BEDROCK_GESTURES, value).apply()
            notifyChanged(KEY_DISABLE_BEDROCK_GESTURES)
        }

    var disableLeftHalfTouch: Boolean
        get() = prefs.getBoolean(KEY_DISABLE_LEFT_HALF_TOUCH, false)
        set(value) {
            prefs.edit().putBoolean(KEY_DISABLE_LEFT_HALF_TOUCH, value).apply()
            notifyChanged(KEY_DISABLE_LEFT_HALF_TOUCH)
        }

    var hapticsEnabled: Boolean
        get() = prefs.getBoolean(KEY_HAPTICS_ENABLED, true)
        set(value) {
            prefs.edit().putBoolean(KEY_HAPTICS_ENABLED, value).apply()
            notifyChanged(KEY_HAPTICS_ENABLED)
        }

    var hapticsStrength: HapticStrength
        get() = HapticStrength.fromWire(prefs.getString(KEY_HAPTICS_STRENGTH, HapticStrength.MEDIUM.wire))
        set(value) {
            prefs.edit().putString(KEY_HAPTICS_STRENGTH, value.wire).apply()
            notifyChanged(KEY_HAPTICS_STRENGTH)
        }

    var hotbarTapEnabled: Boolean
        get() = prefs.getBoolean(KEY_HOTBAR_TAP_ENABLED, true)
        set(value) {
            prefs.edit().putBoolean(KEY_HOTBAR_TAP_ENABLED, value).apply()
            notifyChanged(KEY_HOTBAR_TAP_ENABLED)
        }

    var hotbarCustomSize: Boolean
        get() = prefs.getBoolean(KEY_HOTBAR_CUSTOM_SIZE, false)
        set(value) {
            prefs.edit().putBoolean(KEY_HOTBAR_CUSTOM_SIZE, value).apply()
            notifyChanged(KEY_HOTBAR_CUSTOM_SIZE)
        }

    var hotbarWidth: Float
        get() = prefs.getFloat(KEY_HOTBAR_WIDTH, 0.35f).coerceIn(0.15f, 0.8f)
        set(value) {
            val clamped = value.coerceIn(0.15f, 0.8f)
            prefs.edit().putFloat(KEY_HOTBAR_WIDTH, clamped).apply()
            notifyChanged(KEY_HOTBAR_WIDTH)
        }

    var hotbarHeight: Float
        get() = prefs.getFloat(KEY_HOTBAR_HEIGHT, 0.12f).coerceIn(0.05f, 0.3f)
        set(value) {
            val clamped = value.coerceIn(0.05f, 0.3f)
            prefs.edit().putFloat(KEY_HOTBAR_HEIGHT, clamped).apply()
            notifyChanged(KEY_HOTBAR_HEIGHT)
        }

    var hotbarDoubleTapOffhand: Boolean
        get() = prefs.getBoolean(KEY_HOTBAR_DOUBLE_TAP_OFFHAND, false)
        set(value) {
            prefs.edit().putBoolean(KEY_HOTBAR_DOUBLE_TAP_OFFHAND, value).apply()
            notifyChanged(KEY_HOTBAR_DOUBLE_TAP_OFFHAND)
        }

    var hotbarLongPressInventory: Boolean
        get() = prefs.getBoolean(KEY_HOTBAR_LONG_PRESS_INVENTORY, false)
        set(value) {
            prefs.edit().putBoolean(KEY_HOTBAR_LONG_PRESS_INVENTORY, value).apply()
            notifyChanged(KEY_HOTBAR_LONG_PRESS_INVENTORY)
        }

    var hotbarLongPressDelayMs: Int
        get() = prefs.getInt(KEY_HOTBAR_LONG_PRESS_DELAY_MS, 500).coerceIn(250, 1500)
        set(value) {
            val clamped = value.coerceIn(250, 1500)
            prefs.edit().putInt(KEY_HOTBAR_LONG_PRESS_DELAY_MS, clamped).apply()
            notifyChanged(KEY_HOTBAR_LONG_PRESS_DELAY_MS)
        }

    var hotbarDoubleTapWindowMs: Int
        get() = prefs.getInt(KEY_HOTBAR_DOUBLE_TAP_WINDOW_MS, 300).coerceIn(150, 600)
        set(value) {
            val clamped = value.coerceIn(150, 600)
            prefs.edit().putInt(KEY_HOTBAR_DOUBLE_TAP_WINDOW_MS, clamped).apply()
            notifyChanged(KEY_HOTBAR_DOUBLE_TAP_WINDOW_MS)
        }

    var mouseControlMode: MouseControlMode
        get() = MouseControlMode.fromWire(prefs.getString(KEY_MOUSE_CONTROL_MODE, MouseControlMode.CLICK.wire))
        set(value) {
            prefs.edit().putString(KEY_MOUSE_CONTROL_MODE, value.wire).apply()
            notifyChanged(KEY_MOUSE_CONTROL_MODE)
        }

    var physicalMouseControl: Boolean
        get() = prefs.getBoolean(KEY_PHYSICAL_MOUSE_CONTROL, true)
        set(value) {
            prefs.edit().putBoolean(KEY_PHYSICAL_MOUSE_CONTROL, value).apply()
            notifyChanged(KEY_PHYSICAL_MOUSE_CONTROL)
        }

    var externalMouseVisibleSensitivity: Float
        get() = prefs.getFloat(KEY_MOUSE_VISIBLE_SENSITIVITY, 1f).coerceIn(0.2f, 3f)
        set(value) {
            val clamped = value.coerceIn(0.2f, 3f)
            prefs.edit().putFloat(KEY_MOUSE_VISIBLE_SENSITIVITY, clamped).apply()
            notifyChanged(KEY_MOUSE_VISIBLE_SENSITIVITY)
        }

    var cursorSizeDp: Float
        get() = prefs.getFloat(KEY_CURSOR_SIZE_DP, 15f).coerceIn(8f, 40f)
        set(value) {
            val clamped = value.coerceIn(8f, 40f)
            prefs.edit().putFloat(KEY_CURSOR_SIZE_DP, clamped).apply()
            notifyChanged(KEY_CURSOR_SIZE_DP)
        }

    var cursorOffsetXDp: Float
        get() = prefs.getFloat(KEY_CURSOR_OFFSET_X_DP, 0f).coerceIn(-32f, 32f)
        set(value) {
            val clamped = value.coerceIn(-32f, 32f)
            prefs.edit().putFloat(KEY_CURSOR_OFFSET_X_DP, clamped).apply()
            notifyChanged(KEY_CURSOR_OFFSET_X_DP)
        }

    var cursorOffsetYDp: Float
        get() = prefs.getFloat(KEY_CURSOR_OFFSET_Y_DP, 0f).coerceIn(-32f, 32f)
        set(value) {
            val clamped = value.coerceIn(-32f, 32f)
            prefs.edit().putFloat(KEY_CURSOR_OFFSET_Y_DP, clamped).apply()
            notifyChanged(KEY_CURSOR_OFFSET_Y_DP)
        }

    var controllerShowBorder: Boolean
        get() = prefs.getBoolean(KEY_CONTROLLER_SHOW_BORDER, true)
        set(value) {
            prefs.edit().putBoolean(KEY_CONTROLLER_SHOW_BORDER, value).apply()
            notifyChanged(KEY_CONTROLLER_SHOW_BORDER)
        }

    var controllerEdgeSnap: Boolean
        get() = prefs.getBoolean(KEY_CONTROLLER_EDGE_SNAP, true)
        set(value) {
            prefs.edit().putBoolean(KEY_CONTROLLER_EDGE_SNAP, value).apply()
            notifyChanged(KEY_CONTROLLER_EDGE_SNAP)
        }

    var controllerSnapDistance: Float
        get() = prefs.getFloat(KEY_CONTROLLER_SNAP_DISTANCE, 0.02f).coerceIn(0.005f, 0.08f)
        set(value) {
            val clamped = value.coerceIn(0.005f, 0.08f)
            prefs.edit().putFloat(KEY_CONTROLLER_SNAP_DISTANCE, clamped).apply()
            notifyChanged(KEY_CONTROLLER_SNAP_DISTANCE)
        }

    var gyroInvertX: Boolean
        get() = prefs.getBoolean(KEY_GYRO_INVERT_X, false)
        set(value) {
            prefs.edit().putBoolean(KEY_GYRO_INVERT_X, value).apply()
            notifyChanged(KEY_GYRO_INVERT_X)
        }

    var gyroInvertY: Boolean
        get() = prefs.getBoolean(KEY_GYRO_INVERT_Y, false)
        set(value) {
            prefs.edit().putBoolean(KEY_GYRO_INVERT_Y, value).apply()
            notifyChanged(KEY_GYRO_INVERT_Y)
        }

    var menuBallLocked: Boolean
        get() = prefs.getBoolean(KEY_MENU_BALL_LOCKED, false)
        set(value) {
            prefs.edit().putBoolean(KEY_MENU_BALL_LOCKED, value).apply()
            notifyChanged(KEY_MENU_BALL_LOCKED)
        }

    var showPerformanceChart: Boolean
        get() = prefs.getBoolean(KEY_SHOW_PERF_CHART, false)
        set(value) {
            prefs.edit().putBoolean(KEY_SHOW_PERF_CHART, value).apply()
            notifyChanged(KEY_SHOW_PERF_CHART)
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
        const val KEY_GESTURE_ENABLED = "gesture_enabled"
        const val KEY_GESTURE_MODE = "gesture_mode"
        const val KEY_DISABLE_BEDROCK_GESTURES = "disable_bedrock_gestures"
        const val KEY_DISABLE_LEFT_HALF_TOUCH = "disable_left_half_touch"
        const val KEY_HAPTICS_ENABLED = "haptics_enabled"
        const val KEY_HAPTICS_STRENGTH = "haptics_strength"
        const val KEY_HOTBAR_TAP_ENABLED = "hotbar_tap_enabled"
        const val KEY_HOTBAR_CUSTOM_SIZE = "hotbar_custom_size"
        const val KEY_HOTBAR_WIDTH = "hotbar_width"
        const val KEY_HOTBAR_HEIGHT = "hotbar_height"
        const val KEY_HOTBAR_DOUBLE_TAP_OFFHAND = "hotbar_double_tap_offhand"
        const val KEY_HOTBAR_LONG_PRESS_INVENTORY = "hotbar_long_press_inventory"
        const val KEY_HOTBAR_LONG_PRESS_DELAY_MS = "hotbar_long_press_delay_ms"
        const val KEY_HOTBAR_DOUBLE_TAP_WINDOW_MS = "hotbar_double_tap_window_ms"
        const val KEY_MOUSE_CONTROL_MODE = "mouse_control_mode"
        const val KEY_PHYSICAL_MOUSE_CONTROL = "physical_mouse_control"
        const val KEY_MOUSE_VISIBLE_SENSITIVITY = "mouse_visible_sensitivity"
        const val KEY_CURSOR_SIZE_DP = "cursor_size_dp"
        const val KEY_CURSOR_OFFSET_X_DP = "cursor_offset_x_dp"
        const val KEY_CURSOR_OFFSET_Y_DP = "cursor_offset_y_dp"
        const val KEY_CONTROLLER_SHOW_BORDER = "controller_show_border"
        const val KEY_CONTROLLER_EDGE_SNAP = "controller_edge_snap"
        const val KEY_CONTROLLER_SNAP_DISTANCE = "controller_snap_distance"
        const val KEY_GYRO_INVERT_X = "gyro_invert_x"
        const val KEY_GYRO_INVERT_Y = "gyro_invert_y"
        const val KEY_MENU_BALL_LOCKED = "menu_ball_locked"
        const val KEY_SHOW_PERF_CHART = "show_perf_chart"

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
