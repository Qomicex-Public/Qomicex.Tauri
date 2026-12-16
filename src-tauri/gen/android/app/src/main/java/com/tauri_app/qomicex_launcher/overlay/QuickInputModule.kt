package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tauri_app.qomicex_launcher.R

/** 快捷输入：保存常用聊天/指令，一键关闭菜单并在游戏内发送。 */
class QuickInputModule(context: Context) : OverlayModule {
    override val id: String = "overlay.quick_input"
    override val title: String = context.getString(R.string.overlay_module_quick_input)
    override val order: Int = 45

    private var settings: OverlaySettings? = null
    private var listContainer: LinearLayout? = null
    private var inputField: android.widget.EditText? = null
    private var host: OverlayModuleHost? = null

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
            context.getString(R.string.overlay_quick_input_heading),
            context.getString(R.string.overlay_quick_input_desc),
        ))
        val inputRow = OverlayComponents.row(context).apply {
            setPadding(0, OverlayTheme.dp(context, 10f).toInt(), 0, OverlayTheme.dp(context, 8f).toInt())
        }
        val input = OverlayComponents.input(
            context,
            context.getString(R.string.overlay_quick_input_hint),
        ).apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = OverlayTheme.dp(context, 8f).toInt()
            }
            imeOptions = EditorInfo.IME_ACTION_DONE
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_DONE) {
                    addSnippet(text.toString())
                    true
                } else {
                    false
                }
            }
        }
        inputField = input
        inputRow.addView(input)
        inputRow.addView(OverlayComponents.button(
            context,
            context.getString(R.string.overlay_quick_input_add),
            OverlayComponents.ButtonVariant.Primary,
        ) { addSnippet(input.text.toString()) })
        card.addView(inputRow)
        listContainer = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        card.addView(listContainer)
        column.addView(card)
        refreshList()
        return ScrollView(context).apply {
            isFillViewport = true
            addView(
                column,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
    }

    override fun onShow() {
        refreshList()
    }

    override fun onDestroy() {
        settings = null
        listContainer = null
        inputField = null
        host = null
    }

    private fun parseSnippets(): MutableList<String> {
        val raw = settings?.quickInputs ?: return mutableListOf()
        return raw.lines().map { it.trim() }.filter { it.isNotEmpty() }.distinct().toMutableList()
    }

    private fun saveSnippets(items: List<String>) {
        settings?.quickInputs = items.joinToString("\n")
    }

    private fun addSnippet(raw: String) {
        val text = raw.trim().replace('\n', ' ').replace('\r', ' ')
        if (text.isEmpty()) return
        val items = parseSnippets()
        val added = !items.contains(text)
        if (added) {
            items.add(text)
            saveSnippets(items)
        }
        inputField?.setText("")
        refreshList()
        if (added) {
            host?.showMessage(
                listContainer?.context?.getString(R.string.overlay_quick_input_added) ?: return,
            )
        }
    }

    private fun removeSnippet(text: String) {
        val items = parseSnippets().filterNot { it == text }
        saveSnippets(items)
        refreshList()
    }

    private fun refreshList() {
        val container = listContainer ?: return
        val context = container.context
        container.removeAllViews()
        val items = parseSnippets()
        if (items.isEmpty()) {
            container.addView(TextView(context).apply {
                text = context.getString(R.string.overlay_quick_input_empty)
                textSize = 13f
                setTextColor(OverlayTheme.palette.mutedForeground)
                setPadding(0, OverlayTheme.dp(context, 4f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
            })
            return
        }
        for (item in items) {
            val row = OverlayComponents.row(context).apply {
                setPadding(0, OverlayTheme.dp(context, 4f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
            }
            val label = TextView(context).apply {
                text = item
                textSize = 13f
                maxLines = 2
                setTextColor(OverlayTheme.palette.foreground)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginEnd = OverlayTheme.dp(context, 6f).toInt()
                }
            }
            row.addView(label)
            val send = OverlayComponents.button(
                context,
                context.getString(R.string.overlay_quick_input_send),
                OverlayComponents.ButtonVariant.Primary,
            ) { host?.sendQuickInput(item) }
            send.textSize = 12f
            send.minHeight = OverlayTheme.dp(context, 30f).toInt()
            val px = OverlayTheme.dp(context, 10f).toInt()
            val py = OverlayTheme.dp(context, 4f).toInt()
            send.setPadding(px, py, px, py)
            send.layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply { marginEnd = OverlayTheme.dp(context, 6f).toInt() }
            row.addView(send)
            val remove = OverlayComponents.button(
                context,
                context.getString(R.string.overlay_controller_remove),
                OverlayComponents.ButtonVariant.Outline,
            ) { removeSnippet(item) }
            remove.textSize = 12f
            remove.minHeight = OverlayTheme.dp(context, 30f).toInt()
            remove.setPadding(px, py, px, py)
            row.addView(remove)
            container.addView(row)
        }
    }
}
