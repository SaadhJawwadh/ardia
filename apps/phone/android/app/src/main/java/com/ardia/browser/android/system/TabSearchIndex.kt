package com.ardia.browser.android.system

import android.content.Context
import android.net.Uri
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import com.ardia.appmodel.SystemLink
import com.ardia.browser.BrowserUrl
import com.ardia.browser.android.R
import com.ardia.browser.android.SystemIntents
import com.ardia.phone.BrowserQuery
import com.ardia.phone.BrowserRows
import com.ardia.phone.ExpoSqliteBrowserRows
import com.ardia.phone.PhoneSystemLinks
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

data class IndexedTab(
    val id: String,
    val title: String,
    val url: String,
    val isPrivate: Boolean = false,
    val isPinned: Boolean = false,
    val lastActive: Long = 0L,
)

object TabSearchIndex {
    const val SHORTCUT_PREFIX = "tab."
    const val MAX_INDEXED_TABS = 12
    private const val SHORT_LABEL_LIMIT = 40
    private const val LONG_LABEL_LIMIT = 80
    private const val BUSY_TIMEOUT_MS = 1_000
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    fun refreshAsync(context: Context) {
        val app = context.applicationContext ?: context
        scope.launch { runCatching { refresh(app) } }
    }

    fun refresh(context: Context) {
        val app = context.applicationContext ?: context
        val dbFile = File(File(app.filesDir, "SQLite"), "browser.db")
        refresh(app, ExpoSqliteBrowserRows(dbFile))
    }

    fun refresh(context: Context, rows: BrowserRows, maxShortcutsOverride: Int? = null) {
        val app = context.applicationContext ?: context
        val tabs = readLocalTabs(rows) ?: return
        update(app, tabs, maxShortcutsOverride)
    }

    fun update(context: Context, tabs: List<IndexedTab>, maxShortcutsOverride: Int? = null) {
        val app = context.applicationContext ?: context
        val maxTotal = (maxShortcutsOverride ?: runCatching { ShortcutManagerCompat.getMaxShortcutCountPerActivity(app) }.getOrDefault(0)).coerceAtLeast(0)
        val manifestCount = runCatching { ShortcutManagerCompat.getShortcuts(app, ShortcutManagerCompat.FLAG_MATCH_MANIFEST).size }.getOrDefault(0)
        val existing = runCatching { ShortcutManagerCompat.getDynamicShortcuts(app) }.getOrDefault(emptyList())
        val nonTab = existing.filter { !it.id.startsWith(SHORTCUT_PREFIX) }
        val dynamicBudget = (maxTotal - manifestCount).coerceAtLeast(0)
        val tabBudget = (dynamicBudget - nonTab.size).coerceIn(0, MAX_INDEXED_TABS)
        val ranked = tabs
            .asSequence()
            .filter { !it.isPrivate && it.id.isNotBlank() && sanitizeUrl(it.url) != null }
            .distinctBy { it.id }
            .sortedWith(compareByDescending<IndexedTab> { it.isPinned }.thenByDescending { it.lastActive })
            .take(tabBudget)
            .toList()
        val desiredIds = ranked.mapTo(HashSet()) { shortcutId(it.id) }
        val stale = existing.map { it.id }.filter { it.startsWith(SHORTCUT_PREFIX) && it !in desiredIds }
        if (stale.isNotEmpty()) {
            runCatching { ShortcutManagerCompat.removeDynamicShortcuts(app, stale) }
        }
        val tabShortcuts = ranked.mapIndexed { index, tab -> buildShortcut(app, tab, index) }
        val combined = (nonTab + tabShortcuts).take(dynamicBudget)
        runCatching { ShortcutManagerCompat.setDynamicShortcuts(app, combined) }
    }

    fun sanitizeUrl(raw: String): String? {
        val trimmed = raw.trim()
        if (!BrowserUrl.isWeb(trimmed)) return null
        val parsed = runCatching { Uri.parse(trimmed) }.getOrNull() ?: return null
        val scheme = parsed.scheme?.lowercase() ?: return null
        if (scheme != "http" && scheme != "https") return null
        val host = parsed.host?.takeIf { it.isNotBlank() } ?: return null
        val authority = if (parsed.port >= 0) "$host:${parsed.port}" else host
        return parsed.buildUpon()
            .scheme(scheme)
            .encodedAuthority(authority)
            .fragment(null)
            .build()
            .toString()
    }

    fun shortcutId(tabId: String): String = "$SHORTCUT_PREFIX$tabId"

    private fun buildShortcut(context: Context, tab: IndexedTab, rank: Int): ShortcutInfoCompat {
        val safeUrl = sanitizeUrl(tab.url) ?: tab.url
        val host = BrowserUrl.host(safeUrl) ?: "Tab"
        val cleanTitle = tab.title.trim().replace(Regex("[\\r\\n]+"), " ")
        val shortLabel = cleanTitle.ifEmpty { host }.take(SHORT_LABEL_LIMIT)
        val longLabel = if (cleanTitle.isEmpty() || cleanTitle.equals(host, ignoreCase = true)) {
            shortLabel
        } else {
            "$cleanTitle — $host".take(LONG_LABEL_LIMIT)
        }
        val intent = SystemIntents.main(context, SystemLink.Tab(tab.id))
            .putExtra(PhoneSystemLinks.SOURCE_EXTRA, "system")
        return ShortcutInfoCompat.Builder(context, shortcutId(tab.id))
            .setShortLabel(shortLabel)
            .setLongLabel(longLabel)
            .setIcon(IconCompat.createWithResource(context, R.drawable.ardia_logo))
            .setIntent(intent)
            .setRank(rank)
            .build()
    }

    private fun readLocalTabs(rows: BrowserRows): List<IndexedTab>? = runCatching {
        rows.open { query ->
            query.query("PRAGMA busy_timeout = $BUSY_TIMEOUT_MS", emptyList())
            val version = (query.query("PRAGMA user_version", emptyList()).firstOrNull()?.firstOrNull() as? Number)?.toInt() ?: 0
            val sql = if (version >= 2) {
                "SELECT id, title, url, lastActive, pinnedKey FROM tabs WHERE archivedAt IS NULL ORDER BY CASE WHEN pinnedKey IS NOT NULL AND pinnedKey != '' THEN 0 ELSE 1 END, lastActive DESC LIMIT 50"
            } else {
                "SELECT id, title, url, lastActive, NULL FROM tabs WHERE archivedAt IS NULL ORDER BY lastActive DESC LIMIT 50"
            }
            query.query(sql, emptyList()).mapNotNull { row ->
                val id = row[0] as? String ?: return@mapNotNull null
                val title = row[1] as? String ?: ""
                val url = row[2] as? String ?: return@mapNotNull null
                val lastActive = (row[3] as? Number)?.toLong() ?: 0L
                val isPinned = (row[4] as? String)?.isNotEmpty() == true
                IndexedTab(id = id, title = title, url = url, isPrivate = false, isPinned = isPinned, lastActive = lastActive)
            }
        } ?: emptyList()
    }.getOrNull()
}
