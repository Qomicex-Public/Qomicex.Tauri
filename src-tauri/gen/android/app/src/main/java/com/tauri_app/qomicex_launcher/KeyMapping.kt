package com.tauri_app.qomicex_launcher

import android.view.KeyEvent

/** Android KeyEvent 到 GLFW 键码/动作/修饰键的集中映射。 */
object KeyMapping {
    const val GLFW_RELEASE = 0
    const val GLFW_PRESS = 1
    const val GLFW_REPEAT = 2

    private const val MOD_SHIFT = 0x0001
    private const val MOD_CONTROL = 0x0002
    private const val MOD_ALT = 0x0004
    private const val MOD_SUPER = 0x0008

    fun glfwKey(keyCode: Int): Int? = when (keyCode) {
        in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z -> 65 + (keyCode - KeyEvent.KEYCODE_A)
        in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> 48 + (keyCode - KeyEvent.KEYCODE_0)
        KeyEvent.KEYCODE_SPACE -> 32
        KeyEvent.KEYCODE_SHIFT_LEFT -> 340
        KeyEvent.KEYCODE_SHIFT_RIGHT -> 344
        KeyEvent.KEYCODE_ESCAPE -> 256
        else -> null
    }

    fun glfwAction(event: KeyEvent): Int? = when (event.action) {
        KeyEvent.ACTION_DOWN -> if (event.repeatCount > 0) GLFW_REPEAT else GLFW_PRESS
        KeyEvent.ACTION_UP -> GLFW_RELEASE
        else -> null
    }

    fun glfwMods(event: KeyEvent): Int {
        var mods = 0
        if (event.isShiftPressed) mods = mods or MOD_SHIFT
        if (event.isCtrlPressed) mods = mods or MOD_CONTROL
        if (event.isAltPressed) mods = mods or MOD_ALT
        if (event.isMetaPressed) mods = mods or MOD_SUPER
        return mods
    }
}
