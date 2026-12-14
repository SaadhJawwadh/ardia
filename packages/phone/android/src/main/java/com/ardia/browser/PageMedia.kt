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
    documentStarting: () -> Unit,
) : PageMediaAwayTarget {
    private val runs: Map<PageMediaPublisher.Timer, Runnable> = PageMediaPublisher.Timer.values().associateWith { timer -> Runnable { publisher.fire(timer) } }
    private var restorable: PageMediaRestore? = null
    private var restoreHandler: ScriptHandler? = null
    private var resumeOnRestore = false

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
        post = { reply, message -> runCatching { reply.postMessage(message) }.isSuccess },
        heardBy = heardBy,
        emit = emit,
        keepsPlaying = keepsPlaying,
        documentStarting = documentStarting,
    )

    val generation: Int get() = publisher.currentGeneration

    fun heard(
        data: String?,
        reply: JavaScriptReplyProxy,
        from: Int,
        origin: String? = null,
        isMainFrame: Boolean = false,
        pageUrl: String? = null,
    ): Boolean {
        if (data == PageMediaRestore.HELLO) {
            val pending = restorable?.takeIf { it.matchesOrigin(origin, isMainFrame, pageUrl) } ?: return true
            runCatching { reply.postMessage(pending.message(resumeOnRestore)) }
            return true
        }
        if (data == PageMediaRestore.DONE) {
            if (restorable?.matchesOrigin(origin, isMainFrame, pageUrl) == true) {
                restorable = null
                resumeOnRestore = false
                clearRestoreScript()
            }
            return true
        }
        return publisher.heard(data, reply, from, origin)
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
            resumeOnRestore = false
        }
    }

    fun navigatingTo(url: String?) {
        if (restorable?.matchesUrl(url) == false) {
            restorable = null
            resumeOnRestore = false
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
        resumeOnRestore = false
        clearRestoreScript()
    }

    fun transferring() = publisher.transferring()

    fun command(name: String, seconds: Double?, playback: Int? = null, frame: String? = null): Boolean = publisher.command(name, seconds, playback, frame)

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
