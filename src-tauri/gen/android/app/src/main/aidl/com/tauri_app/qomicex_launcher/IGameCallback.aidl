package com.tauri_app.qomicex_launcher;

oneway interface IGameCallback {
    void onLog(int stream, String line);
    void onExit(int code);
    void onGrabStateChanged(boolean grabbing);
}
