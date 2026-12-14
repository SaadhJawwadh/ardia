package com.ardia.browser.android

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import com.ardia.phone.PhoneSystemLinks
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path

object LocalHtmlAccess {
    const val MAX_BYTES = 5 * 1024 * 1024
    const val LOCAL_BASE_URL = "https://local.invalid/"
    private const val BUFFER_BYTES = 16 * 1024
    private const val DEFAULT_TITLE = "Local Page"
    private val ALLOWED_MIME_TYPES = setOf("text/html", "application/xhtml+xml")
    private val GENERIC_MIME_TYPES = setOf("application/octet-stream", "*/*")
    private val ALLOWED_EXTENSIONS = setOf("html", "htm", "xhtml")
    private val ALLOWED_ROOT_SYMLINKS = setOf("/var", "/tmp", "/sdcard")

    fun reader(context: Context): PhoneSystemLinks.LocalHtmlReader =
        PhoneSystemLinks.LocalHtmlReader { uri, mimeType -> read(context, uri, mimeType) }

    fun read(context: Context, uri: Uri, explicitMimeType: String? = null): PhoneSystemLinks.LocalHtml? {
        return when (uri.scheme?.lowercase()) {
            "file" -> readFile(context, uri, explicitMimeType)
            "content" -> readContent(context, uri, explicitMimeType)
            else -> null
        }
    }

    private fun readFile(context: Context, uri: Uri, explicitMimeType: String?): PhoneSystemLinks.LocalHtml? {
        if (!uri.host.isNullOrEmpty()) return null
        val pathText = uri.path?.takeIf { it.isNotEmpty() && '\u0000' !in it } ?: return null
        val rawFile = File(pathText)
        if (!rawFile.isAbsolute) return null
        val rawPath = rawFile.toPath()
        if (Files.isSymbolicLink(rawPath) || !Files.isRegularFile(rawPath, LinkOption.NOFOLLOW_LINKS)) return null
        if (hasDisallowedSymlinkAncestor(rawFile)) return null
        val normalized = rawPath.toAbsolutePath().normalize()
        val canonical = runCatching { rawFile.canonicalFile.toPath().normalize() }.getOrNull() ?: return null
        if (isRestrictedPath(context, normalized) || isRestrictedPath(context, canonical)) return null
        val mime = normalizeMime(explicitMimeType) ?: guessMime(rawFile.name)
        if (!isAcceptedType(mime, rawFile.name)) return null
        val length = runCatching { rawFile.length() }.getOrNull() ?: return null
        if (length > MAX_BYTES) return null
        val html = runCatching {
            Files.newInputStream(rawPath, LinkOption.NOFOLLOW_LINKS).use { readBoundedUtf8(it) }
        }.getOrNull() ?: return null
        val title = rawFile.name.takeIf { it.isNotBlank() } ?: DEFAULT_TITLE
        return PhoneSystemLinks.LocalHtml(html = html, title = title, baseUrl = LOCAL_BASE_URL)
    }

    private fun readContent(context: Context, uri: Uri, explicitMimeType: String?): PhoneSystemLinks.LocalHtml? {
        val resolver = context.contentResolver
        val resolverMime = runCatching { resolver.getType(uri) }.getOrNull()
        val mime = normalizeMime(explicitMimeType) ?: normalizeMime(resolverMime)
        val metadata = queryMetadata(context, uri)
        if (metadata.size != null && metadata.size > MAX_BYTES) return null
        val name = metadata.displayName ?: uri.lastPathSegment
        if (!isAcceptedType(mime, name)) return null
        val html = runCatching {
            resolver.openInputStream(uri)?.use { readBoundedUtf8(it) }
        }.getOrNull() ?: return null
        val title = name?.takeIf { it.isNotBlank() } ?: DEFAULT_TITLE
        return PhoneSystemLinks.LocalHtml(html = html, title = title, baseUrl = LOCAL_BASE_URL)
    }

    private data class ContentMeta(val displayName: String?, val size: Long?)

    private fun queryMetadata(context: Context, uri: Uri): ContentMeta = runCatching {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
            if (!cursor.moveToFirst()) return@use ContentMeta(null, null)
            val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
            val displayName = if (nameIdx >= 0 && !cursor.isNull(nameIdx)) cursor.getString(nameIdx) else null
            val size = if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) cursor.getLong(sizeIdx) else null
            ContentMeta(displayName, size)
        } ?: ContentMeta(null, null)
    }.getOrDefault(ContentMeta(null, null))

    private fun hasDisallowedSymlinkAncestor(file: File): Boolean {
        var dir = file.parentFile
        while (dir != null) {
            if (Files.isSymbolicLink(dir.toPath()) && dir.path !in ALLOWED_ROOT_SYMLINKS) return true
            dir = dir.parentFile
        }
        return false
    }

    private fun isRestrictedPath(context: Context, candidate: Path): Boolean {
        val restricted = buildList {
            add(context.dataDir)
            add(context.filesDir)
            add(context.cacheDir)
            add(context.noBackupFilesDir)
            add(context.codeCacheDir)
            context.externalCacheDir?.let(::add)
            add(File("/data/data/${context.packageName}"))
            add(File("/data/user"))
            add(File("/data/user_de"))
            add(File("/proc"))
            add(File("/sys"))
            add(File("/dev"))
        }
        for (dir in restricted) {
            val base = runCatching { dir.canonicalFile.toPath().normalize() }.getOrElse { dir.toPath().toAbsolutePath().normalize() }
            if (candidate.startsWith(base)) return true
            val abs = dir.toPath().toAbsolutePath().normalize()
            if (candidate.startsWith(abs)) return true
        }
        return false
    }

    private fun normalizeMime(raw: String?): String? =
        raw?.substringBefore(';')?.trim()?.lowercase()?.ifEmpty { null }

    private fun guessMime(fileName: String): String? {
        val ext = fileName.substringAfterLast('.', "").lowercase()
        if (ext.isEmpty()) return null
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)?.lowercase()
    }

    private fun isAcceptedType(mime: String?, fileName: String?): Boolean {
        if (mime in ALLOWED_MIME_TYPES) return true
        if (mime != null && mime !in GENERIC_MIME_TYPES) return false
        val ext = fileName?.substringAfterLast('.', "")?.lowercase().orEmpty()
        return ext in ALLOWED_EXTENSIONS
    }

    private fun readBoundedUtf8(stream: InputStream): String? {
        val buffer = ByteArray(BUFFER_BYTES)
        val output = ByteArrayOutputStream()
        var total = 0
        while (true) {
            val read = stream.read(buffer)
            if (read < 0) break
            total += read
            if (total > MAX_BYTES) return null
            output.write(buffer, 0, read)
        }
        return output.toByteArray().toString(Charsets.UTF_8).removePrefix("\uFEFF")
    }
}
