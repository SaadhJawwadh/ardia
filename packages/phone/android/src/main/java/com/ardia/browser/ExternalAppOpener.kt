package com.ardia.browser

import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.net.Uri
import android.os.Build

object ExternalAppOpener {
    private const val MAX_URL_LENGTH = 4096
    private const val HTTPS_PROBE_URL = "https://ardia-check.example/"
    private const val HTTP_PROBE_URL = "http://ardia-check.example/"
    private val SYSTEM_RESOLVER_PACKAGES = setOf("android", "com.android.intentresolver")

    fun validatedWebUri(url: String?): Uri? {
        if (url == null || url.any { it.code < 0x20 || it.code == 0x7F }) return null
        val raw = url.trim()
        if (raw.isEmpty() || raw.length > MAX_URL_LENGTH) return null
        if (raw.any { it.code <= 0x20 || it.code == 0x7F }) return null
        if (!BrowserUrl.isWeb(raw) || BrowserUrl.rawHost(raw) == null) return null
        val parsed = runCatching { Uri.parse(raw) }.getOrNull() ?: return null
        val scheme = parsed.scheme?.lowercase() ?: return null
        if (scheme != "http" && scheme != "https") return null
        if (parsed.host.isNullOrBlank()) return null
        return if (parsed.scheme == scheme) parsed else parsed.buildUpon().scheme(scheme).build()
    }

    fun dedicatedHandlers(context: Context, url: String?): List<ResolveInfo> {
        val uri = validatedWebUri(url) ?: return emptyList()
        val manager = context.packageManager ?: return emptyList()
        val candidates = queryActivities(manager, viewIntent(uri))
        if (candidates.isEmpty()) return emptyList()
        val excludedPackages = HashSet<String>(SYSTEM_RESOLVER_PACKAGES)
        context.packageName?.takeIf { it.isNotEmpty() }?.let(excludedPackages::add)
        for (probe in probeUris(uri.scheme)) {
            for (handler in queryActivities(manager, viewIntent(probe))) {
                handler.activityInfo?.packageName?.takeIf { it.isNotEmpty() }?.let(excludedPackages::add)
            }
        }
        return candidates.filter { info ->
            val activity = info.activityInfo ?: return@filter false
            val pkg = activity.packageName
            if (pkg.isNullOrEmpty() || pkg in excludedPackages) return@filter false
            val activityName = activity.name.orEmpty()
            !activityName.endsWith(".ResolverActivity") && !activityName.endsWith(".ChooserActivity")
        }
    }

    fun canOpenInApp(context: Context, url: String?): Boolean = dedicatedHandlers(context, url).isNotEmpty()

    fun openInApp(context: Context, url: String?): Boolean {
        val intent = buildLaunchIntent(context, url) ?: return false
        return try {
            context.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            false
        } catch (_: SecurityException) {
            false
        }
    }

    internal fun buildLaunchIntent(context: Context, url: String?, sdkInt: Int = Build.VERSION.SDK_INT): Intent? {
        val uri = validatedWebUri(url) ?: return null
        val handlers = dedicatedHandlers(context, uri.toString())
        if (handlers.isEmpty()) return null
        val intent = viewIntent(uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (sdkInt >= Build.VERSION_CODES.R) {
            intent.addFlags(Intent.FLAG_ACTIVITY_REQUIRE_NON_BROWSER)
        } else if (handlers.size == 1) {
            val activity = handlers.first().activityInfo
            intent.component = ComponentName(activity.packageName, activity.name)
        }
        return intent
    }

    private fun probeUris(scheme: String?): List<Uri> = if (scheme == "http") {
        listOf(Uri.parse(HTTPS_PROBE_URL), Uri.parse(HTTP_PROBE_URL))
    } else {
        listOf(Uri.parse(HTTPS_PROBE_URL))
    }

    private fun viewIntent(uri: Uri): Intent = Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)

    private fun queryActivities(manager: PackageManager, intent: Intent): List<ResolveInfo> = runCatching {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            manager.queryIntentActivities(intent, PackageManager.ResolveInfoFlags.of(PackageManager.MATCH_DEFAULT_ONLY.toLong()))
        } else {
            @Suppress("DEPRECATION")
            manager.queryIntentActivities(intent, PackageManager.MATCH_DEFAULT_ONLY)
        }
    }.getOrDefault(emptyList())
}
