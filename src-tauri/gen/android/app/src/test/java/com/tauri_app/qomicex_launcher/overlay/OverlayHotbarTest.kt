package com.tauri_app.qomicex_launcher.overlay

import org.junit.Assert.assertEquals
import org.junit.Test

class OverlayHotbarTest {
    @Test
    fun defaultBoundsKeepLegacyHotbarArea() {
        val bounds = OverlayHotbar.bounds(false, 0f, 0f)
        assertEquals(0.325f, bounds.left, 0.0001f)
        assertEquals(0.675f, bounds.right, 0.0001f)
        assertEquals(0.88f, bounds.top, 0.0001f)
        assertEquals(1f, bounds.bottom, 0.0001f)
        assertEquals(0, OverlayHotbar.slotAt(0.33f, 0.9f, bounds))
        assertEquals(8, OverlayHotbar.slotAt(0.67f, 0.95f, bounds))
        assertEquals(-1, OverlayHotbar.slotAt(0.2f, 0.9f, bounds))
        assertEquals(-1, OverlayHotbar.slotAt(0.5f, 0.5f, bounds))
    }

    @Test
    fun customBoundsAreCenteredAndClamped() {
        val bounds = OverlayHotbar.bounds(true, 0.5f, 0.2f)
        assertEquals(0.25f, bounds.left, 0.0001f)
        assertEquals(0.75f, bounds.right, 0.0001f)
        assertEquals(0.8f, bounds.top, 0.0001f)
        val clamped = OverlayHotbar.bounds(true, 0.95f, 0.01f)
        assertEquals(0.1f, clamped.left, 0.0001f)
        assertEquals(0.95f, clamped.top, 0.0001f)
        assertEquals(4, OverlayHotbar.slotAt(0.5f, 0.9f, bounds))
    }
}
