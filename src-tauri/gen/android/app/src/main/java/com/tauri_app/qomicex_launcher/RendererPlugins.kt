package com.tauri_app.qomicex_launcher

import android.content.Context
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest

object RendererPlugins {
    private const val MOBILEGLUES_PACKAGE = "com.fcl.plugin.mobileglues"
    private const val MOBILEGLUES_CERT_SHA256 =
        "324f4efaff81632373dec9bc714a904b64740249410b551b61805340e42ff5d5"
    private const val MOBILEGLUES_LIBRARY = "libmobileglues.so"

    @JvmStatic
    fun queryJson(context: Context): String {
        return try {
            queryMobileGlues(context)?.toString() ?: ""
        } catch (_: Exception) {
            ""
        }
    }

    private fun queryMobileGlues(context: Context): JSONObject? {
        val pm = context.packageManager
        val info = packageInfo(pm, MOBILEGLUES_PACKAGE) ?: return null
        val signers = signerDigests(info)
        if (signers.size != 1 || signers[0] != MOBILEGLUES_CERT_SHA256) return null
        val appInfo = info.applicationInfo ?: return null
        val library = File(appInfo.nativeLibraryDir, MOBILEGLUES_LIBRARY)
        if (!library.isFile) return null
        return JSONObject().apply {
            put("id", "mobileglues")
            put("version", info.versionName ?: "")
            put("libPath", library.absolutePath)
        }
    }

    private fun packageInfo(pm: PackageManager, pkg: String): PackageInfo? {
        val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            PackageManager.GET_SIGNING_CERTIFICATES
        } else {
            @Suppress("DEPRECATION")
            PackageManager.GET_SIGNATURES
        }
        return try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                pm.getPackageInfo(pkg, PackageManager.PackageInfoFlags.of(flags.toLong()))
            } else {
                @Suppress("DEPRECATION")
                pm.getPackageInfo(pkg, flags)
            }
        } catch (_: PackageManager.NameNotFoundException) {
            null
        }
    }

    private fun signerDigests(info: PackageInfo): List<String> {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val signing = info.signingInfo ?: return emptyList()
            return signing.apkContentsSigners.map { sha256(it.toByteArray()) }
        }
        @Suppress("DEPRECATION")
        val signatures = info.signatures ?: return emptyList()
        return signatures.map { sha256(it.toByteArray()) }
    }

    private fun sha256(bytes: ByteArray): String {
        return MessageDigest.getInstance("SHA-256")
            .digest(bytes)
            .joinToString("") { "%02x".format(it.toInt() and 0xff) }
    }
}
