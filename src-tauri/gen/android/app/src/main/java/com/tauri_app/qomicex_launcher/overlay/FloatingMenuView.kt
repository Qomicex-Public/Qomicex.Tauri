package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.util.AttributeSet
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.tauri_app.qomicex_launcher.R

/**
 * 悬浮菜单外壳：负责遮罩、面板、页签和模块生命周期。
 * 默认内容区域为空；模块由 OverlayModuleRegistry 注入。
 */
class FloatingMenuView @JvmOverloads constructor(
    context: Context,
    private val host: OverlayModuleHost,
    attrs: AttributeSet? = null,
) : FrameLayout(context, attrs) {
    private val dimPaint = Paint().apply { color = Color.argb(150, 0, 0, 0) }
    private val panel: LinearLayout
    private val tabsContainer: FrameLayout
    private val tabsView: OverlayTabsView
    private val content: FrameLayout

    private val builtModules = mutableListOf<OverlayModule>()
    private val builtViews = mutableListOf<View>()
    private var builtIds: List<String> = emptyList()
    private var currentIndex = -1
    private var menuOpen = false
    private var dockLeft = false
    private var insetLeft = 0
    private var insetTop = 0
    private var insetRight = 0
    private var insetBottom = 0

    init {
        setWillNotDraw(false)
        setBackgroundColor(Color.TRANSPARENT)
        clipChildren = false
        ViewCompat.setOnApplyWindowInsetsListener(this) { _, windowInsets ->
            val bars = windowInsets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
            )
            val ime = windowInsets.getInsets(WindowInsetsCompat.Type.ime())
            insetLeft = bars.left
            insetTop = bars.top
            insetRight = bars.right
            insetBottom = maxOf(bars.bottom, ime.bottom)
            requestLayout()
            windowInsets
        }

        panel = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            background = OverlayComponents.roundedBackground(
                OverlayTheme.palette.card,
                OverlayTheme.dp(context, OverlayTheme.RADIUS_LG),
                OverlayTheme.palette.border,
                OverlayTheme.dp(context, 1f).toInt(),
            )
            clipToOutline = true
            elevation = OverlayTheme.dp(context, 12f)
            isClickable = true
        }

        val header = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            val hPad = OverlayTheme.dp(context, 16f).toInt()
            val vPad = OverlayTheme.dp(context, 12f).toInt()
            setPadding(hPad, vPad, hPad, vPad)
        }
        val title = TextView(context).apply {
            text = context.getString(R.string.overlay_menu_title)
            textSize = 17f
            typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val close = OverlayComponents.button(
            context,
            context.getString(R.string.overlay_close),
            OverlayComponents.ButtonVariant.Ghost,
        ) { host.closeMenu() }
        header.addView(title)
        header.addView(close)
        panel.addView(header)
        panel.addView(OverlayComponents.divider(context))

        tabsContainer = FrameLayout(context).apply {
            val hPad = OverlayTheme.dp(context, 16f).toInt()
            val top = OverlayTheme.dp(context, 10f).toInt()
            val bottom = OverlayTheme.dp(context, 2f).toInt()
            setPadding(hPad, top, hPad, bottom)
        }
        tabsView = OverlayTabsView(context)
        val tabsScroll = HorizontalScrollView(context).apply {
            isHorizontalScrollBarEnabled = false
            addView(
                tabsView,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        tabsContainer.addView(
            tabsScroll,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        panel.addView(
            tabsContainer,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        content = FrameLayout(context).apply {
            val p = OverlayTheme.dp(context, 16f).toInt()
            setPadding(p, p, p, p)
            isClickable = true
        }
        panel.addView(
            content,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )

        addView(panel)
        visibility = GONE
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = MeasureSpec.getSize(widthMeasureSpec)
        val h = MeasureSpec.getSize(heightMeasureSpec)
        setMeasuredDimension(
            resolveSize(w, widthMeasureSpec),
            resolveSize(h, heightMeasureSpec),
        )
        val margin = OverlayTheme.dp(context, 8f).toInt()
        val preferred = OverlayTheme.dp(context, 420f).toInt()
        val availableWidth = (w - insetLeft - insetRight).coerceAtLeast(1)
        val availableHeight = (h - insetTop - insetBottom).coerceAtLeast(1)
        val panelWidth = preferred.coerceAtMost((availableWidth - margin * 2).coerceAtLeast(1))
        val panelHeight = (availableHeight - margin * 2).coerceAtLeast(1)
        panel.measure(
            MeasureSpec.makeMeasureSpec(panelWidth, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(panelHeight, MeasureSpec.EXACTLY),
        )
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val panelWidth = panel.measuredWidth
        val panelHeight = panel.measuredHeight
        val margin = OverlayTheme.dp(context, 8f).toInt()
        val minX = insetLeft + margin
        val maxX = (right - left) - insetRight - margin - panelWidth
        val x = if (dockLeft) minX else maxX.coerceAtLeast(minX)
        val y = insetTop + margin
        panel.layout(x, y, x + panelWidth, y + panelHeight)
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), dimPaint)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_UP) {
            host.closeMenu()
        }
        return true
    }

    fun open(dockLeft: Boolean = false) {
        this.dockLeft = dockLeft
        ensureBuilt()
        if (visibility != VISIBLE) {
            visibility = VISIBLE
            bringToFront()
        }
        requestLayout()
        menuOpen = true
        if (currentIndex in builtModules.indices) {
            builtModules[currentIndex].onShow()
        }
    }

    fun close() {
        if (menuOpen && currentIndex in builtModules.indices) {
            builtModules[currentIndex].onHide()
        }
        menuOpen = false
        visibility = GONE
    }

    fun destroy() {
        if (menuOpen && currentIndex in builtModules.indices) {
            builtModules[currentIndex].onHide()
        }
        menuOpen = false
        for (module in builtModules) {
            module.onDestroy()
        }
        builtModules.clear()
        builtViews.clear()
        builtIds = emptyList()
        currentIndex = -1
        content.removeAllViews()
        tabsView.removeAllViews()
        visibility = GONE
    }

    private fun ensureBuilt() {
        val modules = OverlayModuleRegistry.modules()
        val ids = modules.map { it.id }
        if (ids == builtIds && (modules.isNotEmpty() || builtModules.isNotEmpty())) {
            return
        }
        if (builtModules.isNotEmpty()) {
            if (menuOpen && currentIndex in builtModules.indices) {
                builtModules[currentIndex].onHide()
            }
            for (module in builtModules) {
                module.onDestroy()
            }
            builtModules.clear()
            builtViews.clear()
            content.removeAllViews()
        }
        builtIds = ids
        if (modules.isEmpty()) {
            tabsView.visibility = GONE
            tabsContainer.visibility = GONE
            currentIndex = -1
            return
        }

        for (module in modules) {
            val view = module.createView(context, host)
            builtModules.add(module)
            builtViews.add(view)
            content.addView(
                view,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
            )
            view.visibility = GONE
        }
        tabsContainer.visibility = VISIBLE
        tabsView.visibility = VISIBLE
        tabsView.configure(modules.map { it.title }, 0) { index -> selectModule(index) }
        currentIndex = -1
        selectModule(0, notifyLifecycle = false)
    }

    private fun selectModule(index: Int, notifyLifecycle: Boolean = true) {
        if (index !in builtModules.indices) return
        if (index == currentIndex) return
        if (notifyLifecycle && menuOpen && currentIndex in builtModules.indices) {
            builtModules[currentIndex].onHide()
        }
        if (currentIndex in builtViews.indices) {
            builtViews[currentIndex].visibility = GONE
        }
        currentIndex = index
        builtViews[index].visibility = VISIBLE
        tabsView.select(index, notify = false)
        if (notifyLifecycle && menuOpen) {
            builtModules[index].onShow()
        }
    }
}
