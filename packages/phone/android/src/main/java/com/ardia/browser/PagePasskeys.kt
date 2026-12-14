package com.ardia.browser

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageInfo
import android.os.Handler
import android.os.Looper
import android.webkit.WebSettings
import android.webkit.WebView
import androidx.core.content.pm.PackageInfoCompat
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import java.util.WeakHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

object PagePasskeys {
    internal interface Bridge {
        fun isSupported(): Boolean

        fun setSupport(settings: WebSettings, mode: Int)

        fun getSupport(settings: WebSettings): Int

        fun currentWebViewPackage(context: Context): PackageInfo?
    }

    private object SystemBridge : Bridge {
        override fun isSupported(): Boolean =
            runCatching { WebViewFeature.isFeatureSupported(WebViewFeature.WEB_AUTHENTICATION) }.getOrDefault(false)

        @SuppressLint("RequiresFeature")
        override fun setSupport(settings: WebSettings, mode: Int) {
            WebSettingsCompat.setWebAuthenticationSupport(settings, mode)
        }

        @SuppressLint("RequiresFeature")
        override fun getSupport(settings: WebSettings): Int =
            WebSettingsCompat.getWebAuthenticationSupport(settings)

        override fun currentWebViewPackage(context: Context): PackageInfo? =
            runCatching { WebViewCompat.getCurrentWebViewPackage(context.applicationContext ?: context) }.getOrNull()
    }

    private data class TrackedView(val context: Context, val supported: Boolean, val isEngine: Boolean)

    private const val PREFERENCES = "ardia-page-passkeys"
    private const val ENTITLED = "entitled"
    private const val PROVIDER = "provider"
    private const val ENABLED = "enabled"
    private const val CAPABLE = "capable"
    private const val REFRESH_TIMEOUT_MILLIS = 250L

    @Volatile
    internal var bridge: Bridge = SystemBridge

    private val trackedViews = WeakHashMap<WebView, TrackedView>()
    private val engines = WeakHashMap<DevelopmentWebViewEngine, Unit>()
    private val changeListeners = CopyOnWriteArrayList<() -> Unit>()
    private val mainHandler by lazy { Handler(Looper.getMainLooper()) }

    fun featureSupported(): Boolean = bridge.isSupported()

    fun isEnabled(context: Context): Boolean = preferences(context).getBoolean(ENABLED, true)

    fun setEnabled(context: Context, enabled: Boolean): Boolean {
        val app = context.applicationContext ?: context
        val stored = preferences(app)
        val previous = stored.getBoolean(ENABLED, true)
        val changed = previous != enabled
        if (!stored.contains(ENABLED) || changed) stored.edit().putBoolean(ENABLED, enabled).apply()
        refreshAll(app, enabled)
        if (changed) notifyListeners()
        return changed
    }

    fun addChangeListener(listener: () -> Unit): AutoCloseable {
        changeListeners += listener
        return AutoCloseable { changeListeners -= listener }
    }

    @SuppressLint("RequiresFeature")
    fun allowForAnySite(settings: WebSettings, supported: Boolean): Boolean {
        if (!supported) return false
        return runCatching {
            bridge.setSupport(settings, WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER)
            bridge.getSupport(settings) == WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER
        }.getOrDefault(false)
    }

    @SuppressLint("RequiresFeature")
    fun applySupport(settings: WebSettings, supported: Boolean, enabled: Boolean): Boolean {
        if (enabled && supported) return allowForAnySite(settings, true)
        if (featureSupported()) {
            runCatching { bridge.setSupport(settings, WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_NONE) }
        }
        return false
    }

    fun registerWebView(context: Context, webView: WebView, supported: Boolean = featureSupported()): Boolean {
        val app = context.applicationContext ?: context
        synchronized(trackedViews) { trackedViews[webView] = TrackedView(app, supported, isEngine = false) }
        val enabled = isEnabled(app)
        val active = applySupport(webView.settings, supported, enabled)
        if (enabled) noteCapable(app, active)
        noteEntitled(app, active)
        return active
    }

    fun unregisterWebView(webView: WebView) {
        synchronized(trackedViews) { trackedViews.remove(webView) }
    }

    internal fun registerEngine(engine: DevelopmentWebViewEngine) {
        synchronized(engines) { engines[engine] = Unit }
    }

    internal fun configureEngineWebView(context: Context, webView: WebView, supported: Boolean, noted: Boolean?): Boolean {
        val app = context.applicationContext ?: context
        synchronized(trackedViews) { trackedViews[webView] = TrackedView(app, supported, isEngine = true) }
        val enabled = isEnabled(app)
        val active = applySupport(webView.settings, supported, enabled)
        if (enabled) noteCapable(app, active)
        if (active != noted || entitled(app) != active) noteEntitled(app, active)
        return active
    }

    internal fun refreshEngineWebViews(context: Context, webViews: List<WebView>, supported: Boolean, noted: Boolean?): Boolean? {
        val app = context.applicationContext ?: context
        val enabled = isEnabled(app)
        if (webViews.isEmpty()) return syncEmptyTargetsEntitled(app, enabled, supported, noted)
        var allActive = true
        for (webView in webViews) {
            synchronized(trackedViews) { trackedViews[webView] = TrackedView(app, supported, isEngine = true) }
            if (!applySupport(webView.settings, supported, enabled)) allActive = false
        }
        val active = enabled && supported && allActive
        if (enabled) noteCapable(app, active)
        if (active != noted || entitled(app) != active) noteEntitled(app, active)
        return active
    }

    private fun refreshAll(app: Context, enabled: Boolean) {
        val hasTargets = synchronized(engines) { engines.isNotEmpty() } || synchronized(trackedViews) { trackedViews.isNotEmpty() }
        if (!hasTargets) {
            syncEmptyTargetsEntitled(app, enabled, featureSupported(), null)
            return
        }
        val run = {
            val engineList = synchronized(engines) { engines.keys.toList() }
            for (engine in engineList) engine.refreshPasskeys()
            val standalone = synchronized(trackedViews) {
                trackedViews.entries.mapNotNull { (view, info) -> if (info.isEngine) null else view to info }
            }
            for ((view, info) in standalone) {
                val active = applySupport(view.settings, info.supported, enabled)
                if (enabled) noteCapable(info.context, active)
                noteEntitled(info.context, active)
            }
            if (engineList.isEmpty() && standalone.isEmpty()) syncEmptyTargetsEntitled(app, enabled, featureSupported(), null)
        }
        if (Looper.myLooper() == Looper.getMainLooper()) {
            run()
        } else {
            val done = CountDownLatch(1)
            mainHandler.post {
                try {
                    run()
                } finally {
                    done.countDown()
                }
            }
            done.await(REFRESH_TIMEOUT_MILLIS, TimeUnit.MILLISECONDS)
        }
    }

    private fun syncEmptyTargetsEntitled(app: Context, enabled: Boolean, supported: Boolean, noted: Boolean?): Boolean? {
        val current = noted ?: entitled(app)
        if (!enabled && current == true) {
            noteEntitled(app, false)
            return false
        }
        if (enabled && supported && current == false && storedCapable(app) == true) {
            noteEntitled(app, true)
            return true
        }
        return noted
    }

    private fun notifyListeners() {
        for (listener in changeListeners) runCatching { listener() }
    }

    private fun preferences(context: Context) = (context.applicationContext ?: context).getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)

    fun webViewProvider(context: Context): String? =
        bridge.currentWebViewPackage(context)?.let { "${it.packageName}/${PackageInfoCompat.getLongVersionCode(it)}" }

    fun webViewProviderDisplay(context: Context): String? =
        bridge.currentWebViewPackage(context)?.let { info ->
            val version = info.versionName?.trim()?.takeIf { it.isNotEmpty() }
            if (version != null) "${info.packageName} ($version)" else info.packageName
        }

    fun noteEntitled(context: Context, entitled: Boolean, provider: String? = webViewProvider(context)) {
        val stored = preferences(context)
        if (stored.contains(ENTITLED) && stored.getBoolean(ENTITLED, false) == entitled && stored.getString(PROVIDER, null) == provider) return
        stored.edit().putBoolean(ENTITLED, entitled).putString(PROVIDER, provider).apply()
    }

    fun entitled(context: Context, provider: String? = webViewProvider(context)): Boolean? {
        val stored = preferences(context)
        if (provider == null || !stored.contains(ENTITLED) || stored.getString(PROVIDER, null) != provider) return null
        return stored.getBoolean(ENTITLED, false)
    }

    private fun noteCapable(context: Context, capable: Boolean, provider: String? = webViewProvider(context)) {
        if (provider == null) return
        val stored = preferences(context)
        if (stored.contains(CAPABLE) && stored.getBoolean(CAPABLE, false) == capable && stored.getString(PROVIDER, null) == provider) return
        stored.edit().putBoolean(CAPABLE, capable).putString(PROVIDER, provider).apply()
    }

    private fun storedCapable(context: Context, provider: String? = webViewProvider(context)): Boolean? {
        val stored = preferences(context)
        if (provider == null || !stored.contains(CAPABLE) || stored.getString(PROVIDER, null) != provider) return null
        return stored.getBoolean(CAPABLE, false)
    }

    internal fun resetForTests(context: Context? = null) {
        bridge = SystemBridge
        synchronized(trackedViews) { trackedViews.clear() }
        synchronized(engines) { engines.clear() }
        changeListeners.clear()
        context?.let { preferences(it).edit().clear().commit() }
    }
}
