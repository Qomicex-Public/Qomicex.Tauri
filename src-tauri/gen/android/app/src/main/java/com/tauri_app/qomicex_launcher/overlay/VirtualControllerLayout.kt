package com.tauri_app.qomicex_launcher.overlay

import android.graphics.RectF
import org.json.JSONArray
import org.json.JSONObject

enum class ControllerButtonKind(val wire: String) {
    KEY("key"),
    MOUSE_LEFT("mouse_left"),
    MOUSE_RIGHT("mouse_right"),
    MOUSE_MIDDLE("mouse_middle"),
    KEYBOARD("keyboard");

    companion object {
        fun fromWire(value: String?): ControllerButtonKind =
            entries.firstOrNull { it.wire == value } ?: KEY
    }
}

enum class ButtonShape(val title: String) {
    ROUNDED("圆角矩形"), CIRCLE("圆形"), RECTANGLE("矩形"),
}

class ControllerButtonConfig(
    var id: String,
    var label: String,
    val key: Int,
    val kind: ControllerButtonKind,
    var nx: Float,
    var ny: Float,
    var nw: Float,
    var nh: Float,
    var opacity: Float = 1f,
    var shape: ButtonShape = ButtonShape.ROUNDED,
) {
    val rect: RectF = RectF()
    var held: Boolean = false
}

/** 虚拟按键配置的默认布局、序列化、旧版迁移与添加预设。 */
object VirtualControllerLayout {
    data class AddPreset(
        val key: Int,
        val kind: ControllerButtonKind,
        val label: String,
        val actionName: String,
        val nw: Float = 0.07f,
        val nh: Float = 0.11f,
    )

    fun defaults(): List<ControllerButtonConfig> = listOf(
        // 顶部工具栏
        ControllerButtonConfig("esc", "Esc", 256, ControllerButtonKind.KEY, 0.01f, 0.015f, 0.075f, 0.11f),
        ControllerButtonConfig("f3", "F3", 292, ControllerButtonKind.KEY, 0.095f, 0.015f, 0.075f, 0.11f),
        ControllerButtonConfig("t", "T", 84, ControllerButtonKind.KEY, 0.18f, 0.015f, 0.075f, 0.11f),
        ControllerButtonConfig("input", "Input", 0, ControllerButtonKind.KEYBOARD, 0.455f, 0.015f, 0.085f, 0.11f),
        ControllerButtonConfig("enter", "Enter", 257, ControllerButtonKind.KEY, 0.80f, 0.015f, 0.085f, 0.11f),
        ControllerButtonConfig("backspace", "BackSp", 259, ControllerButtonKind.KEY, 0.895f, 0.015f, 0.095f, 0.11f),
        // 左侧方向键与潜行
        ControllerButtonConfig("w", "▲", 87, ControllerButtonKind.KEY, 0.095f, 0.54f, 0.07f, 0.11f),
        ControllerButtonConfig("a", "◀", 65, ControllerButtonKind.KEY, 0.02f, 0.66f, 0.07f, 0.11f),
        ControllerButtonConfig("shift", "Shift", 340, ControllerButtonKind.KEY, 0.095f, 0.66f, 0.07f, 0.11f),
        ControllerButtonConfig("d", "▶", 68, ControllerButtonKind.KEY, 0.17f, 0.66f, 0.07f, 0.11f),
        ControllerButtonConfig("s", "▼", 83, ControllerButtonKind.KEY, 0.095f, 0.78f, 0.07f, 0.11f),
        // 右侧动作区
        ControllerButtonConfig("q", "Q", 81, ControllerButtonKind.KEY, 0.91f, 0.22f, 0.07f, 0.10f),
        ControllerButtonConfig("e", "E", 69, ControllerButtonKind.KEY, 0.76f, 0.76f, 0.07f, 0.10f),
        ControllerButtonConfig("mouse_left", "×", 0, ControllerButtonKind.MOUSE_LEFT, 0.75f, 0.48f, 0.065f, 0.10f),
        ControllerButtonConfig("mouse_right", "●", 1, ControllerButtonKind.MOUSE_RIGHT, 0.86f, 0.34f, 0.065f, 0.10f),
        ControllerButtonConfig("mouse_middle", "■", 2, ControllerButtonKind.MOUSE_MIDDLE, 0.86f, 0.48f, 0.065f, 0.10f),
        ControllerButtonConfig("space", "Space", 32, ControllerButtonKind.KEY, 0.865f, 0.745f, 0.115f, 0.15f),
    )

    private fun key(code: Int, label: String, width: Float = 0.07f) =
        AddPreset(code, ControllerButtonKind.KEY, label, label, width)

    private fun chars(labels: String) = labels.map { key(it.code, it.toString()) }

    val keyboardRows = listOf(
        listOf(key(256, "Esc", 0.075f)) + (1..12).map { key(289 + it, "F$it") } +
            listOf(key(283, "PrtSc"), key(281, "ScrLk"), key(284, "Pause")),
        chars("`1234567890-=") + listOf(key(259, "BackSp", 0.095f),
            key(260, "Ins"), key(268, "Home"), key(266, "PgUp")),
        listOf(key(258, "Tab")) + chars("QWERTYUIOP[]\\") +
            listOf(key(261, "Del"), key(269, "End"), key(267, "PgDn")),
        listOf(key(280, "Caps")) + chars("ASDFGHJKL;'") + key(257, "Enter", 0.085f),
        listOf(key(340, "LShift", 0.085f), key(161, "ISO")) + chars("ZXCVBNM,./") +
            listOf(key(344, "RShift", 0.085f), key(265, "↑")),
        listOf(key(341, "LCtrl", 0.075f), key(343, "LWin"), key(342, "LAlt", 0.075f),
            key(32, "Space", 0.09f), key(346, "RAlt"), key(347, "RWin"), key(348, "Menu"),
            key(345, "RCtrl"), key(263, "←"), key(264, "↓"), key(262, "→")),
    )

    val extraButtons = listOf(
        AddPreset(0, ControllerButtonKind.MOUSE_LEFT, "×", "鼠标左键", 0.065f, 0.10f),
        AddPreset(1, ControllerButtonKind.MOUSE_RIGHT, "●", "鼠标右键", 0.065f, 0.10f),
        AddPreset(2, ControllerButtonKind.MOUSE_MIDDLE, "■", "鼠标中键", 0.065f, 0.10f),
        AddPreset(0, ControllerButtonKind.KEYBOARD, "Input", "软键盘", 0.085f, 0.11f),
    )

    private val presets = keyboardRows.flatten() + extraButtons

    fun defaultSize(id: String, key: Int, kind: ControllerButtonKind): Pair<Float, Float> {
        val builtin = defaults().firstOrNull { it.id == id }
        if (builtin != null) return builtin.nw to builtin.nh
        val preset = presets.firstOrNull { it.key == key && it.kind == kind }
        if (preset != null) return preset.nw to preset.nh
        return 0.07f to 0.11f
    }

    fun actionName(key: Int, kind: ControllerButtonKind): String = when (kind) {
        ControllerButtonKind.KEYBOARD -> "软键盘"
        ControllerButtonKind.MOUSE_LEFT -> "鼠标左键"
        ControllerButtonKind.MOUSE_RIGHT -> "鼠标右键"
        ControllerButtonKind.MOUSE_MIDDLE -> "鼠标中键"
        ControllerButtonKind.KEY -> keyName(key)
    }

    fun keyName(key: Int): String =
        presets.firstOrNull { it.kind == ControllerButtonKind.KEY && it.key == key }?.label ?: "GLFW $key"

    private fun restoreMouseLayout(buttons: MutableList<ControllerButtonConfig>) {
        val horizontalKeys = mapOf(
            "mouse_left" to (0.735f to "左键"),
            "mouse_middle" to (0.82f to "中键"),
            "mouse_right" to (0.905f to "右键"),
        )
        val mouse = buttons.filter { it.id in horizontalKeys }
        val horizontal = mouse.size == 3 && mouse.all {
            val (x, label) = horizontalKeys.getValue(it.id)
            it.nx == x && it.ny == 0.52f && it.nw == 0.075f && it.nh == 0.155f &&
                it.shape == ButtonShape.CIRCLE && it.label == label
        }
        val original = mouse.size == 3 && mouse.all {
            when (it.id) {
                "mouse_left" -> it.label == "○" && it.nx == 0.86f && it.ny == 0.34f
                "mouse_right" -> it.label == "×" && it.nx == 0.75f && it.ny == 0.48f
                else -> it.label == "□" && it.nx == 0.86f && it.ny == 0.48f
            }
        }
        if (!horizontal && !original) return
        for (config in defaults().filter { it.id in horizontalKeys }) {
            val index = buttons.indexOfFirst { it.id == config.id }
            val saved = buttons[index]
            config.opacity = saved.opacity
            if (original) {
                config.nw = saved.nw
                config.nh = saved.nh
                config.shape = saved.shape
            }
            buttons[index] = config
        }
    }

    fun parse(raw: String): List<ControllerButtonConfig> {
        if (raw.isBlank()) return defaults()
        try {
            val json = JSONObject(raw)
            if (json.has("buttons")) {
                val array = json.getJSONArray("buttons")
                val result = mutableListOf<ControllerButtonConfig>()
                val seen = mutableSetOf<String>()
                for (index in 0 until array.length()) {
                    val item = array.optJSONObject(index) ?: continue
                    val id = item.optString("id").trim()
                    if (id.isEmpty() || !seen.add(id)) continue
                    val kind = ControllerButtonKind.fromWire(item.optString("kind"))
                    val config = ControllerButtonConfig(
                        id = id,
                        label = item.optString("label").ifBlank { actionName(item.optInt("key", 0), kind) },
                        key = item.optInt("key", 0),
                        kind = kind,
                        nx = item.optDouble("nx", 0.45).toFloat().coerceIn(0f, 1f),
                        ny = item.optDouble("ny", 0.45).toFloat().coerceIn(0f, 1f),
                        nw = item.optDouble("nw", 0.07).toFloat().coerceIn(0.03f, 0.4f),
                        nh = item.optDouble("nh", 0.11).toFloat().coerceIn(0.04f, 0.3f),
                        shape = ButtonShape.entries.firstOrNull { it.name == item.optString("shape") }
                            ?: ButtonShape.ROUNDED,
                        opacity = item.optDouble("opacity", 1.0).toFloat().coerceIn(0.2f, 1f),
                    )
                    result.add(config)
                }
                restoreMouseLayout(result)
                return result
            }
            // v1: {"id":[nx,ny,nw,nh]}，迁移到新版默认按钮上（旧 1-9 键忽略）。
            return defaults().map { config ->
                val array = json.optJSONArray(config.id)
                if (array != null && array.length() >= 4) {
                    config.nx = array.optDouble(0, config.nx.toDouble()).toFloat().coerceIn(0f, 1f)
                    config.ny = array.optDouble(1, config.ny.toDouble()).toFloat().coerceIn(0f, 1f)
                    config.nw = array.optDouble(2, config.nw.toDouble()).toFloat().coerceIn(0.03f, 0.4f)
                    config.nh = array.optDouble(3, config.nh.toDouble()).toFloat().coerceIn(0.04f, 0.3f)
                }
                config
            }
        } catch (_: Exception) {
            return defaults()
        }
    }

    fun encode(buttons: List<ControllerButtonConfig>): String {
        val array = JSONArray()
        for (button in buttons) {
            array.put(
                JSONObject()
                    .put("id", button.id)
                    .put("label", button.label)
                    .put("key", button.key)
                    .put("kind", button.kind.wire)
                    .put("nx", button.nx.toDouble())
                    .put("ny", button.ny.toDouble())
                    .put("nw", button.nw.toDouble())
                    .put("nh", button.nh.toDouble())
                    .put("shape", button.shape.name)
                    .put("opacity", button.opacity.toDouble()),
            )
        }
        return JSONObject().put("version", 2).put("buttons", array).toString()
    }

    fun addButton(existing: List<ControllerButtonConfig>, preset: AddPreset): ControllerButtonConfig {
        var counter = 1
        var id = "custom_$counter"
        while (existing.any { it.id == id }) {
            counter += 1
            id = "custom_$counter"
        }
        val offset = existing.size % 6
        val nx = (0.42f + offset * 0.025f).coerceAtMost(0.78f)
        val ny = (0.44f + (existing.size / 6 % 4) * 0.06f).coerceAtMost(0.76f)
        return ControllerButtonConfig(
            id = id,
            label = preset.label,
            key = preset.key,
            kind = preset.kind,
            nx = nx,
            ny = ny,
            nw = preset.nw,
            nh = preset.nh,
            opacity = 1f,
        )
    }
}
