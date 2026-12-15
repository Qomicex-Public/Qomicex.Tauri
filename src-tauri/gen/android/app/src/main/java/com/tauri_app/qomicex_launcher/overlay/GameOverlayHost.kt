package com.tauri_app.qomicex_launcher.overlay

import android.app.Activity
import android.graphics.Color
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.FrameLayout

/** 管理悬浮球、悬浮菜单、软键盘与输入拦截层的生命周期，并向菜单模块暴露宿主能力。 */
class GameOverlayHost(
    activity: Activity,
    private val root: FrameLayout,
    textInputSink: GameTextInputSink,
    controllerSink: VirtualControllerSink,
    private val onReleaseGameInput: () -> Unit,
    private val onMenuVisibilityChanged: (Boolean) -> Unit = {},
) : OverlayModuleHost {
    private val settings = OverlaySettings.get(activity)
    private val controller = VirtualControllerView(activity, controllerSink)
    private val blocker = View(activity).apply {
        setBackgroundColor(Color.TRANSPARENT)
        isClickable = true
        visibility = View.GONE
        setOnTouchListener { _, _ -> true }
    }
    private val ball = FloatingBallView(activity)
    private val keyboardButton = FloatingInputButtonView(activity)
    private val menu = FloatingMenuView(activity, this)
    private val textInput = TextInputBridge(
        activity,
        root,
        textInputSink,
    ) { open ->
        blocker.visibility = if (open) View.VISIBLE else View.GONE
        keyboardButton.setActive(open)
        if (open) {
            releaseGameInput()
        }
    }

    private val settingsListener: (String) -> Unit = {
        keyboardButton.visibility = if (settings.virtualControllerEnabled) View.GONE else View.VISIBLE
    }

    init {
        ball.onClick = { toggleMenu() }
        keyboardButton.onClick = { textInput.toggle() }
        keyboardButton.visibility = if (settings.virtualControllerEnabled) View.GONE else View.VISIBLE
        settings.addListener(settingsListener)
        root.addView(
            controller,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        root.addView(
            blocker,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        root.addView(
            ball,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        root.addView(
            keyboardButton,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        root.addView(
            menu,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
    }

    fun isMenuOpen(): Boolean = menu.visibility == View.VISIBLE

    fun isKeyboardOpen(): Boolean = textInput.isOpen()

    fun closeKeyboard() {
        textInput.close()
    }

    fun toggleKeyboard() {
        if (!isMenuOpen()) {
            textInput.toggle()
        }
    }

    fun toggleMenu() {
        if (isMenuOpen()) {
            closeMenu()
        } else {
            if (textInput.isOpen()) {
                textInput.close()
            }
            releaseGameInput()
            menu.open()
            onMenuVisibilityChanged(true)
        }
    }

    override fun closeMenu() {
        if (!isMenuOpen()) return
        menu.close()
        onMenuVisibilityChanged(false)
    }

    override fun releaseGameInput() {
        controller.releaseAll()
        onReleaseGameInput()
    }

    override fun showMessage(message: String) {
        OverlayToast.show(root, message)
    }

    /** 菜单打开时消费游戏按键；返回键关闭菜单，软键盘打开时先关闭软键盘。 */
    fun handleKeyEvent(event: KeyEvent): Boolean {
        if (isMenuOpen()) {
            if (event.keyCode != KeyEvent.KEYCODE_BACK &&
                event.keyCode != KeyEvent.KEYCODE_VOLUME_UP &&
                event.keyCode != KeyEvent.KEYCODE_VOLUME_DOWN &&
                event.keyCode != KeyEvent.KEYCODE_VOLUME_MUTE &&
                root.findFocus() is EditText
            ) {
                return false
            }
            when (event.keyCode) {
                KeyEvent.KEYCODE_VOLUME_UP,
                KeyEvent.KEYCODE_VOLUME_DOWN,
                KeyEvent.KEYCODE_VOLUME_MUTE,
                -> return false
                KeyEvent.KEYCODE_BACK -> {
                    if (event.action == KeyEvent.ACTION_UP) {
                        closeMenu()
                    }
                    return true
                }
                else -> return true
            }
        }
        if (textInput.isOpen() && event.keyCode == KeyEvent.KEYCODE_BACK) {
            if (event.action == KeyEvent.ACTION_UP) {
                textInput.close()
            }
            return true
        }
        return false
    }

    fun destroy() {
        settings.removeListener(settingsListener)
        if (textInput.isOpen()) {
            textInput.close()
        }
        textInput.destroy()
        val wasOpen = isMenuOpen()
        controller.releaseAll()
        menu.destroy()
        root.removeView(menu)
        root.removeView(keyboardButton)
        root.removeView(ball)
        root.removeView(blocker)
        root.removeView(controller)
        if (wasOpen) {
            onMenuVisibilityChanged(false)
        }
    }
}
