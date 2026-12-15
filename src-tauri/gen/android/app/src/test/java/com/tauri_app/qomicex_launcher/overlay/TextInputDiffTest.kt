package com.tauri_app.qomicex_launcher.overlay

import org.junit.Assert.assertEquals
import org.junit.Test

class TextInputDiffTest {
    @Test
    fun appendsText() {
        val diff = TextInputDiff.compute("", "hello")
        assertEquals(0, diff.deleteCount)
        assertEquals("hello", diff.inserted)
    }

    @Test
    fun deletesAtEnd() {
        val diff = TextInputDiff.compute("hello", "hell")
        assertEquals(1, diff.deleteCount)
        assertEquals("", diff.inserted)
    }

    @Test
    fun replacesMiddleCharacter() {
        val diff = TextInputDiff.compute("hello", "hallo")
        assertEquals(1, diff.deleteCount)
        assertEquals("a", diff.inserted)
    }

    @Test
    fun replacesWithUnicodeText() {
        val diff = TextInputDiff.compute("nihao", "你好")
        assertEquals(5, diff.deleteCount)
        assertEquals("你好", diff.inserted)
    }
}
