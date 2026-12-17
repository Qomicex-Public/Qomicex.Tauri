package com.tauri_app.qomicex_launcher

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import java.io.File

object UpdateInstaller {
    private var appContext: Context? = null

    @Volatile
    private var pendingPath: String? = null

    fun init(context: Context) {
        appContext = context.applicationContext
    }

    @JvmStatic
    fun installApk(context: Context, path: String): Boolean {
        val source = File(path)
        if (!source.isFile) return false
        if (!canInstallPackages(context)) {
            pendingPath = path
            return openInstallPermissionSettings(context)
        }
        return launchInstaller(context, source)
    }

    @JvmStatic
    fun onResume() {
        val path = pendingPath ?: return
        val context = appContext ?: return
        if (!canInstallPackages(context)) return
        pendingPath = null
        val source = File(path)
        if (!source.isFile) return
        launchInstaller(context, source)
    }

    private fun canInstallPackages(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return true
        return context.packageManager.canRequestPackageInstalls()
    }

    private fun openInstallPermissionSettings(context: Context): Boolean {
        val intent = Intent(
            Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
            Uri.parse("package:${context.packageName}"),
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(intent)
            true
        } catch (_: Exception) {
            pendingPath = null
            false
        }
    }

    private fun launchInstaller(context: Context, source: File): Boolean {
        return try {
            val dir = File(context.cacheDir, "updates").apply { mkdirs() }
            val target = File(dir, "qomicex-update.apk")
            if (target.exists()) target.delete()
            source.inputStream().use { input ->
                target.outputStream().use { output -> input.copyTo(output) }
            }
            val uri = FileProvider.getUriForFile(
                context,
                "${context.packageName}.fileprovider",
                target,
            )
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "application/vnd.android.package-archive")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
                clipData = ClipData.newUri(context.contentResolver, "qomicex-update", uri)
            }
            context.startActivity(intent)
            true
        } catch (_: Exception) {
            false
        }
    }
}
