package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R
import java.util.Locale

/** 陀螺仪开关与灵敏度设置模块。 */
class GyroModule(context: Context) : OverlayModule {
    override val id: String = "input.gyro"
    override val title: String = context.getString(R.string.overlay_module_gyro)
    override val order: Int = 30

    override fun createView(context: Context, host: OverlayModuleHost): View {
        val settings = OverlaySettings.get(context)
        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        val card = OverlayComponents.card(context)
        card.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        )
        card.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_gyro_heading),
            context.getString(R.string.overlay_gyro_desc),
        ))

        val switchRow = OverlayComponents.row(context).apply {
            val label = TextView(context).apply {
                text = context.getString(R.string.overlay_gyro_enabled)
                textSize = 14f
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(label)
            addView(OverlayComponents.switch(context, settings.gyroEnabled) { checked ->
                settings.gyroEnabled = checked
            })
            setPadding(0, OverlayTheme.dp(context, 12f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        card.addView(switchRow)

        val sensitivityRow = OverlayComponents.row(context)
        val sensitivityLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_gyro_sensitivity)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val sensitivityValue = TextView(context).apply {
            text = String.format(Locale.US, "%.1f", settings.gyroSensitivity)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        sensitivityRow.addView(sensitivityLabel)
        sensitivityRow.addView(sensitivityValue)
        card.addView(sensitivityRow)
        card.addView(OverlayComponents.slider(
            context,
            0.1f,
            3.0f,
            settings.gyroSensitivity,
        ) { value ->
            settings.gyroSensitivity = value
            sensitivityValue.text = String.format(Locale.US, "%.1f", value)
        })
        card.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_gyro_invert_x),
            settings.gyroInvertX,
        ) { checked -> settings.gyroInvertX = checked })
        card.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_gyro_invert_y),
            settings.gyroInvertY,
        ) { checked -> settings.gyroInvertY = checked })

        column.addView(card)
        return ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
            )
        }
    }
}
