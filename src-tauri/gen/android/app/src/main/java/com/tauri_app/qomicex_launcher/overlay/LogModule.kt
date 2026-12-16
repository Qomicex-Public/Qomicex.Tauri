package com.tauri_app.qomicex_launcher.overlay

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R

/** 实时游戏日志模块：环形缓冲读取、滚动查看、复制全部。 */
class LogModule(context: Context) : OverlayModule {
    override val id: String = "overlay.logs"
    override val title: String = context.getString(R.string.overlay_module_logs)
    override val order: Int = 40

    private val main = Handler(Looper.getMainLooper())
    private var appContext: Context = context.applicationContext
    private var host: OverlayModuleHost? = null
    private var logText: TextView? = null
    private var scrollView: ScrollView? = null
    private var countBadge: TextView? = null
    private var visible = false
    private var refreshPending = false
    private val listener: () -> Unit = { scheduleRefresh() }

    override fun createView(context: Context, host: OverlayModuleHost): View {
        appContext = context.applicationContext
        this.host = host
        val card = OverlayComponents.card(context)
        card.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT,
        )
        card.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_logs_heading),
            context.getString(R.string.overlay_logs_desc),
        ))
        countBadge = OverlayComponents.badge(context, context.getString(R.string.overlay_logs_count, 0)).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply {
                topMargin = OverlayTheme.dp(context, 6f).toInt()
                bottomMargin = OverlayTheme.dp(context, 8f).toInt()
            }
        }
        card.addView(countBadge)

        val text = TextView(context).apply {
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setTextColor(OverlayTheme.palette.foreground)
            setTextIsSelectable(true)
            background = OverlayComponents.roundedBackground(
                OverlayTheme.palette.background,
                OverlayTheme.dp(context, OverlayTheme.RADIUS_SM),
                OverlayTheme.palette.border,
                OverlayTheme.dp(context, 1f).toInt(),
            )
            val p = OverlayTheme.dp(context, 10f).toInt()
            setPadding(p, p, p, p)
            setText(GameLogBuffer.snapshot())
        }
        logText = text
        val scroll = ScrollView(context).apply {
            isFillViewport = true
            addView(
                text,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        scrollView = scroll
        card.addView(
            scroll,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )

        val buttonRow = OverlayComponents.row(context).apply {
            setPadding(0, OverlayTheme.dp(context, 10f).toInt(), 0, 0)
            addView(OverlayComponents.button(
                context,
                context.getString(R.string.overlay_logs_copy),
                OverlayComponents.ButtonVariant.Primary,
            ) {
                val clipboard = appContext.getSystemService(ClipboardManager::class.java)
                clipboard?.setPrimaryClip(
                    ClipData.newPlainText("Qomicex game log", GameLogBuffer.snapshot()),
                )
                this@LogModule.host?.showMessage(context.getString(R.string.overlay_logs_copied))
            })
            val gap = OverlayTheme.dp(context, 8f).toInt()
            (getChildAt(0).layoutParams as? LinearLayout.LayoutParams)?.marginEnd = gap
            addView(OverlayComponents.button(
                context,
                context.getString(R.string.overlay_logs_refresh),
                OverlayComponents.ButtonVariant.Outline,
            ) { refresh() })
        }
        card.addView(buttonRow)
        GameLogBuffer.addListener(listener)
        refresh()
        return card
    }

    override fun onShow() {
        visible = true
        refresh()
    }

    override fun onHide() {
        visible = false
        main.removeCallbacksAndMessages(null)
        refreshPending = false
    }

    override fun onDestroy() {
        onHide()
        GameLogBuffer.removeListener(listener)
        logText = null
        scrollView = null
        countBadge = null
        host = null
    }

    private fun scheduleRefresh() {
        if (!visible || refreshPending) return
        refreshPending = true
        main.postDelayed({
            refreshPending = false
            if (visible) refresh()
        }, 250L)
    }

    private fun refresh() {
        val text = logText ?: return
        val context = text.context
        text.text = GameLogBuffer.snapshot()
        countBadge?.text = context.getString(R.string.overlay_logs_count, GameLogBuffer.lineCount())
        scrollView?.post { scrollView?.fullScroll(View.FOCUS_DOWN) }
    }
}
