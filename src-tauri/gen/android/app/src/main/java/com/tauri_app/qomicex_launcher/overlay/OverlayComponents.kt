package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.InputType
import android.util.AttributeSet
import android.view.Gravity
import android.view.Menu
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.TextView

/** 与 plugin-ui 对齐的自定义控件与工厂，模块只能使用这一套组件。 */
object OverlayComponents {
    enum class ButtonVariant { Primary, Secondary, Outline, Ghost, Destructive }

    fun dp(context: Context, value: Float): Float = OverlayTheme.dp(context, value)
    fun sp(context: Context, value: Float): Float = OverlayTheme.sp(context, value)

    fun roundedBackground(
        fill: Int,
        radiusPx: Float,
        stroke: Int? = null,
        strokeWidthPx: Int = 0,
    ): GradientDrawable = GradientDrawable().apply {
        shape = GradientDrawable.RECTANGLE
        setColor(fill)
        cornerRadius = radiusPx
        if (stroke != null && strokeWidthPx > 0) {
            setStroke(strokeWidthPx, stroke)
        }
    }

    fun card(context: Context): LinearLayout = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        val p = dp(context, 16f).toInt()
        setPadding(p, p, p, p)
        background = roundedBackground(
            OverlayTheme.palette.card,
            dp(context, OverlayTheme.RADIUS_LG),
            OverlayTheme.palette.border,
            dp(context, 1f).toInt(),
        )
        clipToOutline = true
    }

    fun section(context: Context, title: String, description: String? = null): LinearLayout =
        LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            addView(TextView(context).apply {
                text = title
                textSize = 15f
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                setTextColor(OverlayTheme.palette.foreground)
            })
            if (!description.isNullOrEmpty()) {
                addView(TextView(context).apply {
                    text = description
                    textSize = 12f
                    setTextColor(OverlayTheme.palette.mutedForeground)
                    setPadding(0, dp(context, 4f).toInt(), 0, 0)
                })
            }
        }

    fun row(context: Context): LinearLayout = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
    }

    fun button(
        context: Context,
        text: String,
        variant: ButtonVariant = ButtonVariant.Primary,
        onClick: () -> Unit,
    ): TextView {
        val palette = OverlayTheme.palette
        val fill: Int
        val textColor: Int
        var stroke: Int? = null
        when (variant) {
            ButtonVariant.Primary -> {
                fill = palette.primary
                textColor = palette.primaryForeground
            }
            ButtonVariant.Secondary -> {
                fill = palette.secondary
                textColor = palette.secondaryForeground
            }
            ButtonVariant.Outline -> {
                fill = palette.background
                textColor = palette.mutedForeground
                stroke = palette.input
            }
            ButtonVariant.Ghost -> {
                fill = Color.TRANSPARENT
                textColor = palette.mutedForeground
            }
            ButtonVariant.Destructive -> {
                fill = palette.destructive
                textColor = palette.destructiveForeground
            }
        }
        val radius = dp(context, OverlayTheme.RADIUS_SM)
        val base = roundedBackground(fill, radius, stroke, dp(context, 1f).toInt())
        val ripple = RippleDrawable(
            ColorStateList.valueOf(Color.argb(48, 255, 255, 255)),
            base,
            null,
        )
        return TextView(context).apply {
            this.text = text
            textSize = 14f
            gravity = Gravity.CENTER
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            setTextColor(textColor)
            minHeight = dp(context, 36f).toInt()
            val px = dp(context, 14f).toInt()
            val py = dp(context, 8f).toInt()
            setPadding(px, py, px, py)
            background = ripple
            isClickable = true
            isFocusable = true
            setOnClickListener { onClick() }
        }
    }

    fun switch(context: Context, checked: Boolean, onChanged: (Boolean) -> Unit): OverlaySwitchView =
        OverlaySwitchView(context).apply {
            isChecked = checked
            setOnCheckedChanged { onChanged(it) }
        }

    fun select(
        context: Context,
        options: List<String>,
        selectedIndex: Int,
        onChanged: (Int) -> Unit,
    ): TextView = TextView(context).apply {
        val safeIndex = selectedIndex.coerceIn(0, (options.size - 1).coerceAtLeast(0))
        fun render(index: Int) {
            text = "${options.getOrElse(index) { "" }} ▾"
        }
        render(safeIndex)
        textSize = 13f
        gravity = Gravity.CENTER_VERTICAL or Gravity.END
        setTextColor(OverlayTheme.palette.primary)
        isClickable = true
        isFocusable = true
        val px = dp(context, 8f).toInt()
        val py = dp(context, 4f).toInt()
        setPadding(px, py, px, py)
        setOnClickListener { anchor ->
            val popup = PopupMenu(context, anchor)
            options.forEachIndexed { index, label ->
                popup.menu.add(Menu.NONE, index, index, label)
            }
            popup.setOnMenuItemClickListener { item ->
                val index = item.itemId.coerceIn(0, (options.size - 1).coerceAtLeast(0))
                render(index)
                onChanged(index)
                true
            }
            popup.show()
        }
    }

    fun slider(
        context: Context,
        min: Float,
        max: Float,
        value: Float,
        onChange: (Float) -> Unit,
    ): OverlaySliderView = OverlaySliderView(context).apply {
        setRange(min, max)
        this.value = value.coerceIn(min, max)
        setOnValueChanged(onChange)
    }

    fun tabs(
        context: Context,
        titles: List<String>,
        selectedIndex: Int,
        onSelect: (Int) -> Unit,
    ): OverlayTabsView = OverlayTabsView(context).apply {
        configure(titles, selectedIndex, onSelect)
    }

    fun input(context: Context, hint: String): EditText = EditText(context).apply {
        this.hint = hint
        textSize = 14f
        setTextColor(OverlayTheme.palette.foreground)
        setHintTextColor(OverlayTheme.palette.mutedForeground)
        background = roundedBackground(
            OverlayTheme.palette.background,
            dp(context, OverlayTheme.RADIUS_SM),
            OverlayTheme.palette.input,
            dp(context, 1f).toInt(),
        )
        val px = dp(context, 12f).toInt()
        val py = dp(context, 10f).toInt()
        setPadding(px, py, px, py)
        minHeight = dp(context, 38f).toInt()
        inputType = InputType.TYPE_CLASS_TEXT
        isSingleLine = true
    }

    fun badge(context: Context, text: String, primary: Boolean = false): TextView {
        val palette = OverlayTheme.palette
        return TextView(context).apply {
            this.text = text
            textSize = 11f
            setTextColor(if (primary) palette.primaryForeground else palette.mutedForeground)
            background = roundedBackground(
                if (primary) palette.primary else palette.secondary,
                dp(context, 999f),
            )
            val px = dp(context, 8f).toInt()
            val py = dp(context, 2f).toInt()
            setPadding(px, py, px, py)
        }
    }

    fun divider(context: Context): View = View(context).apply {
        background = roundedBackground(
            OverlayTheme.palette.border,
            dp(context, 1f),
        )
        layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            dp(context, 1f).toInt().coerceAtLeast(1),
        )
    }
}

/** 对齐 plugin-ui Switch：36x20 轨道 + 16 滑块，点击切换。 */
class OverlaySwitchView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    var isChecked: Boolean = false
        set(value) {
            if (field != value) {
                field = value
                invalidate()
            }
        }

    private var listener: ((Boolean) -> Unit)? = null
    private val trackPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val thumbPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val trackRect = RectF()

    private val trackWidth = OverlayTheme.dp(context, 36f)
    private val trackHeight = OverlayTheme.dp(context, 20f)
    private val thumbSize = OverlayTheme.dp(context, 16f)
    private val thumbInset = OverlayTheme.dp(context, 2f)

    fun setOnCheckedChanged(callback: (Boolean) -> Unit) {
        listener = callback
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = (trackWidth + OverlayTheme.dp(context, 4f)).toInt()
        val h = OverlayTheme.dp(context, 28f).toInt()
        setMeasuredDimension(resolveSize(w, widthMeasureSpec), resolveSize(h, heightMeasureSpec))
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val palette = OverlayTheme.palette
        val left = (width - trackWidth) / 2f
        val top = (height - trackHeight) / 2f
        trackRect.set(left, top, left + trackWidth, top + trackHeight)
        trackPaint.color = if (isChecked) palette.primary else palette.input
        val radius = trackHeight / 2f
        canvas.drawRoundRect(trackRect, radius, radius, trackPaint)

        val thumbLeft = if (isChecked) {
            trackRect.right - thumbInset - thumbSize
        } else {
            trackRect.left + thumbInset
        }
        val thumbTop = (height - thumbSize) / 2f
        thumbPaint.color = palette.background
        canvas.drawCircle(thumbLeft + thumbSize / 2f, thumbTop + thumbSize / 2f, thumbSize / 2f, thumbPaint)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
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
        }
        return super.onTouchEvent(event)
    }

    override fun performClick(): Boolean {
        super.performClick()
        isChecked = !isChecked
        listener?.invoke(isChecked)
        return true
    }
}

/** 对齐 plugin-ui Slider：细轨道 + primary 填充 + 圆形滑块。 */
class OverlaySliderView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    private var minValue = 0f
    private var maxValue = 1f
    var value: Float = 0f
        set(v) {
            val clamped = v.coerceIn(minValue, maxValue)
            if (field != clamped) {
                field = clamped
                invalidate()
            }
        }
    private var listener: ((Float) -> Unit)? = null
    private val trackPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val activePaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val thumbPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val padding = OverlayTheme.dp(context, 8f)
    private val trackHeight = OverlayTheme.dp(context, 4f)
    private val thumbRadius = OverlayTheme.dp(context, 7f)

    fun setRange(min: Float, max: Float) {
        require(max > min) { "slider max must be greater than min" }
        minValue = min
        maxValue = max
    }

    fun setOnValueChanged(callback: (Float) -> Unit) {
        listener = callback
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = resolveSize(OverlayTheme.dp(context, 220f).toInt(), widthMeasureSpec)
        val h = OverlayTheme.dp(context, 32f).toInt()
        setMeasuredDimension(w, h)
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val palette = OverlayTheme.palette
        val centerY = height / 2f
        val startX = padding
        val endX = width - padding
        if (endX <= startX) return
        val halfTrack = trackHeight / 2f
        trackPaint.color = palette.input
        canvas.drawRoundRect(startX, centerY - halfTrack, endX, centerY + halfTrack, halfTrack, halfTrack, trackPaint)
        val fraction = if (maxValue > minValue) (value - minValue) / (maxValue - minValue) else 0f
        val thumbX = startX + (endX - startX) * fraction.coerceIn(0f, 1f)
        activePaint.color = palette.primary
        canvas.drawRoundRect(startX, centerY - halfTrack, thumbX, centerY + halfTrack, halfTrack, halfTrack, activePaint)
        thumbPaint.color = palette.foreground
        canvas.drawCircle(thumbX, centerY, thumbRadius, thumbPaint)
        thumbPaint.color = palette.primary
        canvas.drawCircle(thumbX, centerY, thumbRadius - OverlayTheme.dp(context, 2f), thumbPaint)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                parent?.requestDisallowInterceptTouchEvent(true)
                updateFromTouch(event.x)
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                updateFromTouch(event.x)
                return true
            }
            MotionEvent.ACTION_UP -> {
                updateFromTouch(event.x)
                parent?.requestDisallowInterceptTouchEvent(false)
                performClick()
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                parent?.requestDisallowInterceptTouchEvent(false)
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    private fun updateFromTouch(x: Float) {
        val startX = padding
        val endX = width - padding
        if (endX <= startX) return
        val fraction = ((x - startX) / (endX - startX)).coerceIn(0f, 1f)
        val next = minValue + (maxValue - minValue) * fraction
        if (next != value) {
            value = next
            listener?.invoke(next)
        }
    }
}

/** 对齐 plugin-ui Tabs 的横向页签。 */
class OverlayTabsView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : LinearLayout(context, attrs) {
    private val tabViews = mutableListOf<TextView>()
    private var selectedIndex = 0
    private var listener: ((Int) -> Unit)? = null

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
    }

    fun configure(titles: List<String>, selected: Int, onSelect: (Int) -> Unit) {
        removeAllViews()
        tabViews.clear()
        listener = onSelect
        selectedIndex = selected.coerceIn(0, (titles.size - 1).coerceAtLeast(0))
        titles.forEachIndexed { index, title ->
            val tab = TextView(context).apply {
                text = title
                textSize = 13f
                gravity = Gravity.CENTER
                val px = OverlayTheme.dp(context, 12f).toInt()
                val py = OverlayTheme.dp(context, 6f).toInt()
                setPadding(px, py, px, py)
                isClickable = true
                isFocusable = true
                setOnClickListener { select(index, true) }
                layoutParams = LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ).apply {
                    marginEnd = OverlayTheme.dp(context, 4f).toInt()
                }
            }
            tabViews.add(tab)
            addView(tab)
        }
        updateTabStyles()
    }

    fun select(index: Int, notify: Boolean = false) {
        if (index !in tabViews.indices) return
        selectedIndex = index
        updateTabStyles()
        if (notify) listener?.invoke(index)
    }

    private fun updateTabStyles() {
        val palette = OverlayTheme.palette
        tabViews.forEachIndexed { index, tab ->
            val selected = index == selectedIndex
            tab.setTextColor(if (selected) palette.foreground else palette.mutedForeground)
            tab.typeface = Typeface.create(
                if (selected) "sans-serif-medium" else "sans-serif",
                Typeface.NORMAL,
            )
            tab.background = if (selected) {
                OverlayComponents.roundedBackground(
                    palette.accent,
                    OverlayTheme.dp(context, OverlayTheme.RADIUS_SM),
                )
            } else {
                null
            }
        }
    }
}

/** 轻量 toast，按启动器卡片样式显示在悬浮层底部。 */
object OverlayToast {
    private const val TAG = "overlay_toast"

    fun show(root: View, message: String) {
        val parent = root as? FrameLayout ?: return
        parent.findViewWithTag<View>(TAG)?.let { parent.removeView(it) }
        val context = parent.context
        val toast = TextView(context).apply {
            tag = TAG
            text = message
            textSize = 13f
            setTextColor(OverlayTheme.palette.foreground)
            background = OverlayComponents.roundedBackground(
                OverlayTheme.palette.card,
                OverlayTheme.dp(context, OverlayTheme.RADIUS_MD),
                OverlayTheme.palette.border,
                OverlayTheme.dp(context, 1f).toInt(),
            )
            val px = OverlayTheme.dp(context, 14f).toInt()
            val py = OverlayTheme.dp(context, 8f).toInt()
            setPadding(px, py, px, py)
            elevation = OverlayTheme.dp(context, 6f)
        }
        val params = FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply {
            gravity = Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            bottomMargin = OverlayTheme.dp(context, 32f).toInt()
        }
        parent.addView(toast, params)
        parent.postDelayed({ parent.removeView(toast) }, 2000L)
    }
}
