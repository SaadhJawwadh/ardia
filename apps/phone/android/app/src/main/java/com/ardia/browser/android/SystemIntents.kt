package com.ardia.browser.android

import android.content.Context
import android.content.Intent
import android.net.Uri
import com.ardia.appmodel.SystemLink
import com.ardia.phone.PhoneSystemLinks

object SystemIntents {
    fun main(context: Context, link: SystemLink): Intent = main(context, link.uri)

    fun main(context: Context, uri: String): Intent = Intent(Intent.ACTION_VIEW, Uri.parse(uri))
        .setClass(context, BrowserActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    fun localHtml(context: Context, uri: Uri, mimeType: String? = "text/html"): Intent = Intent(Intent.ACTION_VIEW)
        .setClass(context, BrowserActivity::class.java)
        .setDataAndType(uri, mimeType)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)

    fun shareOpen(context: Context, urls: List<String>, spaceId: String?): Intent? {
        val first = urls.firstOrNull() ?: return null
        return main(context, SystemLink.Open(first)).apply {
            putExtra(PhoneSystemLinks.SOURCE_EXTRA, "share")
            if (urls.size > 1) putStringArrayListExtra(PhoneSystemLinks.EXTRA_OPEN_URLS, ArrayList(urls))
            if (!spaceId.isNullOrBlank()) putExtra(PhoneSystemLinks.EXTRA_SPACE_ID, spaceId)
        }
    }
}
