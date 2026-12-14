package com.ardia.blocking

import java.net.URI
import kotlinx.serialization.Serializable

enum class RequestType(internal val bit: Int) {
    DOCUMENT(1),
    SUBDOCUMENT(2),
    SCRIPT(4),
    IMAGE(8),
    STYLESHEET(16),
    FONT(32),
    MEDIA(64),
    XHR(128),
    WEBSOCKET(256),
    PING(512),
    OTHER(1024),
    POPUP(2048),
    UNKNOWN(0),
    ;

    companion object {
        internal const val SUBRESOURCES = 2 or 4 or 8 or 16 or 32 or 64 or 128 or 256 or 512 or 1024
        internal const val EVERYTHING = SUBRESOURCES or 1 or 2048
    }
}

enum class SkipReason {
    UNSUPPORTED_OPTION,
    UNSUPPORTED_COSMETIC,
    INVALID_SELECTOR,
    INVALID_DOMAIN,
    UNSUPPORTED_PATTERN,
    TOO_BROAD,
    NEVER_APPLIES,
    UNSUPPORTED_REGEX,
    UNINDEXED_REGEX,
    REGEX_OVER_BUDGET,
}

internal object Party {
    const val ANY = 0
    const val THIRD = 1
    const val FIRST = 2
}

internal object Anchor {
    const val NONE = 0
    const val START = 1
    const val HOST = 2
}

internal class NetworkFilter(
    val key: String,
    val isException: Boolean,
    val isImportant: Boolean,
    val matchCase: Boolean,
    val party: Int,
    val typeMask: Int,
    val anchor: Int,
    val anchorEnd: Boolean,
    val host: String?,
    val pattern: String,
    val isRegex: Boolean,
    val includeDomains: List<String>,
    val excludeDomains: List<String>,
) {
    val restrictsType: Boolean get() = (typeMask and RequestType.SUBRESOURCES) != RequestType.SUBRESOURCES
}

internal class CosmeticFilter(
    val selector: String,
    val isException: Boolean,
    val includeDomains: List<String>,
    val excludeDomains: List<String>,
)

class ParsedFilterList internal constructor(
    val id: String,
    val convertedLines: Int,
    val skippedLines: Int,
    internal val network: List<NetworkFilter>,
    internal val cosmetic: List<CosmeticFilter>,
    internal val badfilters: Set<String>,
    internal val documentAllows: List<String>,
    internal val elemhideAllows: List<String>,
    internal val genericHideAllows: List<String>,
    val skipped: Map<SkipReason, Int>,
    internal val ruleUnits: Int = 0,
    internal val textChars: Long = 0,
    internal val scriptlets: ScriptletTable = ScriptletTable(),
    internal val regexOverBudget: Set<String> = emptySet(),
) {
    val networkRuleCount: Int get() = network.size
    val cosmeticRuleCount: Int get() = cosmetic.size

    companion object {
        fun empty(id: String) = ParsedFilterList(id, 0, 0, emptyList(), emptyList(), emptySet(), emptyList(), emptyList(), emptyList(), emptyMap())
    }
}

sealed class FilterListState {
    data object Ready : FilterListState()

    data object Downloading : FilterListState()

    data object Compiling : FilterListState()

    data class Failed(val message: String) : FilterListState()

    data object Offline : FilterListState()

    data object TooLarge : FilterListState()
}

data class FilterListInfo(
    val id: String,
    val title: String,
    val group: FilterListGroup,
    val category: BlockingCategory,
    val sourceUrl: String?,
    val supportUrl: String?,
    val languages: List<String>,
    val isEnabled: Boolean,
    val isDefault: Boolean,
    val isCustom: Boolean,
    val ruleCount: Int,
    val skippedCount: Int,
    val updatedAt: Long?,
    val state: FilterListState,
)

data class MyFiltersResult(val ruleCount: Int, val skippedCount: Int, val isTooLarge: Boolean = false)

data class FilterListsState(
    val lists: List<FilterListInfo> = emptyList(),
    val isUpdating: Boolean = false,
    val isOffline: Boolean = false,
    val lastUpdated: Long? = null,
    val myFilters: String = "",
    val myFiltersResult: MyFiltersResult = MyFiltersResult(0, 0),
    val buildError: String? = null,
) {
    val enabledLists: List<FilterListInfo> get() = lists.filter { it.isEnabled }
    val customListCount: Int get() = lists.count { it.isCustom }
    val enabledRuleCount: Int
        get() {
            var total = myFiltersResult.ruleCount.toLong().coerceAtLeast(0L)
            for (list in enabledLists) total += list.ruleCount.toLong().coerceAtLeast(0L)
            return minOf(total, Int.MAX_VALUE.toLong()).toInt()
        }

    fun list(id: String): FilterListInfo? = lists.firstOrNull { it.id == id }
}

sealed class FilterListError(val message: String) {
    data object InvalidAddress : FilterListError("Enter an address that starts with https://.")

    data object AlreadyAdded : FilterListError("This list is already in your lists.")

    class Unreachable(reason: String) : FilterListError(reason)

    data object TooLarge : FilterListError("This list is too large for Ardia to use.")

    data object NotAFilterList : FilterListError("This doesn’t look like a filter list. Check the address and try again.")
}

class FilterListException(val error: FilterListError) : Exception(error.message)

@Serializable
internal data class CustomFilterList(val id: String, val url: String, val title: String)

@Serializable
internal data class FilterListRecord(
    val etag: String? = null,
    val lastModified: String? = null,
    val downloadedAt: Long? = null,
    val ruleCount: Int = 0,
    val skipped: Int = 0,
)

@Serializable
internal data class FilterBuildRecord(
    val lists: Map<String, FilterListRecord> = emptyMap(),
    val builtAt: Long? = null,
    val signature: String? = null,
)

class CompiledFilters internal constructor(val sources: List<EngineSource>, val revision: Long)

object FilterListAddress {
    sealed class Validation {
        data class Valid(val address: String) : Validation()

        data class Invalid(val message: String) : Validation()

        val url: String? get() = (this as? Valid)?.address
    }

    fun validate(text: String): Validation {
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return Validation.Invalid("Enter the list’s address.")
        val uri = runCatching { URI(trimmed) }.getOrNull()
        val scheme = uri?.scheme?.lowercase()
        val host = uri?.host
        if (uri == null || (scheme != "https" && scheme != "http") || host == null || !host.contains('.') || !uri.userInfo.isNullOrEmpty()) {
            return Validation.Invalid(FilterListError.InvalidAddress.message)
        }
        return Validation.Valid(trimmed)
    }
}
