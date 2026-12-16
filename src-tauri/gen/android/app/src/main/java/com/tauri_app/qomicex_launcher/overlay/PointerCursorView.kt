package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.view.View

/** 应用内自绘指针：仅在指针可见时按尺寸与偏移绘制，不消费触摸。 */
class PointerCursorView(context: Context) : View(context) {
    private val settings = OverlaySettings.get(context)
    private val density = resources.displayMetrics.density
    private val shadowPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 3.2f * density
        color = Color.argb(170, 0, 0, 0)
    }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.5f * density
        color = Color.WHITE
    }
    private val dotPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        color = Color.WHITE
    }
    private var cursorX = 0f
    private var cursorY = 0f
    private var visible = false
    private var listening = false
    private val settingsListener: (String) -> Unit = {
        if (it == OverlaySettings.KEY_CURSOR_SIZE_DP ||
            it == OverlaySettings.KEY_CURSOR_OFFSET_X_DP ||
            it == OverlaySettings.KEY_CURSOR_OFFSET_Y_DP
        ) {
            invalidate()
        }
    }

    init {
        setWillNotDraw(false)
        isClickable = false
        isFocusable = false
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (!listening) {
            settings.addListener(settingsListener)
            listening = true
        }
    }

    override fun onDetachedFromWindow() {
        if (listening) {
            settings.removeListener(settingsListener)
            listening = false
        }
        super.onDetachedFromWindow()
    }

    fun showAt(x: Float, y: Float, shouldShow: Boolean) {
        if (cursorX == x && cursorY == y && visible == shouldShow) return
        cursorX = x
        cursorY = y
        visible = shouldShow
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (!visible) return
        val offsetX = settings.cursorOffsetXDp * density
        val offsetY = settings.cursorOffsetYDp * density
        val radius = settings.cursorSizeDp * density * 0.5f
        val cx = (cursorX + offsetX).coerceIn(radius, (width - radius).coerceAtLeast(radius))
        val cy = (cursorY + offsetY).coerceIn(radius, (height - radius).coerceAtLeast(radius))
        canvas.drawCircle(cx, cy, radius, shadowPaint)
        canvas.drawCircle(cx, cy, radius, strokePaint)
        canvas.drawLine(cx - radius * 0.45f, cy, cx + radius * 0.45f, cy, strokePaint)
        canvas.drawLine(cx, cy - radius * 0.45f, cx, cy + radius * 0.45f, strokePaint)
        canvas.drawCircle(cx, cy, 1.6f * density, dotPaint)
    }
}
