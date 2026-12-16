package com.tauri_app.qomicex_launcher.overlay

import android.view.HapticFeedbackConstants
import android.view.View

object OverlayHaptics {
    fun perform(view: View, settings: OverlaySettings) {
        if (!settings.hapticsEnabled) return
        val constant = when (settings.hapticsStrength) {
            HapticStrength.LIGHT -> HapticFeedbackConstants.CLOCK_TICK
            HapticStrength.MEDIUM -> HapticFeedbackConstants.VIRTUAL_KEY
            HapticStrength.STRONG -> HapticFeedbackConstants.LONG_PRESS
        }
        view.performHapticFeedback(constant)
    }
}
