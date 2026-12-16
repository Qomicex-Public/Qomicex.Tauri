package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R

/** 游戏级操作：返回启动器、停止游戏、快速切换虚拟按键与进入布局编辑。 */
class GameActionsModule(context: Context) : OverlayModule {
    override val id: String = "game.actions"
    override val title: String = context.getString(R.string.overlay_module_game_actions)
    override val order: Int = 0

    private val main = Handler(Looper.getMainLooper())
    private var settings: OverlaySettings? = null
    private var controllerSwitch: OverlaySwitchView? = null
    private var stopButton: TextView? = null
    private var resetStop: Runnable? = null
    private var stopArmed = false

    override fun createView(context: Context, host: OverlayModuleHost): View {
        val settings = OverlaySettings.get(context)
        this.settings = settings
        val reset = Runnable {
            stopArmed = false
            stopButton?.text = context.getString(R.string.overlay_action_stop_game)
        }
        resetStop = reset

        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

        val actionsCard = OverlayComponents.card(context)
        actionsCard.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { bottomMargin = OverlayTheme.dp(context, 12f).toInt() }
        actionsCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_actions_heading),
            context.getString(R.string.overlay_actions_desc),
        ))
        val actionsRow = OverlayComponents.row(context).apply {
            setPadding(0, OverlayTheme.dp(context, 12f).toInt(), 0, 0)
        }
        val launcherButton = OverlayComponents.button(
            context,
            context.getString(R.string.overlay_action_return_launcher),
            OverlayComponents.ButtonVariant.Secondary,
        ) { host.returnToLauncher() }
        launcherButton.layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
            marginEnd = OverlayTheme.dp(context, 8f).toInt()
        }
        actionsRow.addView(launcherButton)

        val stop = OverlayComponents.button(
            context,
            context.getString(R.string.overlay_action_stop_game),
            OverlayComponents.ButtonVariant.Destructive,
        ) {
            if (!stopArmed) {
                stopArmed = true
                stopButton?.text = context.getString(R.string.overlay_action_stop_game_confirm)
                host.showMessage(context.getString(R.string.overlay_action_stop_game_hint))
                main.removeCallbacks(reset)
                main.postDelayed(reset, 3000L)
            } else {
                main.removeCallbacks(reset)
                stopArmed = false
                host.stopGame()
            }
        }
        stopButton = stop
        stop.layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        actionsRow.addView(stop)
        actionsCard.addView(actionsRow)
        column.addView(actionsCard)

        val controllerCard = OverlayComponents.card(context)
        controllerCard.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        )
        controllerCard.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_actions_controller_heading),
            context.getString(R.string.overlay_actions_controller_desc),
        ))
        val switchRow = OverlayComponents.row(context).apply {
            val label = TextView(context).apply {
                text = context.getString(R.string.overlay_action_show_controller)
                textSize = 14f
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(label)
            addView(OverlayComponents.switch(context, settings.virtualControllerEnabled) { checked ->
                settings.virtualControllerEnabled = checked
                if (!checked && settings.virtualControllerEditMode) {
                    settings.virtualControllerEditMode = false
                }
            }.also { controllerSwitch = it })
            setPadding(0, OverlayTheme.dp(context, 12f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        controllerCard.addView(switchRow)
        val edit = OverlayComponents.button(
            context,
            context.getString(R.string.overlay_action_edit_controller),
            OverlayComponents.ButtonVariant.Primary,
        ) {
            if (!settings.virtualControllerEnabled) {
                host.showMessage(context.getString(R.string.overlay_controller_enable_first))
                return@button
            }
            settings.virtualControllerEditMode = true
            host.closeMenu()
        }
        controllerCard.addView(edit, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { topMargin = OverlayTheme.dp(context, 8f).toInt() })
        column.addView(controllerCard)

        return ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
    }

    override fun onShow() {
        controllerSwitch?.isChecked = settings?.virtualControllerEnabled ?: false
    }

    override fun onDestroy() {
        resetStop?.let { main.removeCallbacks(it) }
        resetStop = null
        stopButton = null
        controllerSwitch = null
        settings = null
        stopArmed = false
    }
}
