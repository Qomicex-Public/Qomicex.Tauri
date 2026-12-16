package com.tauri_app.qomicex_launcher.overlay

import android.app.ActivityManager
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import android.view.MotionEvent
import android.view.View
import com.tauri_app.qomicex_launcher.R
import java.util.Locale
import kotlin.math.max

/** 可拖动的性能浮层：显示 FPS 与设备内存占用。 */
class PerformanceHudView(context: Context) : View(context) {
    private val settings = OverlaySettings.get(context)
    private val activityManager = context.getSystemService(ActivityManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val choreographer = Choreographer.getInstance()
    private val density = resources.displayMetrics.density

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.MONOSPACE
        textSize = 11f * resources.displayMetrics.scaledDensity
        color = Color.WHITE
    }
    private val chartLinePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.6f * density
        strokeJoin = Paint.Join.ROUND
        strokeCap = Paint.Cap.ROUND
        color = OverlayTheme.palette.primary
    }
    private val chartGridPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1f * density
        color = Color.argb(55, 255, 255, 255)
    }
    private val chartFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        color = Color.argb(36, 255, 255, 255)
    }
    private val rect = RectF()
    private val chartRect = RectF()
    private val chartPath = Path()
    private val fpsHistory = ArrayDeque<Int>()
    private var active = false
    private var frames = 0
    private var fps = 0
    private var memoryText = ""
    private var lines = listOf<String>()
    private var centerX = 0f
    private var centerY = 0f
    private var positionLoaded = false
    private var dragging = false
    private var dragOffsetX = 0f
    private var dragOffsetY = 0f
    private var listening = false
    private var paused = false

    private val settingsListener: (String) -> Unit = { key -> applySettings(key) }

    private val tick = object : Runnable {
        override fun run() {
            if (!active) return
            fps = frames
            frames = 0
            if (settings.showPerformanceChart) {
                fpsHistory.addLast(fps)
                while (fpsHistory.size > CHART_SAMPLES) fpsHistory.removeFirst()
            } else {
                fpsHistory.clear()
            }
            memoryText = readMemory()
            rebuildLines()
            updateRect()
            invalidate()
            main.postDelayed(this, 1000L)
        }
    }

    private val frameCallback: Choreographer.FrameCallback = object : Choreographer.FrameCallback {
        override fun doFrame(frameTimeNanos: Long) {
            if (active) {
                frames += 1
                choreographer.postFrameCallback(this)
            }
        }
    }

    init {
        setWillNotDraw(false)
        visibility = GONE
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (!listening) {
            settings.addListener(settingsListener)
            listening = true
        }
        applySettings(null)
    }

    override fun onDetachedFromWindow() {
        if (listening) {
            settings.removeListener(settingsListener)
            listening = false
        }
        setActive(false)
        super.onDetachedFromWindow()
    }

    private fun applySettings(key: String?) {
        if ((key == OverlaySettings.KEY_PERF_HUD_X || key == OverlaySettings.KEY_PERF_HUD_Y) &&
            (settings.performanceHudX < 0f || settings.performanceHudY < 0f)
        ) {
            positionLoaded = false
        }
        rebuildLines()
        updateRect()
        setActive(!paused && (settings.showPerformanceFps || settings.showPerformanceMemory || settings.showPerformanceChart))
        invalidate()
    }

    fun setPaused(value: Boolean) {
        if (paused == value) return
        paused = value
        applySettings(null)
    }

    private fun setActive(enabled: Boolean) {
        if (enabled == active) {
            visibility = if (active) VISIBLE else GONE
            return
        }
        active = enabled
        visibility = if (active) VISIBLE else GONE
        if (active) {
            frames = 0
            fps = 0
            memoryText = readMemory()
            rebuildLines()
            main.removeCallbacks(tick)
            main.post(tick)
            choreographer.removeFrameCallback(frameCallback)
            choreographer.postFrameCallback(frameCallback)
        } else {
            main.removeCallbacks(tick)
            choreographer.removeFrameCallback(frameCallback)
        }
    }

    private fun rebuildLines() {
        val result = mutableListOf<String>()
        if (settings.showPerformanceFps || settings.showPerformanceChart) {
            result.add(context.getString(R.string.overlay_perf_fps, fps))
        }
        if (settings.showPerformanceMemory) {
            result.add(memoryText)
        }
        lines = result
        updateRect()
    }

    private fun readMemory(): String {
        val info = ActivityManager.MemoryInfo()
        activityManager?.getMemoryInfo(info)
        if (info.totalMem <= 0L) return context.getString(R.string.overlay_perf_memory_unavailable)
        val used = info.totalMem - info.availMem
        val percent = (used * 100L / info.totalMem).toInt().coerceIn(0, 100)
        val usedMb = used / 1024L / 1024L
        val totalMb = info.totalMem / 1024L / 1024L
        return String.format(Locale.US, "MEM: %d%%  %d/%d MB", percent, usedMb, totalMb)
    }

    private fun updateRect() {
        if (width <= 0 || height <= 0) return
        if (!positionLoaded) {
            val savedX = settings.performanceHudX
            val savedY = settings.performanceHudY
            val nx = if (savedX >= 0f) savedX else 0.12f
            val ny = if (savedY >= 0f) savedY else 0.22f
            centerX = nx * width
            centerY = ny * height
            positionLoaded = true
        }
        val pad = 9f * density
        val lineHeight = (textPaint.fontMetrics.descent - textPaint.fontMetrics.ascent + 2f * density)
        val chart = settings.showPerformanceChart
        val maxWidth = lines.maxOfOrNull { textPaint.measureText(it) } ?: 0f
        var boxWidth = (maxWidth + pad * 2f).coerceAtLeast(72f * density)
        if (chart) boxWidth = boxWidth.coerceAtLeast(136f * density)
        var boxHeight = (lineHeight * lines.size.coerceAtLeast(1) + pad * 2f).coerceAtLeast(30f * density)
        if (chart) boxHeight += CHART_HEIGHT_DP * density + 2f * density
        val minX = boxWidth / 2f + 4f * density
        val maxX = (width - boxWidth / 2f - 4f * density).coerceAtLeast(minX)
        val minY = boxHeight / 2f + 4f * density
        val maxY = (height - boxHeight / 2f - 4f * density).coerceAtLeast(minY)
        centerX = centerX.coerceIn(minX, maxX)
        centerY = centerY.coerceIn(minY, maxY)
        rect.set(centerX - boxWidth / 2f, centerY - boxHeight / 2f, centerX + boxWidth / 2f, centerY + boxHeight / 2f)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        positionLoaded = false
        updateRect()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (lines.isEmpty()) return
        fillPaint.color = Color.argb(170, 12, 16, 22)
        borderPaint.color = Color.argb(90, 255, 255, 255)
        borderPaint.strokeWidth = 1f * density
        val radius = 7f * density
        canvas.drawRoundRect(rect, radius, radius, fillPaint)
        canvas.drawRoundRect(rect, radius, radius, borderPaint)
        val pad = 9f * density
        val lineHeight = textPaint.fontMetrics.descent - textPaint.fontMetrics.ascent + 2f * density
        var baseline = rect.top + pad - textPaint.fontMetrics.ascent
        for (line in lines) {
            canvas.drawText(line, rect.left + pad, baseline, textPaint)
            baseline += lineHeight
        }
        if (!settings.showPerformanceChart) return
        val chartHeight = CHART_HEIGHT_DP * density
        val chartLeft = rect.left + pad
        val chartRight = rect.right - pad
        val chartBottom = rect.bottom - pad
        val chartTop = chartBottom - chartHeight
        chartRect.set(chartLeft, chartTop, chartRight, chartBottom)
        canvas.drawRect(chartRect, chartFillPaint)
        canvas.drawLine(chartLeft, chartTop, chartRight, chartTop, chartGridPaint)
        canvas.drawLine(chartLeft, chartBottom, chartRight, chartBottom, chartGridPaint)
        if (fpsHistory.isEmpty()) return
        val maxFps = max(60, ((maxOf(fpsHistory.maxOrNull() ?: 0, 60) + 29) / 30) * 30)
        val step = (chartRight - chartLeft) / (CHART_SAMPLES - 1).coerceAtLeast(1)
        val startX = chartRight - (fpsHistory.size - 1) * step
        chartPath.reset()
        fpsHistory.forEachIndexed { index, sample ->
            val x = startX + index * step
            val fraction = (sample.toFloat() / maxFps.toFloat()).coerceIn(0f, 1f)
            val y = chartBottom - fraction * (chartBottom - chartTop)
            if (index == 0) chartPath.moveTo(x, y) else chartPath.lineTo(x, y)
        }
        canvas.drawPath(chartPath, chartLinePaint)
        val lastIndex = fpsHistory.size - 1
        val lastX = startX + lastIndex * step
        val lastFraction = (fpsHistory.last().toFloat() / maxFps.toFloat()).coerceIn(0f, 1f)
        val lastY = chartBottom - lastFraction * (chartBottom - chartTop)
        canvas.drawCircle(lastX, lastY, 2.2f * density, chartLinePaint)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (visibility != VISIBLE) return false
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (!rect.contains(event.x, event.y)) return false
                dragging = true
                dragOffsetX = event.x - centerX
                dragOffsetY = event.y - centerY
                parent?.requestDisallowInterceptTouchEvent(true)
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                if (!dragging) return false
                centerX = event.x - dragOffsetX
                centerY = event.y - dragOffsetY
                updateRect()
                invalidate()
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                if (!dragging) return false
                dragging = false
                parent?.requestDisallowInterceptTouchEvent(false)
                if (width > 0 && height > 0) {
                    settings.performanceHudX = centerX / width
                    settings.performanceHudY = centerY / height
                }
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    private companion object {
        const val CHART_SAMPLES = 30
        const val CHART_HEIGHT_DP = 34f
    }
}
