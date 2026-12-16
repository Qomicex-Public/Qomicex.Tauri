package com.tauri_app.qomicex_launcher

import android.view.KeyEvent

/** Android KeyEvent 到 GLFW 键码/动作/修饰键的集中映射。 */
object KeyMapping {
    const val GLFW_RELEASE = 0
    const val GLFW_PRESS = 1
    const val GLFW_REPEAT = 2

    const val MOD_SHIFT = 0x0001
    const val MOD_CONTROL = 0x0002
    const val MOD_ALT = 0x0004
    const val MOD_SUPER = 0x0008

    fun glfwKey(keyCode: Int): Int? = when (keyCode) {
        in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z -> 65 + (keyCode - KeyEvent.KEYCODE_A)
        in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> 48 + (keyCode - KeyEvent.KEYCODE_0)
        in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12 -> 290 + (keyCode - KeyEvent.KEYCODE_F1)
        KeyEvent.KEYCODE_SPACE -> 32
        KeyEvent.KEYCODE_ESCAPE, KeyEvent.KEYCODE_BACK -> 256
        KeyEvent.KEYCODE_ENTER -> 257
        KeyEvent.KEYCODE_TAB -> 258
        KeyEvent.KEYCODE_DEL -> 259
        KeyEvent.KEYCODE_FORWARD_DEL -> 261
        KeyEvent.KEYCODE_INSERT -> 260
        KeyEvent.KEYCODE_DPAD_RIGHT -> 262
        KeyEvent.KEYCODE_DPAD_LEFT -> 263
        KeyEvent.KEYCODE_DPAD_DOWN -> 264
        KeyEvent.KEYCODE_DPAD_UP -> 265
        KeyEvent.KEYCODE_PAGE_UP -> 266
        KeyEvent.KEYCODE_PAGE_DOWN -> 267
        KeyEvent.KEYCODE_MOVE_HOME -> 268
        KeyEvent.KEYCODE_MOVE_END -> 269
        KeyEvent.KEYCODE_SHIFT_LEFT -> 340
        KeyEvent.KEYCODE_SHIFT_RIGHT -> 344
        KeyEvent.KEYCODE_CTRL_LEFT -> 341
        KeyEvent.KEYCODE_CTRL_RIGHT -> 345
        KeyEvent.KEYCODE_ALT_LEFT -> 342
        KeyEvent.KEYCODE_ALT_RIGHT -> 346
        KeyEvent.KEYCODE_META_LEFT -> 343
        KeyEvent.KEYCODE_META_RIGHT -> 347
        KeyEvent.KEYCODE_NUMPAD_0 -> 320
        KeyEvent.KEYCODE_NUMPAD_1 -> 321
        KeyEvent.KEYCODE_NUMPAD_2 -> 322
        KeyEvent.KEYCODE_NUMPAD_3 -> 323
        KeyEvent.KEYCODE_NUMPAD_4 -> 324
        KeyEvent.KEYCODE_NUMPAD_5 -> 325
        KeyEvent.KEYCODE_NUMPAD_6 -> 326
        KeyEvent.KEYCODE_NUMPAD_7 -> 327
        KeyEvent.KEYCODE_NUMPAD_8 -> 328
        KeyEvent.KEYCODE_NUMPAD_9 -> 329
        KeyEvent.KEYCODE_NUMPAD_DOT -> 330
        KeyEvent.KEYCODE_NUMPAD_DIVIDE -> 331
        KeyEvent.KEYCODE_NUMPAD_MULTIPLY -> 332
        KeyEvent.KEYCODE_NUMPAD_SUBTRACT -> 333
        KeyEvent.KEYCODE_NUMPAD_ADD -> 334
        KeyEvent.KEYCODE_NUMPAD_ENTER -> 335
        KeyEvent.KEYCODE_MINUS -> 45
        KeyEvent.KEYCODE_EQUALS -> 61
        KeyEvent.KEYCODE_LEFT_BRACKET -> 91
        KeyEvent.KEYCODE_RIGHT_BRACKET -> 93
        KeyEvent.KEYCODE_BACKSLASH -> 92
        KeyEvent.KEYCODE_SEMICOLON -> 59
        KeyEvent.KEYCODE_APOSTROPHE -> 39
        KeyEvent.KEYCODE_GRAVE -> 96
        KeyEvent.KEYCODE_SLASH -> 47
        KeyEvent.KEYCODE_COMMA -> 44
        KeyEvent.KEYCODE_PERIOD -> 46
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

    /** 返回可打印 BMP 字符；带 Ctrl/Alt/Meta 的组合键不产生文本，避免快捷键被当输入。 */
    fun glfwChar(event: KeyEvent): Char? {
        if (event.action == KeyEvent.ACTION_UP) return null
        val mods = glfwMods(event)
        if (mods and (MOD_CONTROL or MOD_ALT or MOD_SUPER) != 0) return null
        val codePoint = event.getUnicodeChar(event.metaState)
        if (codePoint <= 0 || codePoint > 0xFFFF) return null
        if (Character.isISOControl(codePoint)) return null
        return codePoint.toChar()
    }
}
