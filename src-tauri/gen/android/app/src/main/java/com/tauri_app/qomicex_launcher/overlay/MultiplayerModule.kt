package com.tauri_app.qomicex_launcher.overlay

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R
import org.json.JSONObject

/** 管理当前联机会话：状态、房间码、玩家列表、离开与房主踢人。 */
class MultiplayerModule(context: Context) : OverlayModule {
    override val id: String = "overlay.multiplayer"
    override val title: String = context.getString(R.string.overlay_module_multiplayer)
    override val order: Int = 50

    private val main = Handler(Looper.getMainLooper())
    private var appContext: Context = context.applicationContext
    private var host: OverlayModuleHost? = null
    private var rootView: View? = null
    private var statusText: TextView? = null
    private var roomRow: LinearLayout? = null
    private var roomCodeText: TextView? = null
    private var serverText: TextView? = null
    private var playersContainer: LinearLayout? = null
    private var currentRoomCode: String? = null
    private var visible = false
    private var generation = 0
    private var polling = false
    private var form: LinearLayout? = null
    private var leaveButton: View? = null
    private var starting = false

    override fun createView(context: Context, host: OverlayModuleHost): View {
        appContext = context.applicationContext
        this.host = host
        val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        val card = OverlayComponents.card(context)
        card.layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        )
        card.addView(OverlayComponents.section(
            context,
            context.getString(R.string.overlay_multiplayer_heading),
            context.getString(R.string.overlay_multiplayer_desc),
        ))

        statusText = TextView(context).apply {
            text = context.getString(R.string.overlay_multiplayer_loading)
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            setPadding(0, OverlayTheme.dp(context, 8f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
        }
        card.addView(statusText)

        roomRow = OverlayComponents.row(context).apply {
            val label = TextView(context).apply {
                text = context.getString(R.string.overlay_multiplayer_room_code)
                textSize = 13f
                setTextColor(OverlayTheme.palette.mutedForeground)
                setPadding(0, 0, OverlayTheme.dp(context, 8f).toInt(), 0)
            }
            roomCodeText = TextView(context).apply {
                textSize = 14f
                typeface = android.graphics.Typeface.MONOSPACE
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(label)
            addView(roomCodeText)
            addView(OverlayComponents.button(
                context,
                context.getString(R.string.overlay_multiplayer_copy),
                OverlayComponents.ButtonVariant.Outline,
            ) {
                val code = currentRoomCode
                if (!code.isNullOrEmpty()) {
                    val clipboard = appContext.getSystemService(ClipboardManager::class.java)
                    clipboard?.setPrimaryClip(ClipData.newPlainText("Qomicex room code", code))
                    this@MultiplayerModule.host?.showMessage(
                        context.getString(R.string.overlay_multiplayer_copied),
                    )
                }
            })
            visibility = View.GONE
        }
        card.addView(roomRow)

        serverText = TextView(context).apply {
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
            setPadding(0, OverlayTheme.dp(context, 4f).toInt(), 0, 0)
        }
        card.addView(serverText)

        val port = OverlayComponents.input(context, "开放到局域网的端口").apply {
            inputType = InputType.TYPE_CLASS_NUMBER
        }
        val code = OverlayComponents.input(context, "房间码")
        form = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            addView(OverlayComponents.row(context).apply {
                addView(port, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                addView(OverlayComponents.button(context, "创建房间") {
                    val number = port.text.toString().trim().toIntOrNull()
                    if (number == null || number !in 1..65535) {
                        port.error = "请输入 1 到 65535 之间的端口"
                    } else {
                        startRoom { BackendClient.hostPort(appContext, number) }
                    }
                })
            })
            addView(OverlayComponents.row(context).apply {
                addView(code, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                addView(OverlayComponents.button(context, "加入房间") {
                    val value = code.text.toString().trim()
                    if (value.isBlank()) {
                        code.error = "请输入房间码"
                    } else {
                        startRoom { BackendClient.join(appContext, value) }
                    }
                })
            })
        }
        card.addView(form)

        playersContainer = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, OverlayTheme.dp(context, 8f).toInt(), 0, 0)
        }
        card.addView(playersContainer)

        val actions = OverlayComponents.row(context).apply {
            setPadding(0, OverlayTheme.dp(context, 12f).toInt(), 0, 0)
            addView(OverlayComponents.button(
                context,
                context.getString(R.string.overlay_multiplayer_refresh),
                OverlayComponents.ButtonVariant.Outline,
            ) { refreshNow() })
            val gap = OverlayTheme.dp(context, 8f).toInt()
            (getChildAt(0).layoutParams as? LinearLayout.LayoutParams)?.marginEnd = gap
            addView(OverlayComponents.button(
                context,
                context.getString(R.string.overlay_multiplayer_leave),
                OverlayComponents.ButtonVariant.Destructive,
            ) { leaveRoom() }.also { leaveButton = it })
        }
        leaveButton?.visibility = View.GONE
        card.addView(actions)

        column.addView(card)
        val scroll = ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        rootView = scroll
        return scroll
    }

    override fun onShow() {
        visible = true
        generation += 1
        polling = false
        main.removeCallbacksAndMessages(null)
        if (starting) statusText?.setText(R.string.overlay_multiplayer_status_starting)
        pollOnce(generation)
    }

    override fun onHide() {
        visible = false
        generation += 1
        polling = false
        main.removeCallbacksAndMessages(null)
    }

    override fun onDestroy() {
        onHide()
        host = null
        form = null
        leaveButton = null
        rootView = null
        statusText = null
        roomRow = null
        roomCodeText = null
        serverText = null
        playersContainer = null
    }

    private fun startRoom(request: () -> JSONObject) {
        if (starting) return
        val root = rootView ?: return
        root.findFocus()?.clearFocus()
        root.context.getSystemService(android.view.inputmethod.InputMethodManager::class.java)
            ?.hideSoftInputFromWindow(root.windowToken, 0)
        starting = true
        form?.visibility = View.GONE
        statusText?.text = rootView?.context?.getString(R.string.overlay_multiplayer_status_starting)
        generation++
        main.removeCallbacksAndMessages(null)
        Thread({
            val result = runCatching { request() }
            main.post {
                starting = false
                result.onFailure { host?.showMessage(it.message ?: "联机失败") }
                refreshNow()
            }
        }, "qomicex-overlay-connect").start()
    }

    private fun refreshNow() {
        if (!visible || starting) return
        val gen = ++generation
        main.removeCallbacksAndMessages(null)
        polling = false
        pollOnce(gen)
    }

    private fun pollOnce(gen: Int) {
        if (!visible || gen != generation || polling || starting) return
        polling = true
        Thread({
            val result = runCatching { BackendClient.getStatus(appContext) }
            main.post {
                if (!visible || gen != generation) return@post
                polling = false
                result.onSuccess { renderStatus(it) }
                    .onFailure { renderError(it.message ?: "加载联机状态失败") }
                main.removeCallbacksAndMessages(null)
                main.postDelayed({ if (visible && gen == generation) pollOnce(gen) }, 2000L)
            }
        }, "qomicex-overlay-mp").start()
    }

    private fun renderStatus(json: JSONObject) {
        val root = rootView ?: return
        val context = root.context
        val mode = json.optString("mode", "idle")
        form?.visibility = if (mode == "idle") View.VISIBLE else View.GONE
        leaveButton?.visibility = if (mode == "host" || mode == "guest") View.VISIBLE else View.GONE
        statusText?.text = when (mode) {
            "host" -> context.getString(R.string.overlay_multiplayer_status_host)
            "guest" -> context.getString(R.string.overlay_multiplayer_status_guest)
            "starting" -> context.getString(R.string.overlay_multiplayer_status_starting)
            else -> context.getString(R.string.overlay_multiplayer_status_idle)
        }
        val code = json.optString("roomCode").takeIf { it.isNotEmpty() && it != "null" }
        currentRoomCode = code
        roomCodeText?.text = code.orEmpty()
        roomRow?.visibility = if (code == null) View.GONE else View.VISIBLE
        val mcHost = json.optString("mcHost").takeIf { it.isNotEmpty() && it != "null" }
        val mcPort = json.optInt("mcPort", 0)
        serverText?.text = if (mcHost != null && mcPort > 0) {
            context.getString(R.string.overlay_multiplayer_server, mcHost, mcPort)
        } else {
            val error = json.optString("error").takeIf { it.isNotEmpty() && it != "null" }
            error?.let { context.getString(R.string.overlay_multiplayer_error, it) }.orEmpty()
        }
        val container = playersContainer ?: return
        container.removeAllViews()
        val players = json.optJSONArray("players")
        if (players != null && players.length() > 0) {
            val title = TextView(context).apply {
                text = context.getString(R.string.overlay_multiplayer_players)
                textSize = 13f
                setTextColor(OverlayTheme.palette.mutedForeground)
                setPadding(0, 0, 0, OverlayTheme.dp(context, 4f).toInt())
            }
            container.addView(title)
            for (index in 0 until players.length()) {
                val player = players.optJSONObject(index) ?: continue
                val name = player.optString("name").ifBlank { "?" }
                val kind = player.optString("kind")
                val machineId = player.optString("machineId")
                val row = OverlayComponents.row(context).apply {
                    setPadding(0, OverlayTheme.dp(context, 4f).toInt(), 0, 0)
                }
                val nameView = TextView(context).apply {
                    text = if (kind == "host") {
                        context.getString(R.string.overlay_multiplayer_player_host, name)
                    } else {
                        name
                    }
                    textSize = 14f
                    setTextColor(OverlayTheme.palette.foreground)
                    layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
                }
                row.addView(nameView)
                if (mode == "host" && kind != "host" && machineId.isNotEmpty()) {
                    row.addView(OverlayComponents.button(
                        context,
                        context.getString(R.string.overlay_multiplayer_kick),
                        OverlayComponents.ButtonVariant.Outline,
                    ) { kickPlayer(machineId) })
                }
                container.addView(row)
            }
        } else {
            val empty = TextView(context).apply {
                text = context.getString(R.string.overlay_multiplayer_no_players)
                textSize = 13f
                setTextColor(OverlayTheme.palette.mutedForeground)
            }
            container.addView(empty)
        }
    }

    private fun renderError(message: String) {
        val context = rootView?.context ?: return
        form?.visibility = View.GONE
        leaveButton?.visibility = View.GONE
        statusText?.text = context.getString(R.string.overlay_multiplayer_unavailable, message)
        roomRow?.visibility = View.GONE
        serverText?.text = ""
        playersContainer?.removeAllViews()
    }

    private fun leaveRoom() {
        val context = rootView?.context ?: return
        Thread({
            val result = runCatching { BackendClient.leave(appContext) }
            main.post {
                result.onSuccess {
                    host?.showMessage(context.getString(R.string.overlay_multiplayer_left))
                    refreshNow()
                }.onFailure {
                    host?.showMessage(
                        context.getString(R.string.overlay_multiplayer_leave_failed, it.message ?: ""),
                    )
                }
            }
        }, "qomicex-overlay-mp-leave").start()
    }

    private fun kickPlayer(machineId: String) {
        val context = rootView?.context ?: return
        Thread({
            val result = runCatching { BackendClient.kick(appContext, machineId) }
            main.post {
                result.onSuccess {
                    host?.showMessage(context.getString(R.string.overlay_multiplayer_kicked))
                    refreshNow()
                }.onFailure {
                    host?.showMessage(
                        context.getString(R.string.overlay_multiplayer_kick_failed, it.message ?: ""),
                    )
                }
            }
        }, "qomicex-overlay-mp-kick").start()
    }
}
