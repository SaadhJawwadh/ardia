package com.ardia.browser

import android.webkit.WebView
import java.util.Locale
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PageZoomTest {
    private val savedLocale = Locale.getDefault()

    @After
    fun restoreLocale() {
        Locale.setDefault(savedLocale)
    }

    @Test
    fun clampBoundsAndHandlesNonFiniteInputsSafely() {
        assertEquals(0.5, PageZoomCss.clamp(0.1), 0.0)
        assertEquals(3.0, PageZoomCss.clamp(9.0), 0.0)
        assertEquals(1.25, PageZoomCss.clamp(1.25), 0.0)
        assertEquals(1.0, PageZoomCss.clamp(Double.NaN), 0.0)
        assertEquals(1.0, PageZoomCss.clamp(Double.POSITIVE_INFINITY), 0.0)
        assertEquals(1.0, PageZoomCss.clamp(Double.NEGATIVE_INFINITY), 0.0)
    }

    @Test
    fun formatFactorAlwaysUsesUsLocaleDecimalPoint() {
        Locale.setDefault(Locale.FRANCE)
        assertEquals("1.15", PageZoomCss.formatFactor(1.15))
        assertEquals("0.85", PageZoomCss.formatFactor(0.85))
        assertEquals("0.5", PageZoomCss.formatFactor(0.1))
        assertEquals("3", PageZoomCss.formatFactor(9.0))
        assertEquals("1", PageZoomCss.formatFactor(1.0))
        assertEquals("1", PageZoomCss.formatFactor(Double.NaN))
    }

    @Test
    fun applyScriptSetsZoomOrRemovesPropertyAtBaselineWithoutInjection() {
        val zoomed = PageZoomCss.applyScript(1.5)
        assertTrue(zoomed.contains("window !== window.top"))
        assertTrue(zoomed.contains("root.style.setProperty(\"zoom\", \"1.5\")"))
        assertFalse(zoomed.contains("removeProperty"))

        val reset = PageZoomCss.applyScript(1.0)
        assertTrue(reset.contains("root.style.removeProperty(\"zoom\")"))
        assertFalse(reset.contains("setProperty"))

        val clamped = PageZoomCss.applyScript(42.0)
        assertTrue(clamped.contains("root.style.setProperty(\"zoom\", \"3\")"))
    }

    @Test
    fun sessionAppliesCssZoomAndKeepsWebViewTextZoomAtHundred() {
        val web = WebView(RuntimeEnvironment.getApplication())
        web.settings.textZoom = 140
        val shadow = shadowOf(web)
        val session = PageZoomSession(supportsDocumentStartScripts = false)

        session.applyInteractive(web, 1.5)
        assertEquals(100, web.settings.textZoom)
        assertEquals(PageZoomCss.applyScript(1.5), shadow.lastEvaluatedJavascript)

        session.onDocumentCommitOrFinished(web, 1.5)
        assertEquals(100, web.settings.textZoom)
        assertEquals(PageZoomCss.applyScript(1.5), shadow.lastEvaluatedJavascript)

        session.applyInteractive(web, 1.0)
        assertEquals(100, web.settings.textZoom)
        assertEquals(PageZoomCss.applyScript(1.0), shadow.lastEvaluatedJavascript)

        session.applyInteractive(web, 1.75)
        session.onDocumentCommitOrFinished(web, 1.0)
        assertEquals(100, web.settings.textZoom)
        assertEquals(PageZoomCss.applyScript(1.0), shadow.lastEvaluatedJavascript)
    }
}
