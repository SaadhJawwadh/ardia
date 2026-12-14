package com.ardia.browser

import android.content.Context
import android.content.pm.PackageInfo
import android.os.Build
import android.webkit.WebSettings
import android.webkit.WebView
import androidx.core.content.pm.PackageInfoCompat
import androidx.webkit.WebSettingsCompat
import java.lang.ref.WeakReference
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PagePasskeysUnitTest {
    private lateinit var context: Context
    private val modes = LinkedHashMap<WebSettings, Int>()
    private var supportedFlag = true
    private var failSetSupport = false
    private var webViewPkg: PackageInfo? = null

    private fun makePackageInfo(name: String, versionName: String?, versionCode: Long): PackageInfo =
        PackageInfo().apply {
            packageName = name
            this.versionName = versionName
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                longVersionCode = versionCode
            } else {
                @Suppress("DEPRECATION")
                this.versionCode = versionCode.toInt()
            }
        }

    @Before
    fun setUp() {
        context = RuntimeEnvironment.getApplication()
        PagePasskeys.resetForTests(context)
        modes.clear()
        supportedFlag = true
        failSetSupport = false
        webViewPkg = makePackageInfo("com.google.android.webview", "133.0.6943.49", 694304933L)
        PagePasskeys.bridge = object : PagePasskeys.Bridge {
            override fun isSupported(): Boolean = supportedFlag

            override fun setSupport(settings: WebSettings, mode: Int) {
                if (failSetSupport) throw UnsupportedOperationException("blocked")
                modes[settings] = mode
            }

            override fun getSupport(settings: WebSettings): Int =
                modes[settings] ?: WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_NONE

            override fun currentWebViewPackage(context: Context): PackageInfo? = webViewPkg
        }
    }

    @After
    fun tearDown() {
        PagePasskeys.resetForTests(context)
    }

    @Test
    fun passkeysEnabledDefaultsToTrueAndPersistsAcrossChanges() {
        assertTrue(PagePasskeys.isEnabled(context))
        assertTrue(PagePasskeys.setEnabled(context, false))
        assertFalse(PagePasskeys.isEnabled(context))
        assertFalse(PagePasskeys.setEnabled(context, false))
        assertTrue(PagePasskeys.setEnabled(context, true))
        assertTrue(PagePasskeys.isEnabled(context))
    }

    @Test
    fun setEnabledUpdatesAllLiveWebViewsImmediatelyAndRespectsSupport() {
        val first = WebView(context)
        val second = WebView(context)
        assertTrue(PagePasskeys.registerWebView(context, first))
        assertTrue(PagePasskeys.registerWebView(context, second))
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[first.settings])
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[second.settings])
        assertEquals(true, PagePasskeys.entitled(context))

        PagePasskeys.setEnabled(context, false)
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_NONE, modes[first.settings])
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_NONE, modes[second.settings])
        assertEquals(false, PagePasskeys.entitled(context))

        PagePasskeys.setEnabled(context, true)
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[first.settings])
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[second.settings])
        assertEquals(true, PagePasskeys.entitled(context))

        PagePasskeys.unregisterWebView(second)
        PagePasskeys.setEnabled(context, false)
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_NONE, modes[first.settings])
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[second.settings])

        first.destroy()
        second.destroy()
    }

    @Test
    fun allowForAnySiteLeavesUnsupportedWebViewsOff() {
        val webView = WebView(context)
        assertFalse(PagePasskeys.allowForAnySite(webView.settings, supported = false))
        assertNull(modes[webView.settings])

        assertTrue(PagePasskeys.allowForAnySite(webView.settings, supported = true))
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[webView.settings])

        failSetSupport = true
        assertFalse(PagePasskeys.allowForAnySite(webView.settings, supported = true))
        webView.destroy()
    }

    @Test
    fun webViewProviderFormatsStorageKeyAndDisplayLabel() {
        assertEquals("com.google.android.webview/694304933", PagePasskeys.webViewProvider(context))
        assertEquals("com.google.android.webview (133.0.6943.49)", PagePasskeys.webViewProviderDisplay(context))

        webViewPkg = makePackageInfo("com.android.chrome", "   ", 10L)
        assertEquals("com.android.chrome/10", PagePasskeys.webViewProvider(context))
        assertEquals("com.android.chrome", PagePasskeys.webViewProviderDisplay(context))

        webViewPkg = null
        assertNull(PagePasskeys.webViewProvider(context))
        assertNull(PagePasskeys.webViewProviderDisplay(context))
        assertNull(PagePasskeys.entitled(context))
    }

    @Test
    fun entitledTracksProviderChangesAndRestoresWhenReEnabledWithoutLiveViews() {
        assertNull(PagePasskeys.entitled(context))
        val webView = WebView(context)
        assertTrue(PagePasskeys.registerWebView(context, webView))
        assertEquals(true, PagePasskeys.entitled(context))
        PagePasskeys.unregisterWebView(webView)
        webView.destroy()

        PagePasskeys.setEnabled(context, false)
        assertEquals(false, PagePasskeys.entitled(context))

        PagePasskeys.setEnabled(context, true)
        assertEquals(true, PagePasskeys.entitled(context))

        val code = PackageInfoCompat.getLongVersionCode(webViewPkg!!)
        webViewPkg = makePackageInfo("com.google.android.webview", "134.0.0.0", code + 1)
        assertNull(PagePasskeys.entitled(context))
    }

    @Test
    fun unsupportedDeviceDoesNotGainEntitlementOnToggle() {
        supportedFlag = false
        val webView = WebView(context)
        assertFalse(PagePasskeys.registerWebView(context, webView))
        assertEquals(false, PagePasskeys.entitled(context))

        PagePasskeys.unregisterWebView(webView)
        webView.destroy()
        PagePasskeys.setEnabled(context, false)
        PagePasskeys.setEnabled(context, true)
        assertEquals(false, PagePasskeys.entitled(context))
    }

    @Test
    fun changeListenersFireOnlyWhenToggleValueChangesAndStopAfterClose() {
        var notifications = 0
        val subscription = PagePasskeys.addChangeListener { notifications += 1 }
        PagePasskeys.setEnabled(context, true)
        assertEquals(0, notifications)

        PagePasskeys.setEnabled(context, false)
        assertEquals(1, notifications)

        PagePasskeys.setEnabled(context, false)
        assertEquals(1, notifications)

        PagePasskeys.setEnabled(context, true)
        assertEquals(2, notifications)

        subscription.close()
        PagePasskeys.setEnabled(context, false)
        assertEquals(2, notifications)
    }

    @Test
    fun developmentWebViewEngineAppliesAndRefreshesPasskeysAcrossLiveWebViews() {
        val engine = DevelopmentWebViewEngine(context)
        engine.multiProfileSupported = false
        val first = engine.createWebView(isPrivate = false)
        val second = engine.createWebView(isPrivate = false)
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[first.settings])
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[second.settings])
        assertEquals(true, PagePasskeys.entitled(context))

        val ref = WeakReference(first)
        assertTrue(ref.get() != null)
        engine.beforeDestroyWebView(first)
        first.destroy()

        PagePasskeys.setEnabled(context, false)
        var noted = PagePasskeys.refreshEngineWebViews(context, listOf(second), supported = true, noted = true)
        assertEquals(false, noted)
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_NONE, modes[second.settings])
        assertEquals(false, PagePasskeys.entitled(context))

        PagePasskeys.setEnabled(context, true)
        noted = PagePasskeys.refreshEngineWebViews(context, listOf(second), supported = true, noted = noted)
        assertEquals(true, noted)
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER, modes[second.settings])
        assertEquals(true, PagePasskeys.entitled(context))

        noted = PagePasskeys.refreshEngineWebViews(context, listOf(second), supported = false, noted = noted)
        assertEquals(false, noted)
        assertEquals(WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_NONE, modes[second.settings])
        assertEquals(false, PagePasskeys.entitled(context))

        engine.passkeysSupported = false
        engine.refreshPasskeys()
        assertEquals(false, PagePasskeys.entitled(context))

        engine.beforeDestroyWebView(second)
        second.destroy()
    }
}
