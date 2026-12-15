package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.AttributeSet
import android.util.TypedValue
import android.view.MotionEvent
import android.view.View
import com.tauri_app.qomicex_launcher.R
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.hypot

interface VirtualControllerSink {
    fun sendKey(key: Int, action: Int)
    fun sendMouseButton(button: Int, action: Int)
    fun sendCursorPosAbsolute(x: Float, y: Float)
    fun sendCursorPosRelative(dx: Float, dy: Float)
    fun sendScroll(dy: Double)
    fun isGrabbing(): Boolean
}

/** FCL 风格的移动端虚拟按键与触控鼠标，支持多指组合、抓取态与布局编辑。 */
class VirtualControllerView @JvmOverloads constructor(
    context: Context,
    private val sink: VirtualControllerSink,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    private class KeyButton(
        val id: String,
        val label: String,
        val glfwKey: Int,
        val defaultX: Float,
        val defaultY: Float,
        val defaultW: Float,
        val defaultH: Float,
    ) {
        var nx = defaultX
        var ny = defaultY
        var nw = defaultW
        var nh = defaultH
        val rect = RectF()
        var held = false
    }

    private val settings = OverlaySettings.get(context)
    private val main = Handler(Looper.getMainLooper())
    private val density = resources.displayMetrics.density
    private val buttons = buildButtons()
    private val pointerButtons = mutableMapOf<Int, KeyButton>()
    private var settingsListening = false
    private val settingsListener: (String) -> Unit = { applySettings() }

    private var editMode = false
    private var scale = 1f
    private var editDragButton: KeyButton? = null
    private var editDragOffsetX = 0f
    private var editDragOffsetY = 0f

    private var mousePointerId = -1
    private var rightPointerId = -1
    private var twoFingerActive = false
    private var mouseDownX = 0f
    private var mouseDownY = 0f
    private var mouseLastX = 0f
    private var mouseLastY = 0f
    private var mouseDownTime = 0L
    private var mouseMoved = false
    private var rightLastY = 0f
    private var scrollAccum = 0f
    private var leftClickPending = false
    private val leftReleaseRunnable = Runnable {
        if (leftClickPending) {
            leftClickPending = false
            sink.sendMouseButton(0, KEY_RELEASE)
        }
    }

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    }
    private val hintPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        textSize = sp(13f)
        color = OverlayTheme.palette.foreground
    }

    init {
        setWillNotDraw(false)
        applySettings()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (!settingsListening) {
            settings.addListener(settingsListener)
            settingsListening = true
        }
        applySettings()
    }

    override fun onDetachedFromWindow() {
        if (settingsListening) {
            settings.removeListener(settingsListener)
            settingsListening = false
        }
        releaseAll()
        super.onDetachedFromWindow()
    }

    private fun buildButtons(): List<KeyButton> {
        val list = mutableListOf<KeyButton>()
        for (index in 0 until 9) {
            list.add(
                KeyButton(
                    id = "hotbar_${index + 1}",
                    label = "${index + 1}",
                    glfwKey = 49 + index,
                    defaultX = 0.30f + index * 0.05f,
                    defaultY = 0.06f,
                    defaultW = 0.042f,
                    defaultH = 0.07f,
                ),
            )
        }
        list.add(KeyButton("esc", "Esc", 256, 0.955f, 0.06f, 0.034f, 0.07f))
        list.add(KeyButton("w", "W", 87, 0.16f, 0.52f, 0.07f, 0.09f))
        list.add(KeyButton("a", "A", 65, 0.08f, 0.62f, 0.07f, 0.09f))
        list.add(KeyButton("s", "S", 83, 0.16f, 0.62f, 0.07f, 0.09f))
        list.add(KeyButton("d", "D", 68, 0.24f, 0.62f, 0.07f, 0.09f))
        list.add(KeyButton("shift", "Shift", 340, 0.08f, 0.76f, 0.14f, 0.09f))
        list.add(KeyButton("e", "E", 69, 0.56f, 0.40f, 0.07f, 0.08f))
        list.add(KeyButton("q", "Q", 81, 0.64f, 0.40f, 0.07f, 0.08f))
        list.add(KeyButton("f3", "F3", 292, 0.72f, 0.40f, 0.07f, 0.08f))
        list.add(KeyButton("space", "Space", 32, 0.62f, 0.80f, 0.16f, 0.10f))
        return list
    }

    private fun applySettings() {
        val enabled = settings.virtualControllerEnabled
        editMode = enabled && settings.virtualControllerEditMode
        scale = settings.virtualControllerScale
        alpha = settings.virtualControllerOpacity
        visibility = if (enabled) VISIBLE else GONE
        loadLayout()
        rebuildRects()
        if (!enabled || !editMode) {
            editDragButton = null
        }
        invalidate()
    }

    private fun loadLayout() {
        for (button in buttons) {
            button.nx = button.defaultX
            button.ny = button.defaultY
            button.nw = button.defaultW
            button.nh = button.defaultH
        }
        val raw = settings.virtualControllerLayout
        if (raw.isBlank()) return
        try {
            val json = JSONObject(raw)
            for (button in buttons) {
                val array = json.optJSONArray(button.id) ?: continue
                if (array.length() < 4) continue
                val nx = array.optDouble(0, button.nx.toDouble()).toFloat()
                val ny = array.optDouble(1, button.ny.toDouble()).toFloat()
                val nw = array.optDouble(2, button.nw.toDouble()).toFloat()
                val nh = array.optDouble(3, button.nh.toDouble()).toFloat()
                if (!nx.isFinite() || !ny.isFinite() || !nw.isFinite() || !nh.isFinite()) continue
                button.nx = nx.coerceIn(0f, 1f)
                button.ny = ny.coerceIn(0f, 1f)
                button.nw = nw.coerceIn(0.03f, 0.4f)
                button.nh = nh.coerceIn(0.04f, 0.3f)
            }
        } catch (_: Exception) {
            // 损坏的布局记录回退到默认布局。
        }
    }

    private fun persistLayout() {
        val json = JSONObject()
        for (button in buttons) {
            json.put(
                button.id,
                JSONArray()
                    .put(button.nx.toDouble())
                    .put(button.ny.toDouble())
                    .put(button.nw.toDouble())
                    .put(button.nh.toDouble()),
            )
        }
        settings.virtualControllerLayout = json.toString()
    }

    private fun rebuildRects() {
        if (width <= 0 || height <= 0) return
        for (button in buttons) {
            val centerX = (button.nx + button.nw / 2f) * width
            val centerY = (button.ny + button.nh / 2f) * height
            val w = (button.nw * width * scale).coerceAtLeast(sp(24f))
            val h = (button.nh * height * scale).coerceAtLeast(sp(24f))
            val left = (centerX - w / 2f).coerceIn(0f, (width - w).coerceAtLeast(0f))
            val top = (centerY - h / 2f).coerceIn(0f, (height - h).coerceAtLeast(0f))
            button.rect.set(left, top, left + w, top + h)
        }
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        rebuildRects()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val palette = OverlayTheme.palette
        borderPaint.strokeWidth = 1f * density
        for (button in buttons) {
            val radius = 8f * density
            fillPaint.color = if (button.held) palette.primary else palette.card
            borderPaint.color = if (editMode) palette.primary else if (button.held) palette.primary else palette.border
            borderPaint.strokeWidth = if (editMode) 2f * density else 1f * density
            canvas.drawRoundRect(button.rect, radius, radius, fillPaint)
            canvas.drawRoundRect(button.rect, radius, radius, borderPaint)
            textPaint.color = if (button.held) palette.primaryForeground else palette.foreground
            textPaint.textSize = when {
                button.label.length <= 1 -> sp(16f)
                button.label.length <= 2 -> sp(13f)
                else -> sp(11f)
            }
            val baseline = button.rect.centerY() - (textPaint.ascent() + textPaint.descent()) / 2f
            canvas.drawText(button.label, button.rect.centerX(), baseline, textPaint)
        }
        if (editMode) {
            val hint = context.getString(R.string.overlay_controller_edit_hint)
            canvas.drawText(hint, width / 2f, sp(28f), hintPaint)
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (visibility != VISIBLE) return false
        if (editMode) return handleEditTouch(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> handlePointerDown(event, 0)
            MotionEvent.ACTION_POINTER_DOWN -> handlePointerDown(event, event.actionIndex)
            MotionEvent.ACTION_MOVE -> handleMove(event)
            MotionEvent.ACTION_POINTER_UP -> handlePointerUp(event, event.actionIndex, false)
            MotionEvent.ACTION_UP -> handlePointerUp(event, event.actionIndex, true)
            MotionEvent.ACTION_CANCEL -> releaseAll()
        }
        return true
    }

    private fun handlePointerDown(event: MotionEvent, index: Int) {
        val pointerId = event.getPointerId(index)
        val x = event.getX(index)
        val y = event.getY(index)
        val button = findButton(x, y)
        if (button != null) {
            pointerButtons[pointerId] = button
            if (!button.held) {
                button.held = true
                sink.sendKey(button.glfwKey, KEY_PRESS)
                invalidate()
            }
            return
        }
        if (mousePointerId == -1) {
            mousePointerId = pointerId
            mouseDownX = x
            mouseDownY = y
            mouseLastX = x
            mouseLastY = y
            mouseDownTime = SystemClock.uptimeMillis()
            mouseMoved = false
            if (!sink.isGrabbing()) {
                sink.sendCursorPosAbsolute(x, y)
            }
            return
        }
        if (!twoFingerActive) {
            val elapsed = SystemClock.uptimeMillis() - mouseDownTime
            val distance = hypot((x - mouseDownX).toDouble(), (y - mouseDownY).toDouble())
            if (!mouseMoved && elapsed < 250L && distance < 24f * density) {
                clickLeft()
            }
            twoFingerActive = true
            rightPointerId = pointerId
            rightLastY = y
            scrollAccum = 0f
            sink.sendMouseButton(1, KEY_PRESS)
        }
    }

    private fun handleMove(event: MotionEvent) {
        val step = 60f * density
        for (index in 0 until event.pointerCount) {
            val pointerId = event.getPointerId(index)
            val x = event.getX(index)
            val y = event.getY(index)
            if (twoFingerActive && pointerId == rightPointerId) {
                val dy = y - rightLastY
                rightLastY = y
                scrollAccum += dy
                while (scrollAccum >= step) {
                    sink.sendScroll(1.0)
                    scrollAccum -= step
                }
                while (scrollAccum <= -step) {
                    sink.sendScroll(-1.0)
                    scrollAccum += step
                }
            } else if (pointerId == mousePointerId) {
                if (!twoFingerActive) {
                    val dx = x - mouseLastX
                    val dy = y - mouseLastY
                    if (hypot((x - mouseDownX).toDouble(), (y - mouseDownY).toDouble()) > 24f * density) {
                        mouseMoved = true
                    }
                    if (sink.isGrabbing()) {
                        sink.sendCursorPosRelative(dx, dy)
                    } else {
                        sink.sendCursorPosAbsolute(x, y)
                    }
                }
                mouseLastX = x
                mouseLastY = y
            }
        }
    }

    private fun handlePointerUp(event: MotionEvent, index: Int, finalUp: Boolean) {
        val pointerId = event.getPointerId(index)
        val x = event.getX(index)
        val y = event.getY(index)
        val button = pointerButtons.remove(pointerId)
        if (button != null) {
            if (button.held) {
                button.held = false
                sink.sendKey(button.glfwKey, KEY_RELEASE)
                invalidate()
            }
            return
        }
        if (pointerId == rightPointerId) {
            if (twoFingerActive) {
                twoFingerActive = false
                rightPointerId = -1
                sink.sendMouseButton(1, KEY_RELEASE)
            }
            return
        }
        if (pointerId == mousePointerId) {
            if (!twoFingerActive) {
                val elapsed = SystemClock.uptimeMillis() - mouseDownTime
                val distance = hypot((x - mouseDownX).toDouble(), (y - mouseDownY).toDouble())
                if (!mouseMoved && elapsed < 250L && distance < 24f * density) {
                    clickLeft()
                }
            }
            mousePointerId = -1
            mouseLastX = x
            mouseLastY = y
            if (twoFingerActive) {
                twoFingerActive = false
                if (rightPointerId != -1) {
                    rightPointerId = -1
                    sink.sendMouseButton(1, KEY_RELEASE)
                }
            }
        }
        if (finalUp) {
            releaseButtonPointers()
        }
    }

    private fun handleEditTouch(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                val button = findButton(event.x, event.y) ?: return true
                editDragButton = button
                editDragOffsetX = event.x - button.rect.left
                editDragOffsetY = event.y - button.rect.top
            }
            MotionEvent.ACTION_MOVE -> {
                val button = editDragButton ?: return true
                if (width <= 0 || height <= 0) return true
                val left = (event.x - editDragOffsetX).coerceIn(0f, (width - button.rect.width()).coerceAtLeast(0f))
                val top = (event.y - editDragOffsetY).coerceIn(0f, (height - button.rect.height()).coerceAtLeast(0f))
                val savedScale = scale
                scale = 1f
                button.nx = (left / width).coerceIn(0f, 1f)
                button.ny = (top / height).coerceIn(0f, 1f)
                button.nw = (button.rect.width() / width).coerceIn(0.03f, 0.4f)
                button.nh = (button.rect.height() / height).coerceIn(0.04f, 0.3f)
                scale = savedScale
                rebuildRects()
                invalidate()
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                if (editDragButton != null) {
                    editDragButton = null
                    persistLayout()
                }
            }
        }
        return true
    }

    private fun clickLeft() {
        if (leftClickPending) {
            main.removeCallbacks(leftReleaseRunnable)
            leftClickPending = false
            sink.sendMouseButton(0, KEY_RELEASE)
        }
        sink.sendMouseButton(0, KEY_PRESS)
        leftClickPending = true
        main.postDelayed(leftReleaseRunnable, 50L)
    }

    fun releaseAll() {
        releaseButtonPointers()
        if (leftClickPending) {
            main.removeCallbacks(leftReleaseRunnable)
            leftClickPending = false
            sink.sendMouseButton(0, KEY_RELEASE)
        }
        if (mousePointerId != -1 || rightPointerId != -1 || twoFingerActive) {
            if (twoFingerActive) {
                sink.sendMouseButton(1, KEY_RELEASE)
            }
            mousePointerId = -1
            rightPointerId = -1
            twoFingerActive = false
        }
        editDragButton = null
        invalidate()
    }

    private fun releaseButtonPointers() {
        if (pointerButtons.isNotEmpty()) {
            for (button in pointerButtons.values) {
                if (button.held) {
                    button.held = false
                    sink.sendKey(button.glfwKey, KEY_RELEASE)
                }
            }
            pointerButtons.clear()
            invalidate()
        }
        // 防止异常路径留下未释放的按下态。
        for (button in buttons) {
            if (button.held) {
                button.held = false
                sink.sendKey(button.glfwKey, KEY_RELEASE)
            }
        }
    }

    private fun findButton(x: Float, y: Float): KeyButton? {
        for (index in buttons.indices.reversed()) {
            val button = buttons[index]
            if (button.rect.contains(x, y)) return button
        }
        return null
    }

    private fun sp(value: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, value, resources.displayMetrics)

    private companion object {
        const val KEY_RELEASE = 0
        const val KEY_PRESS = 1
    }
}
