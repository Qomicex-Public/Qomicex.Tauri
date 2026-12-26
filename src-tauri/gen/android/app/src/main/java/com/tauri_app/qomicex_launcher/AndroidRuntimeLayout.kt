// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
package com.tauri_app.qomicex_launcher

import java.io.File

internal object AndroidRuntimeLayout {
    fun isProcessor(noWorkingDir: Boolean, targetType: String?, argCount: Int?): Boolean =
        noWorkingDir && targetType == "mainClass" && argCount == 0

    fun legacyAbi(lib: File, arch: String): File? {
        if (!File(lib, "rt.jar").isFile) return null
        val names = when (arch.lowercase()) {
            "aarch64", "arm64", "arm64-v8a" -> listOf("aarch64", "arm64")
            "arm", "armv7l", "armeabi-v7a" -> listOf("arm")
            "x86_64", "amd64" -> listOf("x86_64", "amd64")
            "x86", "i686", "i386" -> listOf("i686", "i386", "x86")
            else -> return null
        }
        return names.map { File(lib, it) }.firstOrNull { File(it, "server/libjvm.so").isFile }
    }

    fun usesSdl(args: List<String>): Boolean {
        val paths = args.lastOrNull { it.startsWith("-Djava.library.path=") } ?: return false
        return paths.substringAfter('=').split(File.pathSeparatorChar).any { it.isNotBlank() && File(it, "libSDL3.so").isFile }
    }
}
