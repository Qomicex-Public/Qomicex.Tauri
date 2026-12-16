package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import com.tauri_app.qomicex_launcher.R
import java.util.Locale

/** 鼠标控制、灵敏度与自绘指针外观设置。 */
class ExternalInputModule(context: Context) : OverlayModule {
    override val id: String = "input.external"
    override val title: String = context.getString(R.string.overlay_module_external_input)
    override val order: Int = 10

    override fun createView(context: Context, host: OverlayModuleHost): View {
        val settings = OverlaySettings.get(context)
        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

        val controlCard = OverlaySettingRows.card(context)
        controlCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_mouse_control_heading),
            context.getString(R.string.overlay_mouse_control_desc),
        ))
        val modes = listOf(
            context.getString(R.string.overlay_mouse_mode_click),
            context.getString(R.string.overlay_mouse_mode_drag),
        )
        controlCard.addView(OverlaySettingRows.selectRow(
            context,
            context.getString(R.string.overlay_mouse_control_mode),
            modes,
            MouseControlMode.entries.indexOf(settings.mouseControlMode),
        ) { index ->
            settings.mouseControlMode = MouseControlMode.entries.getOrElse(index) { MouseControlMode.CLICK }
        })
        controlCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_mouse_physical_control),
            settings.physicalMouseControl,
        ) { checked -> settings.physicalMouseControl = checked })
        column.addView(controlCard)

        val sensitivityCard = OverlaySettingRows.card(context)
        sensitivityCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_mouse_sensitivity_heading),
            context.getString(R.string.overlay_mouse_sensitivity_desc),
        ))
        OverlaySettingRows.slider(
            context,
            sensitivityCard,
            context.getString(R.string.overlay_external_sensitivity),
            0.2f,
            3f,
            settings.externalMouseSensitivity,
            { value -> String.format(Locale.US, "%.1f", value) },
        ) { value -> settings.externalMouseSensitivity = value }
        OverlaySettingRows.slider(
            context,
            sensitivityCard,
            context.getString(R.string.overlay_mouse_visible_sensitivity),
            0.2f,
            3f,
            settings.externalMouseVisibleSensitivity,
            { value -> String.format(Locale.US, "%.1f", value) },
        ) { value -> settings.externalMouseVisibleSensitivity = value }
        column.addView(sensitivityCard)

        val cursorCard = OverlaySettingRows.card(context)
        cursorCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_cursor_heading),
            context.getString(R.string.overlay_cursor_desc),
        ))
        OverlaySettingRows.slider(
            context,
            cursorCard,
            context.getString(R.string.overlay_cursor_size),
            8f,
            40f,
            settings.cursorSizeDp,
            { value -> "${String.format(Locale.US, "%.0f", value)} dp" },
        ) { value -> settings.cursorSizeDp = value }
        OverlaySettingRows.slider(
            context,
            cursorCard,
            context.getString(R.string.overlay_cursor_offset_x),
            -32f,
            32f,
            settings.cursorOffsetXDp,
            { value -> "${String.format(Locale.US, "%.0f", value)} dp" },
        ) { value -> settings.cursorOffsetXDp = value }
        OverlaySettingRows.slider(
            context,
            cursorCard,
            context.getString(R.string.overlay_cursor_offset_y),
            -32f,
            32f,
            settings.cursorOffsetYDp,
            { value -> "${String.format(Locale.US, "%.0f", value)} dp" },
        ) { value -> settings.cursorOffsetYDp = value }
        val reset = OverlayComponents.button(
            context,
            context.getString(R.string.overlay_cursor_reset),
            OverlayComponents.ButtonVariant.Outline,
        ) {
            settings.cursorSizeDp = 15f
            settings.cursorOffsetXDp = 0f
            settings.cursorOffsetYDp = 0f
            host.showMessage(context.getString(R.string.overlay_cursor_reset_done))
        }
        cursorCard.addView(reset, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { topMargin = OverlayTheme.dp(context, 10f).toInt() })
        column.addView(cursorCard)

        return ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
    }
}
