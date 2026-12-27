package com.tauri_app.qomicex_launcher;

import android.view.Surface;
import com.tauri_app.qomicex_launcher.IGameCallback;

interface IGameService {
    void start(String planJson, IGameCallback callback);
    void stop();
    boolean setSurface(in Surface surface);
    void surfaceChanged(int width, int height);
    void surfaceDestroyed();

    void sendKey(int key, int scancode, int action, int mods);
    void sendChar(char codepoint);
    void sendCursorPos(float x, float y);
    void sendMouseButton(int button, int action, int mods);
    void sendScroll(double dx, double dy);
    void setGrabbing(boolean grabbing);
    void setWindowAttrib(int attrib, int value);
    void setGamepadButton(int button, boolean pressed);
    void setGamepadAxis(int axis, float value);
    void resetGamepad();
    int gamePid();
}
