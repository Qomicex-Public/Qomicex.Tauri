package com.tauri_app.qomicex_launcher

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import java.lang.ref.WeakReference

object StorageAccess {
    private var activityRef: WeakReference<Activity>? = null

    fun attach(activity: Activity) {
        activityRef = WeakReference(activity)
    }

    @JvmStatic
    fun publicGamesDir(context: Context): String {
        @Suppress("DEPRECATION")
        val root = Environment.getExternalStorageDirectory()
        return java.io.File(root, "QML/games").absolutePath
    }

    @JvmStatic
    fun hasAllFilesAccess(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return Environment.isExternalStorageManager()
        }
        return context.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) ==
            PackageManager.PERMISSION_GRANTED
    }

    @JvmStatic
    fun requestAllFilesAccess(context: Context) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val packageUri = Uri.parse("package:${context.packageName}")
            val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, packageUri)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            try {
                context.startActivity(intent)
            } catch (_: Exception) {
                val fallback = Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                runCatching { context.startActivity(fallback) }
            }
            return
        }
        val activity = activityRef?.get() ?: return
        activity.requestPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), 0x5200)
    }

    /**
     * 将应用私有文件流式写入 SAF 返回的 `content://` 文档。
     * 成功返回空串，失败返回可读错误信息（由 Rust 侧转成 API 错误）。
     */
    @JvmStatic
    fun copyToUri(context: Context, uriString: String, sourcePath: String): String {
        return try {
            val source = java.io.File(sourcePath)
            if (!source.isFile) return "源文件不存在：$sourcePath"
            val uri = Uri.parse(uriString)
            val output = context.contentResolver.openOutputStream(uri, "wt")
                ?: context.contentResolver.openOutputStream(uri)
                ?: return "无法打开目标文件输出流"
            output.use { out ->
                source.inputStream().use { input -> input.copyTo(out) }
                out.flush()
            }
            ""
        } catch (error: Exception) {
            "写入目标文件失败：${error.message ?: error.javaClass.simpleName}"
        }
    }
}
