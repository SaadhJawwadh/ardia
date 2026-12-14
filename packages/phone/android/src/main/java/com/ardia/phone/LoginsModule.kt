package com.ardia.phone

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.ContextCompat
import com.ardia.browser.PagePasskeys
import com.ardia.logins.LoginStore
import com.ardia.logins.PageLogins
import com.ardia.sync.SyncController
import expo.modules.kotlin.exception.CodedException
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

class LoginsModule : Module() {
    private val context: Context get() = appContext.reactContext?.applicationContext ?: throw CodedException("ERR_NO_CONTEXT", "The app context is gone", null)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var watching: Job? = null
    private var passkeysWatcher: AutoCloseable? = null

    override fun definition() = ModuleDefinition {
        Name("ArdiaLogins")

        Events("onLoginsChange")

        AsyncFunction("state") { -> state(context) }

        AsyncFunction("passkeysState") { -> passkeysState(context) }

        AsyncFunction("setPasskeysEnabled") { enabled: Boolean ->
            val app = context
            val changed = PagePasskeys.setEnabled(app, enabled)
            if (changed && passkeysWatcher == null) emitState(app)
            passkeysState(app)
        }

        AsyncFunction("setEnabled") { on: Boolean ->
            val app = context
            val store = LoginStore.shared(app)
            lab("switch asked ${if (on) "on" else "off"}: supported ${LoginStore.supported(app)}, screen lock ${LoginStore.deviceSecure(app)}, can prove ${LoginStore.canProve(app)}")
            if (!LoginStore.supported(app)) return@AsyncFunction state(app)
            if (on) {
                when (LoginStore.lock(app)) {
                    com.ardia.logins.Readiness.NOT_READY -> return@AsyncFunction state(app) + ("needsScreenLock" to true)
                    com.ardia.logins.Readiness.UNKNOWN -> return@AsyncFunction state(app) + ("lockUnavailable" to true)
                    com.ardia.logins.Readiness.READY -> Unit
                }
                if (!LoginStore.switchOn(app, true)) {
                    lab("the switch couldn't be saved on")
                    return@AsyncFunction state(app) + ("saveFailed" to true)
                }
                SyncController.active?.refreshLogins()
            } else {
                val saved = LoginStore.switchOn(app, false)
                if (!saved) lab("the switch couldn't be saved off; it reads off until a retry saves it")
                store.revoke()
            }
            state(app)
        }

        AsyncFunction("removeFromPhone") { ->
            val app = context
            val saved = LoginStore.switchOn(app, false)
            val ok = LoginStore.shared(app).revoke()
            lab("remove from phone asked: ${if (ok) "nothing left" else "still something on this phone"}; filling turned off${if (saved) "" else " (not saved yet)"}")
            state(app)
        }

        AsyncFunction("openProviderSettings") { ->
            openProviderSettings(context, appContext.currentActivity)
        }

        OnStartObserving("onLoginsChange") {
            watching?.cancel()
            passkeysWatcher?.close()
            watching = scope.launch {
                LoginStore.changes.drop(1).collect { emitState(context) }
            }
            passkeysWatcher = PagePasskeys.addChangeListener { emitState(context) }
        }

        OnStopObserving("onLoginsChange") {
            watching?.cancel()
            watching = null
            passkeysWatcher?.close()
            passkeysWatcher = null
        }

        OnActivityEntersForeground {
            PageLogins.foreground = true
            scope.launch {
                val app = context
                LoginStore.retryUnsavedOff(app)
                LoginStore.shared(app).reconcile()
                if (LoginStore.switchedOn(app)) SyncController.active?.refreshLogins()
            }
        }

        OnActivityEntersBackground {
            PageLogins.foreground = false
        }

        OnDestroy {
            passkeysWatcher?.close()
            passkeysWatcher = null
            scope.cancel()
        }
    }

    private fun emitState(app: Context) {
        runCatching { sendEvent("onLoginsChange", state(app)) }
    }

    private fun lab(line: String) {
        if (PhoneLab.isOn) android.util.Log.i("PAGELAB", "PAGELAB logins $line")
    }

    private fun state(app: Context): Map<String, Any?> = statePayload(app)

    companion object {
        private const val SET_ORIGIN_PERMISSION = Manifest.permission.CREDENTIAL_MANAGER_SET_ORIGIN
        private const val ACTION_CREDENTIAL_PROVIDER = Settings.ACTION_CREDENTIAL_PROVIDER

        internal fun statePayload(app: Context): Map<String, Any?> {
            val store = LoginStore.shared(app)
            val supported = LoginStore.supported(app)
            val on = supported && LoginStore.switchedOn(app)
            LoginStore.retryUnsavedOff(app)
            val ready = store.reconcile() && on
            return buildMap {
                put("supported", supported)
                put("providerEnabled", on)
                put("count", if (ready) store.count else 0)
                if (on) {
                    when (LoginStore.lock(app)) {
                        com.ardia.logins.Readiness.NOT_READY -> put("needsScreenLock", true)
                        com.ardia.logins.Readiness.UNKNOWN -> put("lockUnavailable", true)
                        com.ardia.logins.Readiness.READY -> Unit
                    }
                }
                if (store.revokeFailed) put("leftOnPhone", true)
                if (LoginStore.offUnsaved(app)) put("offNotSaved", true)
                put("passkeys", passkeysState(app))
            }
        }

        internal fun hasSetOriginPermission(context: Context): Boolean = runCatching {
            ContextCompat.checkSelfPermission(context, SET_ORIGIN_PERMISSION) == PackageManager.PERMISSION_GRANTED
        }.getOrDefault(false)

        internal fun passkeysState(context: Context, sdkInt: Int = Build.VERSION.SDK_INT): Map<String, Any?> {
            val app = context.applicationContext ?: context
            return mapOf(
                "enabled" to PagePasskeys.isEnabled(app),
                "supported" to PagePasskeys.featureSupported(),
                "credentialManagerAvailable" to (sdkInt >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE),
                "hasSetOriginPermission" to hasSetOriginPermission(app),
                "entitled" to (PagePasskeys.entitled(app) == true),
                "webViewProvider" to PagePasskeys.webViewProviderDisplay(app),
            )
        }

        internal fun providerSettingsIntents(packageName: String, sdkInt: Int = Build.VERSION.SDK_INT): List<Intent> {
            val packageUri = Uri.parse("package:$packageName")
            return buildList {
                if (sdkInt >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    add(Intent(ACTION_CREDENTIAL_PROVIDER, packageUri))
                    add(Intent(ACTION_CREDENTIAL_PROVIDER))
                }
                add(Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, packageUri))
                add(Intent(Settings.ACTION_SETTINGS))
            }
        }

        internal fun openProviderSettings(
            context: Context,
            activity: Activity? = null,
            sdkInt: Int = Build.VERSION.SDK_INT,
            starterAction: (Context, Intent) -> Unit = { starter, intent -> starter.startActivity(intent) },
        ): Boolean {
            val app = context.applicationContext ?: context
            val activeActivity = activity?.takeUnless { it.isFinishing || it.isDestroyed }
            val starter: Context = activeActivity ?: app
            val packageManager = app.packageManager
            for (candidate in providerSettingsIntents(app.packageName, sdkInt)) {
                val intent = Intent(candidate)
                if (starter !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                if (resolveActivity(packageManager, intent) == null) continue
                try {
                    starterAction(starter, intent)
                    return true
                } catch (_: ActivityNotFoundException) {
                } catch (_: SecurityException) {
                }
            }
            return false
        }

        private fun resolveActivity(packageManager: PackageManager, intent: Intent): ResolveInfo? = runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                packageManager.resolveActivity(intent, PackageManager.ResolveInfoFlags.of(PackageManager.MATCH_DEFAULT_ONLY.toLong()))
            } else {
                @Suppress("DEPRECATION")
                packageManager.resolveActivity(intent, PackageManager.MATCH_DEFAULT_ONLY)
            }
        }.getOrNull()
    }
}
