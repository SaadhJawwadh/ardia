package com.ardia.browser

import android.os.Bundle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PageMediaRestoreTest {
    private fun report(
        state: PageMediaState = PageMediaState.Paused,
        duration: Double? = 600.0,
        position: Double = 120.0,
        rate: Double = 1.0,
        ended: Boolean = false,
        hasVideo: Boolean = true,
    ) = PageMediaReport(
        token = "aaaaaaaa",
        state = state,
        hasVideo = hasVideo,
        title = "  Episode\nOne  ",
        artist = "Host",
        duration = duration,
        position = position,
        rate = rate,
        ended = ended,
        playback = 3,
    )

    @Test
    fun restoreRoundTripsThroughBundleAndRejectsUnsafeOrExhaustedStates() {
        val restore = PageMediaRestore.from("https://video.example/watch?v=1#t=5", report(), 120.5, "https://embed.example/player")!!
        assertEquals("https://video.example/watch?v=1", restore.url)
        assertEquals("https://embed.example", restore.frameOrigin)
        assertEquals("Episode One", restore.title)

        val bundle = Bundle()
        restore.writeTo(bundle)
        val restored = PageMediaRestore.readFrom(bundle)
        assertEquals(restore, restored)

        assertNull(PageMediaRestore.from("https://video.example/watch?v=1", report(duration = null), 120.0, null))
        assertNull(PageMediaRestore.from("https://video.example/watch?v=1", report(ended = true), 120.0, null))
        assertNull(PageMediaRestore.from("https://video.example/watch?v=1", report(), 0.0, null))
        assertNull(PageMediaRestore.from("https://video.example/watch?v=1", report(duration = 100.0), 99.9, null))
        assertNull(PageMediaRestore.from("javascript:alert(1)", report(), 50.0, null))
        assertNull(PageMediaRestore.from("https://user:pass@video.example/watch", report(), 50.0, null))
    }

    @Test
    fun readFromRejectsCorruptedOrTamperedBundles() {
        val badUrl = Bundle().apply {
            putString("ardia.media.url", "file:///etc/passwd")
            putDouble("ardia.media.pos", 10.0)
            putDouble("ardia.media.dur", 100.0)
        }
        assertNull(PageMediaRestore.readFrom(badUrl))

        val badPos = Bundle().apply {
            putString("ardia.media.url", "https://video.example/v")
            putDouble("ardia.media.pos", Double.NaN)
            putDouble("ardia.media.dur", 100.0)
        }
        assertNull(PageMediaRestore.readFrom(badPos))

        val pastEnd = Bundle().apply {
            putString("ardia.media.url", "https://video.example/v")
            putDouble("ardia.media.pos", 120.0)
            putDouble("ardia.media.dur", 100.0)
        }
        assertNull(PageMediaRestore.readFrom(pastEnd))
    }

    @Test
    fun matchesOriginStrictlyValidatesPageUrlMainFrameAndRecordedSubframeOrigins() {
        val mainOnly = PageMediaRestore.from("https://video.example/watch?v=1#frag", report(), 40.0, "https://video.example")!!
        assertTrue(mainOnly.matchesUrl("https://video.example/watch?v=1#other"))
        assertFalse(mainOnly.matchesUrl("https://video.example/watch?v=2"))
        assertTrue(mainOnly.matchesOrigin("https://video.example", isMainFrame = true, pageUrl = "https://video.example/watch?v=1"))
        assertFalse(mainOnly.matchesOrigin("null", isMainFrame = true, pageUrl = "https://video.example/watch?v=1"))
        assertFalse(mainOnly.matchesOrigin("https://evil.example", isMainFrame = true, pageUrl = "https://video.example/watch?v=1"))
        assertFalse(mainOnly.matchesOrigin("https://ad.example", isMainFrame = false, pageUrl = "https://video.example/watch?v=1"))

        val embedded = PageMediaRestore.from("https://news.example/article", report(), 40.0, "https://player.example:8443")!!
        assertTrue(embedded.matchesOrigin("https://player.example:8443", isMainFrame = false, pageUrl = "https://news.example/article"))
        assertFalse(embedded.matchesOrigin("https://other.example", isMainFrame = false, pageUrl = "https://news.example/article"))
    }

    @Test
    fun publisherBestSnapshotExtrapolatesPlayingPositionAndTracksFrameOriginAcrossDiscard() {
        var now = 1_000L
        var wall = 10_000.0
        val publisher = PageMediaPublisher<String>(
            pageId = "tab-1",
            isPrivate = false,
            clock = { now },
            wallClock = { wall },
            timers = { _, _ -> },
            post = { _, _ -> true },
            heardBy = { _, _ -> },
            emit = { },
        )
        val gen = publisher.currentGeneration
        val msg = PageMediaScript.PREFIX + """{"type":"media","token":"aaaaaaaa","state":"playing","plays":1,"duration":600,"position":25,"rate":1.5,"hasVideo":true}"""
        assertTrue(publisher.heard(msg, "frame1", gen, "https://cdn.example"))
        now = 11_000L
        wall = 20_000.0
        val snapshot = publisher.bestSnapshot("https://site.example/watch?v=9#t=1")
        assertNotNull(snapshot)
        assertEquals(40.0, snapshot!!.position, 0.001)
        assertEquals("https://cdn.example", snapshot.frameOrigin)
        assertTrue(snapshot.playing)
        publisher.ended()
        assertNull(publisher.bestSnapshot("https://site.example/watch?v=9"))
    }
}
