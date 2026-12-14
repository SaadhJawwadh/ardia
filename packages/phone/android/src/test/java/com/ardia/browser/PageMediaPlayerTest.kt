package com.ardia.browser

import android.os.Looper
import androidx.media3.common.Player
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PageMediaPlayerTest {
    private fun item(
        playing: Boolean,
        positionMs: Long,
        bare: Boolean = false,
        frame: String = "aaaaaaaa",
        playback: Int = 1,
        canPrevious: Boolean = false,
        canNext: Boolean = false,
    ) = PageMediaSessionItem(
        pageId = "page",
        isPrivate = false,
        playing = playing,
        hasVideo = true,
        title = "Episode 1",
        artist = "Channel",
        artworkUrl = null,
        durationMs = 200_000L,
        positionMs = positionMs,
        rate = 1f,
        sampledAtWallMs = System.currentTimeMillis().toDouble(),
        startedAtWallMs = 1_000.0,
        canPrevious = canPrevious,
        canNext = canNext,
        playback = playback,
        frame = frame,
        bare = bare,
    )

    @Test
    fun pausedPositionUpdatesEmitSeekDiscontinuitiesEvenUnderOneSecondWithoutDrift() {
        val discontinuities = ArrayList<Triple<Long, Long, Int>>()
        PageMediaSessionHub.publish(item(playing = false, positionMs = 15_000L), 15)
        val player = PageMediaPlayer(Looper.getMainLooper())
        player.addListener(object : Player.Listener {
            override fun onPositionDiscontinuity(oldPosition: Player.PositionInfo, newPosition: Player.PositionInfo, reason: Int) {
                discontinuities += Triple(oldPosition.positionMs, newPosition.positionMs, reason)
            }
        })
        try {
            assertEquals(15_000L, player.currentPosition)
            assertFalse(player.playWhenReady)

            PageMediaSessionHub.publish(item(playing = false, positionMs = 15_400L), 15)
            assertEquals(15_400L, player.currentPosition)
            assertEquals(listOf(Triple(15_000L, 15_400L, Player.DISCONTINUITY_REASON_SEEK)), discontinuities)

            PageMediaSessionHub.publish(item(playing = false, positionMs = 42_000L), 15)
            assertEquals(42_000L, player.currentPosition)
            assertEquals(
                listOf(
                    Triple(15_000L, 15_400L, Player.DISCONTINUITY_REASON_SEEK),
                    Triple(15_400L, 42_000L, Player.DISCONTINUITY_REASON_SEEK),
                ),
                discontinuities,
            )
            assertFalse(player.playWhenReady)
        } finally {
            player.release()
            PageMediaSessionHub.publish(null, 15)
        }
    }

    @Test
    fun playSkipTrackAndStopCommandsDispatchSafelyWhenPausedAndRespectRelease() {
        val sent = ArrayList<String>()
        val savedCommand = PageMediaSessionHub.command
        val savedPauseAll = PageMediaSessionHub.pauseAll
        PageMediaSessionHub.command = { shown, name, seconds ->
            sent += "${shown.frame}:${shown.playback}:$name:${seconds?.toInt() ?: ""}"
            true
        }
        PageMediaSessionHub.pauseAll = { sent += "sound:pause" }
        PageMediaSessionHub.publish(item(playing = false, positionMs = 20_000L, canPrevious = true, canNext = true), 15)
        val player = PageMediaPlayer(Looper.getMainLooper())
        try {
            assertTrue(player.isCommandAvailable(Player.COMMAND_PLAY_PAUSE))
            assertTrue(player.isCommandAvailable(Player.COMMAND_SEEK_BACK))
            assertTrue(player.isCommandAvailable(Player.COMMAND_SEEK_FORWARD))
            assertTrue(player.isCommandAvailable(Player.COMMAND_SEEK_TO_NEXT))
            assertTrue(player.isCommandAvailable(Player.COMMAND_SEEK_TO_PREVIOUS))

            player.seekForward()
            player.seekBack()
            player.seekToNext()
            player.seekToPrevious()
            player.play()
            player.stop()

            assertEquals(
                listOf(
                    "aaaaaaaa:1:skip:15",
                    "aaaaaaaa:1:skip:-15",
                    "aaaaaaaa:1:next:",
                    "aaaaaaaa:1:previous:",
                    "aaaaaaaa:1:play:",
                    "aaaaaaaa:1:pause:",
                    "sound:pause",
                    "aaaaaaaa:1:dismiss:",
                ),
                sent,
            )

            sent.clear()
            PageMediaSessionHub.publish(item(playing = false, positionMs = 0L, bare = true, frame = "", playback = 0), 15)
            assertFalse(player.isCommandAvailable(Player.COMMAND_PLAY_PAUSE))
            player.play()
            assertTrue(sent.isEmpty())

            player.release()
            player.play()
            player.stop()
            Shadows.shadowOf(Looper.getMainLooper()).idle()
            assertTrue(sent.isEmpty())
        } finally {
            player.release()
            PageMediaSessionHub.command = savedCommand
            PageMediaSessionHub.pauseAll = savedPauseAll
            PageMediaSessionHub.publish(null, 15)
        }
    }
}
