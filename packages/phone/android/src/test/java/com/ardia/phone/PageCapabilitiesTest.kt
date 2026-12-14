package com.ardia.phone

import android.content.Context
import android.content.ContextWrapper
import com.ardia.browser.PageEngine
import com.ardia.browser.PageFilter
import com.ardia.browser.PageSetup
import com.ardia.browser.PageZoom
import com.ardia.browser.PopupRequest
import com.ardia.browser.WebsiteDataKind
import java.io.File
import java.nio.file.Files
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PageCapabilitiesTest {
    private val root = Files.createTempDirectory("capabilities").toFile().apply { deleteOnExit() }

    private val app: Context = object : ContextWrapper(null) {
        override fun getApplicationContext(): Context = this

        override fun getDataDir(): File = root

        override fun getFilesDir(): File = File(root, "files").apply { mkdirs() }

        override fun getNoBackupFilesDir(): File = File(root, "no_backup").apply { mkdirs() }
    }

    @After
    fun forget() = UpgradeGate.forgetForTests()

    @Test
    fun whileTheImportIsPendingTheCapabilitiesSayNotReadyInsteadOfThrowingAndMakeNoEngine() {
        File(root, "databases").mkdirs()
        File(root, "databases/browser.db").writeText("compose")
        UpgradeGate.forgetForTests()
        val payload = PageCapabilities.payload(app)
        assertEquals(false, payload["ready"])
        assertEquals(false, payload["supportsPrivatePages"])
        assertEquals(false, payload["pageZoomScalesTextOnly"])
        assertEquals(PageZoom.levels, payload["pageZoomLevels"])
        assertEquals(false, PhonePages.hasEngine())
    }

    @Test
    fun capabilitiesReportWholePageZoomWithEnginePresent() {
        val engine = object : PageEngine {
            override val name = "Fake"
            override val isDevelopmentOnly = false
            override val separatesPrivatePages = true
            override val livePageIds = emptyList<String>()
            override var filter: PageFilter? = null
            override var privateFilter: PageFilter? = null
            override var isInspectable = false
            override var onPrivateBrowsingEnded: (() -> Unit)? = null
            override fun open(id: String, setup: PageSetup) = throw UnsupportedOperationException()
            override fun openPopup(id: String, popup: PopupRequest) = throw UnsupportedOperationException()
            override fun existing(id: String) = null
            override fun close(id: String) = Unit
            override fun discardBackgroundPages() = Unit
            override fun refreshSitePreferences() = Unit
            override fun attach(activity: Context) = Unit
            override fun detach(activity: Context) = Unit
            override fun warmUp() = Unit
            override suspend fun clearWebsiteData(kinds: Set<WebsiteDataKind>) = Unit
        }
        val payload = PageCapabilities.of(engine)
        assertEquals(true, payload["ready"])
        assertEquals(false, payload["pageZoomScalesTextOnly"])
        assertEquals(PageZoom.levels, payload["pageZoomLevels"])
    }
}
