package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import com.tauri_app.qomicex_launcher.R
import kotlin.math.roundToInt

/** 手势、快捷栏规则与振动设置。 */
class GestureModule(context: Context) : OverlayModule {
    override val id: String = "input.gesture"
    override val title: String = context.getString(R.string.overlay_module_gesture)
    override val order: Int = 7

    override fun createView(context: Context, host: OverlayModuleHost): View {
        val settings = OverlaySettings.get(context)
        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

        val gestureCard = OverlaySettingRows.card(context)
        gestureCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_gesture_heading),
            context.getString(R.string.overlay_gesture_desc),
        ))
        gestureCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_gesture_enabled),
            settings.gestureEnabled,
        ) { checked -> settings.gestureEnabled = checked })
        val gestureModes = listOf(
            context.getString(R.string.overlay_gesture_mode_standard),
            context.getString(R.string.overlay_gesture_mode_build),
        )
        gestureCard.addView(OverlaySettingRows.selectRow(
            context,
            context.getString(R.string.overlay_gesture_mode),
            gestureModes,
            TouchGestureMode.entries.indexOf(settings.gestureMode),
        ) { index ->
            settings.gestureMode = TouchGestureMode.entries.getOrElse(index) { TouchGestureMode.STANDARD }
        })
        gestureCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_gesture_disable_bedrock),
            settings.disableBedrockGestures,
        ) { checked -> settings.disableBedrockGestures = checked })
        gestureCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_gesture_disable_left_half),
            settings.disableLeftHalfTouch,
        ) { checked -> settings.disableLeftHalfTouch = checked })
        column.addView(gestureCard)

        val hotbarCard = OverlaySettingRows.card(context)
        hotbarCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_hotbar_heading),
            context.getString(R.string.overlay_hotbar_desc),
        ))
        hotbarCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_hotbar_tap_enabled),
            settings.hotbarTapEnabled,
        ) { checked -> settings.hotbarTapEnabled = checked })
        hotbarCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_hotbar_custom_size),
            settings.hotbarCustomSize,
        ) { checked -> settings.hotbarCustomSize = checked })
        OverlaySettingRows.slider(
            context,
            hotbarCard,
            context.getString(R.string.overlay_hotbar_width),
            15f,
            80f,
            settings.hotbarWidth * 100f,
            { value -> "${value.roundToInt()}%" },
        ) { value -> settings.hotbarWidth = value / 100f }
        OverlaySettingRows.slider(
            context,
            hotbarCard,
            context.getString(R.string.overlay_hotbar_height),
            5f,
            30f,
            settings.hotbarHeight * 100f,
            { value -> "${value.roundToInt()}%" },
        ) { value -> settings.hotbarHeight = value / 100f }
        hotbarCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_hotbar_double_tap_offhand),
            settings.hotbarDoubleTapOffhand,
        ) { checked -> settings.hotbarDoubleTapOffhand = checked })
        hotbarCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_hotbar_long_press_inventory),
            settings.hotbarLongPressInventory,
        ) { checked -> settings.hotbarLongPressInventory = checked })
        OverlaySettingRows.slider(
            context,
            hotbarCard,
            context.getString(R.string.overlay_hotbar_long_press_delay),
            250f,
            1500f,
            settings.hotbarLongPressDelayMs.toFloat(),
            { value -> "${value.roundToInt()} ms" },
        ) { value -> settings.hotbarLongPressDelayMs = value.roundToInt() }
        OverlaySettingRows.slider(
            context,
            hotbarCard,
            context.getString(R.string.overlay_hotbar_double_tap_window),
            150f,
            600f,
            settings.hotbarDoubleTapWindowMs.toFloat(),
            { value -> "${value.roundToInt()} ms" },
        ) { value -> settings.hotbarDoubleTapWindowMs = value.roundToInt() }
        column.addView(hotbarCard)

        val vibrationCard = OverlaySettingRows.card(context)
        vibrationCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_vibration_heading),
            context.getString(R.string.overlay_vibration_desc),
        ))
        vibrationCard.addView(OverlaySettingRows.switchRow(
            context,
            context.getString(R.string.overlay_vibration_enabled),
            settings.hapticsEnabled,
        ) { checked -> settings.hapticsEnabled = checked })
        val strengths = listOf(
            context.getString(R.string.overlay_vibration_light),
            context.getString(R.string.overlay_vibration_medium),
            context.getString(R.string.overlay_vibration_strength_strong),
        )
        vibrationCard.addView(OverlaySettingRows.selectRow(
            context,
            context.getString(R.string.overlay_vibration_strength),
            strengths,
            HapticStrength.entries.indexOf(settings.hapticsStrength),
        ) { index ->
            settings.hapticsStrength = HapticStrength.entries.getOrElse(index) { HapticStrength.MEDIUM }
        })
        column.addView(vibrationCard)

        return ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
    }
}
