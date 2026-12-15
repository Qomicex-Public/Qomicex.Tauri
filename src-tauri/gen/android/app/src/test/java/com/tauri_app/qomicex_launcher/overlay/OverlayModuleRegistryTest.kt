package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import android.view.View
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test

class OverlayModuleRegistryTest {
    private fun module(id: String, order: Int): OverlayModule = object : OverlayModule {
        override val id: String = id
        override val title: String = id
        override val order: Int = order
        override fun createView(context: Context, host: OverlayModuleHost): View =
            throw UnsupportedOperationException("not used in registry test")
    }

    @After
    fun tearDown() {
        OverlayModuleRegistry.clear()
    }

    @Test
    fun sortsModulesByOrderThenIdAndReplacesSameId() {
        OverlayModuleRegistry.register(module("b", 20))
        OverlayModuleRegistry.register(module("a", 20))
        OverlayModuleRegistry.register(module("first", 10))
        OverlayModuleRegistry.register(module("first", 5))

        assertEquals(listOf("first", "a", "b"), OverlayModuleRegistry.modules().map { it.id })
    }

    @Test
    fun unregisterRemovesModule() {
        OverlayModuleRegistry.register(module("debug", 0))
        OverlayModuleRegistry.unregister("debug")
        assertEquals(emptyList<String>(), OverlayModuleRegistry.modules().map { it.id })
    }
}
