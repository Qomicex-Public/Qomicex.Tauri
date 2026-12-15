package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R
import java.util.Locale

/** 虚拟控制器开关、透明度、缩放与布局编辑模块。 */
class VirtualControllerModule(context: Context) : OverlayModule {
    override val id: String = "input.virtual_controller"
    override val title: String = context.getString(R.string.overlay_module_virtual_controller)
    override val order: Int = 5

    private var settings: OverlaySettings? = null
    private var host: OverlayModuleHost? = null
    private var editButton: TextView? = null

    override fun createView(context: Context, host: OverlayModuleHost): View {
        this.host = host
        val settings = OverlaySettings.get(context)
        this.settings = settings
        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        val card = OverlayComponents.card(context)
        card.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        )
        card.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_controller_heading),
            context.getString(R.string.overlay_controller_desc),
        ))

        val switchRow = OverlayComponents.row(context).apply {
            val label = TextView(context).apply {
                text = context.getString(R.string.overlay_controller_enabled)
                textSize = 14f
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(label)
            addView(OverlayComponents.switch(context, settings.virtualControllerEnabled) { checked ->
                settings.virtualControllerEnabled = checked
                if (!checked && settings.virtualControllerEditMode) {
                    settings.virtualControllerEditMode = false
                    updateEditLabel()
                }
            })
            setPadding(0, OverlayTheme.dp(context, 12f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        card.addView(switchRow)

        val opacityRow = OverlayComponents.row(context)
        val opacityLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_controller_opacity)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val opacityValue = TextView(context).apply {
            text = String.format(Locale.US, "%.2f", settings.virtualControllerOpacity)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        opacityRow.addView(opacityLabel)
        opacityRow.addView(opacityValue)
        card.addView(opacityRow)
        card.addView(OverlayComponents.slider(
            context,
            0.2f,
            1.0f,
            settings.virtualControllerOpacity,
        ) { value ->
            settings.virtualControllerOpacity = value
            opacityValue.text = String.format(Locale.US, "%.2f", value)
        })

        val scaleRow = OverlayComponents.row(context)
        val scaleLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_controller_scale)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val scaleValue = TextView(context).apply {
            text = String.format(Locale.US, "%.2f", settings.virtualControllerScale)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        scaleRow.addView(scaleLabel)
        scaleRow.addView(scaleValue)
        card.addView(scaleRow)
        card.addView(OverlayComponents.slider(
            context,
            0.6f,
            1.4f,
            settings.virtualControllerScale,
        ) { value ->
            settings.virtualControllerScale = value
            scaleValue.text = String.format(Locale.US, "%.2f", value)
        })

        val actionRow = OverlayComponents.row(context).apply {
            setPadding(0, OverlayTheme.dp(context, 14f).toInt(), 0, 0)
        }
        val edit = OverlayComponents.button(
            context,
            "",
            OverlayComponents.ButtonVariant.Primary,
        ) {
            val current = this.settings ?: return@button
            if (!current.virtualControllerEnabled) {
                this.host?.showMessage(context.getString(R.string.overlay_controller_enable_first))
                return@button
            }
            val next = !current.virtualControllerEditMode
            current.virtualControllerEditMode = next
            updateEditLabel()
            if (next) {
                this.host?.closeMenu()
            }
        }
        editButton = edit
        updateEditLabel()
        actionRow.addView(edit)
        val gap = OverlayTheme.dp(context, 8f).toInt()
        (edit.layoutParams as? LinearLayout.LayoutParams)?.marginEnd = gap
        actionRow.addView(OverlayComponents.button(
            context,
            context.getString(R.string.overlay_controller_reset),
            OverlayComponents.ButtonVariant.Outline,
        ) {
            val current = this.settings ?: return@button
            current.virtualControllerLayout = ""
            this.host?.showMessage(context.getString(R.string.overlay_controller_reset_done))
        })
        card.addView(actionRow)

        column.addView(card)
        return ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
            )
        }
    }

    override fun onShow() {
        updateEditLabel()
    }

    override fun onHide() {
        updateEditLabel()
    }

    override fun onDestroy() {
        val current = settings
        if (current?.virtualControllerEditMode == true) {
            current.virtualControllerEditMode = false
        }
        settings = null
        host = null
        editButton = null
    }

    private fun updateEditLabel() {
        val button = editButton ?: return
        val context = button.context
        val editing = settings?.virtualControllerEditMode == true
        button.text = context.getString(
            if (editing) R.string.overlay_controller_finish_edit else R.string.overlay_controller_edit,
        )
    }
}
