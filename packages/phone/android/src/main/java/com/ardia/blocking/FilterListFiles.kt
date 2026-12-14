package com.ardia.blocking

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.nio.file.StandardOpenOption
import java.security.MessageDigest

internal class FilterCompileOutput(
    val lists: List<Pair<String, ParsedFilterList>>,
    val mine: ParsedFilterList?,
    val failed: Set<String>,
    val tooLarge: Set<String>,
    val mineTooLarge: Boolean,
    val reused: Int,
    val parsed: Int,
)

internal object FilterListFiles {
    private const val MAX_RECORD_BYTES = 4_000_000L

    fun isExistingRegularFile(file: File): Boolean =
        !Files.isSymbolicLink(file.toPath()) &&
            file.parentFile?.let { !Files.isSymbolicLink(it.toPath()) } != false &&
            file.isFile

    fun compile(
        ids: List<String>,
        mine: String,
        previous: Map<String, ParsedFilterList>,
        budget: ListBudget,
        sourceFile: (String) -> File,
        compiledFile: (String) -> File,
    ): FilterCompileOutput {
        val lists = ArrayList<Pair<String, ParsedFilterList>>()
        val failed = HashSet<String>()
        val tooLarge = HashSet<String>()
        var reused = 0
        var parsedCount = 0
        var rules = 0
        var chars = 0L
        for (id in ids) {
            val limit = budget.copy(
                maxRulesPerList = minOf(budget.maxRulesPerList, budget.maxRulesTotal - rules),
                maxCharsPerList = minOf(budget.maxCharsPerList, budget.maxCharsTotal - chars),
            )
            val keepPrevious = { previous[id]?.takeIf { it.ruleUnits <= limit.maxRulesPerList && it.textChars <= limit.maxCharsPerList } }
            val source = sourceFile(id)
            if (!isExistingRegularFile(source)) {
                failed += id
                keepPrevious()?.let {
                    lists += id to it
                    rules += it.ruleUnits
                    chars += it.textChars
                }
                continue
            }
            val size = source.length()
            val modified = source.lastModified()
            var list = if (limit.maxRulesPerList > 0 && limit.maxCharsPerList > 0) CompiledListFile.read(compiledFile(id), id, size, modified, limit) else null
            if (list != null) {
                reused++
            } else {
                list = try {
                    if (limit.maxRulesPerList <= 0 || limit.maxCharsPerList <= 0) throw FilterListTooLargeException(id)
                    val parsed = source.bufferedReader(Charsets.UTF_8).use { FilterParser.parse(it, id, limit.maxRulesPerList, limit.maxCharsPerList) }
                    parsedCount++
                    runCatching { CompiledListFile.write(compiledFile(id), parsed, size, modified) }
                    parsed
                } catch (error: FilterListTooLargeException) {
                    tooLarge += id
                    keepPrevious()
                } catch (error: OutOfMemoryError) {
                    tooLarge += id
                    keepPrevious()
                } catch (error: IOException) {
                    failed += id
                    keepPrevious()
                }
            }
            if (list != null) {
                lists += id to list
                rules += list.ruleUnits
                chars += list.textChars
            }
        }
        val owner = if (mine.isBlank()) null else parseMine(mine, budget)
        return FilterCompileOutput(lists, owner, failed, tooLarge, mineTooLarge = !mine.isBlank() && owner == null, reused, parsedCount)
    }

    fun parseMine(text: String, budget: ListBudget): ParsedFilterList? = try {
        FilterParser.parse(text, FilterLists.MY_FILTERS_ID, budget.maxRulesPerList, budget.maxCharsPerList)
    } catch (error: FilterListTooLargeException) {
        null
    } catch (error: OutOfMemoryError) {
        null
    }

    fun loadRecord(recordFile: File): FilterBuildRecord {
        if (!isExistingRegularFile(recordFile) || recordFile.length() > MAX_RECORD_BYTES) return FilterBuildRecord()
        val loaded = runCatching { blockingJson.decodeFromString(FilterBuildRecord.serializer(), recordFile.readText()) }.getOrNull()
            ?: return FilterBuildRecord()
        val sanitized = loaded.lists.mapValues { (_, entry) ->
            entry.copy(ruleCount = entry.ruleCount.coerceAtLeast(0), skipped = entry.skipped.coerceAtLeast(0))
        }
        return loaded.copy(lists = sanitized)
    }

    fun saveRecord(recordFile: File, record: FilterBuildRecord) {
        runCatching { writeText(recordFile, blockingJson.encodeToString(FilterBuildRecord.serializer(), record)) }
    }

    fun looksLikeFilterList(text: String): Boolean {
        val head = text.take(200_000)
        if (head.indexOf('\u0000') >= 0) return false
        val trimmed = head.trimStart { it == '\uFEFF' || it.isWhitespace() }
        if (trimmed.startsWith("<!doctype", ignoreCase = true) || trimmed.startsWith("<html", ignoreCase = true) || trimmed.startsWith("<?xml", ignoreCase = true)) {
            return false
        }
        if (head.contains("[Adblock") || head.contains("! Title:")) return true
        if (head.contains("<html", ignoreCase = true) || head.contains("<!doctype", ignoreCase = true)) return false
        var rules = 0
        for (line in head.lineSequence()) {
            if (line.startsWith("||") || line.contains("##") || line.startsWith("@@") || line.startsWith("0.0.0.0 ") || line.startsWith("127.0.0.1 ")) rules++
            if (rules >= 3) break
        }
        return rules >= 1
    }

    fun title(text: String): String? {
        for (line in text.take(4000).lineSequence()) {
            if (line.startsWith("! Title:")) return line.removePrefix("! Title:").trim().ifEmpty { null }
        }
        return null
    }

    fun hash(text: String): String =
        MessageDigest.getInstance("SHA-256").digest(text.toByteArray(Charsets.UTF_8)).joinToString("") { "%02x".format(it) }

    fun decode(bytes: ByteArray): String {
        val text = try {
            Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(bytes))
                .toString()
        } catch (error: CharacterCodingException) {
            String(bytes, Charsets.ISO_8859_1)
        }
        return if (text.startsWith('\uFEFF')) text.substring(1) else text
    }

    fun writeText(file: File, text: String) {
        val targetPath = file.toPath()
        if (Files.isSymbolicLink(targetPath)) throw IOException("refusing symlink ${file.name}")
        val parent = file.parentFile ?: throw IOException("missing parent for ${file.name}")
        if (Files.isSymbolicLink(parent.toPath())) throw IOException("refusing symlink ${parent.name}")
        parent.mkdirs()
        val temporary = Files.createTempFile(parent.toPath(), file.name + ".", ".tmp").toFile()
        try {
            FileOutputStream(temporary).use { out ->
                out.write(text.toByteArray(Charsets.UTF_8))
                out.flush()
                out.fd.sync()
            }
            try {
                Files.move(temporary.toPath(), targetPath, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
            } catch (unsupported: AtomicMoveNotSupportedException) {
                Files.move(temporary.toPath(), targetPath, StandardCopyOption.REPLACE_EXISTING)
            }
            runCatching { FileChannel.open(parent.toPath(), StandardOpenOption.READ).use { it.force(true) } }
        } finally {
            temporary.delete()
        }
    }

    fun demoRecords(catalog: FilterListCatalog, now: Long): Map<String, FilterListRecord> {
        val counts = mapOf(
            "ublock-filters" to (9460 to 14490), "ublock-badware" to (4375 to 628), "ublock-privacy" to (1115 to 741),
            "ublock-unbreak" to (1954 to 617), "ublock-quick-fixes" to (239 to 265), "adguard-mobile" to (7015 to 927),
            "easylist" to (84792 to 1001), "easyprivacy" to (56280 to 103), "urlhaus-1" to (77295 to 0),
            "fanboy-cookiemonster" to (25393 to 2767), "plowe-0" to (3563 to 0),
        )
        val records = HashMap<String, FilterListRecord>()
        catalog.lists.forEachIndexed { offset, entry ->
            val count = counts[entry.id] ?: ((2000 + (offset * 7919) % 30000) to ((offset * 131) % 900))
            records[entry.id] = FilterListRecord(downloadedAt = now - (3600 + offset * 1700) * 1000L, ruleCount = count.first, skipped = count.second)
        }
        return records
    }
}
