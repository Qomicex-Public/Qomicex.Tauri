package com.tauri_app.qomicex_launcher.overlay

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class VirtualControllerLayoutTest {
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
