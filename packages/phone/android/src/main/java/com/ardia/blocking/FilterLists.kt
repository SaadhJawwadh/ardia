package com.ardia.blocking

import java.io.File
import java.io.IOException
import java.net.URI
import java.util.Locale
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer

class FilterLists(
    val directory: File,
    private val store: BlockingStore,
    private val downloader: FilterListDownloader,
    private val languages: List<String> = listOf(Locale.getDefault().toLanguageTag()),
    private val isMobile: Boolean = true,
    val catalog: FilterListCatalog = FilterListCatalog.bundled,
    private val clock: () -> Long = System::currentTimeMillis,
    private val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
    private val workDispatcher: CoroutineDispatcher = BlockingWorker.dispatcher,
    val budget: ListBudget = ListBudget(),
) {
    private val serial = Dispatchers.Default.limitedParallelism(1)
    private val downloadLock = Mutex()
    private val buildLock = Mutex()
    private var selection: MutableSet<String>
    private var custom: MutableList<CustomFilterList>
    private var myFilters: String
    private var myFiltersResult = MyFiltersResult(0, 0)
    private var record: FilterBuildRecord
    private val states = HashMap<String, FilterListState>()
    private var isUpdating = false
    private var isOffline = false
    private var lastUpdated: Long?
    private var buildError: String? = null
    private val buildFailures = HashSet<String>()
    private var building: Deferred<Unit>? = null
    private var needsBuild = false
    private var revision = 0L
    private val loaded = HashMap<String, ParsedFilterList>()

    var isDemo = false
        private set

    private val mutableState = MutableStateFlow(FilterListsState())
    private val mutableCompiled = MutableStateFlow<CompiledFilters?>(null)

    val state: StateFlow<FilterListsState> = mutableState.asStateFlow()
    val compiled: StateFlow<CompiledFilters?> = mutableCompiled.asStateFlow()

    var lastBuildStats = BuildStats(0, 0, 0)
        private set

    data class BuildStats(val reused: Int, val parsed: Int, val millis: Long)

    init {
        val saved = store.strings(KEY_SELECTION)
        selection = if (saved != null) {
            saved.filter(::isSafeId).toMutableSet()
        } else {
            catalog.defaultSelection(languages, isMobile).toMutableSet().also { store.setStrings(KEY_SELECTION, it.sorted()) }
        }
        if (isMobile && store.boolean(KEY_PHONE_DEFAULTS) != true) {
            if (selection.removeAll(FilterListCatalog.OVER_PHONE_BUDGET)) store.setStrings(KEY_SELECTION, selection.sorted())
            store.setBoolean(KEY_PHONE_DEFAULTS, true)
        }
        custom = store.string(KEY_CUSTOM)?.let { text ->
            runCatching { blockingJson.decodeFromString(ListSerializer(CustomFilterList.serializer()), text) }.getOrNull()
        }.orEmpty().filter { isSafeCustomId(it.id) }.toMutableList()
        myFilters = store.string(KEY_MINE)?.takeIf { it.length <= MAX_LIST_BYTES }.orEmpty()
        record = FilterListFiles.loadRecord(recordFile)
        lastUpdated = record.lists.values.mapNotNull { it.downloadedAt }.maxOrNull()
        publish()
    }

    val recordFile: File get() = File(directory, "filters.json")

    fun sourceFile(id: String): File = File(File(directory, "Lists"), "$id.txt")

    internal fun compiledFile(id: String): File = File(File(directory, "Compiled"), "$id.bin")

    fun list(id: String): FilterListInfo? = mutableState.value.list(id)

    fun setEnabled(id: String, enabled: Boolean): Job = scope.launch(serial) {
        if (!isSafeId(id)) return@launch
        val changed = if (enabled) selection.add(id) else selection.remove(id)
        if (!changed) return@launch
        if (!enabled) {
            states.remove(id)
            buildFailures.remove(id)
        }
        store.setStrings(KEY_SELECTION, selection.sorted())
        publish()
        if (enabled && record.lists[id]?.downloadedAt == null) download(listOf(id), allowExpensive = true, force = false)
        rebuildOnSerial()
    }

    suspend fun updateNow() = withContext(serial) {
        download(enabledIds(), allowExpensive = true, force = true)
        rebuildOnSerial()
    }

    suspend fun updateIfNeeded(now: Long = clock()) = withContext(serial) {
        val due = ArrayList<String>()
        val urgent = ArrayList<String>()
        for (id in enabledIds()) {
            val downloaded = record.lists[id]?.downloadedAt
            if (downloaded == null) {
                urgent += id
                continue
            }
            val interval = updateAfterDays(id) * DAY_MILLIS
            val age = now - downloaded
            if (age >= 2 * interval || age < 0) urgent += id else if (age >= interval) due += id
        }
        val changedUrgent = download(urgent, allowExpensive = true, force = false)
        val changedDue = download(due, allowExpensive = false, force = false)
        if (changedUrgent || changedDue || (loaded.isEmpty() && enabledIds().isNotEmpty())) rebuildOnSerial()
    }

    suspend fun addList(url: String): String? = try {
        addCustomList(url)
        null
    } catch (error: FilterListException) {
        error.error.message
    }

    suspend fun addCustomList(url: String): FilterListInfo = withContext(serial) {
        val parsedUrl = runCatching { URI(url.trim()) }.getOrNull()
        val host = parsedUrl?.host
        if (parsedUrl == null || parsedUrl.scheme?.lowercase() != "https" || host.isNullOrEmpty() || !host.contains('.') || !parsedUrl.userInfo.isNullOrEmpty()) {
            throw FilterListException(FilterListError.InvalidAddress)
        }
        val address = parsedUrl.toString()
        val known = catalog.lists.flatMap { it.urls }.toSet() + custom.map { it.url }
        if (address in known) throw FilterListException(FilterListError.AlreadyAdded)
        val id = "custom-" + hash(address).take(12)
        if (isDemo) {
            custom += CustomFilterList(id, address, host)
            selection += id
            record = record.copy(lists = record.lists + (id to FilterListRecord(downloadedAt = clock(), ruleCount = 1240, skipped = 12)))
            publish()
            return@withContext list(id) ?: mutableState.value.lists.last()
        }
        val fetched = try {
            fetch(address, null, allowExpensive = true) ?: throw FilterListException(FilterListError.NotAFilterList)
        } catch (error: FilterListException) {
            throw error
        } catch (error: ResponseTooLargeException) {
            throw FilterListException(FilterListError.TooLarge)
        } catch (error: Exception) {
            throw FilterListException(FilterListError.Unreachable(DownloadMessages.forError(error)))
        }
        val parsed = withContext(workDispatcher) {
            try {
                FilterParser.parse(fetched.text, id, budget.maxRulesPerList, budget.maxCharsPerList)
            } catch (error: FilterListTooLargeException) {
                null
            } catch (error: OutOfMemoryError) {
                null
            }
        } ?: throw FilterListException(FilterListError.TooLarge)
        if (parsed.convertedLines == 0) throw FilterListException(FilterListError.NotAFilterList)
        val title = title(fetched.text) ?: host
        buildLock.withLock {
            try {
                withContext(Dispatchers.IO) {
                    writeText(sourceFile(id), fetched.text)
                    compiledFile(id).delete()
                }
            } catch (error: IOException) {
                throw FilterListException(FilterListError.Unreachable(DownloadMessages.GENERIC))
            }
            record = record.copy(
                lists = record.lists + (
                    id to FilterListRecord(fetched.etag, fetched.lastModified, clock(), ruleCount = 0, skipped = parsed.skippedLines.coerceAtLeast(0))
                    ),
            )
            custom += CustomFilterList(id, address, title)
            selection += id
            saveCustom()
            store.setStrings(KEY_SELECTION, selection.sorted())
            saveRecord()
        }
        publish()
        rebuildOnSerial()
        list(id) ?: mutableState.value.lists.last()
    }

    fun removeList(id: String): Job = scope.launch(serial) {
        if (custom.none { it.id == id }) return@launch
        buildLock.withLock {
            custom.removeAll { it.id == id }
            selection.remove(id)
            states.remove(id)
            buildFailures.remove(id)
            record = record.copy(lists = record.lists - id)
            withContext(Dispatchers.IO) {
                sourceFile(id).delete()
                compiledFile(id).delete()
            }
            loaded.remove(id)
            saveCustom()
            store.setStrings(KEY_SELECTION, selection.sorted())
            saveRecord()
        }
        publish()
        rebuildOnSerial()
    }

    suspend fun applyMyFilters(text: String): MyFiltersResult = withContext(serial) {
        if (text.length > MAX_LIST_BYTES) {
            myFiltersResult = MyFiltersResult(0, 0, isTooLarge = true)
            publish()
            return@withContext myFiltersResult
        }
        myFilters = text
        store.setString(KEY_MINE, text)
        val parsed = withContext(workDispatcher) { FilterListFiles.parseMine(text, budget) }
        myFiltersResult = parsed?.let { MyFiltersResult(it.convertedLines, it.skippedLines) } ?: MyFiltersResult(0, 0, isTooLarge = true)
        publish()
        rebuildOnSerial()
        myFiltersResult
    }

    suspend fun resetToDefaults() = withContext(serial) {
        buildLock.withLock {
            selection = catalog.defaultSelection(languages, isMobile).toMutableSet()
            for (list in custom) {
                states.remove(list.id)
                buildFailures.remove(list.id)
                withContext(Dispatchers.IO) {
                    sourceFile(list.id).delete()
                    compiledFile(list.id).delete()
                }
                loaded.remove(list.id)
            }
            custom = mutableListOf()
            saveCustom()
            store.setStrings(KEY_SELECTION, selection.sorted())
        }
        publish()
        download(enabledIds().filter { record.lists[it]?.downloadedAt == null }, allowExpensive = true, force = false)
        rebuildOnSerial()
    }

    suspend fun loadCompiled() = withContext(serial) {
        if (isDemo) return@withContext
        buildLock.withLock {
            val ids = enabledIds().filter { FilterListFiles.isExistingRegularFile(sourceFile(it)) }
            val mine = myFilters
            val previous = HashMap(loaded)
            val started = System.nanoTime()
            val output = withContext(workDispatcher) { FilterListFiles.compile(ids, mine, previous, budget, ::sourceFile, ::compiledFile) }
            lastBuildStats = BuildStats(output.reused, output.parsed, (System.nanoTime() - started) / 1_000_000)
            replaceLoaded(output)
            myFiltersResult = output.mine?.let { MyFiltersResult(it.convertedLines, it.skippedLines) } ?: MyFiltersResult(0, 0, output.mineTooLarge)
            for (id in output.tooLarge) {
                states[id] = FilterListState.TooLarge
                buildFailures += id
            }
            for (id in output.failed) {
                states[id] = FilterListState.Failed("Ardia couldn’t use this list’s rules. It keeps the last version that worked.")
                buildFailures += id
            }
            publishCompiled(ids, output.mine)
            publish()
        }
    }

    suspend fun rebuild() = withContext(serial) { rebuildOnSerial() }

    fun seedDemo(states: Map<String, FilterListState>): Job? {
        if (!isDemo) return null
        return scope.launch(serial) {
            this@FilterLists.states.clear()
            this@FilterLists.states.putAll(states)
            isOffline = states.values.contains(FilterListState.Offline)
            isUpdating = states.values.any { it == FilterListState.Downloading || it == FilterListState.Compiling }
            publish()
        }
    }

    private suspend fun rebuildOnSerial() {
        building?.let {
            needsBuild = true
            it.await()
            return
        }
        val task = scope.async(serial) {
            try {
                buildLock.withLock {
                    do {
                        needsBuild = false
                        build()
                    } while (needsBuild)
                }
            } finally {
                building = null
            }
        }
        building = task
        task.await()
    }

    private suspend fun build() {
        if (isDemo) return
        val ids = enabledIds().filter { FilterListFiles.isExistingRegularFile(sourceFile(it)) }
        val signature = buildSignature(ids)
        if (signature == record.signature && (mutableCompiled.value != null || (ids.isEmpty() && myFilters.isEmpty()))) {
            lastBuildStats = BuildStats(ids.size, 0, 0)
            return
        }
        for (id in ids) if (states[id] == null || id in buildFailures) states[id] = FilterListState.Compiling
        publish()
        val started = System.nanoTime()
        val mine = myFilters
        val previous = HashMap(loaded)
        val output = withContext(workDispatcher) { FilterListFiles.compile(ids, mine, previous, budget, ::sourceFile, ::compiledFile) }
        var counts = record.lists
        replaceLoaded(output)
        for ((id, list) in output.lists) {
            val entry = counts[id] ?: FilterListRecord()
            counts = counts + (id to entry.copy(ruleCount = list.convertedLines.coerceAtLeast(0), skipped = list.skippedLines.coerceAtLeast(0)))
        }
        myFiltersResult = output.mine?.let { MyFiltersResult(it.convertedLines, it.skippedLines) } ?: MyFiltersResult(0, 0, output.mineTooLarge)
        val complete = output.failed.isEmpty() && output.tooLarge.isEmpty() && !output.mineTooLarge
        record = record.copy(lists = counts, signature = if (complete) signature else null, builtAt = clock())
        saveRecord()
        for (id in ids) {
            when {
                id !in selection -> {
                    states.remove(id)
                    buildFailures.remove(id)
                }
                id in output.tooLarge -> {
                    states[id] = FilterListState.TooLarge
                    buildFailures += id
                }
                id in output.failed -> {
                    states[id] = FilterListState.Failed("Ardia couldn’t use this list’s rules. It keeps the last version that worked.")
                    buildFailures += id
                }
                id in buildFailures || states[id] == FilterListState.Compiling -> {
                    states.remove(id)
                    buildFailures.remove(id)
                }
            }
        }
        buildError = when {
            output.tooLarge.isNotEmpty() -> "Some lists are too large for Ardia to use. Ardia keeps the last version that worked."
            output.failed.isNotEmpty() -> "Some lists couldn’t be applied. Ardia keeps the last version that worked."
            else -> null
        }
        lastBuildStats = BuildStats(output.reused, output.parsed, (System.nanoTime() - started) / 1_000_000)
        publishCompiled(ids, output.mine)
        publish()
    }

    private fun replaceLoaded(output: FilterCompileOutput) {
        val included = output.lists.map { it.first }.toSet()
        loaded.keys.retainAll(included)
        output.lists.forEach { (id, list) -> loaded[id] = list }
    }

    private fun publishCompiled(ids: List<String>, mine: ParsedFilterList?) {
        val sources = ArrayList<EngineSource>()
        for (id in ids) {
            val list = loaded[id] ?: continue
            sources += EngineSource(list, category(id))
        }
        if (mine != null) sources += EngineSource(mine, null, isOwner = true)
        revision++
        mutableCompiled.value = CompiledFilters(sources, revision)
    }

    private class Fetched(val text: String, val etag: String?, val lastModified: String?)

    private suspend fun download(ids: List<String>, allowExpensive: Boolean, force: Boolean): Boolean = downloadLock.withLock {
        if (ids.isEmpty() || isDemo) return@withLock false
        isUpdating = true
        var changed = false
        var offline = false
        try {
            for (id in ids) {
                if (!isSafeId(id)) continue
                buildFailures.remove(id)
                states[id] = FilterListState.Downloading
                publish()
                var outcome: FilterListState? = FilterListState.Failed(DownloadMessages.GENERIC)
                for (url in sourceUrls(id)) {
                    try {
                        val previous = if (force || !FilterListFiles.isExistingRegularFile(sourceFile(id))) null else record.lists[id]
                        val fetched = fetch(url, previous, allowExpensive)
                        if (fetched == null) {
                            if (previous != null) {
                                buildLock.withLock {
                                    val latest = record.lists[id] ?: previous
                                    record = record.copy(lists = record.lists + (id to latest.copy(downloadedAt = clock())))
                                }
                                outcome = null
                                break
                            }
                            continue
                        }
                        buildLock.withLock {
                            withContext(Dispatchers.IO) {
                                writeText(sourceFile(id), fetched.text)
                                compiledFile(id).delete()
                            }
                            val entry = record.lists[id] ?: FilterListRecord()
                            record = record.copy(
                                lists = record.lists + (id to entry.copy(etag = fetched.etag, lastModified = fetched.lastModified, downloadedAt = clock())),
                            )
                        }
                        changed = true
                        outcome = null
                        break
                    } catch (error: NetworkUnavailableException) {
                        offline = true
                        outcome = FilterListState.Offline
                        break
                    } catch (error: ResponseTooLargeException) {
                        outcome = FilterListState.TooLarge
                    } catch (error: FilterListException) {
                        outcome = if (error.error == FilterListError.TooLarge) FilterListState.TooLarge else FilterListState.Failed(error.error.message)
                    } catch (error: Exception) {
                        outcome = FilterListState.Failed(DownloadMessages.forError(error))
                    }
                }
                if (id in selection) {
                    if (outcome == null) states.remove(id) else states[id] = outcome
                } else {
                    states.remove(id)
                }
            }
        } finally {
            isUpdating = false
        }
        isOffline = offline
        buildLock.withLock { saveRecord() }
        lastUpdated = record.lists.values.mapNotNull { it.downloadedAt }.maxOrNull()
        publish()
        changed
    }

    private suspend fun fetch(url: String, previous: FilterListRecord?, allowExpensive: Boolean): Fetched? {
        val response = downloader.fetch(url, previous?.etag, previous?.lastModified, allowExpensive)
        if (response.status == 304) return null
        if (response.status !in 200..299) throw FilterListException(FilterListError.Unreachable(DownloadMessages.SERVER))
        if (response.body.size >= MAX_LIST_BYTES) throw FilterListException(FilterListError.TooLarge)
        val text = decode(response.body)
        if (!looksLikeFilterList(text)) throw FilterListException(FilterListError.NotAFilterList)
        return Fetched(text, response.etag, response.lastModified)
    }

    private fun buildSignature(ids: List<String>): String {
        val parts = mutableListOf(
            "format=${CompiledListFile.FORMAT}",
            "policy=${ListRegex.POLICY}",
            "budget=${budget.maxRulesPerList}:${budget.maxCharsPerList}:${budget.maxRulesTotal}:${budget.maxCharsTotal}",
            "mine=${hash(myFilters)}",
        )
        for (id in ids) {
            val file = sourceFile(id)
            parts += "$id:${file.length()}:${file.lastModified()}"
        }
        return hash(parts.joinToString("|"))
    }

    private fun isSafeId(id: String): Boolean =
        id.isNotEmpty() && id.length <= 128 && !id.contains('/') && !id.contains('\\') && !id.contains("..") && id.none { it.code < 0x20 }

    private fun isSafeCustomId(id: String): Boolean = id.startsWith("custom-") && id.length > 7 && isSafeId(id)

    private fun enabledIds(): List<String> =
        catalog.lists.map { it.id }.filter { it in selection } + custom.map { it.id }.filter { it in selection }

    private fun sourceUrls(id: String): List<String> =
        catalog.lists.firstOrNull { it.id == id }?.urls ?: custom.firstOrNull { it.id == id }?.let { listOf(it.url) }.orEmpty()

    private fun updateAfterDays(id: String): Long = (catalog.lists.firstOrNull { it.id == id }?.updateAfter ?: 5).toLong()

    internal fun category(id: String): BlockingCategory = catalog.lists.firstOrNull { it.id == id }?.category ?: BlockingCategory.ADS

    private fun publish() {
        val defaults = catalog.defaultSelection(languages, isMobile)
        val catalogLists = catalog.lists.map { entry ->
            val saved = record.lists[entry.id]
            FilterListInfo(
                id = entry.id,
                title = entry.title,
                group = FilterListGroup.fromCatalogGroup(if (entry.group2 == "cookies") "cookies" else entry.group),
                category = entry.category,
                sourceUrl = entry.urls.firstOrNull(),
                supportUrl = entry.supportURL,
                languages = entry.lang.orEmpty(),
                isEnabled = entry.id in selection,
                isDefault = entry.id in defaults,
                isCustom = false,
                ruleCount = (saved?.ruleCount ?: 0).coerceAtLeast(0),
                skippedCount = (saved?.skipped ?: 0).coerceAtLeast(0),
                updatedAt = saved?.downloadedAt,
                state = states[entry.id] ?: FilterListState.Ready,
            )
        }
        val customLists = custom.map { list ->
            val saved = record.lists[list.id]
            FilterListInfo(
                id = list.id,
                title = list.title,
                group = FilterListGroup.CUSTOM,
                category = BlockingCategory.ADS,
                sourceUrl = list.url,
                supportUrl = null,
                languages = emptyList(),
                isEnabled = list.id in selection,
                isDefault = false,
                isCustom = true,
                ruleCount = (saved?.ruleCount ?: 0).coerceAtLeast(0),
                skippedCount = (saved?.skipped ?: 0).coerceAtLeast(0),
                updatedAt = saved?.downloadedAt,
                state = states[list.id] ?: FilterListState.Ready,
            )
        }
        mutableState.value = FilterListsState(
            lists = catalogLists + customLists,
            isUpdating = isUpdating,
            isOffline = isOffline,
            lastUpdated = lastUpdated,
            myFilters = myFilters,
            myFiltersResult = myFiltersResult,
            buildError = buildError,
        )
    }

    private fun saveCustom() = store.setString(KEY_CUSTOM, blockingJson.encodeToString(ListSerializer(CustomFilterList.serializer()), custom))

    private fun saveRecord() = FilterListFiles.saveRecord(recordFile, record)

    companion object {
        const val MY_FILTERS_ID = "my-filters"
        const val KEY_SELECTION = "filters.selection"
        const val KEY_CUSTOM = "filters.custom"
        const val KEY_MINE = "filters.myFilters"
        const val KEY_PHONE_DEFAULTS = "filters.phoneDefaults"
        const val MAX_LIST_BYTES = 16_000_000
        private const val DAY_MILLIS = 86_400_000L

        private val offlineDownloader = object : FilterListDownloader {
            override suspend fun fetch(url: String, etag: String?, lastModified: String?, allowExpensive: Boolean): FetchResponse =
                throw NetworkUnavailableException()
        }

        fun demo(directory: File, store: BlockingStore, scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)): FilterLists {
            val now = System.currentTimeMillis()
            val lists = FilterLists(
                directory, store, offlineDownloader, languages = listOf("en-US"), isMobile = true, scope = scope,
            )
            lists.isDemo = true
            lists.record = FilterBuildRecord(FilterListFiles.demoRecords(lists.catalog, now))
            lists.lastUpdated = now - 3_600_000
            lists.publish()
            return lists
        }

        fun looksLikeFilterList(text: String): Boolean = FilterListFiles.looksLikeFilterList(text)

        fun title(text: String): String? = FilterListFiles.title(text)

        fun hash(text: String): String = FilterListFiles.hash(text)

        internal fun decode(bytes: ByteArray): String = FilterListFiles.decode(bytes)

        internal fun writeText(file: File, text: String) = FilterListFiles.writeText(file, text)
    }
}
