package com.ardia.blocking

import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.EOFException
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.nio.file.StandardOpenOption
import java.util.zip.CRC32
import java.util.zip.CheckedOutputStream

internal object CompiledListFile {
    const val FORMAT = 8
    private const val MAGIC = 0x41524442
    private const val MAX_FILE_BYTES = 96L * 1024 * 1024
    private const val MAX_TEXT_BYTES = 1 shl 20
    private const val MAX_TEXTS_PER_RULE = FilterParser.MAX_LINE_LENGTH + 1

    fun write(file: File, list: ParsedFilterList, sourceSize: Long, sourceModified: Long, regexPolicy: Int = ListRegex.POLICY) {
        val targetPath = file.toPath()
        if (Files.isSymbolicLink(targetPath)) throw IOException("refusing symlink ${file.name}")
        val parent = file.parentFile ?: throw IOException("missing parent for ${file.name}")
        if (Files.isSymbolicLink(parent.toPath())) throw IOException("refusing symlink ${parent.name}")
        parent.mkdirs()
        val temporary = Files.createTempFile(parent.toPath(), file.name + ".", ".tmp").toFile()
        try {
            FileOutputStream(temporary).use { raw ->
                val checked = CheckedOutputStream(raw, CRC32())
                val out = DataOutputStream(BufferedOutputStream(checked, 64 * 1024))
                writeBody(out, list, sourceSize, sourceModified, regexPolicy)
                out.flush()
                val crc = checked.checksum.value
                val trailer = DataOutputStream(raw)
                trailer.writeLong(crc)
                trailer.flush()
                raw.fd.sync()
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

    fun read(file: File, expectedId: String, sourceSize: Long, sourceModified: Long, budget: ListBudget = ListBudget(), regexPolicy: Int = ListRegex.POLICY): ParsedFilterList? {
        if (Files.isSymbolicLink(file.toPath()) || file.parentFile?.let { Files.isSymbolicLink(it.toPath()) } == true || !file.isFile) return null
        return try {
            FileInputStream(file).use { stream ->
                val length = stream.channel.size()
                if (length < 40 || length > MAX_FILE_BYTES) return null
                if (!checksumMatches(stream, length)) return null
                stream.channel.position(0)
                val input = DataInputStream(BufferedInputStream(stream, 64 * 1024))
                Reader(input, length - 8, budget).list(expectedId, sourceSize, sourceModified, regexPolicy)
            }
        } catch (error: IOException) {
            null
        } catch (error: IllegalArgumentException) {
            null
        } catch (error: IndexOutOfBoundsException) {
            null
        } catch (error: OutOfMemoryError) {
            null
        }
    }

    private fun checksumMatches(stream: FileInputStream, length: Long): Boolean {
        val crc = CRC32()
        val buffer = ByteArray(64 * 1024)
        var remaining = length - 8
        while (remaining > 0) {
            val read = stream.read(buffer, 0, minOf(buffer.size.toLong(), remaining).toInt())
            if (read < 0) return false
            crc.update(buffer, 0, read)
            remaining -= read
        }
        val trailer = ByteArray(8)
        var offset = 0
        while (offset < trailer.size) {
            val read = stream.read(trailer, offset, trailer.size - offset)
            if (read < 0) return false
            offset += read
        }
        return ByteBuffer.wrap(trailer).long == crc.value
    }

    private fun writeBody(out: DataOutputStream, list: ParsedFilterList, sourceSize: Long, sourceModified: Long, regexPolicy: Int) {
        out.writeInt(MAGIC)
        out.writeInt(FORMAT)
        out.writeInt(regexPolicy)
        out.writeLong(sourceSize)
        out.writeLong(sourceModified)
        out.writeText(list.id)
        out.writeInt(list.convertedLines)
        out.writeInt(list.skippedLines)
        out.writeInt(list.skipped.size)
        for ((reason, count) in list.skipped) {
            out.writeInt(reason.ordinal)
            out.writeInt(count)
        }
        out.writeInt(list.network.size)
        for (filter in list.network) {
            var flags = 0
            if (filter.isException) flags = flags or 1
            if (filter.isImportant) flags = flags or 2
            if (filter.matchCase) flags = flags or 4
            if (filter.anchorEnd) flags = flags or 8
            if (filter.isRegex) flags = flags or 16
            if (filter.host != null) flags = flags or 32
            out.writeByte(flags)
            out.writeByte(filter.party)
            out.writeByte(filter.anchor)
            out.writeInt(filter.typeMask)
            out.writeText(filter.key)
            filter.host?.let { out.writeText(it) }
            out.writeText(filter.pattern)
            out.writeTexts(filter.includeDomains)
            out.writeTexts(filter.excludeDomains)
        }
        out.writeInt(list.cosmetic.size)
        for (filter in list.cosmetic) {
            out.writeBoolean(filter.isException)
            out.writeText(filter.selector)
            out.writeTexts(filter.includeDomains)
            out.writeTexts(filter.excludeDomains)
        }
        out.writeTexts(list.badfilters.toList())
        out.writeTexts(list.documentAllows)
        out.writeTexts(list.elemhideAllows)
        out.writeTexts(list.genericHideAllows)
        val scriptlets = list.scriptlets
        out.writeInt(scriptlets.bodies.size)
        scriptlets.bodies.forEach { out.writeTexts(it) }
        out.writeIndices(scriptlets.hosts)
        out.writeIndices(scriptlets.exceptions)
        out.writeTexts(list.regexOverBudget.toList())
    }

    private fun DataOutputStream.writeIndices(map: Map<String, List<Int>>) {
        writeInt(map.size)
        for ((host, indices) in map) {
            writeText(host)
            writeInt(indices.size)
            indices.forEach { writeInt(it) }
        }
    }

    private fun DataOutputStream.writeText(text: String) {
        val bytes = text.toByteArray(Charsets.UTF_8)
        writeInt(bytes.size)
        write(bytes)
    }

    private fun DataOutputStream.writeTexts(texts: List<String>) {
        writeInt(texts.size)
        texts.forEach { writeText(it) }
    }

    private class Reader(private val input: DataInputStream, private val payloadBytes: Long, private val budget: ListBudget) {
        private var consumed = 0L
        private var buffer = ByteArray(256)
        private var units = 0
        private var chars = 0L

        fun list(expectedId: String, sourceSize: Long, sourceModified: Long, regexPolicy: Int): ParsedFilterList? {
            if (int() != MAGIC || int() != FORMAT || int() != regexPolicy) return null
            if (long() != sourceSize || long() != sourceModified) return null
            val id = text(counted = false)
            if (id != expectedId) return null
            val converted = count(Int.MAX_VALUE)
            val skippedLines = count(Int.MAX_VALUE)
            val skipped = HashMap<SkipReason, Int>()
            repeat(count(SkipReason.entries.size)) {
                val reason = SkipReason.entries.getOrNull(int()) ?: throw EOFException("bad reason")
                skipped[reason] = count(Int.MAX_VALUE)
            }
            val networkCount = count(budget.maxRulesPerList)
            val network = ArrayList<NetworkFilter>(minOf(networkCount, 4096))
            var unindexedRegex = 0
            repeat(networkCount) {
                val flags = byte()
                val party = byte()
                val anchor = byte()
                if (party !in 0..2 || anchor !in 0..2 || flags and 0x3F.inv() != 0) throw EOFException("bad flags")
                val typeMask = int()
                val key = text()
                val host = if (flags and 32 != 0) text().also { if (it.isEmpty() || it.length > 253) throw EOFException("bad host") } else null
                val pattern = text()
                val includeDomains = texts(MAX_TEXTS_PER_RULE)
                val excludeDomains = texts(MAX_TEXTS_PER_RULE)
                if (includeDomains.any { it.length > 253 } || excludeDomains.any { it.length > 253 }) return null
                val filter = NetworkFilter(
                    key = key,
                    isException = flags and 1 != 0,
                    isImportant = flags and 2 != 0,
                    matchCase = flags and 4 != 0,
                    party = party,
                    typeMask = typeMask and RequestType.EVERYTHING,
                    anchor = anchor,
                    anchorEnd = flags and 8 != 0,
                    host = host,
                    pattern = pattern,
                    isRegex = flags and 16 != 0,
                    includeDomains = includeDomains,
                    excludeDomains = excludeDomains,
                )
                if (filter.isRegex) {
                    if (filter.pattern.isEmpty() || filter.pattern.length > ListRegex.MAX_SOURCE_LENGTH) return null
                    if (ListRegex.isUnindexed(filter) && ++unindexedRegex > ListRegex.MAX_UNINDEXED_PER_LIST) return null
                } else if (filter.pattern.length > FilterParser.MAX_PATTERN_LENGTH) {
                    return null
                }
                spend()
                network += filter
            }
            val cosmeticCount = count(budget.maxRulesPerList)
            val cosmetic = ArrayList<CosmeticFilter>(minOf(cosmeticCount, 4096))
            repeat(cosmeticCount) {
                val isException = when (byte()) {
                    0 -> false
                    1 -> true
                    else -> throw EOFException("bad flag")
                }
                val selector = text()
                if (!FilterParser.isValidSelector(selector)) return null
                val includeDomains = texts(MAX_TEXTS_PER_RULE)
                val excludeDomains = texts(MAX_TEXTS_PER_RULE)
                if (includeDomains.any { it.length > 253 } || excludeDomains.any { it.length > 253 }) return null
                cosmetic += CosmeticFilter(selector, isException, includeDomains, excludeDomains)
                spend()
            }
            val badfilters = texts().toSet()
            val documentAllows = texts()
            val elemhideAllows = texts()
            val genericHideAllows = texts()
            if (documentAllows.any { it.length > 253 } || elemhideAllows.any { it.length > 253 } || genericHideAllows.any { it.length > 253 }) return null
            repeat(badfilters.size + documentAllows.size + elemhideAllows.size + genericHideAllows.size) { spend() }
            val bodies = List(count(budget.maxRulesPerList)) { texts(MAX_TEXTS_PER_RULE).also { spend() } }
            val scriptlets = ScriptletTable.restore(bodies, indices(), indices()) ?: return null
            if (!ScriptletTable.trusts(id) && !scriptlets.isEmpty) return null
            val regexOverBudget = texts().toSet()
            repeat(regexOverBudget.size) { spend() }
            if (consumed != payloadBytes) return null
            return ParsedFilterList(
                id, converted, skippedLines, network, cosmetic, badfilters, documentAllows, elemhideAllows, genericHideAllows, skipped, units, chars, scriptlets, regexOverBudget,
            )
        }

        private fun spend() {
            units++
            if (units > budget.maxRulesPerList || chars > budget.maxCharsPerList) throw EOFException("over budget")
        }

        private fun take(bytes: Int) {
            consumed += bytes
            if (consumed > payloadBytes) throw EOFException("past the payload")
        }

        private fun byte(): Int {
            take(1)
            return input.readUnsignedByte()
        }

        private fun int(): Int {
            take(4)
            return input.readInt()
        }

        private fun long(): Long {
            take(8)
            return input.readLong()
        }

        private fun count(max: Int): Int {
            val value = int()
            if (value < 0 || value > max) throw EOFException("bad count")
            return value
        }

        fun text(counted: Boolean = true): String {
            val size = int()
            if (size < 0 || size > MAX_TEXT_BYTES || consumed + size > payloadBytes) throw EOFException("bad length")
            take(size)
            if (buffer.size < size) buffer = ByteArray(maxOf(size, buffer.size * 2))
            input.readFully(buffer, 0, size)
            val text = String(buffer, 0, size, Charsets.UTF_8)
            if (counted) chars += text.length
            return text
        }

        fun indices(): Map<String, List<Int>> {
            val map = LinkedHashMap<String, List<Int>>()
            repeat(count(budget.maxRulesPerList)) {
                val host = text()
                map[host] = List(count(budget.maxRulesPerList)) { int().also { spend() } }
            }
            return map
        }

        fun texts(max: Int = budget.maxRulesPerList): List<String> {
            val count = count(max)
            if (count == 0) return emptyList()
            if (consumed + count * 4L > payloadBytes) throw EOFException("bad count")
            return List(count) { text() }
        }
    }
}
