package com.tauri_app.qomicex_launcher.overlay

data class HotbarBounds(
    val left: Float,
    val top: Float,
    val right: Float,
    val bottom: Float,
)

object OverlayHotbar {
    private const val DEFAULT_WIDTH = 0.35f
    private const val DEFAULT_HEIGHT = 0.12f

    fun bounds(customSize: Boolean, width: Float, height: Float): HotbarBounds {
        val w = if (customSize) width.coerceIn(0.15f, 0.8f) else DEFAULT_WIDTH
        val h = if (customSize) height.coerceIn(0.05f, 0.3f) else DEFAULT_HEIGHT
        val left = (1f - w) / 2f
        return HotbarBounds(left, 1f - h, left + w, 1f)
    }

    fun slotAt(nx: Float, ny: Float, bounds: HotbarBounds): Int {
        if (nx < bounds.left || nx > bounds.right || ny < bounds.top || ny > bounds.bottom) return -1
        val width = (bounds.right - bounds.left).coerceAtLeast(0.0001f)
        val slot = ((nx - bounds.left) / width * 9f).toInt()
        return slot.coerceIn(0, 8)
    }
}
