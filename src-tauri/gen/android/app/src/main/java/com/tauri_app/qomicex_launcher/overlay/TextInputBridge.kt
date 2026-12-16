package com.tauri_app.qomicex_launcher.overlay

import android.app.Activity
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

interface GameTextInputSink {
    fun sendKey(key: Int)
    fun sendChar(ch: Char)
}

/** 隐藏 EditText 承接系统输入法，只提交已确认文本并按差量转换为游戏输入。 */
class TextInputBridge(
    private val activity: Activity,
    root: FrameLayout,
    private val sink: GameTextInputSink,
    private val onOpenChanged: (Boolean) -> Unit,
) : TextWatcher {
    private val main = Handler(Looper.getMainLooper())
    private val editText = EditText(activity)
    private var open = false
    private var suppress = false
    private var lastCommitted = ""
    private var sawIme = false

    private val processRunnable = Runnable { processCommitted() }

    init {
        editText.apply {
            background = null
            setTextColor(Color.TRANSPARENT)
            setHintTextColor(Color.TRANSPARENT)
            isCursorVisible = false
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
            setSingleLine(false)
            isFocusable = true
            isFocusableInTouchMode = true
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            setPadding(0, 0, 0, 0)
            addTextChangedListener(this@TextInputBridge)
        }
        root.addView(editText, FrameLayout.LayoutParams(1, 1))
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
        suppress = true
        editText.text.clear()
        suppress = false
        lastCommitted = ""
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
        main.removeCallbacks(processRunnable)
        val imm = activity.getSystemService(InputMethodManager::class.java)
        imm?.hideSoftInputFromWindow(editText.windowToken, 0)
        editText.clearFocus()
        suppress = true
        editText.text.clear()
        suppress = false
        lastCommitted = ""
        onOpenChanged(false)
    }

    fun destroy() {
        close()
        main.removeCallbacks(processRunnable)
        editText.removeTextChangedListener(this)
        (editText.parent as? ViewGroup)?.removeView(editText)
    }

    fun isOpen(): Boolean = open

    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit

    override fun afterTextChanged(s: Editable?) {
        if (suppress || !open) return
        main.removeCallbacks(processRunnable)
        main.post(processRunnable)
    }

    private fun processCommitted() {
        if (!open) return
        val editable = editText.text ?: return
        val raw = editable.toString()
        val composeStart = BaseInputConnection.getComposingSpanStart(editable)
        val composeEnd = BaseInputConnection.getComposingSpanEnd(editable)
        val committed = if (composeStart >= 0 && composeEnd > composeStart && composeEnd <= raw.length) {
            raw.removeRange(composeStart, composeEnd)
        } else {
            raw
        }
        if (committed == lastCommitted) return
        val diff = TextInputDiff.compute(lastCommitted, committed)
        lastCommitted = committed
        repeat(diff.deleteCount) {
            sink.sendKey(GLFW_KEY_BACKSPACE)
        }
        for (ch in diff.inserted) {
            when {
                ch == '\n' || ch == '\r' -> sink.sendKey(GLFW_KEY_ENTER)
                Character.isISOControl(ch) -> Unit
                else -> sink.sendChar(ch)
            }
        }
    }

    private companion object {
        const val GLFW_KEY_BACKSPACE = 259
        const val GLFW_KEY_ENTER = 257
    }
}

internal object TextInputDiff {
    data class Result(val deleteCount: Int, val inserted: String)

    fun compute(old: String, next: String): Result {
        val minLength = minOf(old.length, next.length)
        var prefix = 0
        while (prefix < minLength && old[prefix] == next[prefix]) {
            prefix += 1
        }
        var suffix = 0
        while (suffix < minLength - prefix &&
            old[old.length - 1 - suffix] == next[next.length - 1 - suffix]
        ) {
            suffix += 1
        }
        return Result(
            deleteCount = old.length - prefix - suffix,
            inserted = next.substring(prefix, next.length - suffix),
        )
    }
}
