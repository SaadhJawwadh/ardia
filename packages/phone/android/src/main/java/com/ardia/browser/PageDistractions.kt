package com.ardia.browser

import android.annotation.SuppressLint
import android.content.Context
import android.content.SharedPreferences
import android.webkit.WebView
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import java.util.UUID
import java.util.WeakHashMap
import org.json.JSONArray
import org.json.JSONObject

object PageDistractions {
    const val MAX_SELECTOR_LENGTH = 256
    const val MAX_SELECTORS_PER_HOST = 50
    const val MAX_HOSTS = 200
    const val BRIDGE_COMMIT_TYPE = "ardiaHideItems:commit"
    const val BRIDGE_CANCEL_TYPE = "ardiaHideItems:cancel"
    const val STYLE_ELEMENT_ID = "ardia-hidden-items"
    private const val ASSET_NAME = "ardia-browser/hide-items.js"
    private val UNSAFE_LITERAL = Regex("javascript:|vbscript:|data:|expression\\s*\\(|url\\s*\\(", RegexOption.IGNORE_CASE)
    private val BROAD_SUBJECTS = setOf("", "*", "html", "body", "head", ":root", ":host")
    private val HOST_TOKEN = Regex("^[a-z0-9._-]+$")
    private val IPV6_TOKEN = Regex("^\\[[0-9a-f:.]+\\]$")

    sealed interface BridgeMessage {
        val token: String

        data class Commit(override val token: String, val selectors: List<String>) : BridgeMessage

        data class Cancel(override val token: String) : BridgeMessage
    }

    fun hostKey(urlOrHost: String?): String? {
        if (urlOrHost == null || urlOrHost.any { it.code < 0x20 || it.code == 0x7F }) return null
        val raw = urlOrHost.trim().takeIf { it.isNotEmpty() } ?: return null
        if (raw.contains("://")) {
            if (!BrowserUrl.isWeb(raw)) return null
            return BrowserUrl.host(raw)?.takeIf { isValidHost(it) }
        }
        if (BrowserUrl.scheme(raw) != null) return null
        val normalized = raw.lowercase().trim('.', ' ').removePrefix("www.").trimEnd('.')
        return normalized.takeIf { isValidHost(it) }
    }

    private fun isValidHost(host: String): Boolean {
        if (host.isEmpty() || host.length > 255) return false
        if (host.any { it.code <= 0x20 || it.code == 0x7F }) return false
        return HOST_TOKEN.matches(host) || IPV6_TOKEN.matches(host)
    }

    fun sanitizeSelector(raw: String?): String? {
        if (raw == null || raw.any { it.code < 0x20 || it.code == 0x7F }) return null
        val trimmed = raw.trim()
        if (trimmed.isEmpty() || trimmed.length > MAX_SELECTOR_LENGTH) return null
        if (trimmed.indexOf('{') >= 0 || trimmed.indexOf('}') >= 0 || trimmed.indexOf(';') >= 0 || trimmed.indexOf('@') >= 0 || trimmed.indexOf('<') >= 0) return null
        if (trimmed.contains("/*") || trimmed.contains("*/")) return null
        if (UNSAFE_LITERAL.containsMatchIn(trimmed)) return null
        val parts = ArrayList<String>()
        var start = 0
        val valid = scanTopLevel(trimmed) { index, ch ->
            if (ch == ',') {
                val part = trimmed.substring(start, index).trim()
                if (part.isEmpty()) return null
                parts += part
                start = index + 1
            }
        }
        if (!valid) return null
        val tail = trimmed.substring(start).trim()
        if (tail.isEmpty()) return null
        parts += tail
        if (parts.any { isOverlyBroad(it) }) return null
        return trimmed
    }

    private inline fun scanTopLevel(text: String, onTopLevelChar: (index: Int, ch: Char) -> Unit): Boolean {
        var inSingle = false
        var inDouble = false
        var parenDepth = 0
        var bracketDepth = 0
        var index = 0
        while (index < text.length) {
            val ch = text[index]
            if (ch == '\\') {
                if (index + 1 >= text.length) return false
                val next = text[index + 1]
                if (next == '{' || next == '}' || next == ';' || next == '@' || next == '<' || next == '/') return false
                index += 2
                continue
            }
            if (inSingle) {
                if (ch == '\'') inSingle = false
            } else if (inDouble) {
                if (ch == '"') inDouble = false
            } else {
                when (ch) {
                    '\'' -> inSingle = true
                    '"' -> inDouble = true
                    '(' -> parenDepth++
                    ')' -> if (--parenDepth < 0) return false
                    '[' -> bracketDepth++
                    ']' -> if (--bracketDepth < 0) return false
                    else -> if (parenDepth == 0 && bracketDepth == 0) onTopLevelChar(index, ch)
                }
            }
            index++
        }
        return !inSingle && !inDouble && parenDepth == 0 && bracketDepth == 0
    }

    private fun isOverlyBroad(selectorPart: String): Boolean {
        val trimmed = selectorPart.trim().lowercase()
        if (trimmed in BROAD_SUBJECTS) return true
        var lastBoundary = -1
        scanTopLevel(trimmed) { index, ch ->
            if (ch == ' ' || ch == '>' || ch == '+' || ch == '~') lastBoundary = index
        }
        val subject = trimmed.substring(lastBoundary + 1).trim()
        if (subject in BROAD_SUBJECTS) return true
        if (leadingTypeOrUniversal(subject) in setOf("*", "html", "body", "head")) return true
        val withoutPseudos = stripPseudos(subject)
        return withoutPseudos.isEmpty() || withoutPseudos in BROAD_SUBJECTS
    }

    private fun leadingTypeOrUniversal(compound: String): String {
        var end = 0
        while (end < compound.length) {
            val ch = compound[end]
            if (ch == '.' || ch == '#' || ch == '[' || ch == ':') break
            end += if (ch == '\\' && end + 1 < compound.length) 2 else 1
        }
        return compound.substring(0, end).trim()
    }

    private fun stripPseudos(compound: String): String {
        val out = StringBuilder()
        var bracketDepth = 0
        var skipPseudo = false
        var pseudoParen = 0
        var inSingle = false
        var inDouble = false
        var index = 0
        while (index < compound.length) {
            val ch = compound[index]
            if (ch == '\\' && index + 1 < compound.length) {
                if (!skipPseudo) out.append(ch).append(compound[index + 1])
                index += 2
                continue
            }
            if (inSingle) {
                if (ch == '\'') inSingle = false
                if (!skipPseudo) out.append(ch)
                index++
                continue
            }
            if (inDouble) {
                if (ch == '"') inDouble = false
                if (!skipPseudo) out.append(ch)
                index++
                continue
            }
            if (skipPseudo) {
                when (ch) {
                    '\'' -> inSingle = true
                    '"' -> inDouble = true
                    '(' -> pseudoParen++
                    ')' -> if (--pseudoParen <= 0) skipPseudo = false
                    '.', '#', '[' -> if (pseudoParen == 0) {
                        skipPseudo = false
                        continue
                    }
                }
                index++
                continue
            }
            when (ch) {
                '\'' -> {
                    inSingle = true
                    out.append(ch)
                }
                '"' -> {
                    inDouble = true
                    out.append(ch)
                }
                '[' -> {
                    bracketDepth++
                    out.append(ch)
                }
                ']' -> {
                    if (bracketDepth > 0) bracketDepth--
                    out.append(ch)
                }
                ':' -> if (bracketDepth == 0) {
                    skipPseudo = true
                    pseudoParen = 0
                } else {
                    out.append(ch)
                }
                else -> out.append(ch)
            }
            index++
        }
        return out.toString().trim()
    }

    fun buildCss(selectors: List<String>): String {
        val clean = LinkedHashSet<String>()
        for (raw in selectors) {
            val sanitized = sanitizeSelector(raw) ?: continue
            clean += sanitized
            if (clean.size >= MAX_SELECTORS_PER_HOST) break
        }
        if (clean.isEmpty()) return ""
        return clean.joinToString("\n") { "$it{display:none!important}" }
    }

    fun applyCssScript(selectors: List<String>): String {
        val css = buildCss(selectors)
        val literal = jsString(css)
        return """
            (() => {
              if (window !== window.top) return;
              const css = $literal;
              const id = "$STYLE_ELEMENT_ID";
              const apply = () => {
                const existing = document.getElementById(id);
                if (!css) {
                  if (existing) existing.remove();
                  return true;
                }
                const parent = document.head || document.documentElement;
                if (!parent) return false;
                if (existing) {
                  existing.textContent = css;
                  return true;
                }
                const style = document.createElement("style");
                style.id = id;
                style.textContent = css;
                parent.appendChild(style);
                return true;
              };
              if (apply()) return;
              const observer = new MutationObserver(() => {
                if (apply()) observer.disconnect();
              });
              observer.observe(document, { childList: true, subtree: true });
            })();
        """.trimIndent()
    }

    fun pickerScript(assetSource: String, token: String, existingSelectors: List<String>): String {
        val clean = existingSelectors.mapNotNull(::sanitizeSelector).distinct().take(MAX_SELECTORS_PER_HOST)
        val jsonArray = JSONArray(clean).toString()
        return "if (window === window.top) {\n(${assetSource.trim()})(${jsString(token)}, $jsonArray);\n}"
    }

    fun parseBridgeMessage(data: String?): BridgeMessage? {
        if (data == null || !data.startsWith("{") || (!data.contains(BRIDGE_COMMIT_TYPE) && !data.contains(BRIDGE_CANCEL_TYPE))) return null
        val json = runCatching { JSONObject(data) }.getOrNull() ?: return null
        val type = json.optString("type")
        val token = json.optString("token").takeIf { it.isNotEmpty() } ?: return null
        return when (type) {
            BRIDGE_COMMIT_TYPE -> {
                val array = json.optJSONArray("selectors") ?: JSONArray()
                val selectors = ArrayList<String>(minOf(array.length(), MAX_SELECTORS_PER_HOST))
                for (index in 0 until minOf(array.length(), MAX_SELECTORS_PER_HOST)) {
                    val sanitized = sanitizeSelector(array.optString(index, "")) ?: continue
                    if (sanitized !in selectors) selectors += sanitized
                }
                BridgeMessage.Commit(token, selectors)
            }
            BRIDGE_CANCEL_TYPE -> BridgeMessage.Cancel(token)
            else -> null
        }
    }

    internal fun jsString(text: String): String {
        val out = StringBuilder(text.length + 16)
        out.append('"')
        for (char in text) {
            when (char) {
                '"' -> out.append("\\\"")
                '\\' -> out.append("\\\\")
                '\n' -> out.append("\\n")
                '\r' -> out.append("\\r")
                '\u2028' -> out.append("\\u2028")
                '\u2029' -> out.append("\\u2029")
                '<' -> out.append("\\x3c")
                else -> if (char.code < 0x20) out.append("\\u%04x".format(char.code)) else out.append(char)
            }
        }
        out.append('"')
        return out.toString()
    }

    internal fun loadAsset(context: Context): String =
        context.applicationContext.assets.open(ASSET_NAME).bufferedReader(Charsets.UTF_8).use { it.readText() }
}

class PageDistractionStore(
    private val storage: Storage,
    private val clock: () -> Long = System::currentTimeMillis,
) {
    interface Storage {
        fun read(): String?

        fun write(text: String?)
    }

    class Preferences(private val preferences: SharedPreferences) : Storage {
        override fun read(): String? = preferences.getString(KEY, null)

        override fun write(text: String?) {
            preferences.edit().apply { if (text == null) remove(KEY) else putString(KEY, text) }.apply()
        }
    }

    private class Entry(val selectors: ArrayList<String>, var updatedAt: Long)

    private val lock = Any()
    private var loaded: LinkedHashMap<String, Entry>? = null
    private val privateEntries = LinkedHashMap<String, Entry>()

    fun selectors(urlOrHost: String?, isPrivate: Boolean): List<String> = synchronized(lock) {
        val key = PageDistractions.hostKey(urlOrHost) ?: return emptyList()
        val entry = table(isPrivate)[key] ?: return emptyList()
        entry.selectors.toList()
    }

    fun count(urlOrHost: String?, isPrivate: Boolean): Int = synchronized(lock) {
        val key = PageDistractions.hostKey(urlOrHost) ?: return 0
        table(isPrivate)[key]?.selectors?.size ?: 0
    }

    fun add(urlOrHost: String?, newSelectors: List<String>, isPrivate: Boolean): Int = synchronized(lock) {
        val key = PageDistractions.hostKey(urlOrHost) ?: return 0
        val sanitized = newSelectors.mapNotNull(PageDistractions::sanitizeSelector)
        val table = table(isPrivate)
        val existing = table.remove(key)?.selectors ?: ArrayList()
        for (selector in sanitized) {
            if (selector !in existing && existing.size < PageDistractions.MAX_SELECTORS_PER_HOST) existing += selector
        }
        if (existing.isEmpty()) {
            if (!isPrivate) save()
            return 0
        }
        table[key] = Entry(existing, clock())
        while (table.size > PageDistractions.MAX_HOSTS) table.remove(table.keys.first())
        if (!isPrivate) save()
        existing.size
    }

    fun clear(urlOrHost: String?, isPrivate: Boolean): Int = synchronized(lock) {
        val key = PageDistractions.hostKey(urlOrHost) ?: return 0
        val removed = table(isPrivate).remove(key)?.selectors?.size ?: 0
        if (removed > 0 && !isPrivate) save()
        removed
    }

    fun endPrivateBrowsing() = synchronized(lock) {
        privateEntries.clear()
    }

    private fun table(isPrivate: Boolean): LinkedHashMap<String, Entry> =
        if (isPrivate) privateEntries else loaded ?: parse(storage.read()).also { loaded = it }

    private fun save() {
        val table = table(false)
        if (table.isEmpty()) {
            storage.write(null)
            return
        }
        val root = JSONObject()
        for ((host, entry) in table) {
            if (entry.selectors.isEmpty()) continue
            root.put(host, JSONObject().put("selectors", JSONArray(entry.selectors)).put("updatedAt", entry.updatedAt))
        }
        storage.write(if (root.length() == 0) null else root.toString())
    }

    private fun parse(text: String?): LinkedHashMap<String, Entry> {
        val root = runCatching { JSONObject(text ?: "{}") }.getOrElse { JSONObject() }
        val parsed = ArrayList<Pair<String, Entry>>()
        val keys = root.keys()
        while (keys.hasNext()) {
            val rawHost = keys.next()
            val host = PageDistractions.hostKey(rawHost) ?: continue
            val item = root.optJSONObject(rawHost) ?: continue
            val array = item.optJSONArray("selectors") ?: continue
            val selectors = ArrayList<String>()
            for (index in 0 until minOf(array.length(), PageDistractions.MAX_SELECTORS_PER_HOST)) {
                val clean = PageDistractions.sanitizeSelector(array.optString(index, "")) ?: continue
                if (clean !in selectors) selectors += clean
            }
            if (selectors.isNotEmpty()) parsed += host to Entry(selectors, item.optLong("updatedAt", 0L))
        }
        val map = LinkedHashMap<String, Entry>()
        for ((host, entry) in parsed.sortedBy { it.second.updatedAt }) {
            map.remove(host)
            map[host] = entry
        }
        while (map.size > PageDistractions.MAX_HOSTS) map.remove(map.keys.first())
        return map
    }

    companion object {
        private const val KEY = "distractions.sites"
    }
}

object PageDistractionStores {
    private val stores = WeakHashMap<Context, PageDistractionStore>()

    @Synchronized
    fun forContext(context: Context): PageDistractionStore {
        val app = context.applicationContext ?: context
        return stores.getOrPut(app) {
            PageDistractionStore(PageDistractionStore.Preferences(app.getSharedPreferences("ardia-site-preferences", Context.MODE_PRIVATE)))
        }
    }
}

internal class PageDistractionsController(
    private val appContext: Context,
    private val isPrivate: Boolean,
    private val supportsDocumentStartScripts: Boolean,
    private val store: PageDistractionStore = PageDistractionStores.forContext(appContext),
) {
    private var scriptHandler: ScriptHandler? = null
    private var installedCss = ""
    private var hasInjectedCss = false
    private var activeToken: String? = null
    private var activeHost: String? = null

    fun count(url: String?): Int = store.count(url, isPrivate)

    @SuppressLint("RequiresFeature")
    fun install(web: WebView, url: String?) {
        val selectors = store.selectors(url, isPrivate)
        val css = PageDistractions.buildCss(selectors)
        if (!supportsDocumentStartScripts) {
            installedCss = css
            return
        }
        if (css.isEmpty()) {
            scriptHandler?.remove()
            scriptHandler = null
            installedCss = ""
            return
        }
        if (css == installedCss && scriptHandler != null) return
        scriptHandler?.remove()
        scriptHandler = WebViewCompat.addDocumentStartJavaScript(web, PageDistractions.applyCssScript(selectors), setOf("*"))
        installedCss = css
    }

    fun onCommitOrFinished(web: WebView, url: String?) {
        install(web, url)
        val selectors = store.selectors(url, isPrivate)
        if (selectors.isNotEmpty() || hasInjectedCss) {
            web.evaluateJavascript(PageDistractions.applyCssScript(selectors), null)
            hasInjectedCss = selectors.isNotEmpty()
        }
    }

    fun startPicker(web: WebView, url: String?): Boolean {
        val host = PageDistractions.hostKey(url) ?: return false
        val asset = runCatching { PageDistractions.loadAsset(appContext) }.getOrNull() ?: return false
        val token = UUID.randomUUID().toString()
        activeToken = token
        activeHost = host
        val existing = store.selectors(host, isPrivate)
        web.evaluateJavascript(PageDistractions.pickerScript(asset, token, existing), null)
        return true
    }

    fun clear(web: WebView?, url: String?, onChanged: (Int) -> Unit): Boolean {
        val host = PageDistractions.hostKey(url) ?: return false
        val wasOpen = activeToken != null
        val removed = store.clear(host, isPrivate)
        activeToken = null
        activeHost = null
        if (web != null) {
            if (wasOpen) web.evaluateJavascript("if (typeof window.__ardiaHideItemsCleanup === 'function') window.__ardiaHideItemsCleanup(false);", null)
            install(web, url)
            web.evaluateJavascript(PageDistractions.applyCssScript(emptyList()), null)
            hasInjectedCss = false
        }
        if (removed > 0) onChanged(0)
        return removed > 0
    }

    fun heard(data: String?, origin: String, isMainFrame: Boolean, web: WebView, currentUrl: String?, onChanged: (Int) -> Unit): Boolean {
        val parsed = PageDistractions.parseBridgeMessage(data) ?: return false
        if (!isMainFrame) return true
        val expectedToken = activeToken
        val expectedHost = activeHost
        val originHost = PageDistractions.hostKey(origin)
        val pageHost = PageDistractions.hostKey(currentUrl)
        if (expectedToken == null || parsed.token != expectedToken || expectedHost == null || originHost != expectedHost || pageHost != expectedHost) {
            return true
        }
        activeToken = null
        activeHost = null
        if (parsed is PageDistractions.BridgeMessage.Commit) {
            val nextCount = if (parsed.selectors.isEmpty()) store.count(expectedHost, isPrivate) else store.add(expectedHost, parsed.selectors, isPrivate)
            install(web, currentUrl)
            val all = store.selectors(expectedHost, isPrivate)
            web.evaluateJavascript(PageDistractions.applyCssScript(all), null)
            hasInjectedCss = all.isNotEmpty()
            onChanged(nextCount)
        }
        return true
    }

    fun resetPicker() {
        activeToken = null
        activeHost = null
    }

    fun forget() {
        scriptHandler?.remove()
        scriptHandler = null
        installedCss = ""
        hasInjectedCss = false
        resetPicker()
    }
}
