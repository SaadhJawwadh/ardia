package com.ardia.browser

import android.annotation.SuppressLint
import android.webkit.WebView
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import java.util.Locale
import kotlin.math.abs

object PageZoomCss {
    const val DEFAULT_TEXT_ZOOM = 100
    const val BASELINE_ZOOM = 1.0
    private const val ZOOM_EPSILON = 0.0005
    private val FACTOR_PATTERN = Regex("^[0-9]+(?:\\.[0-9]+)?$")

    fun clamp(zoom: Double): Double = if (zoom.isFinite()) PageZoom.clamp(zoom) else BASELINE_ZOOM

    fun isBaseline(zoom: Double): Boolean = abs(clamp(zoom) - BASELINE_ZOOM) < ZOOM_EPSILON

    fun formatFactor(zoom: Double): String {
        val clamped = clamp(zoom)
        if (isBaseline(clamped)) return "1"
        val formatted = String.format(Locale.US, "%.4f", clamped).trimEnd('0').trimEnd('.')
        return if (formatted.isEmpty() || !FACTOR_PATTERN.matches(formatted)) "1" else formatted
    }

    fun applyScript(zoom: Double): String {
        val clamped = clamp(zoom)
        val mutation = if (isBaseline(clamped)) {
            "if (root.style.getPropertyValue(\"zoom\")) root.style.removeProperty(\"zoom\");"
        } else {
            val factor = formatFactor(clamped)
            "root.style.setProperty(\"zoom\", \"$factor\");"
        }
        return """
            (() => {
              if (window !== window.top) return;
              const apply = () => {
                const root = document.documentElement;
                if (!root) return false;
                $mutation
                return true;
              };
              if (apply()) return;
              const observer = new MutationObserver(() => {
                if (apply()) observer.disconnect();
              });
              observer.observe(document, { childList: true, subtree: true });
            })();
        """.trimIndent()
    }

    fun ensureTextZoom(web: WebView) {
        if (web.settings.textZoom != DEFAULT_TEXT_ZOOM) web.settings.textZoom = DEFAULT_TEXT_ZOOM
    }
}

internal class PageZoomSession(private val supportsDocumentStartScripts: Boolean) {
    private var handler: ScriptHandler? = null
    private var installedZoom: Double? = null
    private var hasNonBaselineZoom = false

    @SuppressLint("RequiresFeature")
    fun install(web: WebView, zoom: Double) {
        val clamped = PageZoomCss.clamp(zoom)
        PageZoomCss.ensureTextZoom(web)
        if (!supportsDocumentStartScripts) return
        if (PageZoomCss.isBaseline(clamped)) {
            handler?.remove()
            handler = null
            installedZoom = null
            return
        }
        if (installedZoom == clamped && handler != null) return
        handler?.remove()
        handler = WebViewCompat.addDocumentStartJavaScript(web, PageZoomCss.applyScript(clamped), setOf("*"))
        installedZoom = clamped
    }

    fun applyInteractive(web: WebView, zoom: Double) {
        val clamped = PageZoomCss.clamp(zoom)
        install(web, clamped)
        web.evaluateJavascript(PageZoomCss.applyScript(clamped), null)
        hasNonBaselineZoom = !PageZoomCss.isBaseline(clamped)
    }

    fun onDocumentCommitOrFinished(web: WebView, zoom: Double) {
        val clamped = PageZoomCss.clamp(zoom)
        install(web, clamped)
        val baseline = PageZoomCss.isBaseline(clamped)
        if (!baseline || hasNonBaselineZoom) {
            web.evaluateJavascript(PageZoomCss.applyScript(clamped), null)
            hasNonBaselineZoom = !baseline
        }
    }

    fun forget() {
        handler?.remove()
        handler = null
        installedZoom = null
        hasNonBaselineZoom = false
    }
}
