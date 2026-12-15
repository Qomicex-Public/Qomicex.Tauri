package com.tauri_app.qomicex_launcher.overlay

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test

class GameLogBufferTest {
    @After
    fun tearDown() {
        GameLogBuffer.clear()
    }

    @Test
    fun keepsOnlyLatestLines() {
        for (index in 0 until 2005) {
            GameLogBuffer.append("line-$index")
        }
        assertEquals(2000, GameLogBuffer.lineCount())
        val snapshot = GameLogBuffer.snapshot()
        assertEquals(true, snapshot.startsWith("line-5\n"))
        assertEquals(true, snapshot.endsWith("line-2004"))
    }
}
