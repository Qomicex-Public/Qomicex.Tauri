package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.graphics.Color
import android.view.View
import android.view.ViewGroup
import android.app.Dialog
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R
import java.util.Locale

/** 虚拟控制器：全局开关/透明度/缩放、按键增删改名、大小/单键透明度与布局编辑。 */
class VirtualControllerModule(context: Context) : OverlayModule {
    override val id: String = "input.virtual_controller"
    override val title: String = context.getString(R.string.overlay_module_virtual_controller)
    override val order: Int = 5

    private var settings: OverlaySettings? = null
    private var host: OverlayModuleHost? = null
    private var editButton: TextView? = null
    private var listContainer: LinearLayout? = null
    private var editorContainer: LinearLayout? = null
    private var keyboardDialog: Dialog? = null
    private var selectedId: String? = null
    private var enabledSwitch: OverlaySwitchView? = null

    override fun createView(context: Context, host: OverlayModuleHost): View {
        this.host = host
        val settings = OverlaySettings.get(context)
        this.settings = settings
        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

        // 全局设置
        val globalCard = OverlayComponents.card(context)
        globalCard.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { bottomMargin = OverlayTheme.dp(context, 12f).toInt() }
        globalCard.addView(OverlayComponents.section(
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
            }.also { enabledSwitch = it })
            setPadding(0, OverlayTheme.dp(context, 12f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        globalCard.addView(switchRow)

        addGlobalSlider(
            context,
            globalCard,
            R.string.overlay_controller_opacity,
            0.2f,
            1.0f,
            settings.virtualControllerOpacity,
        ) { value -> settings.virtualControllerOpacity = value }

        addGlobalSlider(
            context,
            globalCard,
            R.string.overlay_controller_scale,
            0.6f,
            1.4f,
            settings.virtualControllerScale,
        ) { value -> settings.virtualControllerScale = value }

        addGlobalSlider(
            context,
            globalCard,
            R.string.overlay_controller_touch_sensitivity,
            0.2f,
            3.0f,
            settings.touchLookSensitivity,
        ) { value -> settings.touchLookSensitivity = value }

        globalCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_controller_show_border),
            settings.controllerShowBorder,
        ) { checked -> settings.controllerShowBorder = checked })
        globalCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_controller_edge_snap),
            settings.controllerEdgeSnap,
        ) { checked -> settings.controllerEdgeSnap = checked })
        OverlaySettingRows.slider(
            context,
            globalCard,
            context.getString(R.string.overlay_controller_snap_distance),
            0.005f,
            0.08f,
            settings.controllerSnapDistance,
            { value -> String.format(Locale.US, "%.1f%%", value * 100f) },
        ) { value -> settings.controllerSnapDistance = value }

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
        (edit.layoutParams as? LinearLayout.LayoutParams)?.marginEnd = OverlayTheme.dp(context, 8f).toInt()
        actionRow.addView(OverlayComponents.button(
            context,
            context.getString(R.string.overlay_controller_reset),
            OverlayComponents.ButtonVariant.Outline,
        ) {
            val current = this.settings ?: return@button
            current.virtualControllerLayout = ""
            current.virtualControllerEditMode = false
            updateEditLabel()
            selectedId = null
            refreshListAndEditor()
            this.host?.showMessage(context.getString(R.string.overlay_controller_reset_done))
        })
        globalCard.addView(actionRow)
        column.addView(globalCard)

        // 按键列表与选中按键编辑器
        val listCard = OverlayComponents.card(context)
        listCard.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { bottomMargin = OverlayTheme.dp(context, 12f).toInt() }
        listCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_controller_keys_heading),
            context.getString(R.string.overlay_controller_keys_desc),
        ))
        listContainer = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        listCard.addView(listContainer)
        editorContainer = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, OverlayTheme.dp(context, 8f).toInt(), 0, 0)
        }
        listCard.addView(editorContainer)
        column.addView(listCard)

        // 添加按键
        column.addView(OverlayComponents.button(
            context,
            context.getString(R.string.overlay_controller_add_heading),
        ) { showKeyboard(context) }, 1)

        val scroll = ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        refreshListAndEditor()
        return scroll
    }

    private fun addGlobalSlider(
        context: Context,
        card: LinearLayout,
        labelRes: Int,
        min: Float,
        max: Float,
        initial: Float,
        onChange: (Float) -> Unit,
    ) {
        val row = OverlayComponents.row(context)
        val label = TextView(context).apply {
            text = context.getString(labelRes)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val value = TextView(context).apply {
            text = String.format(Locale.US, "%.2f", initial)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        row.addView(label)
        row.addView(value)
        card.addView(row)
        card.addView(OverlayComponents.slider(context, min, max, initial) { updated ->
            onChange(updated)
            value.text = String.format(Locale.US, "%.2f", updated)
        })
    }

    private fun showKeyboard(context: Context) {
        if (keyboardDialog != null) return
        val dialog = Dialog(context, android.R.style.Theme_Material_NoActionBar_Fullscreen)
        val keyboard = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(OverlayTheme.palette.background)
        }
        val gap = OverlayTheme.dp(context, 2f).toInt()
        fun addRow(row: LinearLayout) {
            keyboard.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        fun keyButton(preset: VirtualControllerLayout.AddPreset): TextView {
            val label = if (preset.kind == ControllerButtonKind.KEY) preset.label else preset.actionName
            return OverlayComponents.button(context, label, OverlayComponents.ButtonVariant.Outline) {
                dialog.dismiss()
                addPreset(preset)
            }.apply {
                setPadding(0, 0, 0, 0)
                setSingleLine()
                androidx.core.widget.TextViewCompat.setAutoSizeTextTypeUniformWithConfiguration(
                    this, 6, 16, 1, android.util.TypedValue.COMPLEX_UNIT_DIP,
                )
            }
        }
        fun cell(weight: Float) = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, weight).apply {
            setMargins(gap, gap, gap, gap)
        }
        val widths = mapOf(
            259 to 2f, 258 to 1.5f, 92 to 1.5f, 280 to 1.75f, 257 to 2.25f,
            340 to 1.25f, 344 to 2.75f, 32 to 6.25f,
        )
        VirtualControllerLayout.keyboardRows.forEachIndexed { index, keys ->
            val row = OverlayComponents.row(context).apply { weightSum = 18.25f }
            keys.forEachIndexed { column, preset ->
                val units = widths[preset.key] ?: if (index == 5 && column < 8) 1.25f else 1f
                val space = when {
                    index == 0 && column == 1 -> 1f
                    index == 0 && column in listOf(5, 9) -> 0.5f
                    index == 4 && preset.key == 265 -> 2.25f
                    column == keys.size - 3 && index != 3 -> 0.25f
                    else -> 0f
                }
                if (space > 0f) row.addView(View(context), LinearLayout.LayoutParams(0, 1, space))
                row.addView(keyButton(preset), cell(units))
            }
            addRow(row)
        }
        val extras = OverlayComponents.row(context)
        for (preset in VirtualControllerLayout.extraButtons) {
            extras.addView(keyButton(preset), cell(1f))
        }
        extras.addView(OverlayComponents.button(
            context,
            context.getString(R.string.overlay_close),
        ) { dialog.dismiss() }, cell(1f))
        addRow(extras)
        dialog.setContentView(keyboard)
        dialog.setOnDismissListener { keyboardDialog = null }
        keyboardDialog = dialog
        dialog.show()
        dialog.window?.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
    }

    private fun currentButtons(): MutableList<ControllerButtonConfig> {
        val settings = settings ?: return mutableListOf()
        return VirtualControllerLayout.parse(settings.virtualControllerLayout).toMutableList()
    }

    private fun persist(buttons: List<ControllerButtonConfig>) {
        settings?.virtualControllerLayout = VirtualControllerLayout.encode(buttons)
    }

    private fun refreshListAndEditor() {
        val list = listContainer ?: return
        val context = list.context
        val buttons = currentButtons()
        if (buttons.none { it.id == selectedId }) {
            selectedId = buttons.firstOrNull()?.id
        }

        list.removeAllViews()
        if (buttons.isEmpty()) {
            list.addView(TextView(context).apply {
                text = context.getString(R.string.overlay_controller_no_keys)
                textSize = 13f
                setTextColor(OverlayTheme.palette.mutedForeground)
                setPadding(0, OverlayTheme.dp(context, 6f).toInt(), 0, OverlayTheme.dp(context, 6f).toInt())
            })
        } else {
            for (button in buttons) {
                val selected = button.id == selectedId
                val row = OverlayComponents.row(context).apply {
                    isClickable = true
                    setOnClickListener {
                        selectedId = button.id
                        refreshListAndEditor()
                    }
                    background = OverlayComponents.roundedBackground(
                        if (selected) OverlayTheme.palette.accent else Color.TRANSPARENT,
                        OverlayTheme.dp(context, OverlayTheme.RADIUS_SM),
                    )
                    val pad = OverlayTheme.dp(context, 8f).toInt()
                    setPadding(pad, pad, pad, pad)
                    layoutParams = LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                    ).apply { bottomMargin = OverlayTheme.dp(context, 4f).toInt() }
                }
                val name = TextView(context).apply {
                    text = (if (selected) "▸ " else "") + button.label +
                        "  ·  " + VirtualControllerLayout.actionName(button.key, button.kind)
                    textSize = 13f
                    setTextColor(OverlayTheme.palette.foreground)
                    layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
                }
                row.addView(name)
                val remove = OverlayComponents.button(
                    context,
                    context.getString(R.string.overlay_controller_remove),
                    OverlayComponents.ButtonVariant.Outline,
                ) { removeButton(button.id) }
                remove.textSize = 12f
                remove.minHeight = OverlayTheme.dp(context, 30f).toInt()
                val px = OverlayTheme.dp(context, 10f).toInt()
                val py = OverlayTheme.dp(context, 4f).toInt()
                remove.setPadding(px, py, px, py)
                row.addView(remove)
                list.addView(row)
            }
        }

        refreshEditor(buttons)
    }

    private fun refreshEditor(buttons: List<ControllerButtonConfig>) {
        val container = editorContainer ?: return
        val context = container.context
        container.removeAllViews()
        val selected = buttons.firstOrNull { it.id == selectedId } ?: return

        container.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_controller_selected, selected.label),
            context.getString(
                R.string.overlay_controller_selected_desc,
                VirtualControllerLayout.actionName(selected.key, selected.kind),
            ),
        ))

        val nameRow = OverlayComponents.row(context).apply {
            setPadding(0, OverlayTheme.dp(context, 8f).toInt(), 0, OverlayTheme.dp(context, 6f).toInt())
        }
        val nameInput = OverlayComponents.input(
            context,
            context.getString(R.string.overlay_controller_name_hint),
        ).apply {
            setText(selected.label)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = OverlayTheme.dp(context, 8f).toInt()
            }
        }
        nameRow.addView(nameInput)
        nameRow.addView(OverlayComponents.button(
            context,
            context.getString(R.string.overlay_controller_apply_name),
            OverlayComponents.ButtonVariant.Secondary,
        ) {
            val nextLabel = nameInput.text.toString().trim()
            selected.label = nextLabel.ifEmpty {
                VirtualControllerLayout.actionName(selected.key, selected.kind)
            }
            persist(buttons)
            refreshListAndEditor()
            this.host?.showMessage(context.getString(R.string.overlay_controller_name_saved))
        })
        container.addView(nameRow)
        container.addView(OverlayComponents.button(
            context,
            "按键形状：${selected.shape.title}",
            OverlayComponents.ButtonVariant.Secondary,
        ) {
            val shapes = ButtonShape.entries
            selected.shape = shapes[(selected.shape.ordinal + 1) % shapes.size]
            persist(buttons)
            refreshEditor(buttons)
        })

        val baseSize = VirtualControllerLayout.defaultSize(selected.id, selected.key, selected.kind)
        val sizeFactor = if (baseSize.second > 0f) {
            (selected.nh / baseSize.second).coerceIn(0.6f, 2.0f)
        } else {
            1f
        }
        val sizeRow = OverlayComponents.row(context)
        val sizeLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_controller_size)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val sizeValue = TextView(context).apply {
            text = String.format(Locale.US, "%.2f", sizeFactor)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        sizeRow.addView(sizeLabel)
        sizeRow.addView(sizeValue)
        container.addView(sizeRow)
        container.addView(OverlayComponents.slider(context, 0.6f, 2.0f, sizeFactor) { value ->
            selected.nw = (baseSize.first * value).coerceIn(0.03f, 0.4f)
            selected.nh = (baseSize.second * value).coerceIn(0.04f, 0.3f)
            sizeValue.text = String.format(Locale.US, "%.2f", value)
            persist(buttons)
        })

        val opacityRow = OverlayComponents.row(context)
        val opacityLabel = TextView(context).apply {
            text = context.getString(R.string.overlay_controller_key_opacity)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val opacityValue = TextView(context).apply {
            text = String.format(Locale.US, "%.2f", selected.opacity)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        opacityRow.addView(opacityLabel)
        opacityRow.addView(opacityValue)
        container.addView(opacityRow)
        container.addView(OverlayComponents.slider(context, 0.2f, 1.0f, selected.opacity) { value ->
            selected.opacity = value
            opacityValue.text = String.format(Locale.US, "%.2f", value)
            persist(buttons)
        })
    }

    private fun addPreset(preset: VirtualControllerLayout.AddPreset) {
        val settings = settings ?: return
        val buttons = currentButtons()
        val added = VirtualControllerLayout.addButton(buttons, preset)
        buttons.add(added)
        persist(buttons)
        selectedId = added.id
        refreshListAndEditor()
        val message = if (settings.virtualControllerEnabled) {
            host?.contextMessage(R.string.overlay_controller_added, preset.actionName)
        } else {
            host?.contextMessage(R.string.overlay_controller_added_disabled, preset.actionName)
        }
        if (message != null) host?.showMessage(message)
    }

    private fun removeButton(id: String) {
        val buttons = currentButtons()
        buttons.removeAll { it.id == id }
        persist(buttons)
        if (selectedId == id) selectedId = buttons.firstOrNull()?.id
        refreshListAndEditor()
        val message = host?.contextMessage(R.string.overlay_controller_removed) ?: return
        host?.showMessage(message)
    }

    private fun OverlayModuleHost.contextMessage(resId: Int, vararg args: Any): String? {
        val context = listContainer?.context ?: return null
        return context.getString(resId, *args)
    }

    override fun onShow() {
        enabledSwitch?.isChecked = settings?.virtualControllerEnabled ?: false
        updateEditLabel()
        refreshListAndEditor()
    }

    override fun onHide() {
        keyboardDialog?.dismiss()
        updateEditLabel()
    }

    override fun onDestroy() {
        val current = settings
        if (current?.virtualControllerEditMode == true) {
            current.virtualControllerEditMode = false
        }
        settings = null
        host = null
        enabledSwitch = null
        editButton = null
        listContainer = null
        editorContainer = null
        keyboardDialog?.dismiss()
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
