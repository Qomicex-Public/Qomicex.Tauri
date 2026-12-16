package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.util.AttributeSet
import android.view.MotionEvent
import android.view.View
import com.tauri_app.qomicex_launcher.R

/** 右下角悬浮键盘按钮，用于切换系统输入法。 */
class FloatingInputButtonView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    var onClick: (() -> Unit)? = null
    private var active = false

    private val density = resources.displayMetrics.density
    private val buttonWidth = 52f * density
    private val buttonHeight = 36f * density
    private val margin = 12f * density
    private val buttonRect = RectF()

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1f * density
    }
    private val iconPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.6f * density
        strokeCap = Paint.Cap.ROUND
    }

    init {
        setWillNotDraw(false)
        contentDescription = context.getString(R.string.overlay_keyboard_toggle)
        isClickable = true
    }

    fun setActive(value: Boolean) {
        if (active != value) {
            active = value
            invalidate()
        }
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (w <= 0 || h <= 0) return
        val right = w - margin
        val bottom = h - margin
        buttonRect.set(right - buttonWidth, bottom - buttonHeight, right, bottom)
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (buttonRect.isEmpty) return
        val palette = OverlayTheme.palette
        val radius = buttonHeight / 2f
        fillPaint.color = if (active) palette.primary else palette.card
        borderPaint.color = if (active) palette.primary else palette.border
        canvas.drawRoundRect(buttonRect, radius, radius, fillPaint)
        canvas.drawRoundRect(buttonRect, radius, radius, borderPaint)

        iconPaint.color = if (active) palette.primaryForeground else palette.foreground
        val cx = buttonRect.centerX()
        val cy = buttonRect.centerY()
        val iconW = 20f * density
        val iconH = 13f * density
        val left = cx - iconW / 2f
        val top = cy - iconH / 2f
        val iconRadius = 2.5f * density
        canvas.drawRoundRect(left, top, left + iconW, top + iconH, iconRadius, iconRadius, iconPaint)
        val dotPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
            color = iconPaint.color
        }
        for (row in 0..1) {
            val y = top + iconH * (0.38f + row * 0.28f)
            for (col in 0..3) {
                val x = left + iconW * (0.2f + col * 0.2f)
                canvas.drawCircle(x, y, 1f * density, dotPaint)
            }
        }
        val spaceY = top + iconH * 0.8f
        canvas.drawLine(left + iconW * 0.3f, spaceY, left + iconW * 0.7f, spaceY, iconPaint)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (!buttonRect.contains(event.x, event.y)) return false
                isPressed = true
                return true
            }
            MotionEvent.ACTION_UP -> {
                isPressed = false
                performClick()
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                isPressed = false
                return true
            }
            MotionEvent.ACTION_MOVE -> return true
        }
        return super.onTouchEvent(event)
    }

    override fun performClick(): Boolean {
        super.performClick()
        onClick?.invoke()
        return true
    }
}
