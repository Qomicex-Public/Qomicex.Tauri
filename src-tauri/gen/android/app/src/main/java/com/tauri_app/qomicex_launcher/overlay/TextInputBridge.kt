package com.tauri_app.qomicex_launcher.overlay

import android.app.Activity
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

interface GameTextInputSink {
    fun sendKey(key: Int)
    fun sendChar(ch: Char)
}

class TextInputBridge(
    private val activity: Activity,
    root: FrameLayout,
    private val sink: GameTextInputSink,
    private val onOpenChanged: (Boolean) -> Unit,
) {
    private val editText = OverlayComponents.input(activity, "输入游戏文本")
    private val bar = OverlayComponents.row(activity)
    private var open = false
    private var sawIme = false

    init {
        editText.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_ACTION_DONE
        editText.setOnEditorActionListener { _, action, event ->
            when {
                action == EditorInfo.IME_ACTION_DONE -> submit(true)
                event?.keyCode != android.view.KeyEvent.KEYCODE_ENTER -> return@setOnEditorActionListener false
                event.action == android.view.KeyEvent.ACTION_UP -> submit(true)
            }
            true
        }
        bar.visibility = View.GONE
        bar.setBackgroundColor(OverlayTheme.palette.background)
        bar.addView(editText, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        bar.addView(OverlayComponents.button(activity, "输入") { submit(false) })
        bar.addView(OverlayComponents.button(activity, "回车") { submit(true) })
        bar.addView(OverlayComponents.button(activity, "取消", OverlayComponents.ButtonVariant.Outline) { close() })
        val margin = OverlayTheme.dp(activity, 12f).toInt()
        root.addView(bar, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.TOP,
        ).apply { setMargins(margin, margin, margin, 0) })
        ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
            val visible = insets.isVisible(WindowInsetsCompat.Type.ime())
            if (visible) {
                sawIme = true
            } else if (sawIme && open) {
                sawIme = false
                editText.post { if (open) close() }
            }
            insets
        }
    }

    fun toggle() {
        if (open) close() else open()
    }

    fun open() {
        if (open) return
        open = true
        sawIme = false
        bar.visibility = View.VISIBLE
        bar.bringToFront()
        editText.requestFocus()
        onOpenChanged(true)
        editText.post {
            if (!open) return@post
            val imm = activity.getSystemService(InputMethodManager::class.java)
            imm?.showSoftInput(editText, InputMethodManager.SHOW_IMPLICIT)
        }
    }

    fun close() {
        if (!open) return
        open = false
        sawIme = false
        val imm = activity.getSystemService(InputMethodManager::class.java)
        imm?.hideSoftInputFromWindow(editText.windowToken, 0)
        editText.clearFocus()
        bar.visibility = View.GONE
        editText.text.clear()
        onOpenChanged(false)
    }

    fun destroy() {
        close()
        (bar.parent as? ViewGroup)?.removeView(bar)
    }

    fun isOpen(): Boolean = open

    private fun submit(enter: Boolean) {
        if (!open) return
        val text = editText.text.toString()
        close()
        sink.sendText(text, enter)
    }
}

internal fun GameTextInputSink.sendText(text: String, enter: Boolean) {
    for (ch in text) {
        if (!Character.isISOControl(ch)) sendChar(ch)
    }
    if (enter) sendKey(257)
}
