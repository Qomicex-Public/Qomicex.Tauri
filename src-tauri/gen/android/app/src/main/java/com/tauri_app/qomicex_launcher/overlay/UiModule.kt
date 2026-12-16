package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R
import java.util.Locale

/** 悬浮层外观与性能显示设置：悬浮球透明度/位置、FPS/内存浮层。 */
class UiModule(context: Context) : OverlayModule {
    override val id: String = "overlay.ui"
    override val title: String = context.getString(R.string.overlay_module_ui)
    override val order: Int = 35

    override fun createView(context: Context, host: OverlayModuleHost): View {
        val settings = OverlaySettings.get(context)
        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

        val ballCard = OverlayComponents.card(context)
        ballCard.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { bottomMargin = OverlayTheme.dp(context, 12f).toInt() }
        ballCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_ui_ball_heading),
            context.getString(R.string.overlay_ui_ball_desc),
        ))
        val opacityRow = OverlayComponents.row(context)
        val opacityLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_ui_ball_opacity)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val opacityValue = TextView(context).apply {
            text = String.format(Locale.US, "%.2f", settings.menuBallOpacity)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        opacityRow.addView(opacityLabel)
        opacityRow.addView(opacityValue)
        ballCard.addView(opacityRow)
        ballCard.addView(OverlayComponents.slider(context, 0.3f, 1.0f, settings.menuBallOpacity) { value ->
            settings.menuBallOpacity = value
            opacityValue.text = String.format(Locale.US, "%.2f", value)
        })
        ballCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_ui_ball_locked),
            settings.menuBallLocked,
        ) { checked -> settings.menuBallLocked = checked })
        val resetBall = OverlayComponents.button(
            context,
            context.getString(R.string.overlay_ui_reset_ball),
            OverlayComponents.ButtonVariant.Outline,
        ) {
            settings.menuBallResetToken = settings.menuBallResetToken + 1
            host.showMessage(context.getString(R.string.overlay_ui_reset_ball_done))
        }
        ballCard.addView(resetBall, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { topMargin = OverlayTheme.dp(context, 10f).toInt() })
        column.addView(ballCard)

        val perfCard = OverlayComponents.card(context)
        perfCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_ui_perf_heading),
            context.getString(R.string.overlay_ui_perf_desc),
        ))
        val fpsRow = OverlayComponents.row(context).apply {
            val label = TextView(context).apply {
                text = context.getString(R.string.overlay_ui_show_fps)
                textSize = 14f
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(label)
            addView(OverlayComponents.switch(context, settings.showPerformanceFps) { checked ->
                settings.showPerformanceFps = checked
            })
            setPadding(0, OverlayTheme.dp(context, 12f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        perfCard.addView(fpsRow)
        val memRow = OverlayComponents.row(context).apply {
            val label = TextView(context).apply {
                text = context.getString(R.string.overlay_ui_show_memory)
                textSize = 14f
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(label)
            addView(OverlayComponents.switch(context, settings.showPerformanceMemory) { checked ->
                settings.showPerformanceMemory = checked
            })
            setPadding(0, OverlayTheme.dp(context, 4f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        perfCard.addView(memRow)
        perfCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_ui_show_fps_chart),
            settings.showPerformanceChart,
        ) { checked -> settings.showPerformanceChart = checked })
        val resetHud = OverlayComponents.button(
            context,
            context.getString(R.string.overlay_ui_reset_perf_hud),
            OverlayComponents.ButtonVariant.Outline,
        ) {
            settings.performanceHudX = -1f
            settings.performanceHudY = -1f
            host.showMessage(context.getString(R.string.overlay_ui_reset_perf_hud_done))
        }
        perfCard.addView(resetHud, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { topMargin = OverlayTheme.dp(context, 10f).toInt() })
        column.addView(perfCard)

        return ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
    }
}
