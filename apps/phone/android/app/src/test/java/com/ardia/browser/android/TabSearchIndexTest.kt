package com.ardia.browser.android

import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.database.sqlite.SQLiteDatabase
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.test.core.app.ApplicationProvider
import com.ardia.browser.android.system.IndexedTab
import com.ardia.browser.android.system.TabSearchIndex
import com.ardia.phone.BrowserQuery
import com.ardia.phone.BrowserRows
import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class TabSearchIndexTest {
    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        ShortcutManagerCompat.removeAllDynamicShortcuts(context)
        File(File(context.filesDir, "SQLite"), "browser.db").delete()
    }

    @Test
    fun excludesIncognitoTabsAndNonWebUrlsAndStripsSensitiveFragments() {
        TabSearchIndex.update(
            context,
            tabs = listOf(
                IndexedTab("pub-1", "Public Docs", "https://alice:secret@example.com/docs?q=1#token", isPrivate = false, isPinned = false, lastActive = 100L),
                IndexedTab("priv-1", "Secret Page", "https://secret.example/private", isPrivate = true, isPinned = true, lastActive = 999L),
                IndexedTab("local-1", "Internal", "ardia://settings", isPrivate = false, isPinned = false, lastActive = 500L),
                IndexedTab("js-1", "Bad", "javascript:alert(1)", isPrivate = false, isPinned = false, lastActive = 500L),
            ),
            maxShortcutsOverride = 12,
        )

        val dynamic = ShortcutManagerCompat.getDynamicShortcuts(context).sortedBy { it.rank }
        assertEquals(listOf(TabSearchIndex.shortcutId("pub-1")), dynamic.map { it.id })
        assertFalse(dynamic.any { it.id == TabSearchIndex.shortcutId("priv-1") })
        val shortcut = dynamic.single()
        assertEquals("Public Docs", shortcut.shortLabel.toString())
        assertEquals(Intent.ACTION_VIEW, shortcut.intent.action)
        assertEquals("ardia://tab/pub-1", shortcut.intent.dataString)
        assertEquals(BrowserActivity::class.java.name, shortcut.intent.component?.className)
        assertEquals("https://example.com/docs?q=1", TabSearchIndex.sanitizeUrl("https://alice:secret@example.com/docs?q=1#token"))
        assertNull(TabSearchIndex.sanitizeUrl("file:///etc/passwd"))
        assertNull(TabSearchIndex.sanitizeUrl("ardia://search"))
    }

    @Test
    fun prunesClosedOrNewlyPrivateTabsAndPreservesStaticManifestShortcuts() {
        val manifestBefore = ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_MANIFEST).map { it.id }

        TabSearchIndex.update(
            context,
            tabs = listOf(
                IndexedTab("t1", "One", "https://one.example/", isPrivate = false, lastActive = 10L),
                IndexedTab("t2", "Two", "https://two.example/", isPrivate = false, lastActive = 20L),
            ),
            maxShortcutsOverride = 12,
        )
        assertEquals(
            listOf(TabSearchIndex.shortcutId("t2"), TabSearchIndex.shortcutId("t1")),
            ShortcutManagerCompat.getDynamicShortcuts(context).sortedBy { it.rank }.map { it.id },
        )

        TabSearchIndex.update(
            context,
            tabs = listOf(
                IndexedTab("t1", "One", "https://one.example/", isPrivate = true, lastActive = 10L),
            ),
            maxShortcutsOverride = 12,
        )
        assertEquals(emptyList<String>(), ShortcutManagerCompat.getDynamicShortcuts(context).map { it.id })

        val manifestAfter = ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_MANIFEST).map { it.id }
        assertEquals(manifestBefore, manifestAfter)
    }

    @Test
    fun respectsMaxShortcutCapAndPrioritizesPinnedTabs() {
        val manifestCount = ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_MANIFEST).size
        TabSearchIndex.update(
            context,
            tabs = listOf(
                IndexedTab("recent", "Recent", "https://recent.example/", isPinned = false, lastActive = 900L),
                IndexedTab("pinned", "Pinned", "https://pinned.example/", isPinned = true, lastActive = 100L),
                IndexedTab("older", "Older", "https://older.example/", isPinned = false, lastActive = 50L),
            ),
            maxShortcutsOverride = manifestCount + 2,
        )
        val ids = ShortcutManagerCompat.getDynamicShortcuts(context).sortedBy { it.rank }.map { it.id }
        assertEquals(listOf(TabSearchIndex.shortcutId("pinned"), TabSearchIndex.shortcutId("recent")), ids)
    }

    @Test
    fun refreshReadsOnlyOpenTabsFromBrowserDatabase() {
        val sqliteDir = File(context.filesDir, "SQLite").apply { mkdirs() }
        val dbFile = File(sqliteDir, "browser.db")
        SQLiteDatabase.openOrCreateDatabase(dbFile, null).use { db ->
            db.execSQL(
                "CREATE TABLE tabs (id TEXT PRIMARY KEY NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL, created INTEGER NOT NULL, lastActive INTEGER NOT NULL, archivedAt INTEGER, position REAL NOT NULL, profileSyncId TEXT, faviconUrl TEXT, themeColorHex TEXT, snapshotFileName TEXT, origin TEXT NOT NULL, receivedKey TEXT, receivedFromDevice TEXT, pinnedKey TEXT)",
            )
            db.execSQL("PRAGMA user_version = 2")
            db.execSQL("INSERT INTO tabs VALUES ('open-1', 'https://open.example/', 'Open Tab', 1, 200, NULL, 0, NULL, NULL, NULL, NULL, 'typed', NULL, NULL, NULL)")
            db.execSQL("INSERT INTO tabs VALUES ('pin-1', 'https://pin.example/', 'Pinned Tab', 1, 100, NULL, 1024, NULL, NULL, NULL, NULL, 'typed', NULL, NULL, 'p-1')")
            db.execSQL("INSERT INTO tabs VALUES ('arch-1', 'https://archived.example/', 'Archived Tab', 1, 900, 950, 2048, NULL, NULL, NULL, NULL, 'typed', NULL, NULL, NULL)")
        }

        val manifestCount = ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_MANIFEST).size
        val hostRows = object : BrowserRows {
            override fun <T> open(block: (BrowserQuery) -> T): T? {
                if (!dbFile.isFile) return null
                return SQLiteDatabase.openDatabase(dbFile.path, null, SQLiteDatabase.OPEN_READONLY).use { db ->
                    block(
                        BrowserQuery { sql, args ->
                            db.rawQuery(sql, args.toTypedArray()).use { cursor ->
                                val out = ArrayList<List<Any?>>()
                                while (cursor.moveToNext()) {
                                    out.add((0 until cursor.columnCount).map { col ->
                                        when (cursor.getType(col)) {
                                            Cursor.FIELD_TYPE_NULL -> null
                                            Cursor.FIELD_TYPE_INTEGER -> cursor.getLong(col)
                                            Cursor.FIELD_TYPE_FLOAT -> cursor.getDouble(col)
                                            Cursor.FIELD_TYPE_STRING -> cursor.getString(col)
                                            Cursor.FIELD_TYPE_BLOB -> cursor.getBlob(col)
                                            else -> null
                                        }
                                    })
                                }
                                out
                            }
                        },
                    )
                }
            }
        }
        TabSearchIndex.refresh(context, hostRows, maxShortcutsOverride = manifestCount + 5)
        val published = ShortcutManagerCompat.getDynamicShortcuts(context).sortedBy { it.rank }.map { it.id }
        assertEquals(listOf(TabSearchIndex.shortcutId("pin-1"), TabSearchIndex.shortcutId("open-1")), published)
        assertFalse(TabSearchIndex.shortcutId("arch-1") in published)
    }
}
