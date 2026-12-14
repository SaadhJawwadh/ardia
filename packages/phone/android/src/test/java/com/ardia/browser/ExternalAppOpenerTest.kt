package com.ardia.browser

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.ResolveInfo
import android.net.Uri
import android.os.Build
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
class ExternalAppOpenerTest {
    private fun app(): Application = RuntimeEnvironment.getApplication()

    private fun registerHandler(packageName: String, className: String, scheme: String, host: String? = null) {
        val shadowPm = shadowOf(app().packageManager)
        val component = ComponentName(packageName, className)
        shadowPm.addActivityIfNotPresent(component)
        val filter = IntentFilter(Intent.ACTION_VIEW).apply {
            addCategory(Intent.CATEGORY_DEFAULT)
            addCategory(Intent.CATEGORY_BROWSABLE)
            addDataScheme(scheme)
            if (host != null) addDataAuthority(host, null)
        }
        val info = ResolveInfo().apply {
            activityInfo = ActivityInfo().apply {
                this.packageName = packageName
                this.name = className
                this.exported = true
            }
        }
        shadowPm.addIntentFilterForActivity(component, filter)
        shadowPm.addResolveInfoForIntent(Intent(Intent.ACTION_VIEW, Uri.parse("$scheme://${host ?: "ardia-check.example"}/")), info)
    }

    @Test
    fun validatesOnlySafeHttpAndHttpsUris() {
        assertNull(ExternalAppOpener.validatedWebUri(null))
        assertNull(ExternalAppOpener.validatedWebUri(""))
        assertNull(ExternalAppOpener.validatedWebUri("about:blank"))
        assertNull(ExternalAppOpener.validatedWebUri("javascript:alert(1)"))
        assertNull(ExternalAppOpener.validatedWebUri("intent://open#Intent;end"))
        assertNull(ExternalAppOpener.validatedWebUri("file:///etc/hosts"))
        assertNull(ExternalAppOpener.validatedWebUri("https://"))
        assertNull(ExternalAppOpener.validatedWebUri("https://example.com/\n"))
        assertNull(ExternalAppOpener.validatedWebUri("https://example.com/" + "a".repeat(4096)))
        assertEquals("https://www.youtube.com/watch?v=1", ExternalAppOpener.validatedWebUri("HTTPS://www.youtube.com/watch?v=1").toString())
        assertEquals("http://example.com/a", ExternalAppOpener.validatedWebUri("http://example.com/a").toString())
    }

    @Test
    fun filtersOutSelfGenericBrowsersAndSystemResolverAndFindsDedicatedNativeApp() {
        val app = app()
        val url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        val shadowPm = shadowOf(app.packageManager)

        val selfComp = ComponentName(app.packageName, "com.ardia.browser.BrowserActivity")
        val browserComp = ComponentName("com.android.chrome", "com.google.android.apps.chrome.Main")
        val resolverComp = ComponentName("android", "com.android.internal.app.ResolverActivity")
        val youtubeComp = ComponentName("com.google.android.youtube", "com.google.android.youtube.WatchActivity")

        for ((comp, host) in listOf(selfComp to null, browserComp to null, resolverComp to null, youtubeComp to "www.youtube.com")) {
            shadowPm.addActivityIfNotPresent(comp)
            val filter = IntentFilter(Intent.ACTION_VIEW).apply {
                addCategory(Intent.CATEGORY_DEFAULT)
                addCategory(Intent.CATEGORY_BROWSABLE)
                addDataScheme("https")
                if (host != null) addDataAuthority(host, null)
            }
            shadowPm.addIntentFilterForActivity(comp, filter)
        }

        val handlers = ExternalAppOpener.dedicatedHandlers(app, url)
        assertEquals(listOf("com.google.android.youtube"), handlers.map { it.activityInfo.packageName })
        assertTrue(ExternalAppOpener.canOpenInApp(app, url))
        assertFalse(ExternalAppOpener.canOpenInApp(app, "https://other-site.example/page"))
    }

    @Test
    fun launchIntentIncludesNewTaskAndRequireNonBrowserOnApi30Plus() {
        val app = app()
        val url = "https://open.spotify.com/track/123"
        val shadowPm = shadowOf(app.packageManager)
        val spotify = ComponentName("com.spotify.music", "com.spotify.music.MainActivity")
        shadowPm.addActivityIfNotPresent(spotify)
        shadowPm.addIntentFilterForActivity(
            spotify,
            IntentFilter(Intent.ACTION_VIEW).apply {
                addCategory(Intent.CATEGORY_DEFAULT)
                addCategory(Intent.CATEGORY_BROWSABLE)
                addDataScheme("https")
                addDataAuthority("open.spotify.com", null)
            },
        )

        val api30Intent = ExternalAppOpener.buildLaunchIntent(app, url, sdkInt = Build.VERSION_CODES.R)
        assertNotNull(api30Intent)
        assertTrue((api30Intent!!.flags and Intent.FLAG_ACTIVITY_NEW_TASK) != 0)
        assertTrue((api30Intent.flags and Intent.FLAG_ACTIVITY_REQUIRE_NON_BROWSER) != 0)
        assertNull(api30Intent.component)

        val api29Intent = ExternalAppOpener.buildLaunchIntent(app, url, sdkInt = Build.VERSION_CODES.Q)
        assertNotNull(api29Intent)
        assertTrue((api29Intent!!.flags and Intent.FLAG_ACTIVITY_NEW_TASK) != 0)
        assertEquals(spotify, api29Intent.component)
    }

    @Test
    fun openInAppLaunchesAndHandlesActivityNotFoundSafely() {
        val app = app()
        val url = "https://maps.example.com/place"
        val shadowPm = shadowOf(app.packageManager)
        val maps = ComponentName("com.example.maps", "com.example.maps.MapsActivity")
        shadowPm.addActivityIfNotPresent(maps)
        shadowPm.addIntentFilterForActivity(
            maps,
            IntentFilter(Intent.ACTION_VIEW).apply {
                addCategory(Intent.CATEGORY_DEFAULT)
                addCategory(Intent.CATEGORY_BROWSABLE)
                addDataScheme("https")
                addDataAuthority("maps.example.com", null)
            },
        )

        val launched = ArrayList<Intent>()
        val recordingContext: Context = object : ContextWrapper(app) {
            override fun startActivity(intent: Intent) {
                launched += intent
            }
        }
        assertTrue(ExternalAppOpener.openInApp(recordingContext, url))
        assertEquals(1, launched.size)
        assertEquals(Uri.parse(url), launched[0].data)
        assertTrue((launched[0].flags and Intent.FLAG_ACTIVITY_NEW_TASK) != 0)

        val failingContext: Context = object : ContextWrapper(app) {
            override fun startActivity(intent: Intent) {
                throw android.content.ActivityNotFoundException("none")
            }
        }
        assertFalse(ExternalAppOpener.openInApp(failingContext, url))
        assertFalse(ExternalAppOpener.openInApp(app, "https://no-app-here.example/"))
    }
}
