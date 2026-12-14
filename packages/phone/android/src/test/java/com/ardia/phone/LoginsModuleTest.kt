package com.ardia.phone

import android.Manifest
import android.app.Activity
import android.app.Application
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageInfo
import android.content.pm.ResolveInfo
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.webkit.WebSettings
import androidx.webkit.WebSettingsCompat
import com.ardia.browser.PagePasskeys
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class LoginsModuleTest {
    private lateinit var app: Application
    private var supportedFlag = true
    private var webViewPkg: PackageInfo? = null

    private fun resolveTarget(pkg: String = "com.android.settings", cls: String = "com.android.settings.Settings"): ResolveInfo =
        ResolveInfo().apply {
            activityInfo = ActivityInfo().apply {
                packageName = pkg
                name = cls
            }
        }

    private fun registerResolution(intent: Intent) {
        Shadows.shadowOf(app.packageManager).addResolveInfoForIntent(intent, resolveTarget())
    }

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
        app = RuntimeEnvironment.getApplication()
        PagePasskeys.resetForTests(app)
        supportedFlag = true
        webViewPkg = makePackageInfo("com.google.android.webview", "133.0.6943.49", 694304933L)
        PagePasskeys.bridge = object : PagePasskeys.Bridge {
            override fun isSupported(): Boolean = supportedFlag

            override fun setSupport(settings: WebSettings, mode: Int) = Unit

            override fun getSupport(settings: WebSettings): Int = WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_NONE

            override fun currentWebViewPackage(context: Context): PackageInfo? = webViewPkg
        }
    }

    @After
    fun tearDown() {
        PagePasskeys.resetForTests(app)
    }

    @Test
    fun passkeysStateReportsReadinessDiagnosticsAcrossSdkPermissionAndProvider() {
        val initial = LoginsModule.passkeysState(app, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        assertEquals(true, initial["enabled"])
        assertEquals(true, initial["supported"])
        assertEquals(true, initial["credentialManagerAvailable"])
        assertEquals(false, initial["hasSetOriginPermission"])
        assertEquals(false, initial["entitled"])
        assertEquals("com.google.android.webview (133.0.6943.49)", initial["webViewProvider"])

        Shadows.shadowOf(app).grantPermissions(Manifest.permission.CREDENTIAL_MANAGER_SET_ORIGIN)
        PagePasskeys.noteEntitled(app, true)

        val ready = LoginsModule.passkeysState(app, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        assertEquals(true, ready["enabled"])
        assertEquals(true, ready["supported"])
        assertEquals(true, ready["credentialManagerAvailable"])
        assertEquals(true, ready["hasSetOriginPermission"])
        assertEquals(true, ready["entitled"])

        PagePasskeys.setEnabled(app, false)
        val disabled = LoginsModule.passkeysState(app, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        assertEquals(false, disabled["enabled"])
        assertEquals(false, disabled["entitled"])

        supportedFlag = false
        webViewPkg = null
        val older = LoginsModule.passkeysState(app, sdkInt = Build.VERSION_CODES.TIRAMISU)
        assertEquals(false, older["supported"])
        assertEquals(false, older["credentialManagerAvailable"])
        assertEquals(false, older["entitled"])
        assertNull(older["webViewProvider"])
    }

    @Test
    fun statePayloadCarriesPasskeysStateAndChangeListenerNotifiesOnToggle() {
        var events = 0
        val listener = PagePasskeys.addChangeListener { events += 1 }
        try {
            PagePasskeys.setEnabled(app, false)
            assertEquals(1, events)
            val payload = LoginsModule.statePayload(app)
            @Suppress("UNCHECKED_CAST")
            val passkeys = payload["passkeys"] as Map<String, Any?>
            assertEquals(false, passkeys["enabled"])

            PagePasskeys.setEnabled(app, true)
            assertEquals(2, events)
            @Suppress("UNCHECKED_CAST")
            val reenabled = LoginsModule.statePayload(app)["passkeys"] as Map<String, Any?>
            assertEquals(true, reenabled["enabled"])
        } finally {
            listener.close()
        }
    }

    @Test
    fun openProviderSettingsPrefersCredentialProviderWithPackageUriOnApi34Plus() {
        val packageUri = Uri.parse("package:${app.packageName}")
        val expected = Intent(Settings.ACTION_CREDENTIAL_PROVIDER, packageUri)
        registerResolution(expected)

        val launched = LoginsModule.openProviderSettings(app, activity = null, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        assertTrue(launched)
        val started = Shadows.shadowOf(app).nextStartedActivity
        assertEquals(Settings.ACTION_CREDENTIAL_PROVIDER, started.action)
        assertEquals(packageUri, started.data)
        assertNotEquals(0, started.flags and Intent.FLAG_ACTIVITY_NEW_TASK)
    }

    @Test
    fun openProviderSettingsOmitsNewTaskFlagWhenLaunchedFromActivity() {
        val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
        val packageUri = Uri.parse("package:${app.packageName}")
        registerResolution(Intent(Settings.ACTION_CREDENTIAL_PROVIDER, packageUri))

        val launched = LoginsModule.openProviderSettings(app, activity = activity, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        assertTrue(launched)
        val started = Shadows.shadowOf(activity).nextStartedActivity
        assertEquals(Settings.ACTION_CREDENTIAL_PROVIDER, started.action)
        assertEquals(0, started.flags and Intent.FLAG_ACTIVITY_NEW_TASK)
    }

    @Test
    fun openProviderSettingsFallsBackThroughCredentialProviderAutofillAndSettings() {
        val packageUri = Uri.parse("package:${app.packageName}")
        val withPackage = Intent(Settings.ACTION_CREDENTIAL_PROVIDER, packageUri)
        val withoutPackage = Intent(Settings.ACTION_CREDENTIAL_PROVIDER)
        val autofill = Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, packageUri)
        val general = Intent(Settings.ACTION_SETTINGS)

        val pm = Shadows.shadowOf(app.packageManager)
        pm.addResolveInfoForIntent(withPackage, resolveTarget(cls = "CredWithPackage"))
        pm.addResolveInfoForIntent(withoutPackage, resolveTarget(cls = "CredWithoutPackage"))
        pm.addResolveInfoForIntent(autofill, resolveTarget(cls = "Autofill"))
        pm.addResolveInfoForIntent(general, resolveTarget(cls = "GeneralSettings"))

        val attempts = ArrayList<Pair<String?, Uri?>>()
        val toMiuiFallback = LoginsModule.openProviderSettings(app, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE) { _, intent ->
            attempts += intent.action to intent.data
            if (intent.action == Settings.ACTION_CREDENTIAL_PROVIDER && intent.data != null) {
                throw ActivityNotFoundException("no package handler")
            }
        }
        assertTrue(toMiuiFallback)
        assertEquals(
            listOf(
                Settings.ACTION_CREDENTIAL_PROVIDER to packageUri,
                Settings.ACTION_CREDENTIAL_PROVIDER to null,
            ),
            attempts,
        )

        attempts.clear()
        val toAutofill = LoginsModule.openProviderSettings(app, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE) { _, intent ->
            attempts += intent.action to intent.data
            if (intent.action == Settings.ACTION_CREDENTIAL_PROVIDER) {
                throw SecurityException("restricted")
            }
        }
        assertTrue(toAutofill)
        assertEquals(
            listOf(
                Settings.ACTION_CREDENTIAL_PROVIDER to packageUri,
                Settings.ACTION_CREDENTIAL_PROVIDER to null,
                Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE to packageUri,
            ),
            attempts,
        )

        attempts.clear()
        val toGeneral = LoginsModule.openProviderSettings(app, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE) { _, intent ->
            attempts += intent.action to intent.data
            if (intent.action != Settings.ACTION_SETTINGS) {
                throw ActivityNotFoundException("missing")
            }
        }
        assertTrue(toGeneral)
        assertEquals(Settings.ACTION_SETTINGS, attempts.last().first)
    }

    @Test
    fun openProviderSettingsSkipsCredentialProviderBelowApi34AndNeverThrowsWhenNothingResolves() {
        val packageUri = Uri.parse("package:${app.packageName}")
        val intents = LoginsModule.providerSettingsIntents(app.packageName, sdkInt = Build.VERSION_CODES.TIRAMISU)
        assertEquals(
            listOf(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, Settings.ACTION_SETTINGS),
            intents.map { it.action },
        )

        assertFalse(LoginsModule.openProviderSettings(app, sdkInt = Build.VERSION_CODES.UPSIDE_DOWN_CAKE))

        registerResolution(Intent(Settings.ACTION_SETTINGS))
        registerResolution(Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, packageUri))
        val launched = LoginsModule.openProviderSettings(app, sdkInt = Build.VERSION_CODES.TIRAMISU) { _, _ ->
            throw SecurityException("denied")
        }
        assertFalse(launched)
    }
}
