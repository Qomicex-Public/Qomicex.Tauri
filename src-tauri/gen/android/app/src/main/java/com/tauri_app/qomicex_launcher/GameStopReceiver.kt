package com.tauri_app.qomicex_launcher

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class GameStopReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == GameService.ACTION_STOP) {
            GameServiceClient.stopActiveGames()
        }
    }
}
