package dev.alero.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TransferBatchTest {
    private fun batch(vararg sizes: Long) = TransferBatch("p", "PC", true).apply {
        sizes.forEachIndexed { i, s -> start("$i", "f$i", s) }
    }

    @Test fun oneOfThreeIsNotTheEnd() {
        val b = batch(100, 100, 200)
        b.end("0", ok = true, cancelled = false, path = "/x")
        assertEquals(2, b.running.size)
        assertEquals(1, b.over)
        assertEquals(250, b.permille)
        b.files["2"]!!.done = 100
        assertEquals(500, b.permille)
        b.end("1", ok = false, cancelled = false, path = "")
        b.end("2", ok = false, cancelled = true, path = "")
        assertTrue(b.running.isEmpty())
        assertEquals(1000, b.permille)
        assertEquals(setOf("0"), b.ok.keys)
        assertEquals(1, b.failed)
        assertEquals("0", b.first)
    }

    @Test fun theCueTellsAFailureAndIgnoresCancelledAndHushed() {
        val b = batch(1, 1, 1)
        b.end("0", ok = false, cancelled = true, path = "")
        assertEquals(null, b.cue)
        b.end("1", ok = true, cancelled = false, path = "/x")
        assertEquals(Cue.RECEIVED, b.cue)
        b.files["1"]!!.hushed = true
        assertEquals(null, b.cue)
        b.end("2", ok = false, cancelled = false, path = "")
        assertEquals(Cue.FAILED, b.cue)
        val out = TransferBatch("p", "PC", false).apply { start("a", "a", 1); end("a", ok = true, cancelled = false, path = "") }
        assertEquals(Cue.SENT, out.cue)
    }

    @Test fun emptyFilesCountOneByOne() {
        val b = batch(0, 0)
        assertEquals(0, b.permille)
        b.end("0", ok = true, cancelled = false, path = "")
        assertEquals(500, b.permille)
        assertEquals(0, TransferBatch("p", "", false).permille)
    }

    @Test fun aReportBeyondItsSizeStaysInside() {
        val b = batch(10)
        b.files["0"]!!.done = 50
        assertEquals(1000, b.permille)
        b.end("unknown", ok = true, cancelled = false, path = "")
        assertFalse(b.running.isEmpty())
    }

    @Test fun attachmentsShareOneType() {
        assertEquals("image/png", sharedMime(listOf("image/png", "image/png")))
        assertEquals("image/*", sharedMime(listOf("image/png", "image/jpeg")))
        assertEquals("*/*", sharedMime(listOf("image/png", "text/plain")))
    }

    @Test fun theServiceWaitsOnlyIfSomeComputerMayComeBack() {
        assertTrue(onlyPaused(listOf("paused")))
        assertTrue(onlyPaused(listOf("paused", "paused")))
        assertFalse(onlyPaused(listOf("paused", "")))
        assertFalse(onlyPaused(listOf("paused_remote")))
        assertFalse(onlyPaused(emptyList()))
    }

    @Test fun theEchoOfAnAnswerIsNotTheOtherPersonsSameWords() {
        val a = Answer("ok", setOf("500|ok", "900|sticker"), 10_000)
        assertTrue(a.matches("ok", 10_200)) // stamped when sent
        assertTrue(a.matches("ok", 900)) // WhatsApp: the last received message's time
        assertFalse(a.matches("ok", 500)) // it was there before
        assertFalse(a.matches("ok", 25_000)) // written by the other person later
        assertFalse(a.matches("otra", 10_200))
    }

    @Test fun aCallsAgeComesFromItsOwnTimerWhenItMakesSense() {
        assertEquals(90_000, callAge(1_000_000, 1_090_000))
        assertEquals(0, callAge(0, 1_090_000))
        assertEquals(0, callAge(2_000_000, 1_090_000))
        assertEquals(0, callAge(1, 200_000_000))
    }
}
