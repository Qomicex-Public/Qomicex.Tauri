package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R
import java.util.Locale

/** 仅 debug 构建注册，用于验证悬浮菜单的模块注入与共享组件样式。 */
class DebugOverlayModule(private val moduleTitle: String) : OverlayModule {
    override val id: String = "debug.test"
    override val title: String get() = moduleTitle
    override val order: Int = Int.MIN_VALUE

    override fun createView(context: Context, host: OverlayModuleHost): View {
        val column = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
        }
        val card = OverlayComponents.card(context)
        card.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        )
        card.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_debug_heading),
            context.getString(R.string.overlay_debug_description),
        ))

        val badgeRow = OverlayComponents.row(context).apply {
            addView(OverlayComponents.badge(context, context.getString(R.string.overlay_debug_badge), primary = true))
            setPadding(0, OverlayTheme.dp(context, 8f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        card.addView(badgeRow)

        val switchRow = OverlayComponents.row(context).apply {
            val label = TextView(context).apply {
                text = context.getString(R.string.overlay_debug_switch)
                textSize = 14f
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            val toggle = OverlayComponents.switch(context, false) { checked ->
                host.showMessage(
                    context.getString(
                        R.string.overlay_debug_switch_message,
                        if (checked) {
                            context.getString(R.string.overlay_state_on)
                        } else {
                            context.getString(R.string.overlay_state_off)
                        },
                    ),
                )
            }
            addView(label)
            addView(toggle)
            setPadding(0, OverlayTheme.dp(context, 10f).toInt(), 0, OverlayTheme.dp(context, 6f).toInt())
        }
        card.addView(switchRow)

        val sliderLabelRow = OverlayComponents.row(context)
        val sliderLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_debug_slider)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val sliderValue = TextView(context).apply {
            text = "1.0"
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        sliderLabelRow.addView(sliderLabel)
        sliderLabelRow.addView(sliderValue)
        card.addView(sliderLabelRow)
        val slider = OverlayComponents.slider(context, 0.2f, 3.0f, 1.0f) { value ->
            sliderValue.text = String.format(Locale.US, "%.1f", value)
        }
        card.addView(slider)

        val buttonRow = OverlayComponents.row(context).apply {
            val gap = OverlayTheme.dp(context, 8f).toInt()
            setPadding(0, OverlayTheme.dp(context, 14f).toInt(), 0, 0)
            addView(OverlayComponents.button(
                context,
                context.getString(R.string.overlay_debug_button),
                OverlayComponents.ButtonVariant.Primary,
            ) { host.showMessage(context.getString(R.string.overlay_debug_button_message)) })
            val primary = getChildAt(0) as TextView
            (primary.layoutParams as? LinearLayout.LayoutParams)?.marginEnd = gap
            addView(OverlayComponents.button(
                context,
                context.getString(R.string.overlay_close),
                OverlayComponents.ButtonVariant.Outline,
            ) { host.closeMenu() })
        }
        card.addView(buttonRow)

        column.addView(card)
        val scroll = ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        return scroll
    }
}
