package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R
import java.util.Locale

/** 外接键鼠灵敏度设置模块。 */
class ExternalInputModule(context: Context) : OverlayModule {
    override val id: String = "input.external"
    override val title: String = context.getString(R.string.overlay_module_external_input)
    override val order: Int = 10

    override fun createView(context: Context, host: OverlayModuleHost): View {
        val settings = OverlaySettings.get(context)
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
            context.getString(R.string.overlay_external_heading),
            context.getString(R.string.overlay_external_desc),
        ))
        val labelRow = OverlayComponents.row(context)
        val label = TextView(context).apply {
            text = context.getString(R.string.overlay_external_sensitivity)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val valueText = TextView(context).apply {
            text = String.format(Locale.US, "%.1f", settings.externalMouseSensitivity)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        labelRow.addView(label)
        labelRow.addView(valueText)
        card.addView(labelRow)
        card.addView(OverlayComponents.slider(
            context,
            0.2f,
            3.0f,
            settings.externalMouseSensitivity,
        ) { value ->
            settings.externalMouseSensitivity = value
            valueText.text = String.format(Locale.US, "%.1f", value)
        })
        column.addView(card)
        return ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
    }
}
