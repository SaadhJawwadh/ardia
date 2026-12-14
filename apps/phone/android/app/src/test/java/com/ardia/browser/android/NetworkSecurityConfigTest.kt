package com.ardia.browser.android

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.security.NetworkSecurityPolicy
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.xmlpull.v1.XmlPullParser

@RunWith(RobolectricTestRunner::class)
class NetworkSecurityConfigTest {
    private val context: Context = ApplicationProvider.getApplicationContext()

    @Test
    fun networkSecurityConfigTrustsSystemAndUserCAs() {
        val anchors = ArrayList<String>()
        var cleartextPermitted: String? = null
        var inBaseConfig = false
        var inTrustAnchors = false
        context.resources.getXml(R.xml.network_security_config).use { parser ->
            var event = parser.eventType
            while (event != XmlPullParser.END_DOCUMENT) {
                when (event) {
                    XmlPullParser.START_TAG -> when (parser.name) {
                        "base-config" -> {
                            inBaseConfig = true
                            cleartextPermitted = parser.getAttributeValue(null, "cleartextTrafficPermitted")
                        }
                        "trust-anchors" -> if (inBaseConfig) inTrustAnchors = true
                        "certificates" -> if (inTrustAnchors) {
                            parser.getAttributeValue(null, "src")?.let(anchors::add)
                        }
                    }
                    XmlPullParser.END_TAG -> when (parser.name) {
                        "trust-anchors" -> inTrustAnchors = false
                        "base-config" -> inBaseConfig = false
                    }
                }
                event = parser.next()
            }
        }
        assertEquals("true", cleartextPermitted)
        assertEquals(listOf("system", "user"), anchors)
        assertTrue(NetworkSecurityPolicy.getInstance().isCleartextTrafficPermitted)
    }

    @Test
    fun manifestWiresNetworkSecurityConfigAndLocalHtmlIntentFilters() {
        var configResId = 0
        context.assets.openXmlResourceParser("AndroidManifest.xml").use { parser ->
            var event = parser.eventType
            while (event != XmlPullParser.END_DOCUMENT) {
                if (event == XmlPullParser.START_TAG && parser.name == "application") {
                    configResId = parser.getAttributeResourceValue("http://schemas.android.com/apk/res/android", "networkSecurityConfig", 0)
                    break
                }
                event = parser.next()
            }
        }
        assertEquals(R.xml.network_security_config, configResId)

        val packageManager = context.packageManager
        val cases = listOf(
            "content://com.example.files/doc/1" to "text/html",
            "content://com.example.files/doc/2" to "application/xhtml+xml",
            "file:///storage/emulated/0/Download/page.html" to "text/html",
            "file:///storage/emulated/0/Download/page.xhtml" to "application/xhtml+xml",
        )
        for ((uri, mime) in cases) {
            val intent = Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse(uri), mime).setPackage(context.packageName)
            val resolved = packageManager.queryIntentActivities(intent, 0)
            assertTrue("expected BrowserActivity to resolve $uri ($mime)", resolved.any { it.activityInfo.name == BrowserActivity::class.java.name })
        }
    }
}
