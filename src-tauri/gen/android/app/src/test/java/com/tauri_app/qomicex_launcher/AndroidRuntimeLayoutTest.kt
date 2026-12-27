// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
package com.tauri_app.qomicex_launcher

import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AndroidRuntimeLayoutTest {
    @Test fun distinguishesHeadlessProcessorsFromGames() {
        assertTrue(AndroidRuntimeLayout.isProcessor(true, "mainClass", 0))
        assertFalse(AndroidRuntimeLayout.isProcessor(false, "mainClass", 0))
        assertFalse(AndroidRuntimeLayout.isProcessor(true, "mainClass", 1))
        assertFalse(AndroidRuntimeLayout.isProcessor(true, "jar", 0))
        assertFalse(AndroidRuntimeLayout.isProcessor(true, null, null))
    }

    @get:Rule val folder = TemporaryFolder()

    @Test fun picksOnlyMatchingLegacyAbi() {
        val lib = folder.root
        val layouts = mapOf("arm64-v8a" to "aarch64", "armv7l" to "arm", "amd64" to "x86_64", "x86" to "i686")
        for (dir in layouts.values) folder.newFolder(dir, "server").resolve("libjvm.so").createNewFile()
        assertNull(AndroidRuntimeLayout.legacyAbi(lib, "aarch64"))
        folder.newFile("rt.jar")
        for ((arch, dir) in layouts) assertEquals(lib.resolve(dir), AndroidRuntimeLayout.legacyAbi(lib, arch))
        assertNull(AndroidRuntimeLayout.legacyAbi(lib, "unknown"))
    }

    @Test fun selectsSdlFromEffectiveNativePath() {
        val first = folder.newFolder("custom")
        val second = folder.newFolder("other")
        val args = listOf("-Djava.library.path=$second${java.io.File.pathSeparator}$first")
        assertFalse(AndroidRuntimeLayout.usesSdl(args))
        first.resolve("libSDL3.so").createNewFile()
        assertTrue(AndroidRuntimeLayout.usesSdl(args))
        assertFalse(AndroidRuntimeLayout.usesSdl(args + "-Djava.library.path=$second"))
    }
}
