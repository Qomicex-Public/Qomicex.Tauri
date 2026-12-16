package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R
import java.util.Locale

/** 物理手柄开关与摇杆死区设置模块。 */
class GamepadModule(context: Context) : OverlayModule {
    override val id: String = "input.gamepad"
    override val title: String = context.getString(R.string.overlay_module_gamepad)
    override val order: Int = 20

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
            context.getString(R.string.overlay_gamepad_heading),
            context.getString(R.string.overlay_gamepad_desc),
        ))

        val switchRow = OverlayComponents.row(context).apply {
            val label = TextView(context).apply {
                text = context.getString(R.string.overlay_gamepad_enabled)
                textSize = 14f
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(label)
            addView(OverlayComponents.switch(context, settings.gamepadEnabled) { checked ->
                settings.gamepadEnabled = checked
            })
            setPadding(0, OverlayTheme.dp(context, 12f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        card.addView(switchRow)

        val deadzoneRow = OverlayComponents.row(context)
        val deadzoneLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_gamepad_deadzone)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val deadzoneValue = TextView(context).apply {
            text = String.format(Locale.US, "%.2f", settings.gamepadDeadzone)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        deadzoneRow.addView(deadzoneLabel)
        deadzoneRow.addView(deadzoneValue)
        card.addView(deadzoneRow)
        card.addView(OverlayComponents.slider(
            context,
            0.05f,
            0.5f,
            settings.gamepadDeadzone,
        ) { value ->
            settings.gamepadDeadzone = value
            deadzoneValue.text = String.format(Locale.US, "%.2f", value)
        })

        val cameraRow = OverlayComponents.row(context)
        val cameraLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_gamepad_camera_sensitivity)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val cameraValue = TextView(context).apply {
            text = String.format(Locale.US, "%.2f", settings.gamepadCameraSensitivity)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        cameraRow.addView(cameraLabel)
        cameraRow.addView(cameraValue)
        card.addView(cameraRow)
        card.addView(OverlayComponents.slider(
            context,
            0.2f,
            3.0f,
            settings.gamepadCameraSensitivity,
        ) { value ->
            settings.gamepadCameraSensitivity = value
            cameraValue.text = String.format(Locale.US, "%.2f", value)
        })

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
