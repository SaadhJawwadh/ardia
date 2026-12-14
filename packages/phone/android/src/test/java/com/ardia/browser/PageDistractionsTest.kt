package com.ardia.browser

import android.content.Context
import android.webkit.WebView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PageDistractionsTest {
    private class MemoryStorage : PageDistractionStore.Storage {
        var value: String? = null
        var writes = 0

        override fun read(): String? = value

        override fun write(text: String?) {
            writes++
            value = text
        }
    }

    @Test
    fun sanitizeSelectorRejectsDangerousAndOverlyBroadInputs() {
        val rejected = listOf(
            null,
            "",
            "   ",
            "a".repeat(257),
            ".ad { display: block; }",
            ".ad; body { display: none }",
            "@import url(evil.css)",
            "div /* comment */",
            "div */",
            "div;span",
            "a[href^=\"javascript:alert(1)\"]",
            "a[href^=\"JaVaScRiPt:void(0)\"]",
            "div[style*=\"expression(alert(1))\"]",
            "div[style*=\"url(https://x)\"]",
            "</style><script>alert(1)</script>",
            ".ad\nbody",
            ".ad\r\n",
            ".ad\t.x",
            ".ad\u0000",
            ".ad\\",
            ".ad\\{",
            ".ad[attr=\"unclosed]",
            ".ad(unclosed",
            "html",
            "HTML",
            "body",
            "Body.logged-out",
            "head",
            "*",
            ":root",
            ":host",
            "html > body",
            "html body",
            "body > *",
            "html > *",
            ".ad, body",
            ".ad, *",
            "div, ",
            ", .ad",
            ":not(span)",
        )
        for (input in rejected) {
            assertNull("Expected rejection for: $input", PageDistractions.sanitizeSelector(input))
        }
    }

    @Test
    fun sanitizeSelectorAcceptsLegitimateSpecificSelectors() {
        val accepted = listOf(
            "#cookie-banner",
            ".promo-card",
            "div.feed > aside:nth-of-type(2)",
            "body > div.overlay",
            "[data-testid=\"ad-slot\"]",
            ".sm\\:hidden",
            "#\\:r0\\:",
            ".banner, .sticky-footer",
            "section:not(.main) > div.ad",
        )
        for (input in accepted) {
            assertEquals(input, PageDistractions.sanitizeSelector(input))
        }
    }

    @Test
    fun hostKeyExtractsNormalizedWebHostsAndRejectsNonWebUrls() {
        assertEquals("example.com", PageDistractions.hostKey("https://www.Example.COM/article?a=1"))
        assertEquals("sub.example.com", PageDistractions.hostKey("http://sub.example.com:8080/x"))
        assertNull(PageDistractions.hostKey("about:blank"))
        assertNull(PageDistractions.hostKey("file:///etc/passwd"))
        assertNull(PageDistractions.hostKey("data:text/html,<p>hi</p>"))
        assertNull(PageDistractions.hostKey("javascript:alert(1)"))
    }

    @Test
    fun storePersistsPerHostAndSkipsDiskForPrivateMode() {
        val prefs = RuntimeEnvironment.getApplication().getSharedPreferences("distractions-test", Context.MODE_PRIVATE).apply { edit().clear().commit() }
        val store = PageDistractionStore(PageDistractionStore.Preferences(prefs))

        assertEquals(2, store.add("https://www.news.example/story", listOf("#paywall", ".sticky-ad", "body", "#paywall"), isPrivate = false))
        assertEquals(2, store.count("https://news.example/other", isPrivate = false))
        assertEquals(listOf("#paywall", ".sticky-ad"), store.selectors("news.example", isPrivate = false))

        val reloaded = PageDistractionStore(PageDistractionStore.Preferences(prefs))
        assertEquals(listOf("#paywall", ".sticky-ad"), reloaded.selectors("https://news.example/", isPrivate = false))

        assertEquals(0, reloaded.count("https://news.example/", isPrivate = true))
        assertEquals(1, reloaded.add("https://news.example/", listOf("#private-only"), isPrivate = true))
        assertEquals(1, reloaded.count("https://news.example/", isPrivate = true))
        assertEquals(listOf("#paywall", ".sticky-ad"), reloaded.selectors("https://news.example/", isPrivate = false))

        reloaded.endPrivateBrowsing()
        assertEquals(0, reloaded.count("https://news.example/", isPrivate = true))

        assertEquals(2, reloaded.clear("https://news.example/", isPrivate = false))
        assertEquals(0, reloaded.count("news.example", isPrivate = false))
    }

    @Test
    fun privateOperationsNeverCallStorageWrite() {
        val storage = MemoryStorage()
        val store = PageDistractionStore(storage)
        assertEquals(1, store.add("https://secret.example/", listOf(".popup"), isPrivate = true))
        assertEquals(1, store.clear("https://secret.example/", isPrivate = true))
        assertEquals(0, storage.writes)
    }

    @Test
    fun buildCssAndApplyScriptEscapeSafely() {
        val css = PageDistractions.buildCss(listOf("#ad", "body", ".banner"))
        assertEquals("#ad{display:none!important}\n.banner{display:none!important}", css)
        val escaped = PageDistractions.jsString("div[data-x=\"a<b\"]</style>")
        assertTrue(escaped.contains("\\x3c"))
        assertFalse(escaped.contains("<"))
        val script = PageDistractions.applyCssScript(listOf("div[data-x=\"a<b\"]", ".banner"))
        assertTrue(script.contains(".banner{display:none!important}"))
        assertFalse(script.contains("data-x"))
    }

    @Test
    fun controllerRequiresMatchingSessionTokenMainFrameAndOrigin() {
        val app = RuntimeEnvironment.getApplication()
        val store = PageDistractionStore(MemoryStorage())
        val controller = PageDistractionsController(app, isPrivate = false, supportsDocumentStartScripts = false, store = store)
        val web = WebView(app)
        val shadow = shadowOf(web)
        val url = "https://news.example/article"

        assertTrue(controller.startPicker(web, url))
        val launchedJs = shadow.lastEvaluatedJavascript
        assertNotNull(launchedJs)
        val tokenMatch = Regex("\"([0-9a-f-]{36})\"").find(launchedJs)
        assertNotNull(tokenMatch)
        val token = tokenMatch!!.groupValues[1]

        var changedTo = -1
        assertTrue(controller.heard("""{"type":"ardiaHideItems:commit","token":"$token","selectors":[".sub-ad"]}""", "https://evil.example", isMainFrame = false, web = web, currentUrl = url) { changedTo = it })
        assertEquals(0, store.count(url, isPrivate = false))

        assertTrue(controller.heard("""{"type":"ardiaHideItems:commit","token":"wrong-token","selectors":[".evil"]}""", "https://news.example", isMainFrame = true, web = web, currentUrl = url) { changedTo = it })
        assertEquals(0, store.count(url, isPrivate = false))

        assertTrue(controller.heard("""{"type":"ardiaHideItems:commit","token":"$token","selectors":[".banner","body"]}""", "https://www.news.example", isMainFrame = true, web = web, currentUrl = url) { changedTo = it })
        assertEquals(1, changedTo)
        assertEquals(listOf(".banner"), store.selectors(url, isPrivate = false))

        assertTrue(controller.heard("""{"type":"ardiaHideItems:commit","token":"$token","selectors":[".replay"]}""", "https://news.example", isMainFrame = true, web = web, currentUrl = url) { changedTo = it })
        assertEquals(1, store.count(url, isPrivate = false))

        assertTrue(controller.clear(web, url) { changedTo = it })
        assertEquals(0, changedTo)
        assertEquals(0, store.count(url, isPrivate = false))
    }
}
