package com.ardia.browser

import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

class PageMediaPlayer(looper: Looper) : SimpleBasePlayer(looper) {
    private val mainHandler = Handler(looper)
    private val refresh = Runnable { if (!released) invalidateState() }
    private val changed: () -> Unit = {
        if (!released) {
            if (Looper.myLooper() == applicationLooper) invalidateState() else mainHandler.post(refresh)
        }
    }
    private var released = false
    private var displayed: PageMediaShown? = null
    private var displayedView: PageMediaSessionView? = null
    private var lastShown: PageMediaShown? = null
    private var lastPositionMs = 0L
    private var seekRequested = false

    init {
        PageMediaSessionHub.watch(changed)
    }

    override fun getState(): State {
        if (released) {
            return State.Builder().setAvailableCommands(commandsOf(PageMediaPlayerCommands.of(null))).setPlaybackState(Player.STATE_IDLE).build()
        }
        val view = PageMediaSessionHub.view(System.currentTimeMillis().toDouble())
        val shown = view?.let { PageMediaSessionHub.shown() }
        displayed = shown
        displayedView = view
        if (view == null) {
            lastShown = null
            lastPositionMs = 0L
            seekRequested = false
            return State.Builder().setAvailableCommands(commandsOf(PageMediaPlayerCommands.of(null))).setPlaybackState(Player.STATE_IDLE).build()
        }
        val metadata = MediaMetadata.Builder()
            .setTitle(view.title)
            .setArtist(view.artist)
            .setArtworkUri(view.artworkUrl?.let(Uri::parse))
            .build()
        val mediaId = PageMediaSessionHub.mediaId
        val item = MediaItemData.Builder(mediaId).setMediaItem(MediaItem.Builder().setMediaId(mediaId).build()).setMediaMetadata(metadata)
        view.durationMs?.let { item.setDurationUs(it * 1000) }
        val sameItem = lastShown != null && shown == lastShown
        val builder = State.Builder()
            .setAvailableCommands(commandsOf(PageMediaPlayerCommands.of(view)))
            .setPlaylist(listOf(item.build()))
            .setCurrentMediaItemIndex(0)
            .setPlaybackState(Player.STATE_READY)
            .setPlayWhenReady(view.playing, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            .setPlaybackParameters(PlaybackParameters(view.speed))
            .setContentPositionMs(if (view.moving) PositionSupplier.getExtrapolating(view.positionMs, view.speed) else PositionSupplier.getConstant(view.positionMs))
            .setSeekBackIncrementMs(view.skipMs)
            .setSeekForwardIncrementMs(view.skipMs)
        if (sameItem && view.positionMs != lastPositionMs && (!view.playing || seekRequested)) {
            builder.setPositionDiscontinuity(Player.DISCONTINUITY_REASON_SEEK, view.positionMs)
            seekRequested = false
        } else if (!sameItem) {
            seekRequested = false
        }
        lastShown = shown
        lastPositionMs = view.positionMs
        return builder.build()
    }

    private fun commandsOf(commands: Set<Int>): Player.Commands = Player.Commands.Builder().addAll(*commands.toIntArray()).build()

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        if (released) return Futures.immediateVoidFuture()
        if (!playWhenReady) {
            pauseEverywhere()
        } else if (displayedView?.playing == false && displayedView?.bare == false) {
            sendShown("play")
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleStop(): ListenableFuture<*> {
        if (!released) PageMediaSessionHub.stopEverywhere(displayed)
        return Futures.immediateVoidFuture()
    }

    override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
        if (released) return Futures.immediateVoidFuture()
        val skip = PageMediaSessionHub.skipSeconds.toDouble()
        when (seekCommand) {
            Player.COMMAND_SEEK_BACK -> seekRequested = sendShown("skip", -skip)
            Player.COMMAND_SEEK_FORWARD -> seekRequested = sendShown("skip", skip)
            Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> sendShown("next")
            Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> sendShown("previous")
        }
        return Futures.immediateVoidFuture()
    }

    private fun pauseEverywhere() = PageMediaSessionHub.pauseEverywhere(displayed)

    private fun sendShown(name: String, seconds: Double? = null): Boolean {
        val shown = displayed ?: return false
        return PageMediaSessionHub.sendFor(shown, name, seconds)
    }

    override fun handleRelease(): ListenableFuture<*> {
        released = true
        mainHandler.removeCallbacks(refresh)
        PageMediaSessionHub.unwatch(changed)
        return Futures.immediateVoidFuture()
    }
}
