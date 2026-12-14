package com.ardia.browser

internal class PageMediaSessionCommands(private val page: (String) -> WebViewPage?) {
    fun command(shown: PageMediaShown, name: String, seconds: Double?): Boolean {
        val target = page(shown.pageId) ?: return false
        val engine = target.engine
        if (name == PageMediaSessionHub.DISMISS_COMMAND) {
            engine.mediaAway.dismiss(shown)
            return true
        }
        if (shown.frame.isEmpty() || shown.playback <= 0 || !target.isLive) return false
        if (name == "play" && !engine.mediaKeepsPlaying() && !engine.mediaAway.isInFront) return false
        if (name == "play" && engine.mediaKeepsPlaying() && engine.mediaAway.isVideo(shown)) target.holdWindow(true)
        val sent = engine.mediaCommand(shown.pageId, name, seconds, shown.playback, shown.frame)
        if (sent && name == "play") engine.mediaAway.resuming(shown)
        return sent
    }
}
