package com.tauri_app.qomicex_launcher;

import android.view.Surface;
import com.tauri_app.qomicex_launcher.IGameCallback;

interface IGameService {
    void start(String planJson, IGameCallback callback);
    void stop();
    boolean setSurface(in Surface surface);
    void surfaceChanged(int width, int height);
    void surfaceDestroyed();
}
