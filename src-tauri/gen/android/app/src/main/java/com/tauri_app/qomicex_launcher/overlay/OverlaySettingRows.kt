package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView

object OverlaySettingRows {
    fun card(context: Context): LinearLayout = OverlayComponents.card(context).apply {
        layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { bottomMargin = OverlayTheme.dp(context, 12f).toInt() }
    }

    fun switchRow(
        context: Context,
        label: String,
        checked: Boolean,
        onChanged: (Boolean) -> Unit,
    ): LinearLayout = OverlayComponents.row(context).apply {
        addView(TextView(context).apply {
            text = label
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        addView(OverlayComponents.switch(context, checked, onChanged))
        setPadding(0, OverlayTheme.dp(context, 10f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
    }

    fun selectRow(
        context: Context,
        label: String,
        options: List<String>,
        selectedIndex: Int,
        onChanged: (Int) -> Unit,
    ): LinearLayout = OverlayComponents.row(context).apply {
        addView(TextView(context).apply {
            text = label
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        addView(OverlayComponents.select(context, options, selectedIndex, onChanged))
        setPadding(0, OverlayTheme.dp(context, 10f).toInt(), 0, OverlayTheme.dp(context, 4f).toInt())
    }

    fun slider(
        context: Context,
        card: LinearLayout,
        label: String,
        min: Float,
        max: Float,
        value: Float,
        format: (Float) -> String,
        onChanged: (Float) -> Unit,
    ) {
        val row = OverlayComponents.row(context)
        val labelView = TextView(context).apply {
            text = label
            textSize = 14f
            setTextColor(OverlayTheme.palette.foreground)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val valueView = TextView(context).apply {
            text = format(value)
            textSize = 13f
            setTextColor(OverlayTheme.palette.mutedForeground)
        }
        row.addView(labelView)
        row.addView(valueView)
        card.addView(row)
        card.addView(OverlayComponents.slider(context, min, max, value) { updated ->
            onChanged(updated)
            valueView.text = format(updated)
        })
    }
}
