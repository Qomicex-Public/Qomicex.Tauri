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
        ControllerButtonConfig("w", "▲", 87, ControllerButtonKind.KEY, 0.095f, 0.40f, 0.07f, 0.11f),
        ControllerButtonConfig("a", "◀", 65, ControllerButtonKind.KEY, 0.02f, 0.52f, 0.07f, 0.11f),
        ControllerButtonConfig("shift", "Shift", 340, ControllerButtonKind.KEY, 0.095f, 0.52f, 0.07f, 0.11f),
        ControllerButtonConfig("d", "▶", 68, ControllerButtonKind.KEY, 0.17f, 0.52f, 0.07f, 0.11f),
        ControllerButtonConfig("s", "▼", 83, ControllerButtonKind.KEY, 0.095f, 0.64f, 0.07f, 0.11f),
        // 右侧动作区
        ControllerButtonConfig("q", "Q", 81, ControllerButtonKind.KEY, 0.91f, 0.22f, 0.07f, 0.10f),
        ControllerButtonConfig("e", "E", 69, ControllerButtonKind.KEY, 0.72f, 0.72f, 0.07f, 0.10f),
        ControllerButtonConfig("mouse_left", "○", 0, ControllerButtonKind.MOUSE_LEFT, 0.86f, 0.34f, 0.065f, 0.10f),
        ControllerButtonConfig("mouse_right", "×", 1, ControllerButtonKind.MOUSE_RIGHT, 0.75f, 0.48f, 0.065f, 0.10f),
        ControllerButtonConfig("mouse_middle", "□", 2, ControllerButtonKind.MOUSE_MIDDLE, 0.86f, 0.48f, 0.065f, 0.10f),
        ControllerButtonConfig("space", "Space", 32, ControllerButtonKind.KEY, 0.89f, 0.80f, 0.09f, 0.12f),
    )

    fun addPresets(): List<AddPreset> = listOf(
        AddPreset(87, ControllerButtonKind.KEY, "W", "W"),
        AddPreset(65, ControllerButtonKind.KEY, "A", "A"),
        AddPreset(83, ControllerButtonKind.KEY, "S", "S"),
        AddPreset(68, ControllerButtonKind.KEY, "D", "D"),
        AddPreset(32, ControllerButtonKind.KEY, "Space", "Space", 0.09f, 0.12f),
        AddPreset(340, ControllerButtonKind.KEY, "Shift", "Shift", 0.085f, 0.11f),
        AddPreset(341, ControllerButtonKind.KEY, "Ctrl", "Ctrl", 0.075f, 0.11f),
        AddPreset(342, ControllerButtonKind.KEY, "Alt", "Alt", 0.075f, 0.11f),
        AddPreset(69, ControllerButtonKind.KEY, "E", "E"),
        AddPreset(81, ControllerButtonKind.KEY, "Q", "Q"),
        AddPreset(84, ControllerButtonKind.KEY, "T", "T"),
        AddPreset(292, ControllerButtonKind.KEY, "F3", "F3"),
        AddPreset(256, ControllerButtonKind.KEY, "Esc", "Esc", 0.075f, 0.11f),
        AddPreset(257, ControllerButtonKind.KEY, "Enter", "Enter", 0.085f, 0.11f),
        AddPreset(259, ControllerButtonKind.KEY, "BackSp", "BackSp", 0.095f, 0.11f),
        AddPreset(258, ControllerButtonKind.KEY, "Tab", "Tab", 0.07f, 0.11f),
        AddPreset(0, ControllerButtonKind.MOUSE_LEFT, "○", "鼠标左键", 0.065f, 0.10f),
        AddPreset(1, ControllerButtonKind.MOUSE_RIGHT, "×", "鼠标右键", 0.065f, 0.10f),
        AddPreset(2, ControllerButtonKind.MOUSE_MIDDLE, "□", "鼠标中键", 0.065f, 0.10f),
        AddPreset(0, ControllerButtonKind.KEYBOARD, "Input", "软键盘", 0.085f, 0.11f),
    )

    fun defaultSize(id: String, key: Int, kind: ControllerButtonKind): Pair<Float, Float> {
        val builtin = defaults().firstOrNull { it.id == id }
        if (builtin != null) return builtin.nw to builtin.nh
        val preset = addPresets().firstOrNull { it.key == key && it.kind == kind }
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

    fun keyName(key: Int): String = when (key) {
        32 -> "Space"
        256 -> "Esc"
        257 -> "Enter"
        258 -> "Tab"
        259 -> "BackSp"
        292 -> "F3"
        340 -> "Shift"
        341 -> "Ctrl"
        342 -> "Alt"
        in 48..57 -> key.toChar().toString()
        in 65..90 -> key.toChar().toString()
        else -> "GLFW $key"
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
                        opacity = item.optDouble("opacity", 1.0).toFloat().coerceIn(0.2f, 1f),
                    )
                    result.add(config)
                }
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
