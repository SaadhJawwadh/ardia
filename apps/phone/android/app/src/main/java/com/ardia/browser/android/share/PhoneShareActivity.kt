package com.ardia.browser.android.share

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import com.ardia.browser.android.BrowserActivity
import com.ardia.browser.android.SystemIntents
import com.ardia.browser.android.system.SystemDevice
import com.ardia.browser.android.system.SystemStore
import com.ardia.design.ArdiaTheme
import com.ardia.phone.PhoneBrowsingSource
import com.ardia.phone.ShareSends
import com.ardia.phone.SyncOffer
import com.ardia.phone.UsageConsent
import java.lang.ref.WeakReference
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

class ShareSession : ViewModel() {
    val key: String = UUID.randomUUID().toString()
    var shown: WeakReference<Activity>? = null
    var model: ShareSheetModel? = null
}

class PhoneShareActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val session = ViewModelProvider(this)[ShareSession::class.java]
        session.shown = WeakReference(this)
        val snapshot = SystemStore.shared(this).loadSnapshot()
        val app = applicationContext
        val model = session.model ?: ShareSheetModel(
            page = sharedPage(intent),
            snapshot = snapshot,
            scope = PhoneShare.scope,
            open = { link -> session.shown?.get()?.let { openInMain(it, link) } ?: false },
            send = { shared, device -> PhoneShare.send(app, session.key, shared, device) },
            finish = { session.shown?.get()?.finish() },
            cancel = { session.shown?.get()?.finish() },
            syncOffered = SyncOffer.isOffered,
            saveLater = { urls, title, spaceId -> PhoneShare.saveForLater(app, session.key, urls, title, spaceId) },
            sendToSpace = { shared, device, spaceId -> PhoneShare.send(app, session.key, shared, device, spaceId) },
            openBatch = { urls, spaceId -> session.shown?.get()?.let { openBatchInMain(it, urls, spaceId) } ?: false },
        ).also { session.model = it }
        setContent {
            ArdiaTheme(darkTheme = isSystemInDarkTheme(), look = snapshot.look) {
                ShareSheetView(model)
            }
        }
    }

    companion object {
        private const val TEXT_LIMIT = 16 * 1024
        private const val SUBJECT_LIMIT = 1024

        private fun openInMain(activity: Activity, link: String): Boolean = try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(link), activity, BrowserActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            true
        } catch (missing: ActivityNotFoundException) {
            false
        }

        private fun openBatchInMain(activity: Activity, urls: List<String>, spaceId: String?): Boolean {
            val intent = SystemIntents.shareOpen(activity, urls, spaceId) ?: return false
            return try {
                activity.startActivity(intent)
                true
            } catch (missing: ActivityNotFoundException) {
                false
            }
        }

        fun sharedPage(intent: Intent?): SharedPage {
            if (intent?.action != Intent.ACTION_SEND || intent.type?.startsWith("text/") != true) return SharedPage.from(null, null)
            val text = runCatching { intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString() }.getOrNull()?.take(TEXT_LIMIT)
            val subject = runCatching { intent.getStringExtra(Intent.EXTRA_SUBJECT) ?: intent.getStringExtra(Intent.EXTRA_TITLE) }.getOrNull()?.take(SUBJECT_LIMIT)
            return SharedPage.from(text, subject)
        }
    }
}

object PhoneShare {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    suspend fun send(context: Context, key: String, page: SharedPage, device: SystemDevice, profileSyncId: String? = null): Boolean {
        val urls = page.urls.ifEmpty { listOfNotNull(page.url) }.filter(PhoneBrowsingSource::isSyncable)
        if (urls.isEmpty()) return false
        val window = UsageConsent.window(context)
        val now = System.currentTimeMillis()
        var allSent = true
        urls.forEachIndexed { index, url ->
            val itemKey = if (urls.size == 1) key else "$key-$index"
            val title = if (urls.size == 1) page.displayTitle else ""
            val item = ShareSends.Pending(itemKey, url, title, device.id, now, window, profileSyncId)
            ShareSends.record(context, item)
            val sent = ShareSends.send(context, item)
            if (!sent) {
                ShareSends.remove(context, itemKey)
                allSent = false
            }
        }
        return allSent
    }

    fun saveForLater(context: Context, key: String, urls: List<String>, title: String, spaceId: String?): Boolean {
        val clean = urls.filter(PhoneBrowsingSource::isSyncable)
        if (clean.isEmpty()) return false
        return ShareSends.saveForLater(
            context,
            ShareSends.SavedShare(
                key = key,
                urls = clean,
                title = if (clean.size == 1) title else "",
                spaceId = spaceId,
                at = System.currentTimeMillis(),
            ),
        )
    }
}
