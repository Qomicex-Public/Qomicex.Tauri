package com.tauri_app.qomicex_launcher.overlay

import org.junit.Assert.assertEquals
import org.junit.Test

class TextInputDiffTest {
    private val events = mutableListOf<String>()
    private val sink = object : GameTextInputSink {
        override fun sendKey(key: Int) { events.add("key:$key") }
        override fun sendChar(ch: Char) { events.add(ch.toString()) }
    }

    @Test
    fun insertsEditedTextWithoutEnter() {
        sink.sendText("你好abc", false)
        assertEquals(listOf("你", "好", "a", "b", "c"), events)
    }

    @Test
    fun pastedNewlinesCannotTriggerExtraEnter() {
        sink.sendText("中\r\n文", true)
        assertEquals(listOf("中", "文", "key:257"), events)
    }

    @Test
    fun enterWorksWithEmptyField() {
        sink.sendText("", true)
        assertEquals(listOf("key:257"), events)
    }
}
