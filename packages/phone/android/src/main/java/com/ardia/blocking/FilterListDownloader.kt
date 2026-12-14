package com.ardia.blocking

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.SocketTimeoutException
import java.net.URI
import java.net.URL
import java.net.UnknownHostException
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

class FetchResponse(
    val status: Int,
    val body: ByteArray,
    val etag: String? = null,
    val lastModified: String? = null,
)

class NetworkUnavailableException(message: String = "network unavailable") : IOException(message)

class ResponseTooLargeException : IOException("response too large")

interface FilterListDownloader {
    suspend fun fetch(url: String, etag: String?, lastModified: String?, allowExpensive: Boolean): FetchResponse
}

interface NetworkStatus {
    val isOnline: Boolean
    val isExpensive: Boolean

    companion object {
        val alwaysOnline: NetworkStatus = object : NetworkStatus {
            override val isOnline = true
            override val isExpensive = false
        }
    }
}

class HttpFilterListDownloader(
    private val network: NetworkStatus = NetworkStatus.alwaysOnline,
    private val timeoutMillis: Int = 60_000,
) : FilterListDownloader {
    override suspend fun fetch(url: String, etag: String?, lastModified: String?, allowExpensive: Boolean): FetchResponse =
        withContext(Dispatchers.IO) {
            if (!network.isOnline || (!allowExpensive && network.isExpensive)) throw NetworkUnavailableException()
            val deadlineNanos = System.nanoTime() + timeoutMillis.coerceAtLeast(1).toLong() * 1_000_000L
            val active = AtomicReference<HttpURLConnection?>(null)
            val cancelHook = currentCoroutineContext()[Job]?.invokeOnCompletion { cause ->
                if (cause != null) runCatching { active.getAndSet(null)?.disconnect() }
            }
            try {
                var currentUrl = validatedUrl(url)
                var redirects = 0
                while (true) {
                    currentCoroutineContext().ensureActive()
                    val remaining = remainingMillis(deadlineNanos)
                    val connection = (currentUrl.openConnection() as? HttpURLConnection)
                        ?: throw IOException("unsupported protocol")
                    active.set(connection)
                    try {
                        connection.connectTimeout = remaining
                        connection.readTimeout = remaining
                        connection.useCaches = false
                        connection.allowUserInteraction = false
                        connection.requestMethod = "GET"
                        connection.instanceFollowRedirects = false
                        etag?.let { connection.setRequestProperty("If-None-Match", it) }
                        lastModified?.let { connection.setRequestProperty("If-Modified-Since", it) }
                        val status = try {
                            connection.responseCode
                        } catch (error: IOException) {
                            currentCoroutineContext().ensureActive()
                            if (!network.isOnline) throw NetworkUnavailableException()
                            throw error
                        }
                        if (status in REDIRECT_STATUSES) {
                            val location = connection.getHeaderField("Location")?.trim().orEmpty()
                            if (location.isEmpty() || ++redirects > MAX_REDIRECTS) throw IOException("too many redirects")
                            currentUrl = resolveRedirect(currentUrl, location)
                            continue
                        }
                        val body = if (status in 200..299) {
                            if (connection.contentLengthLong >= FilterLists.MAX_LIST_BYTES) throw ResponseTooLargeException()
                            readBody(connection, deadlineNanos)
                        } else {
                            ByteArray(0)
                        }
                        return@withContext FetchResponse(status, body, connection.getHeaderField("ETag"), connection.getHeaderField("Last-Modified"))
                    } finally {
                        active.compareAndSet(connection, null)
                        connection.disconnect()
                    }
                }
                @Suppress("UNREACHABLE_CODE")
                throw IOException("unreachable")
            } finally {
                cancelHook?.dispose()
            }
        }

    private suspend fun readBody(connection: HttpURLConnection, deadlineNanos: Long): ByteArray {
        return connection.inputStream.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(64 * 1024)
            while (true) {
                currentCoroutineContext().ensureActive()
                connection.readTimeout = remainingMillis(deadlineNanos)
                val read = try {
                    input.read(buffer)
                } catch (error: IOException) {
                    currentCoroutineContext().ensureActive()
                    if (!network.isOnline) throw NetworkUnavailableException()
                    throw error
                }
                if (read < 0) break
                if (out.size().toLong() + read >= FilterLists.MAX_LIST_BYTES) throw ResponseTooLargeException()
                out.write(buffer, 0, read)
            }
            out.toByteArray()
        }
    }

    private fun remainingMillis(deadlineNanos: Long): Int {
        val left = (deadlineNanos - System.nanoTime()) / 1_000_000L
        if (left <= 0L) throw SocketTimeoutException("download timed out")
        return minOf(left, Int.MAX_VALUE.toLong()).toInt()
    }

    private fun validatedUrl(raw: String): URL {
        if (raw.isEmpty() || raw.length > MAX_URL_LENGTH || raw.any { it.code < 0x20 || it.code == 0x7f }) {
            throw IOException("invalid url")
        }
        val uri = runCatching { URI(raw) }.getOrNull() ?: throw IOException("invalid url")
        val scheme = uri.scheme?.lowercase()
        if ((scheme != "https" && scheme != "http") || uri.host.isNullOrEmpty() || uri.rawUserInfo != null || (uri.port != -1 && uri.port !in 1..65535)) {
            throw IOException("unsupported url")
        }
        return URL(uri.toASCIIString())
    }

    private fun resolveRedirect(from: URL, location: String): URL {
        if (location.length > MAX_URL_LENGTH || location.any { it.code < 0x20 || it.code == 0x7f }) {
            throw IOException("invalid redirect")
        }
        val next = runCatching { from.toURI().resolve(location) }.getOrElse { throw IOException("invalid redirect", it) }
        val nextScheme = next.scheme?.lowercase()
        val fromScheme = from.protocol.lowercase()
        if ((nextScheme != "https" && nextScheme != "http") || next.host.isNullOrEmpty() || next.rawUserInfo != null || (next.port != -1 && next.port !in 1..65535)) {
            throw IOException("invalid redirect")
        }
        if (fromScheme == "https" && nextScheme != "https") throw IOException("insecure redirect")
        return URL(next.toASCIIString())
    }

    private companion object {
        const val MAX_REDIRECTS = 5
        const val MAX_URL_LENGTH = 4096
        val REDIRECT_STATUSES = setOf(301, 302, 303, 307, 308)
    }
}

internal object DownloadMessages {
    const val NOT_CONNECTED = "Your phone isn’t connected to the internet."
    const val TIMED_OUT = "The server took too long to respond. Ardia will try again later."
    const val NOT_FOUND = "The server can’t be found. Check the address and try again."
    const val GENERIC = "This list couldn’t be downloaded. Ardia will try again later."
    const val SERVER = "The server couldn’t provide this list right now. Ardia will try again later."

    fun forError(error: Throwable): String = when (error) {
        is FilterListException -> error.error.message
        is ResponseTooLargeException -> FilterListError.TooLarge.message
        is NetworkUnavailableException -> NOT_CONNECTED
        is SocketTimeoutException -> TIMED_OUT
        is UnknownHostException -> NOT_FOUND
        else -> GENERIC
    }
}
