package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.AttributeSet
import android.util.TypedValue
import android.view.MotionEvent
import android.view.View
import com.tauri_app.qomicex_launcher.R
import kotlin.math.hypot

interface VirtualControllerSink {
    fun sendKey(key: Int, action: Int)
    fun sendMouseButton(button: Int, action: Int)
    fun sendCursorPosAbsolute(x: Float, y: Float)
    fun sendCursorPosRelative(dx: Float, dy: Float)
    fun sendScroll(dy: Double)
    fun toggleKeyboard()
    fun isGrabbing(): Boolean
}

/** FCL 风格的移动端虚拟按键与触控鼠标，支持多指组合、抓取态、物品栏直点和按键自定义。 */
class VirtualControllerView @JvmOverloads constructor(
    context: Context,
    private val sink: VirtualControllerSink,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    private val settings = OverlaySettings.get(context)
    private val main = Handler(Looper.getMainLooper())
    private val density = resources.displayMetrics.density
    private var buttons: List<ControllerButtonConfig> = VirtualControllerLayout.defaults()
    private val pointerButtons = mutableMapOf<Int, ControllerButtonConfig>()
    private var settingsListening = false
    private val settingsListener: (String) -> Unit = { applySettings() }

    private var editMode = false
    private var scale = 1f
    private var editDragButton: ControllerButtonConfig? = null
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
    private var dragMousePressed = false
    private var hotbarPointerId = -1
    private var hotbarSlot = -1
    private var hotbarDownX = 0f
    private var hotbarDownY = 0f
    private var hotbarLongPressFired = false
    private var hotbarLongPressRunnable: Runnable? = null
    private var lastHotbarSlot = -1
    private var lastHotbarTapTime = 0L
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
        color = Color.WHITE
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

    private fun applySettings() {
        val enabled = settings.virtualControllerEnabled
        editMode = enabled && settings.virtualControllerEditMode
        scale = settings.virtualControllerScale
        alpha = settings.virtualControllerOpacity
        visibility = if (enabled) VISIBLE else GONE
        buttons = VirtualControllerLayout.parse(settings.virtualControllerLayout)
        rebuildRects()
        if (!enabled || !editMode) {
            editDragButton = null
        }
        invalidate()
    }

    private fun persistLayout() {
        settings.virtualControllerLayout = VirtualControllerLayout.encode(buttons)
    }

    private fun rebuildRects() {
        if (width <= 0 || height <= 0) return
        for (button in buttons) {
            val centerX = (button.nx + button.nw / 2f) * width
            val centerY = (button.ny + button.nh / 2f) * height
            val scaledWidth = (button.nw * width * scale).coerceAtLeast(sp(24f))
            val h = (button.nh * height * scale).coerceAtLeast(sp(24f))
            val w = if (button.shape == ButtonShape.CIRCLE) h else scaledWidth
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
        val primary = OverlayTheme.palette.primary
        for (button in buttons) {
            val opacity = button.opacity.coerceIn(0.2f, 1f)
            val radius = when (button.shape) {
                ButtonShape.CIRCLE -> button.rect.height() / 2f
                ButtonShape.RECTANGLE -> 0f
                ButtonShape.ROUNDED -> 10f * density
            }
            fillPaint.color = if (button.held) {
                Color.argb(
                    (205 * opacity).toInt().coerceIn(0, 255),
                    Color.red(primary),
                    Color.green(primary),
                    Color.blue(primary),
                )
            } else {
                Color.argb((54 * opacity).toInt().coerceIn(0, 255), 10, 14, 20)
            }
            canvas.drawRoundRect(button.rect, radius, radius, fillPaint)
            if (settings.controllerShowBorder || button.held || editMode) {
                borderPaint.color = Color.argb(
                    ((if (button.held || editMode) 220 else 145) * opacity).toInt().coerceIn(0, 255),
                    255,
                    255,
                    255,
                )
                borderPaint.strokeWidth = if (editMode) 2f * density else 1.2f * density
                canvas.drawRoundRect(button.rect, radius, radius, borderPaint)
            }

            textPaint.color = Color.argb(
                (255 * opacity).toInt().coerceIn(0, 255),
                255,
                255,
                255,
            )
            textPaint.textSize = when {
                button.label.length <= 1 -> sp(16f)
                button.label.length <= 2 -> sp(13f)
                button.label.length <= 4 -> sp(10.5f)
                else -> sp(9f)
            }
            val baseline = button.rect.centerY() - (textPaint.ascent() + textPaint.descent()) / 2f
            canvas.drawText(button.label, button.rect.centerX(), baseline, textPaint)
        }
        if (editMode) {
            val hint = context.getString(R.string.overlay_controller_edit_hint)
            canvas.drawText(hint, width / 2f, sp(32f), hintPaint)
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
            if (button.kind == ControllerButtonKind.KEYBOARD) {
                sink.toggleKeyboard()
                return
            }
            pointerButtons[pointerId] = button
            pressButton(button)
            return
        }
        if (handleHotbarDown(pointerId, x, y)) return
        if (!settings.gestureEnabled) return
        if (settings.disableLeftHalfTouch && width > 0 && x < width / 2f) return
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
                if (settings.mouseControlMode == MouseControlMode.DRAG) {
                    dragMousePressed = true
                    sink.sendMouseButton(0, KEY_PRESS)
                }
            } else if (settings.gestureMode == TouchGestureMode.BUILD) {
                sink.sendCursorPosAbsolute(x, y)
            }
            return
        }
        if (!twoFingerActive) {
            if (settings.disableBedrockGestures) return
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

    private fun pressButton(button: ControllerButtonConfig) {
        if (button.held) return
        button.held = true
        triggerHaptic()
        when (button.kind) {
            ControllerButtonKind.KEY -> sink.sendKey(button.key, KEY_PRESS)
            ControllerButtonKind.MOUSE_LEFT,
            ControllerButtonKind.MOUSE_RIGHT,
            ControllerButtonKind.MOUSE_MIDDLE,
            -> sink.sendMouseButton(button.key, KEY_PRESS)
            ControllerButtonKind.KEYBOARD -> Unit
        }
        invalidate()
    }

    private fun triggerHaptic() {
        OverlayHaptics.perform(this, settings)
    }

    private fun releaseButton(button: ControllerButtonConfig) {
        if (!button.held) return
        button.held = false
        when (button.kind) {
            ControllerButtonKind.KEY -> sink.sendKey(button.key, KEY_RELEASE)
            ControllerButtonKind.MOUSE_LEFT,
            ControllerButtonKind.MOUSE_RIGHT,
            ControllerButtonKind.MOUSE_MIDDLE,
            -> sink.sendMouseButton(button.key, KEY_RELEASE)
            ControllerButtonKind.KEYBOARD -> Unit
        }
        invalidate()
    }

    /** 抓取态下直接点击底部物品栏区域切换 1-9 槽位，不需要顶部数字键。 */
    private fun cancelHotbarLongPress() {
        hotbarLongPressRunnable?.let { main.removeCallbacks(it) }
        hotbarLongPressRunnable = null
    }

    private fun handleHotbarDown(pointerId: Int, x: Float, y: Float): Boolean {
        if (!sink.isGrabbing() || !settings.hotbarTapEnabled || width <= 0 || height <= 0) return false
        val bounds = OverlayHotbar.bounds(
            settings.hotbarCustomSize,
            settings.hotbarWidth,
            settings.hotbarHeight,
        )
        val slot = OverlayHotbar.slotAt(x / width, y / height, bounds)
        if (slot < 0) return false
        cancelHotbarLongPress()
        hotbarPointerId = pointerId
        hotbarSlot = slot
        hotbarDownX = x
        hotbarDownY = y
        hotbarLongPressFired = false
        if (settings.hotbarLongPressInventory) {
            val runnable = Runnable {
                if (hotbarPointerId == pointerId && !hotbarLongPressFired) {
                    hotbarLongPressFired = true
                    lastHotbarSlot = -1
                    tapKey(69)
                    triggerHaptic()
                }
            }
            hotbarLongPressRunnable = runnable
            main.postDelayed(runnable, settings.hotbarLongPressDelayMs.toLong())
        }
        return true
    }

    private fun tapKey(glfwKey: Int) {
        sink.sendKey(glfwKey, KEY_PRESS)
        main.postDelayed({ sink.sendKey(glfwKey, KEY_RELEASE) }, 40L)
    }

    private fun handleMove(event: MotionEvent) {
        val step = 60f * density
        for (index in 0 until event.pointerCount) {
            val pointerId = event.getPointerId(index)
            val x = event.getX(index)
            val y = event.getY(index)
            if (pointerId == hotbarPointerId) {
                if (hypot((x - hotbarDownX).toDouble(), (y - hotbarDownY).toDouble()) > 24f * density) {
                    cancelHotbarLongPress()
                    hotbarPointerId = -1
                    hotbarSlot = -1
                    hotbarLongPressFired = false
                }
                continue
            }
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
                    if (sink.isGrabbing() && settings.gestureMode != TouchGestureMode.BUILD) {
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
            releaseButton(button)
            return
        }
        if (pointerId == hotbarPointerId) {
            cancelHotbarLongPress()
            val slot = hotbarSlot
            val longFired = hotbarLongPressFired
            val moved = hypot((x - hotbarDownX).toDouble(), (y - hotbarDownY).toDouble()) > 24f * density
            hotbarPointerId = -1
            hotbarSlot = -1
            hotbarLongPressFired = false
            if (!moved && !longFired && slot >= 0) {
                val now = SystemClock.uptimeMillis()
                if (settings.hotbarDoubleTapOffhand &&
                    lastHotbarSlot == slot &&
                    now - lastHotbarTapTime <= settings.hotbarDoubleTapWindowMs
                ) {
                    lastHotbarSlot = -1
                    lastHotbarTapTime = 0L
                    tapKey(70)
                    triggerHaptic()
                } else {
                    lastHotbarSlot = slot
                    lastHotbarTapTime = now
                    tapKey(49 + slot)
                    triggerHaptic()
                }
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
                if (dragMousePressed) {
                    dragMousePressed = false
                    sink.sendMouseButton(0, KEY_RELEASE)
                } else if (!mouseMoved && elapsed < 250L && distance < 24f * density) {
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
                var left = (event.x - editDragOffsetX).coerceIn(0f, (width - button.rect.width()).coerceAtLeast(0f))
                var top = (event.y - editDragOffsetY).coerceIn(0f, (height - button.rect.height()).coerceAtLeast(0f))
                if (settings.controllerEdgeSnap) {
                    val snapX = settings.controllerSnapDistance * width
                    val snapY = settings.controllerSnapDistance * height
                    if (left <= snapX) {
                        left = 0f
                    } else if (left + button.rect.width() >= width - snapX) {
                        left = (width - button.rect.width()).coerceAtLeast(0f)
                    }
                    if (top <= snapY) {
                        top = 0f
                    } else if (top + button.rect.height() >= height - snapY) {
                        top = (height - button.rect.height()).coerceAtLeast(0f)
                    }
                }
                button.nx = (left + button.rect.width() / 2f) / width - button.nw / 2f
                button.ny = (top + button.rect.height() / 2f) / height - button.nh / 2f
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
        cancelHotbarLongPress()
        hotbarPointerId = -1
        hotbarSlot = -1
        hotbarLongPressFired = false
        if (leftClickPending) {
            main.removeCallbacks(leftReleaseRunnable)
            leftClickPending = false
            sink.sendMouseButton(0, KEY_RELEASE)
        }
        if (dragMousePressed) {
            dragMousePressed = false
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
            val buttonsToRelease = pointerButtons.values.toList()
            pointerButtons.clear()
            for (button in buttonsToRelease) {
                releaseButton(button)
            }
        }
        for (button in buttons) {
            if (button.held) {
                releaseButton(button)
            }
        }
    }

    private fun findButton(x: Float, y: Float): ControllerButtonConfig? {
        for (index in buttons.indices.reversed()) {
            val button = buttons[index]
            if (!button.rect.contains(x, y)) continue
            if (button.shape == ButtonShape.CIRCLE) {
                val dx = x - button.rect.centerX()
                val dy = y - button.rect.centerY()
                val radius = button.rect.height() / 2f
                if (dx * dx + dy * dy > radius * radius) continue
            }
            return button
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
