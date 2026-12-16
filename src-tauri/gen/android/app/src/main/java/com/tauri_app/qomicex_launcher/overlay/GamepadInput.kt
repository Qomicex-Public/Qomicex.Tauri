package com.tauri_app.qomicex_launcher.overlay

import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent

/**
 * 物理手柄到键鼠的 FCL 风格映射。
 * 原版 Minecraft Java 不消费 GLFW gamepad state，因此默认走键鼠事件。
 */
class GamepadInput(
    private val settings: OverlaySettings,
    private val listener: Listener,
) {
    interface Listener {
        fun sendKey(key: Int, action: Int)
        fun sendMouseButton(button: Int, action: Int)
        fun sendScroll(dx: Double, dy: Double)
        fun sendRelativeMove(dx: Float, dy: Float)
        fun resetGamepad()
    }

    private val pressedKeys = mutableSetOf<Int>()
    private val pressedMouse = mutableSetOf<Int>()
    private val stickKeys = mutableMapOf<Int, Boolean>()
    private val triggerMouse = mutableMapOf<Int, Boolean>()

    fun handleKeyEvent(event: KeyEvent): Boolean {
        if (!isGamepadSource(event.source)) return false
        if (!settings.gamepadEnabled) return true
        when (event.action) {
            KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP -> Unit
            else -> return true
        }
        val isDown = event.action == KeyEvent.ACTION_DOWN
        val repeat = isDown && event.repeatCount > 0
        val code = event.keyCode
        val key = KEY_TO_GLFW[code]
        if (key != null) {
            if (isDown) {
                if (pressedKeys.add(key) || repeat) {
                    listener.sendKey(
                        key,
                        if (repeat) KEY_REPEAT else KEY_PRESS,
                    )
                }
            } else if (pressedKeys.remove(key)) {
                listener.sendKey(key, KEY_RELEASE)
            }
            return true
        }
        val mouseButton = KEY_TO_MOUSE[code]
        if (mouseButton != null) {
            if (isDown) {
                if (!repeat && pressedMouse.add(mouseButton)) {
                    listener.sendMouseButton(mouseButton, KEY_PRESS)
                }
            } else if (pressedMouse.remove(mouseButton)) {
                listener.sendMouseButton(mouseButton, KEY_RELEASE)
            }
            return true
        }
        val scroll = KEY_TO_SCROLL[code]
        if (scroll != null) {
            if (isDown && !repeat) {
                listener.sendScroll(0.0, scroll)
            }
            return true
        }
        return true
    }

    fun handleMotionEvent(event: MotionEvent): Boolean {
        if (!isJoystickSource(event.source)) return false
        if (!settings.gamepadEnabled) return true
        if (event.action != MotionEvent.ACTION_MOVE) return true
        val deadzone = settings.gamepadDeadzone
        val lx = event.getAxisValue(MotionEvent.AXIS_X)
        val ly = event.getAxisValue(MotionEvent.AXIS_Y)
        updateStickKey(KEY_W, ly < -deadzone)
        updateStickKey(KEY_S, ly > deadzone)
        updateStickKey(KEY_A, lx < -deadzone)
        updateStickKey(KEY_D, lx > deadzone)

        val rx = event.getAxisValue(MotionEvent.AXIS_Z)
        val ry = event.getAxisValue(MotionEvent.AXIS_RZ)
        if (kotlin.math.abs(rx) > deadzone || kotlin.math.abs(ry) > deadzone) {
            val scale = 12f * settings.gamepadCameraSensitivity
            listener.sendRelativeMove(rx * scale, ry * scale)
        }

        val lt = event.getAxisValue(MotionEvent.AXIS_LTRIGGER)
        val rt = event.getAxisValue(MotionEvent.AXIS_RTRIGGER)
        updateTriggerMouse(0, lt > 0.5f)
        updateTriggerMouse(1, rt > 0.5f)
        return true
    }

    fun reset() {
        for (key in pressedKeys) {
            listener.sendKey(key, KEY_RELEASE)
        }
        pressedKeys.clear()
        for ((key, pressed) in stickKeys) {
            if (pressed) {
                listener.sendKey(key, KEY_RELEASE)
            }
        }
        stickKeys.clear()
        for (button in pressedMouse) {
            listener.sendMouseButton(button, KEY_RELEASE)
        }
        pressedMouse.clear()
        triggerMouse.clear()
        listener.resetGamepad()
    }

    private fun updateStickKey(key: Int, pressed: Boolean) {
        val current = stickKeys[key] ?: false
        if (current == pressed) return
        stickKeys[key] = pressed
        listener.sendKey(key, if (pressed) KEY_PRESS else KEY_RELEASE)
    }

    private fun updateTriggerMouse(button: Int, pressed: Boolean) {
        val current = triggerMouse[button] ?: false
        if (current == pressed) return
        triggerMouse[button] = pressed
        if (pressed) {
            if (pressedMouse.add(button)) {
                listener.sendMouseButton(button, KEY_PRESS)
            }
        } else if (pressedMouse.remove(button)) {
            listener.sendMouseButton(button, KEY_RELEASE)
        }
    }

    companion object {
        private const val KEY_RELEASE = 0
        private const val KEY_PRESS = 1
        private const val KEY_REPEAT = 2
        private const val KEY_SPACE = 32
        private const val KEY_Q = 81
        private const val KEY_E = 69
        private const val KEY_F = 70
        private const val KEY_W = 87
        private const val KEY_A = 65
        private const val KEY_S = 83
        private const val KEY_D = 68
        private const val KEY_ESC = 256
        private const val KEY_TAB = 258
        private const val KEY_LEFT_SHIFT = 340
        private const val KEY_LEFT_CONTROL = 341
        private const val KEY_O = 79
        private const val KEY_J = 74
        private const val KEY_K = 75

        private val KEY_TO_GLFW = mapOf(
            KeyEvent.KEYCODE_BUTTON_A to KEY_SPACE,
            KeyEvent.KEYCODE_BUTTON_B to KEY_Q,
            KeyEvent.KEYCODE_BUTTON_X to KEY_E,
            KeyEvent.KEYCODE_BUTTON_Y to KEY_F,
            KeyEvent.KEYCODE_BUTTON_THUMBL to KEY_LEFT_CONTROL,
            KeyEvent.KEYCODE_BUTTON_THUMBR to KEY_LEFT_SHIFT,
            KeyEvent.KEYCODE_BUTTON_START to KEY_ESC,
            KeyEvent.KEYCODE_BUTTON_SELECT to KEY_TAB,
            KeyEvent.KEYCODE_BACK to KEY_ESC,
            KeyEvent.KEYCODE_DPAD_UP to KEY_LEFT_SHIFT,
            KeyEvent.KEYCODE_DPAD_DOWN to KEY_O,
            KeyEvent.KEYCODE_DPAD_LEFT to KEY_J,
            KeyEvent.KEYCODE_DPAD_RIGHT to KEY_K,
        )
        private val KEY_TO_MOUSE = mapOf(
            KeyEvent.KEYCODE_BUTTON_L2 to 0,
            KeyEvent.KEYCODE_BUTTON_R2 to 1,
        )
        private val KEY_TO_SCROLL = mapOf(
            KeyEvent.KEYCODE_BUTTON_L1 to 1.0,
            KeyEvent.KEYCODE_BUTTON_R1 to -1.0,
        )

        fun isGamepadSource(source: Int): Boolean =
            (source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD

        fun isJoystickSource(source: Int): Boolean =
            (source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK ||
                (source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD
    }
}
