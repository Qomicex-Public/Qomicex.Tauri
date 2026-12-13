package com.tauri_app.qomicex_launcher

import android.content.Intent
import android.os.Bundle
import androidx.activity.enableEdgeToEdge
import com.qomicex.platform.PlatformBridge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  // 平台选择器（SAF）需要 Activity 结果；非平台请求继续交给 Tauri 插件链。
  override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
    if (PlatformBridge.onActivityResult(requestCode, resultCode, data)) return
    super.onActivityResult(requestCode, resultCode, data)
  }
}
