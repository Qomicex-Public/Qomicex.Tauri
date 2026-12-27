package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.util.Log
import android.view.Surface
import android.view.WindowManager

/** 陀螺仪输入：输出本帧旋转弧度增量，是否缩放/发送由宿主按抓取态与设置决定。 */
class GyroInput(
    context: Context,
    private val onRotate: (dxRadians: Float, dyRadians: Float) -> Unit,
) : SensorEventListener {
    private val windowManager = context.getSystemService(WindowManager::class.java)
    private val sensorManager = context.getSystemService(SensorManager::class.java)
    private val sensor = sensorManager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    private var active = false
    private var lastTimestamp = 0L
    private var missingLogged = false

    fun setActive(enabled: Boolean) {
        if (enabled == active) return
        if (enabled) {
            val manager = sensorManager
            val gyro = sensor
            if (manager == null || gyro == null) {
                if (!missingLogged) {
                    missingLogged = true
                    Log.w(TAG, "设备没有陀螺仪传感器")
                }
                return
            }
            lastTimestamp = 0L
            active = manager.registerListener(this, gyro, SensorManager.SENSOR_DELAY_GAME)
        } else {
            active = false
            sensorManager?.unregisterListener(this)
        }
    }

    override fun onSensorChanged(event: SensorEvent) {
        if (!active) return
        val timestamp = event.timestamp
        if (lastTimestamp == 0L) {
            lastTimestamp = timestamp
            return
        }
        val dt = (timestamp - lastTimestamp) / 1_000_000_000f
        lastTimestamp = timestamp
        if (dt <= 0f || dt > 0.1f) return
        val values = event.values
        when (windowManager?.defaultDisplay?.rotation) {
            Surface.ROTATION_90 -> onRotate(values[0] * dt, -values[1] * dt)
            Surface.ROTATION_180 -> onRotate(values[1] * dt, values[0] * dt)
            Surface.ROTATION_270 -> onRotate(-values[0] * dt, values[1] * dt)
            else -> onRotate(-values[1] * dt, -values[0] * dt)
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    private companion object {
        const val TAG = "QomicexGyroInput"
    }
}
