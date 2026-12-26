package com.tauri_app.qomicex_launcher

import android.Manifest
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.WindowManager
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.qomicex.platform.PlatformBridge

class MainActivity : TauriActivity() {
  private var exitDialog: AlertDialog? = null
  private val launcherBack = object : OnBackPressedCallback(true) {
    override fun handleOnBackPressed() {
      if (exitDialog != null || isFinishing || isDestroyed) return
      exitDialog = AlertDialog.Builder(this@MainActivity)
        .setMessage(
          if (GameServiceClient.hasActiveGames()) R.string.launcher_exit_with_game
          else R.string.launcher_exit_question,
        )
        .setNegativeButton(android.R.string.cancel, null)
        .setPositiveButton(R.string.launcher_exit_action) { _, _ ->
          if (isEnabled) {
            GameServiceClient.stopActiveGames()
            finish()
          }
        }
        .setOnDismissListener { exitDialog = null }
        .show()
    }
  }

  fun setLauncherVisible(visible: Boolean) {
    launcherBack.isEnabled = visible
    if (!visible) exitDialog?.dismiss()
  }

  override fun onPostResume() {
    super.onPostResume()
    // WebView 初始化后注册，优先于 Tauri 的历史回退。
    launcherBack.remove()
    onBackPressedDispatcher.addCallback(this, launcherBack)
  }

  override fun onDestroy() {
    exitDialog?.dismiss()
    super.onDestroy()
  }

  private val notificationPermission =
    registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
      if (!granted) {
        Log.w(TAG, "POST_NOTIFICATIONS 被拒绝：前台服务仍会运行，但通知不可见")
      }
    }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    applyImmersiveMode()
    StorageAccess.attach(this)
    requestNotificationPermission()
    GameSurfaceOverlay.install(this)
  }

  // 通知不授予只影响可见性，不阻断启动。
  private fun requestNotificationPermission() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return
    notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
  }

  // 平台选择器（SAF）需要 Activity 结果；非平台请求继续交给 Tauri 插件链。
  override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
    if (PlatformBridge.onActivityResult(requestCode, resultCode, data)) return
    super.onActivityResult(requestCode, resultCode, data)
  }

  // 覆盖层存在时把已映射的按键交给 :game；未映射的键继续走 Tauri/WebView。
  override fun dispatchKeyEvent(event: KeyEvent): Boolean {
    if (GameSurfaceOverlay.dispatchKeyEvent(event)) return true
    return super.dispatchKeyEvent(event)
  }

  // 外接鼠标悬浮移动/滚轮与手柄摇杆轴事件。
  override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
    if (GameSurfaceOverlay.dispatchGenericMotionEvent(event)) return true
    return super.dispatchGenericMotionEvent(event)
  }

  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    if (hasFocus) applyImmersiveMode()
  }

  // 全屏沉浸：隐藏系统状态栏/导航栏，并让内容进入挖孔区由前端 safe-area 让位。
  private fun applyImmersiveMode() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      window.attributes = window.attributes.apply {
        layoutInDisplayCutoutMode =
          WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
      }
    }
    WindowCompat.setDecorFitsSystemWindows(window, false)
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.hide(WindowInsetsCompat.Type.systemBars())
    controller.systemBarsBehavior =
      WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
  }

  override fun onResume() {
    super.onResume()
    UpdateInstaller.onResume()
    GameSurfaceOverlay.onActivityResume()
    applyImmersiveMode()
  }

  override fun onPause() {
    GameSurfaceOverlay.onActivityPause()
    super.onPause()
  }

  private companion object {
    const val TAG = "QomicexNotification"
  }
}
