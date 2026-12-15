package com.tauri_app.qomicex_launcher.overlay

import android.app.Activity
import android.view.KeyEvent
import android.view.ViewGroup
import android.widget.FrameLayout

/** 管理悬浮球与悬浮菜单的生命周期，并向菜单模块暴露宿主能力。 */
class GameOverlayHost(
    activity: Activity,
    private val root: FrameLayout,
    private val onReleaseGameInput: () -> Unit,
    private val onMenuVisibilityChanged: (Boolean) -> Unit = {},
) : OverlayModuleHost {
    private val ball = FloatingBallView(activity)
    private val menu = FloatingMenuView(activity, this)

    init {
        ball.onClick = { toggleMenu() }
        root.addView(
            ball,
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

    fun isMenuOpen(): Boolean = menu.visibility == android.view.View.VISIBLE

    fun toggleMenu() {
        if (isMenuOpen()) {
            closeMenu()
        } else {
            onReleaseGameInput()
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
        onReleaseGameInput()
    }

    override fun showMessage(message: String) {
        OverlayToast.show(root, message)
    }

    /** 菜单打开时消费游戏按键；返回键关闭菜单。 */
    fun handleKeyEvent(event: KeyEvent): Boolean {
        if (!isMenuOpen()) return false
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

    fun destroy() {
        val wasOpen = isMenuOpen()
        menu.destroy()
        root.removeView(menu)
        root.removeView(ball)
        if (wasOpen) {
            onMenuVisibilityChanged(false)
        }
    }
}
