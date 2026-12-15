package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.graphics.Color
import android.util.TypedValue

/**
 * Android 悬浮层主题 token，取值镜像启动器 src/index.css 的 CSS 变量。
 * 启动器默认深色；浅色 token 预留，暂不跟随 WebView 主题切换。
 */
data class OverlayPalette(
    val background: Int,
    val foreground: Int,
    val card: Int,
    val popover: Int,
    val primary: Int,
    val primaryForeground: Int,
    val secondary: Int,
    val secondaryForeground: Int,
    val muted: Int,
    val mutedForeground: Int,
    val accent: Int,
    val accentForeground: Int,
    val destructive: Int,
    val destructiveForeground: Int,
    val border: Int,
    val input: Int,
    val ring: Int,
)

object OverlayTheme {
    val dark = OverlayPalette(
        background = hsl(230f, 20f, 6f),
        foreground = hsl(220f, 20f, 93f),
        card = hsl(228f, 18f, 10f),
        popover = hsl(228f, 18f, 10f),
        primary = hsl(142f, 71f, 48f),
        primaryForeground = hsl(230f, 20f, 6f),
        secondary = hsl(228f, 18f, 14f),
        secondaryForeground = hsl(220f, 20f, 93f),
        muted = hsl(228f, 10f, 18f),
        mutedForeground = hsl(228f, 8f, 55f),
        accent = hsl(228f, 18f, 14f),
        accentForeground = hsl(220f, 20f, 93f),
        destructive = hsl(0f, 84f, 60f),
        destructiveForeground = hsl(220f, 20f, 93f),
        border = hsl(228f, 14f, 21f),
        input = hsl(228f, 14f, 21f),
        ring = hsl(142f, 71f, 48f),
    )

    val light = OverlayPalette(
        background = hsl(0f, 0f, 100f),
        foreground = hsl(228f, 20f, 10f),
        card = hsl(0f, 0f, 98f),
        popover = hsl(0f, 0f, 98f),
        primary = hsl(142f, 71f, 42f),
        primaryForeground = hsl(0f, 0f, 100f),
        secondary = hsl(228f, 15f, 94f),
        secondaryForeground = hsl(228f, 20f, 10f),
        muted = hsl(228f, 15f, 94f),
        mutedForeground = hsl(228f, 8f, 48f),
        accent = hsl(228f, 15f, 94f),
        accentForeground = hsl(228f, 20f, 10f),
        destructive = hsl(0f, 84f, 60f),
        destructiveForeground = hsl(0f, 0f, 100f),
        border = hsl(228f, 12f, 88f),
        input = hsl(228f, 12f, 88f),
        ring = hsl(142f, 71f, 42f),
    )

    val palette: OverlayPalette get() = dark

    const val RADIUS = 10f
    const val RADIUS_LG = 12f
    const val RADIUS_MD = 8f
    const val RADIUS_SM = 6f

    fun dp(context: Context, value: Float): Float = value * context.resources.displayMetrics.density
    fun dp(value: Float, context: Context): Float = dp(context, value)
    fun sp(context: Context, value: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, value, context.resources.displayMetrics)

    private fun hsl(h: Float, s: Float, l: Float): Int {
        val hue = ((h % 360f) + 360f) % 360f / 60f
        val sat = s / 100f
        val lum = l / 100f
        val c = (1f - kotlin.math.abs(2f * lum - 1f)) * sat
        val x = c * (1f - kotlin.math.abs(hue % 2f - 1f))
        val m = lum - c / 2f
        val r: Float
        val g: Float
        val b: Float
        when {
            hue < 1f -> { r = c; g = x; b = 0f }
            hue < 2f -> { r = x; g = c; b = 0f }
            hue < 3f -> { r = 0f; g = c; b = x }
            hue < 4f -> { r = 0f; g = x; b = c }
            hue < 5f -> { r = x; g = 0f; b = c }
            else -> { r = c; g = 0f; b = x }
        }
        return Color.rgb(
            ((r + m) * 255f).toInt().coerceIn(0, 255),
            ((g + m) * 255f).toInt().coerceIn(0, 255),
            ((b + m) * 255f).toInt().coerceIn(0, 255),
        )
    }
}
