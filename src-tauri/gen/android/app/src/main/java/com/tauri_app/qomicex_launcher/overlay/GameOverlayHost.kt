package com.tauri_app.qomicex_launcher.overlay

import android.app.Activity
import android.graphics.Color
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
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
    private val onReturnToLauncher: () -> Unit = {},
    private val onStopGame: () -> Unit = {},
    private val onQuickInput: (String) -> Unit = {},
) : OverlayModuleHost {
    private val settings = OverlaySettings.get(activity)
    private val inputMethodManager = activity.getSystemService(InputMethodManager::class.java)
    private val controller = VirtualControllerView(activity, controllerSink)
    private val performanceHud = PerformanceHudView(activity)
    private val pointerCursor = PointerCursorView(activity)
    private var pendingQuickInput: Runnable? = null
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
            performanceHud,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        root.addView(
            pointerCursor,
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
            menu.open(ball.isLeftSide())
            onMenuVisibilityChanged(true)
        }
    }

    override fun closeMenu() {
        hideSoftInput()
        if (!isMenuOpen()) return
        menu.close()
        onMenuVisibilityChanged(false)
    }

    private fun hideSoftInput() {
        root.findFocus()?.clearFocus()
        inputMethodManager?.hideSoftInputFromWindow(root.windowToken, 0)
    }

    override fun releaseGameInput() {
        controller.releaseAll()
        onReleaseGameInput()
    }

    override fun showMessage(message: String) {
        OverlayToast.show(root, message)
    }

    override fun returnToLauncher() {
        closeMenu()
        onReturnToLauncher()
    }

    override fun stopGame() {
        closeMenu()
        onStopGame()
    }

    fun setSuspended(suspended: Boolean) {
        if (suspended) {
            pendingQuickInput?.let { root.removeCallbacks(it) }
            pendingQuickInput = null
            hideSoftInput()
            pointerCursor.showAt(0f, 0f, false)
            if (textInput.isOpen()) {
                textInput.close()
            }
        }
        performanceHud.setPaused(suspended)
    }

    fun updatePointerCursor(x: Float, y: Float, visible: Boolean) {
        pointerCursor.showAt(x, y, visible)
    }

    override fun sendQuickInput(text: String) {
        if (text.isBlank()) return
        closeMenu()
        releaseGameInput()
        pendingQuickInput?.let { root.removeCallbacks(it) }
        val runnable = Runnable {
            pendingQuickInput = null
            onQuickInput(text)
        }
        pendingQuickInput = runnable
        root.postDelayed(runnable, 80L)
    }

    /** 菜单打开时消费游戏按键；返回键关闭菜单，软键盘打开时先关闭软键盘。 */
    fun handleKeyEvent(event: KeyEvent): Boolean {
        if (isMenuOpen()) {
            if (event.keyCode == KeyEvent.KEYCODE_VOLUME_UP ||
                event.keyCode == KeyEvent.KEYCODE_VOLUME_DOWN ||
                event.keyCode == KeyEvent.KEYCODE_VOLUME_MUTE
            ) {
                return false
            }
            if (event.keyCode == KeyEvent.KEYCODE_BACK) {
                if (event.action == KeyEvent.ACTION_UP) {
                    if (root.findFocus() is EditText) {
                        hideSoftInput()
                    } else {
                        closeMenu()
                    }
                }
                return true
            }
            if (root.findFocus() is EditText) return false
            return true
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
        pendingQuickInput?.let { root.removeCallbacks(it) }
        pendingQuickInput = null
        hideSoftInput()
        performanceHud.setPaused(true)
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
        root.removeView(pointerCursor)
        root.removeView(performanceHud)
        root.removeView(controller)
        if (wasOpen) {
            onMenuVisibilityChanged(false)
        }
    }
}
