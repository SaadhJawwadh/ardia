package com.ardia.browser

import android.annotation.SuppressLint
import android.os.Bundle
import android.os.Handler
import android.os.SystemClock
import android.webkit.WebView
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat

internal class PageMedia(
    override val pageId: String,
    override val isPrivate: Boolean,
    private val handler: Handler,
    heardBy: (pageId: String, heard: PageMediaIntake.Heard<*>) -> Unit,
    emit: (Map<String, Any?>) -> Unit,
    keepsPlaying: () -> Boolean,
    private val isCurrentFrame: (JavaScriptReplyProxy) -> Boolean,
    documentStarting: () -> Unit,
) : PageMediaAwayTarget {
    private val runs: Map<PageMediaPublisher.Timer, Runnable> = PageMediaPublisher.Timer.values().associateWith { timer -> Runnable { publisher.fire(timer) } }
    private var restorable: PageMediaRestore? = null
    private var restoreHandler: ScriptHandler? = null

    private val publisher: PageMediaPublisher<JavaScriptReplyProxy> = PageMediaPublisher(
        pageId = pageId,
        isPrivate = isPrivate,
        clock = SystemClock::uptimeMillis,
        wallClock = { System.currentTimeMillis().toDouble() },
        timers = { timer, at ->
            val run = runs.getValue(timer)
            handler.removeCallbacks(run)
            if (at != null) handler.postAtTime(run, at)
        },
        post = { reply, message -> isCurrentFrame(reply) && runCatching { reply.postMessage(message) }.isSuccess },
        heardBy = heardBy,
        emit = emit,
        keepsPlaying = keepsPlaying,
        documentStarting = documentStarting,
        elapsed = SystemClock::elapsedRealtime,
    )

    val generation: Int get() = publisher.currentGeneration

    fun heard(
        data: String?,
        reply: JavaScriptReplyProxy,
        from: Int,
        fromTop: Boolean,
        origin: String? = null,
        pageUrl: String? = null,
    ): Boolean {
        if (data == PageMediaRestore.HELLO) {
            val pending = restorable?.takeIf { it.matchesOrigin(origin, fromTop, pageUrl) } ?: return true
            if (isCurrentFrame(reply)) runCatching { reply.postMessage(pending.message()) }
            return true
        }
        if (data == PageMediaRestore.DONE) {
            if (isCurrentFrame(reply) && restorable?.matchesOrigin(origin, fromTop, pageUrl) == true) {
                restorable = null
                clearRestoreScript()
            }
            return true
        }
        return publisher.heard(data, reply, from, fromTop, origin)
    }

    fun saveInto(bundle: Bundle, url: String?) {
        val current = publisher.bestSnapshot(url) ?: restorable?.takeIf { it.matchesUrl(url) }
        current?.writeTo(bundle)
    }

    fun captureForDiscard(url: String?) {
        restorable = publisher.bestSnapshot(url) ?: restorable?.takeIf { it.matchesUrl(url) }
    }

    fun restoreFrom(bundle: Bundle?, pendingUrl: String?, fallbackUrl: String?) {
        val target = pendingUrl ?: fallbackUrl
        if (restorable == null && bundle != null) {
            restorable = PageMediaRestore.readFrom(bundle)?.takeIf { target == null || it.matchesUrl(target) }
        } else if (pendingUrl != null && restorable?.matchesUrl(pendingUrl) == false) {
            restorable = null
        }
    }

    fun navigatingTo(url: String?) {
        if (restorable?.matchesUrl(url) == false) {
            restorable = null
            clearRestoreScript()
        }
    }

    @SuppressLint("RequiresFeature")
    fun prepareRestore(web: WebView, supportsScripts: Boolean) {
        clearRestoreScript()
        if (restorable == null || !supportsScripts) return
        restoreHandler = WebViewCompat.addDocumentStartJavaScript(web, PageMediaRestore.script, setOf("*"))
    }

    fun clearRestoreScript() {
        runCatching { restoreHandler?.remove() }
        restoreHandler = null
    }

    fun forgetRestore() {
        restorable = null
        clearRestoreScript()
    }

    fun forget(reply: JavaScriptReplyProxy) = publisher.forget(reply)

    fun transferring() = publisher.transferring()

    fun command(name: String, seconds: Double?, playback: Int? = null, frame: String? = null): Boolean = publisher.command(name, seconds, playback, frame)

    fun invalidateControls() = publisher.invalidateControls()

    fun fullscreenCommand(name: String, seconds: Double?): Boolean = publisher.fullscreenCommand(name, seconds)

    fun videoClock(): VideoClock? = publisher.videoClock()

    fun floatingCommand(frame: String, element: Int, scope: Int, action: String, seconds: Double?): Boolean = publisher.floatingCommand(frame, element, scope, action, seconds)

    fun systemCommand(name: String, playback: Int, frame: String, completed: (Boolean) -> Unit): Boolean = publisher.systemCommand(name, playback, frame, completed)

    fun refresh(): Boolean = publisher.refresh()

    fun ended() = publisher.ended()

    fun documentChanged() = publisher.documentChanged()

    override fun leave(departure: Int, keepsPlaying: Boolean, sparesFullscreen: Boolean): Boolean =
        publisher.leave(departure, keepsPlaying, spares = { if (sparesFullscreen) SPARES_FULLSCREEN else 0 })

    override fun returned() = publisher.returned()

    override fun settingChanged(keepsPlaying: Boolean) = publisher.settingChanged(keepsPlaying)

    companion object {
        const val SPARES_FULLSCREEN = 4
    }
}
