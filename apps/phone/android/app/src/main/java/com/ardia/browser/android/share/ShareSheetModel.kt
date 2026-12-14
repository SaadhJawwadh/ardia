package com.ardia.browser.android.share

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.ardia.appmodel.SystemLink
import com.ardia.browser.android.system.SystemDevice
import com.ardia.browser.android.system.SystemSnapshot
import com.ardia.browser.android.system.SystemSpace
import com.ardia.browser.android.system.SystemTab
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

data class SharedPage(
    val url: String?,
    val title: String,
    val text: String?,
    val urls: List<String> = listOfNotNull(url),
) {
    val host: String? get() = url?.let { SystemTab("", it).host }

    val displayTitle: String
        get() = title.trim().ifEmpty { host ?: text.orEmpty() }

    val hasMultipleLinks: Boolean get() = urls.size > 1

    companion object {
        private const val MAX_LINKS = 25
        private val link = Regex("(?i)\\bhttps?://[^\\s<>\"]+")
        private const val TRAILING = ".,;:!?)]}'\""

        fun from(text: String?, subject: String?): SharedPage {
            val clean = text?.trim()?.ifEmpty { null }
            val urls = clean?.let(::allLinks).orEmpty()
            val url = urls.firstOrNull()
            var title = subject?.trim().orEmpty()
            if (title.isEmpty() && url != null && clean != null && clean != url) title = clean
            if (title == url) title = ""
            return SharedPage(url, title, clean, urls)
        }

        fun firstLink(text: String): String? = allLinks(text).firstOrNull()

        fun allLinks(text: String): List<String> {
            val found = LinkedHashSet<String>()
            for (match in link.findAll(text)) {
                val candidate = match.value.trimEnd { it in TRAILING }
                val afterScheme = candidate.substringAfter("://", "")
                if (afterScheme.isNotEmpty() && !afterScheme.startsWith("/")) {
                    found.add(candidate)
                    if (found.size >= MAX_LINKS) break
                }
            }
            return found.toList()
        }
    }
}

@Stable
class ShareSheetModel(
    val page: SharedPage,
    val snapshot: SystemSnapshot,
    private val scope: CoroutineScope,
    private val open: (String) -> Boolean,
    private val send: suspend (SharedPage, SystemDevice) -> Boolean,
    private val finish: () -> Unit,
    val cancel: () -> Unit,
    private val syncOffered: Boolean = true,
    private val saveLater: suspend (List<String>, String, String?) -> Boolean = { _, _, _ -> false },
    private val sendToSpace: (suspend (SharedPage, SystemDevice, String?) -> Boolean)? = null,
    private val openBatch: ((List<String>, String?) -> Boolean)? = null,
) {
    sealed interface Phase {
        data object Ready : Phase

        data class Sending(val device: SystemDevice) : Phase

        data object Saving : Phase

        data class Done(val message: Message, val succeeded: Boolean) : Phase
    }

    sealed interface Message {
        data class Sent(val deviceName: String, val count: Int = 1, val spaceName: String? = null) : Message

        data class CouldNotSend(val deviceName: String) : Message

        data class Saved(val count: Int, val spaceName: String? = null) : Message

        data object CouldNotSave : Message

        data object CouldNotOpen : Message
    }

    var phase: Phase by mutableStateOf(Phase.Ready)
        private set
    var completions by mutableIntStateOf(0)
        private set
    var failures by mutableIntStateOf(0)
        private set

    val links: List<String> get() = page.urls
    val hasMultipleLinks: Boolean get() = links.size > 1

    var selectAllLinks: Boolean by mutableStateOf(links.size > 1)
        private set

    var chosenUrl: String by mutableStateOf(page.url.orEmpty())
        private set

    val activeUrls: List<String>
        get() = when {
            links.isEmpty() -> emptyList()
            selectAllLinks -> links
            chosenUrl.isNotEmpty() -> listOf(chosenUrl)
            else -> listOfNotNull(page.url)
        }

    var selectedPhoneSpace: SystemSpace? by mutableStateOf(initialSpace(snapshot.spaces, snapshot.selectedSpaceId))
        private set

    var selectedMacSpace: SystemSpace? by mutableStateOf(initialSpace(snapshot.macSpaces, snapshot.selectedSpaceId))
        private set

    val hasContent: Boolean get() = page.url != null || page.text != null

    val opensPage: Boolean get() = activeUrls.isNotEmpty()

    val phoneSpaces: List<SystemSpace>
        get() = if (syncOffered && snapshot.isSyncEnabled && opensPage) snapshot.spaces else emptyList()

    val macSpaces: List<SystemSpace>
        get() = if (syncOffered && snapshot.isSyncEnabled && opensPage) snapshot.macSpaces else emptyList()

    val sendTargets: List<SystemDevice>
        get() {
            if (!syncOffered || !snapshot.isSyncEnabled || activeUrls.isEmpty()) return emptyList()
            val space = selectedMacSpace
            if (space != null && space.sendTargets.isNotEmpty()) {
                val allowed = space.sendTargets.toSet()
                return snapshot.sendTargets.filter { it.id in allowed }
            }
            return snapshot.sendTargets
        }

    val offersSyncHint: Boolean get() = syncOffered && activeUrls.isNotEmpty() && !snapshot.isSyncEnabled

    val sendsOnlyToMacs: Boolean get() = sendTargets.all { it.isMac }

    fun pickAllLinks() {
        if (phase == Phase.Ready && hasMultipleLinks) selectAllLinks = true
    }

    fun pickLink(url: String) {
        if (phase == Phase.Ready && url in links) {
            chosenUrl = url
            selectAllLinks = false
        }
    }

    fun selectPhoneSpace(space: SystemSpace) {
        if (phase == Phase.Ready && space in phoneSpaces) selectedPhoneSpace = space
    }

    fun selectMacSpace(space: SystemSpace) {
        if (phase == Phase.Ready && space in macSpaces) selectedMacSpace = space
    }

    fun openInArdia() {
        val urls = activeUrls
        if (urls.isNotEmpty()) {
            val spaceId = selectedPhoneSpace?.id
            val batchOpener = openBatch
            val opened = when {
                batchOpener != null && (urls.size > 1 || spaceId != null) -> batchOpener(urls, spaceId)
                urls.size == 1 && spaceId == null -> open(SystemLink.Open(urls.single()).uri)
                else -> urls.all { open(SystemLink.Open(it).uri) }
            }
            if (opened) finish() else confirm(Message.CouldNotOpen, succeeded = false)
            return
        }
        val query = page.text ?: return
        if (open(SystemLink.Search(query).uri)) finish() else confirm(Message.CouldNotOpen, succeeded = false)
    }

    fun saveForLater() {
        val urls = activeUrls
        if (phase != Phase.Ready || urls.isEmpty()) return
        phase = Phase.Saving
        val space = selectedPhoneSpace
        scope.launch {
            val saved = runCatching { saveLater(urls, page.displayTitle, space?.id) }.getOrDefault(false)
            confirm(if (saved) Message.Saved(urls.size, space?.name) else Message.CouldNotSave, saved)
        }
    }

    fun send(device: SystemDevice) {
        val urls = activeUrls
        if (phase != Phase.Ready || urls.isEmpty()) return
        phase = Phase.Sending(device)
        val space = selectedMacSpace
        scope.launch {
            val sent = runCatching {
                val spaceSender = sendToSpace
                if (spaceSender != null) {
                    val targetPage = SharedPage(url = urls.first(), title = page.title, text = page.text, urls = urls)
                    spaceSender(targetPage, device, space?.id)
                } else {
                    urls.all { targetUrl ->
                        val singlePage = SharedPage(
                            url = targetUrl,
                            title = if (urls.size == 1) page.title else "",
                            text = page.text,
                            urls = listOf(targetUrl),
                        )
                        send(singlePage, device)
                    }
                }
            }.getOrDefault(false)
            confirm(if (sent) Message.Sent(device.name, urls.size, space?.name) else Message.CouldNotSend(device.name), sent)
        }
    }

    private fun confirm(message: Message, succeeded: Boolean) {
        phase = Phase.Done(message, succeeded)
        if (succeeded) completions++ else failures++
        scope.launch {
            delay(CONFIRMATION_DELAY_MILLIS)
            finish()
        }
    }

    companion object {
        const val CONFIRMATION_DELAY_MILLIS = 1_400L

        private fun initialSpace(spaces: List<SystemSpace>, selectedId: String?): SystemSpace? =
            spaces.firstOrNull { it.id == selectedId } ?: spaces.firstOrNull { it.isDefault } ?: spaces.firstOrNull()
    }
}
