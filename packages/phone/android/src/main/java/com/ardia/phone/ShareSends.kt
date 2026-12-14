package com.ardia.phone

import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import com.ardia.browser.BrowserUrl
import com.ardia.sync.SyncPhase
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject

object ShareWait {
    enum class Next { Send, Wait, GiveUp }

    fun next(isEnabled: Boolean, updated: Boolean, deviceKnown: Boolean, connectedOnDisk: Boolean): Next = when {
        isEnabled && deviceKnown -> Next.Send
        isEnabled && updated -> Next.GiveUp
        isEnabled -> Next.Wait
        connectedOnDisk -> Next.Wait
        else -> Next.GiveUp
    }
}

object ShareSends {
    const val WAIT_MILLIS = 20_000L
    const val RESUME_AFTER_MILLIS = 60_000L
    private const val POLL_MILLIS = 250L
    private const val PREFERENCES = "ardia-share-sends"
    private const val SAVED_PREFERENCES = "ardia-share-saved"
    private const val KEY = "pending"
    private const val SAVED_KEY = "saved"
    private const val WORK = "ardia-share-resume"
    private const val MAX_SAVED_ITEMS = 100
    private const val MAX_SAVED_URLS = 25
    private val savedLock = Any()

    data class Pending(
        val key: String,
        val url: String,
        val title: String,
        val deviceId: String,
        val at: Long,
        val window: Long?,
        val profileSyncId: String? = null,
    )

    data class SavedShare(
        val key: String,
        val urls: List<String>,
        val title: String,
        val spaceId: String?,
        val at: Long,
    ) {
        fun toMap(): Map<String, Any?> = mapOf(
            "key" to key,
            "urls" to urls,
            "title" to title,
            "spaceId" to spaceId,
            "at" to at.toDouble(),
        )
    }

    private fun preferences(context: Context) = (context.applicationContext ?: context).getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)

    private fun savedPreferences(context: Context) = (context.applicationContext ?: context).getSharedPreferences(SAVED_PREFERENCES, Context.MODE_PRIVATE)

    fun pending(context: Context): List<Pending> = synchronized(this) {
        val array = runCatching { JSONArray(preferences(context).getString(KEY, "[]")) }.getOrDefault(JSONArray())
        (0 until array.length()).mapNotNull { index ->
            val item = array.optJSONObject(index) ?: return@mapNotNull null
            Pending(
                key = item.optString("key").takeIf { it.isNotEmpty() } ?: return@mapNotNull null,
                url = item.optString("url").takeIf { it.isNotEmpty() } ?: return@mapNotNull null,
                title = item.optString("title"),
                deviceId = item.optString("deviceId").takeIf { it.isNotEmpty() } ?: return@mapNotNull null,
                at = item.optLong("at"),
                window = if (item.has("window")) item.optLong("window") else null,
                profileSyncId = item.optString("profileSyncId").ifEmpty { null },
            )
        }
    }

    private fun save(context: Context, items: List<Pending>) {
        val array = JSONArray()
        items.forEach { item ->
            array.put(JSONObject().apply {
                put("key", item.key)
                put("url", item.url)
                put("title", item.title)
                put("deviceId", item.deviceId)
                put("at", item.at)
                item.window?.let { put("window", it) }
                item.profileSyncId?.let { put("profileSyncId", it) }
            })
        }
        preferences(context).edit().putString(KEY, array.toString()).commit()
    }

    fun record(context: Context, item: Pending) = synchronized(this) {
        if (pending(context).any { it.key == item.key }) return@synchronized
        save(context, pending(context) + item)
        runCatching {
            WorkManager.getInstance(context.applicationContext ?: context).enqueueUniqueWork(
                WORK,
                ExistingWorkPolicy.KEEP,
                OneTimeWorkRequestBuilder<ShareResumeWorker>().setInitialDelay(RESUME_AFTER_MILLIS, TimeUnit.MILLISECONDS).build(),
            )
        }
        Unit
    }

    fun remove(context: Context, key: String) = synchronized(this) {
        save(context, pending(context).filter { it.key != key })
    }

    fun pendingSaved(context: Context): List<SavedShare> = synchronized(savedLock) { readSavedLocked(context) }

    fun saveForLater(context: Context, item: SavedShare): Boolean {
        val urls = item.urls.map { it.trim() }.filter(BrowserUrl::isWeb).distinct().take(MAX_SAVED_URLS)
        if (urls.isEmpty() || item.key.isBlank()) return false
        val clean = item.copy(urls = urls, spaceId = item.spaceId?.trim()?.ifEmpty { null })
        val written = synchronized(savedLock) {
            val current = readSavedLocked(context)
            if (current.any { it.key == clean.key }) return@synchronized true
            writeSavedLocked(context, (current + clean).takeLast(MAX_SAVED_ITEMS))
        }
        if (written) PhoneSystemLinks.notifySavedShares()
        return written
    }

    fun takeSaved(context: Context): List<SavedShare> = synchronized(savedLock) {
        val current = readSavedLocked(context)
        if (current.isNotEmpty()) writeSavedLocked(context, emptyList())
        current
    }

    private fun readSavedLocked(context: Context): List<SavedShare> {
        val array = runCatching { JSONArray(savedPreferences(context).getString(SAVED_KEY, "[]")) }.getOrDefault(JSONArray())
        return (0 until array.length()).mapNotNull { index ->
            val obj = array.optJSONObject(index) ?: return@mapNotNull null
            val key = obj.optString("key").takeIf { it.isNotEmpty() } ?: return@mapNotNull null
            val rawUrls = obj.optJSONArray("urls") ?: return@mapNotNull null
            val urls = (0 until rawUrls.length()).mapNotNull { rawUrls.optString(it).takeIf(BrowserUrl::isWeb) }
            if (urls.isEmpty()) return@mapNotNull null
            SavedShare(
                key = key,
                urls = urls,
                title = obj.optString("title"),
                spaceId = obj.optString("spaceId").ifEmpty { null },
                at = obj.optLong("at"),
            )
        }
    }

    private fun writeSavedLocked(context: Context, items: List<SavedShare>): Boolean {
        val array = JSONArray()
        items.forEach { item ->
            array.put(JSONObject().apply {
                put("key", item.key)
                put("urls", JSONArray(item.urls))
                put("title", item.title)
                item.spaceId?.let { put("spaceId", it) }
                put("at", item.at)
            })
        }
        return savedPreferences(context).edit().putString(SAVED_KEY, array.toString()).commit()
    }

    suspend fun send(context: Context, item: Pending): Boolean {
        val app = context.applicationContext ?: context
        val sync = runCatching { PhoneSync.controller(app, demo = false) }.getOrNull() ?: return false
        val connected = PhoneSync.connectedOnDisk(app)
        val target = withTimeoutOrNull(WAIT_MILLIS) {
            while (true) {
                val state = sync.state.value
                val device = sync.snapshot.value.devices.firstOrNull { it.id == item.deviceId }
                when (ShareWait.next(state.isEnabled, state.phase == SyncPhase.Updated, device != null, connected)) {
                    ShareWait.Next.Send -> return@withTimeoutOrNull device
                    ShareWait.Next.GiveUp -> return@withTimeoutOrNull null
                    ShareWait.Next.Wait -> delay(POLL_MILLIS)
                }
            }
            @Suppress("UNREACHABLE_CODE")
            null
        } ?: return false
        val sent = runCatching { sync.send(item.url, item.title, target, profileSyncId = item.profileSyncId, key = item.key) }.getOrDefault(false)
        if (sent) {
            remove(app, item.key)
            PendingCounts.add(app, PendingCounts.TABS_SENT, item.window)
        }
        return sent
    }
}

class ShareResumeWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result {
        val now = System.currentTimeMillis()
        ShareSends.pending(applicationContext).filter { now - it.at >= ShareSends.WAIT_MILLIS }.forEach { item ->
            if (!ShareSends.send(applicationContext, item) && now - item.at > MAXIMUM_AGE_MILLIS) ShareSends.remove(applicationContext, item.key)
        }
        return if (ShareSends.pending(applicationContext).isEmpty()) Result.success() else Result.retry()
    }

    private companion object {
        const val MAXIMUM_AGE_MILLIS = 24L * 60 * 60 * 1000
    }
}
