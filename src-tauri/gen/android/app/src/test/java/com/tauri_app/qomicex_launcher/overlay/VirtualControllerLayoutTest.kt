package com.tauri_app.qomicex_launcher.overlay

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class VirtualControllerLayoutTest {
    @Test
    fun mouseButtonsKeepTriangleAndUseCorrectGlfwBindings() {
        val defaults = VirtualControllerLayout.defaults()
        val left = defaults.single { it.label == "×" }
        val right = defaults.single { it.label == "●" }
        val middle = defaults.single { it.label == "■" }
        assertEquals(listOf(0, 1, 2), listOf(left.key, right.key, middle.key))
        assertTrue(left.nx < middle.nx)
        assertEquals(middle.nx, right.nx)
        assertEquals(middle.ny, left.ny)
        assertTrue(right.ny < middle.ny)
    }

    @Test
    fun keyboardCoversAllIsoKeysOnce() {
        val keys = VirtualControllerLayout.keyboardRows.flatten()
        val expected = (65..90) + (48..57) + (290..301) + (340..348) +
            (256..269) + listOf(280, 281, 283, 284, 32, 39, 44, 45, 46, 47, 59, 61, 91, 92, 93, 96, 161)
        assertEquals(88, keys.size)
        assertEquals(expected.sorted(), keys.map { it.key }.sorted())
        for (key in keys) {
            assertEquals(ControllerButtonKind.KEY, key.kind)
            assertEquals(key.label, VirtualControllerLayout.keyName(key.key))
        }
        assertEquals(265, keys.single { it.label == "↑" }.key)
        assertEquals(344, keys.single { it.label == "RShift" }.key)
        assertEquals(301, keys.single { it.label == "F12" }.key)
    }

    @Test
    fun defaultsUseFclStyleWithoutHotbarButtons() {
        val defaults = VirtualControllerLayout.defaults()
        assertTrue(defaults.any { it.id == "input" && it.kind == ControllerButtonKind.KEYBOARD })
        assertTrue(defaults.any { it.id == "backspace" && it.key == 259 })
        assertFalse(defaults.any { it.id.startsWith("hotbar_") })
    }

    @Test
    fun addButtonAssignsUniqueIdsAndPresetBinding() {
        val buttons = VirtualControllerLayout.defaults().toMutableList()
        val preset = VirtualControllerLayout.AddPreset(32, ControllerButtonKind.KEY, "Jump", "Space")
        val first = VirtualControllerLayout.addButton(buttons, preset)
        buttons.add(first)
        val second = VirtualControllerLayout.addButton(buttons, preset)
        assertNotEquals(first.id, second.id)
        assertEquals(32, first.key)
        assertEquals(ControllerButtonKind.KEY, first.kind)
        assertEquals(1f, first.opacity, 0.001f)
        assertTrue(first.nx in 0f..0.78f)
        assertTrue(first.ny in 0f..0.76f)
    }
}
