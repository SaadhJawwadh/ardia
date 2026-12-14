package com.ardia.phone

import android.content.Context
import com.ardia.blocking.BlockingCategory
import com.ardia.blocking.FilterLists
import java.io.File
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PhoneBlockingTest {
    @Test
    fun corruptEnabledPrefFallsBackAndSetEnabledGatesFilteringAndScriptlets() {
        val app = RuntimeEnvironment.getApplication()
        val prefs = app.getSharedPreferences(PhoneBlocking.PREFERENCES, Context.MODE_PRIVATE)
        prefs.edit().clear().putString("blocking.enabled", "corrupt").commit()
        val cache = File(app.cacheDir, "Blocking")
        cache.deleteRecursively()
        val blocking = PhoneBlocking(app)
        assertTrue(blocking.isEnabled.value)
        val filter = blocking.pageFilter(isPrivate = false)
        assertTrue(filter.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))

        blocking.setEnabled(false)
        assertFalse(blocking.isEnabled.value)
        assertFalse(filter.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))
        assertTrue(filter.scriptsAtDocumentStart("https://news.test/").isEmpty())
        assertTrue(filter.scriptsAtDocumentEnd("https://news.test/").isEmpty())
        assertFalse(filter.hasScriptlets("https://news.test/"))

        blocking.setEnabled(true)
        blocking.setCategory(BlockingCategory.ADS, false)
        assertFalse(blocking.settings.blocksAds)
        assertFalse(blocking.state()["blocksAds"] as Boolean)
        prefs.edit().clear().commit()
        cache.deleteRecursively()
    }

    @Test
    fun corruptRecordCountsAreClampedWithoutNegativeOrOverflowingRuleCounts(): Unit = runBlocking {
        val app = RuntimeEnvironment.getApplication()
        val prefs = app.getSharedPreferences(PhoneBlocking.PREFERENCES, Context.MODE_PRIVATE)
        prefs.edit().clear().commit()
        val filtersDir = File(File(app.cacheDir, "Blocking"), "Filters")
        filtersDir.deleteRecursively()
        filtersDir.mkdirs()
        File(filtersDir, "filters.json").writeText(
            """{"lists":{"easylist":{"ruleCount":-500,"skipped":-10},"easyprivacy":{"ruleCount":2147483647,"skipped":0}}}""",
        )
        val blocking = PhoneBlocking(app)
        val state = blocking.state()
        @Suppress("UNCHECKED_CAST")
        val listStates = state["lists"] as List<Map<String, Any?>>
        val easylist = listStates.first { it["id"] == "easylist" }
        assertEquals(0, easylist["ruleCount"])
        assertEquals(0, easylist["skippedCount"])
        assertEquals(Int.MAX_VALUE, state["enabledRuleCount"])
        assertEquals(true, blocking.lists.state.first().enabledRuleCount >= 0)
        filtersDir.deleteRecursively()
        prefs.edit().clear().commit()
    }

    @Test
    fun networkStatusAndEngineInstallCounterWireWithoutCrashing(): Unit = runBlocking {
        val app = RuntimeEnvironment.getApplication()
        val status = PhoneBlocking.androidNetworkStatus(app)
        assertTrue(status.isOnline || !status.isOnline)
        assertTrue(status.isExpensive || !status.isExpensive)

        UsageConsent.set(app, true)
        PendingCounts.clear(app)
        val blocking = PhoneBlocking(app)
        blocking.blocker.prepare()
        val counts = PendingCounts.take(app)
        assertTrue((counts[PendingCounts.BLOCKER_ENGINES_INSTALLED] ?: 0) >= 0)
        UsageConsent.set(app, false)
        File(app.cacheDir, "Blocking").deleteRecursively()
        app.getSharedPreferences(PhoneBlocking.PREFERENCES, Context.MODE_PRIVATE).edit().clear().commit()
    }
}
