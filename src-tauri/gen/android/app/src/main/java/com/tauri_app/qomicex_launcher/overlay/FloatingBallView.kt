package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.util.AttributeSet
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration

/** 全屏透明自定义 View，只在悬浮球命中区域内消费触摸，其余事件透传给游戏 SurfaceView。 */
class FloatingBallView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    var onClick: (() -> Unit)? = null

    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    private val settings = OverlaySettings.get(context)
    private var settingsListening = false
    private var lastResetToken = settings.menuBallResetToken
    private var pendingReset = false
    private val settingsListener: (String) -> Unit = { key ->
        applySettings(key)
    }
    private val density = resources.displayMetrics.density
    private val ballRadius = 22f * density
    private val edgeMargin = 8f * density
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val iconPaint = Paint(Paint.ANTI_ALIAS_FLAG)

    private var centerX = 0f
    private var centerY = 0f
    private var positionLoaded = false
    private var downX = 0f
    private var downY = 0f
    private var ballDownX = 0f
    private var ballDownY = 0f
    private var dragging = false

    init {
        setWillNotDraw(false)
        alpha = settings.menuBallOpacity
        fillPaint.style = Paint.Style.FILL
        fillPaint.color = OverlayTheme.palette.card
        borderPaint.style = Paint.Style.STROKE
        borderPaint.strokeWidth = 1f * density
        borderPaint.color = OverlayTheme.palette.border
        iconPaint.style = Paint.Style.STROKE
        iconPaint.strokeWidth = 2f * density
        iconPaint.strokeCap = Paint.Cap.ROUND
        iconPaint.color = OverlayTheme.palette.foreground
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (!settingsListening) {
            settings.addListener(settingsListener)
            settingsListening = true
        }
        applySettings(null)
    }

    override fun onDetachedFromWindow() {
        if (settingsListening) {
            settings.removeListener(settingsListener)
            settingsListening = false
        }
        super.onDetachedFromWindow()
    }

    private fun applySettings(key: String?) {
        alpha = settings.menuBallOpacity
        val token = settings.menuBallResetToken
        if (key == OverlaySettings.KEY_MENU_BALL_RESET && token != lastResetToken) {
            lastResetToken = token
            if (width > 0 && height > 0) {
                resetToDefaultPosition()
            } else {
                pendingReset = true
            }
        }
    }

    private fun resetToDefaultPosition() {
        if (width <= 0 || height <= 0) {
            pendingReset = true
            return
        }
        pendingReset = false
        centerX = width.toFloat()
        centerY = height * 0.55f
        positionLoaded = true
        snapToEdge()
        persistPosition()
        invalidate()
    }

    fun isLeftSide(): Boolean = width <= 0 || centerX < width / 2f

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (w <= 0 || h <= 0) return
        if (pendingReset) {
            resetToDefaultPosition()
            return
        }
        if (!positionLoaded) {
            val nx = prefs.getFloat(KEY_X, 1f)
            val ny = prefs.getFloat(KEY_Y, 0.55f)
            centerX = nx.coerceIn(0f, 1f) * w
            centerY = ny.coerceIn(0f, 1f) * h
            positionLoaded = true
        } else if (oldw > 0 && oldh > 0) {
            val leftSide = centerX < oldw / 2f
            val ny = (centerY / oldh).coerceIn(0f, 1f)
            centerX = if (leftSide) 0f else w.toFloat()
            centerY = ny * h
            snapToEdge()
            return
        }
        clampCenter()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (centerX <= 0f && centerY <= 0f) return
        canvas.drawCircle(centerX, centerY, ballRadius, fillPaint)
        canvas.drawCircle(centerX, centerY, ballRadius, borderPaint)

        val lineHalf = ballRadius * 0.5f
        val lineGap = ballRadius * 0.32f
        for (index in -1..1) {
            val y = centerY + index * lineGap
            val startX = centerX - lineHalf
            val endX = centerX + lineHalf
            canvas.drawLine(startX, y, endX, y, iconPaint)
            val knobX = when (index) {
                -1 -> centerX + lineHalf * 0.35f
                0 -> centerX - lineHalf * 0.35f
                else -> centerX + lineHalf * 0.1f
            }
            canvas.drawCircle(knobX, y, 2.2f * density, fillPaint)
            canvas.drawCircle(knobX, y, 2.2f * density, iconPaint)
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (!isInsideBall(event.x, event.y)) return false
                downX = event.x
                downY = event.y
                ballDownX = centerX
                ballDownY = centerY
                dragging = false
                isPressed = true
                parent?.requestDisallowInterceptTouchEvent(true)
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                if (settings.menuBallLocked) return true
                val dx = event.x - downX
                val dy = event.y - downY
                if (!dragging && kotlin.math.hypot(dx.toDouble(), dy.toDouble()) > touchSlop) {
                    dragging = true
                }
                if (dragging) {
                    centerX = ballDownX + dx
                    centerY = ballDownY + dy
                    clampCenter()
                    invalidate()
                }
                return true
            }
            MotionEvent.ACTION_UP -> {
                isPressed = false
                parent?.requestDisallowInterceptTouchEvent(false)
                if (dragging) {
                    snapToEdge()
                    persistPosition()
                } else {
                    performClick()
                }
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                isPressed = false
                parent?.requestDisallowInterceptTouchEvent(false)
                if (dragging) {
                    snapToEdge()
                    persistPosition()
                }
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    override fun performClick(): Boolean {
        super.performClick()
        onClick?.invoke()
        return true
    }

    private fun isInsideBall(x: Float, y: Float): Boolean {
        val slop = 8f * density
        val dx = x - centerX
        val dy = y - centerY
        val radius = ballRadius + slop
        return dx * dx + dy * dy <= radius * radius
    }

    private fun clampCenter() {
        if (width <= 0 || height <= 0) return
        val minX = ballRadius + edgeMargin
        val maxX = (width - ballRadius - edgeMargin).coerceAtLeast(minX)
        val minY = ballRadius + edgeMargin
        val maxY = (height - ballRadius - edgeMargin).coerceAtLeast(minY)
        centerX = centerX.coerceIn(minX, maxX)
        centerY = centerY.coerceIn(minY, maxY)
    }

    private fun snapToEdge() {
        if (width <= 0) return
        val minX = ballRadius + edgeMargin
        val maxX = (width - ballRadius - edgeMargin).coerceAtLeast(minX)
        centerX = if (centerX < width / 2f) minX else maxX
        clampCenter()
        invalidate()
    }

    private fun persistPosition() {
        if (width <= 0 || height <= 0) return
        prefs.edit()
            .putFloat(KEY_X, (centerX / width).coerceIn(0f, 1f))
            .putFloat(KEY_Y, (centerY / height).coerceIn(0f, 1f))
            .apply()
    }

    private companion object {
        const val PREFS_NAME = "qomicex_overlay"
        const val KEY_X = "ball_x"
        const val KEY_Y = "ball_y"
    }
}
