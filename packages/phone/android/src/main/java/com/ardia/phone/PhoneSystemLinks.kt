package com.ardia.phone

import android.app.SearchManager
import android.content.Intent
import android.net.Uri
import com.ardia.appmodel.SystemLink
import com.ardia.browser.BrowserUrl

object PhoneSystemLinks {
    const val SOURCE_EXTRA = "com.ardia.SOURCE"
    const val EXTRA_OPEN_URLS = "com.ardia.phone.OPEN_URLS"
    const val EXTRA_SPACE_ID = "com.ardia.phone.SPACE_ID"
    private const val HANDLED_EXTRA = "com.ardia.phone.LINK_HANDLED"
    private const val HELD_SOURCE = "held"
    private const val INBOX_HOST = "inbox"
    private const val QUEUE_LIMIT = 20
    private const val BATCH_LIMIT = 25

    private val sharedLink = Regex("(?i)\\bhttps?://[^\\s<>\"]+")
    private const val TRAILING = ".,;:!?)]}'\""

    data class LocalHtml(val html: String, val title: String, val baseUrl: String)

    fun interface LocalHtmlReader {
        fun read(uri: Uri, mimeType: String?): LocalHtml?
    }

    fun interface Listener {
        fun link(payload: Map<String, Any?>)
    }

    private val lock = Any()
    private val queued = ArrayDeque<Map<String, Any?>>()
    private val held = ArrayDeque<Map<String, Any?>>()
    private var heldFile: java.io.File? = null
    private var listener: Listener? = null

    fun keepHeldIn(file: java.io.File) = synchronized(lock) {
        heldFile = file
        held.clear()
        held.addAll(HeldLinks.read(file).takeLast(QUEUE_LIMIT).map { it + ("source" to HELD_SOURCE) })
    }

    private fun persistHeld() {
        val file = heldFile ?: return
        runCatching { HeldLinks.write(file, held.toList()) }
    }

    private fun takeAllLocked(): List<Map<String, Any?>> {
        val all = ArrayList(held) + ArrayList(queued)
        val hadHeld = held.isNotEmpty()
        held.clear()
        queued.clear()
        if (hadHeld) persistHeld()
        return all
    }

    @Volatile
    private var holding: () -> Boolean = { false }

    fun holdWhile(predicate: () -> Boolean) {
        holding = predicate
    }

    fun release() {
        if (holding()) return
        val (current, waiting) = synchronized(lock) {
            val current = listener ?: return
            current to takeAllLocked()
        }
        waiting.forEach { runCatching { current.link(it) } }
    }

    fun link(intent: Intent?, localHtmlReader: LocalHtmlReader? = null): Map<String, Any?>? {
        intent ?: return null
        return when (intent.action) {
            Intent.ACTION_VIEW -> intent.data?.let { view(it, intent, intent.getStringExtra(SOURCE_EXTRA), localHtmlReader) }
            Intent.ACTION_WEB_SEARCH, Intent.ACTION_SEARCH -> words(intent.getStringExtra(SearchManager.QUERY), "intent") ?: payload(SystemLink.Search(null), "intent")
            Intent.ACTION_PROCESS_TEXT -> words(intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString(), "intent")
            Intent.ACTION_SEND -> shared(intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString())
            else -> null
        }
    }

    fun receive(intent: Intent?, restored: Boolean = false, localHtmlReader: LocalHtmlReader? = null) {
        intent ?: return
        if (restored || intent.getBooleanExtra(HANDLED_EXTRA, false)) return
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        val payload = link(intent, localHtmlReader) ?: return
        intent.putExtra(HANDLED_EXTRA, true)
        deliver(payload)
    }

    fun activityStarted(intent: Intent?, restored: Boolean, localHtmlReader: LocalHtmlReader? = null) {
        if (!restored) synchronized(lock) { queued.clear() }
        receive(intent, restored, localHtmlReader)
    }

    fun notifySavedShares() {
        val current = synchronized(lock) { listener?.takeUnless { holding() } } ?: return
        runCatching { current.link(mapOf("kind" to "savedShares", "source" to "share")) }
    }

    fun takeInitial(): Map<String, Any?>? = if (holding()) null else synchronized(lock) {
        held.removeFirstOrNull()?.also { persistHeld() } ?: queued.removeFirstOrNull()
    }

    fun listen(listener: Listener): Listener {
        val waiting = synchronized(lock) {
            this.listener = listener
            if (holding()) emptyList() else takeAllLocked()
        }
        waiting.forEach { runCatching { listener.link(it) } }
        return listener
    }

    fun stopListening(listener: Listener) = synchronized(lock) {
        if (this.listener === listener) this.listener = null
    }

    internal fun forgetForTests() = synchronized(lock) {
        queued.clear()
        held.clear()
        heldFile = null
        listener = null
        holding = { false }
    }

    private fun deliver(payload: Map<String, Any?>) {
        val current = synchronized(lock) {
            listener?.takeUnless { holding() } ?: run {
                if (holding()) {
                    if (held.size >= QUEUE_LIMIT) held.removeFirst()
                    held.addLast(payload + ("source" to HELD_SOURCE))
                    persistHeld()
                } else {
                    if (queued.size >= QUEUE_LIMIT) queued.removeFirst()
                    queued.addLast(payload)
                }
                null
            }
        }
        current?.let { runCatching { it.link(payload) } }
    }

    private fun view(uri: Uri, intent: Intent, declaredSource: String?, localHtmlReader: LocalHtmlReader?): Map<String, Any?>? {
        val scheme = uri.scheme?.lowercase() ?: return null
        if (scheme == "http" || scheme == "https") return mapOf("kind" to "open", "url" to uri.toString(), "source" to "web")
        if (scheme == "content" || scheme == "file") {
            val local = localHtmlReader?.read(uri, intent.type) ?: return null
            return mapOf(
                "kind" to "openLocalHtml",
                "html" to local.html,
                "title" to local.title,
                "baseUrl" to local.baseUrl,
                "source" to "intent",
            )
        }
        if (scheme != SystemLink.SCHEME) return null
        val source = when (declaredSource) {
            "shortcut" -> "shortcut"
            "share" -> "share"
            else -> "system"
        }
        if (uri.host?.lowercase() == INBOX_HOST) return mapOf("kind" to "inbox", "source" to source)
        val parsed = SystemLink.parse(uri.toString())?.takeIf(SyncOffer::allows) ?: return null
        val spaceId = intent.getStringExtra(EXTRA_SPACE_ID)?.trim()?.ifEmpty { null }
        val batch = intent.getStringArrayListExtra(EXTRA_OPEN_URLS)
            ?.map { it.trim() }
            ?.filter(BrowserUrl::isWeb)
            ?.distinct()
            ?.take(BATCH_LIMIT)
            .orEmpty()
        if (parsed is SystemLink.Open && batch.size > 1) {
            return buildMap {
                put("kind", "openBatch")
                put("urls", batch)
                if (spaceId != null) put("spaceId", spaceId)
                put("source", source)
            }
        }
        if (parsed is SystemLink.Open && (spaceId != null || batch.size == 1)) {
            return buildMap {
                put("kind", "open")
                put("url", batch.firstOrNull() ?: parsed.url)
                if (spaceId != null) put("spaceId", spaceId)
                put("source", source)
            }
        }
        return payload(parsed, source)
    }

    private fun words(text: String?, source: String): Map<String, Any?>? {
        val trimmed = text?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        if (!trimmed.contains(' ') && BrowserUrl.isWeb(trimmed)) return mapOf("kind" to "open", "url" to trimmed, "source" to source)
        return payload(SystemLink.Search(trimmed), source)
    }

    private fun shared(text: String?): Map<String, Any?>? {
        val clean = text?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        val link = sharedLink.find(clean)?.value?.trimEnd { it in TRAILING }?.takeIf { it.substringAfter("://").isNotEmpty() }
        if (link != null) return mapOf("kind" to "open", "url" to link, "source" to "share")
        return words(clean, "share")
    }

    fun payload(link: SystemLink, source: String): Map<String, Any?> = when (link) {
        is SystemLink.Search -> if (link.query == null) mapOf("kind" to "search", "source" to source) else mapOf("kind" to "search", "query" to link.query, "source" to source)
        SystemLink.VoiceSearch -> mapOf("kind" to "voiceSearch", "source" to source)
        SystemLink.Incognito -> mapOf("kind" to "incognito", "source" to source)
        is SystemLink.Open -> mapOf("kind" to "open", "url" to link.url, "source" to source)
        is SystemLink.Tab -> mapOf("kind" to "tab", "id" to link.id, "source" to source)
        SystemLink.MacTabs -> mapOf("kind" to "macTabs", "source" to source)
    }
}
