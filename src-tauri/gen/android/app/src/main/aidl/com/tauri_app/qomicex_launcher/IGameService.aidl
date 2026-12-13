package com.tauri_app.qomicex_launcher;

import com.tauri_app.qomicex_launcher.IGameCallback;

interface IGameService {
    void start(String planJson, IGameCallback callback);
    void stop();
}
