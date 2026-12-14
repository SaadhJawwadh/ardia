package com.ardia.browser.android

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.nio.file.Files
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class LocalHtmlAccessTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private lateinit var tempDir: File

    @Before
    fun setUp() {
        tempDir = Files.createTempDirectory("ardia-local-html").toFile()
    }

    @After
    fun tearDown() {
        tempDir.deleteRecursively()
    }

    @Test
    fun readsValidLocalHtmlFilesWithinByteCap() {
        val htmlFile = File(tempDir, "guide.html").apply { writeText("\uFEFF<html><title>Guide</title><body>Hello</body></html>") }
        val result = LocalHtmlAccess.read(context, Uri.fromFile(htmlFile), "text/html")
        assertNotNull(result)
        assertEquals("<html><title>Guide</title><body>Hello</body></html>", result?.html)
        assertEquals("guide.html", result?.title)
        assertEquals(LocalHtmlAccess.LOCAL_BASE_URL, result?.baseUrl)

        val xhtmlFile = File(tempDir, "doc.xhtml").apply { writeText("<html xmlns=\"http://www.w3.org/1999/xhtml\"/>") }
        assertNotNull(LocalHtmlAccess.read(context, Uri.fromFile(xhtmlFile), "application/xhtml+xml"))

        val exactLimit = File(tempDir, "exact.htm").apply { writeBytes(ByteArray(LocalHtmlAccess.MAX_BYTES) { 'a'.code.toByte() }) }
        assertNotNull(LocalHtmlAccess.read(context, Uri.fromFile(exactLimit), null))
    }

    @Test
    fun rejectsSymlinkFilesAndSymlinkParentDirectories() {
        val target = File(tempDir, "target.html").apply { writeText("<h1>secret</h1>") }
        val linkFile = File(tempDir, "alias.html")
        Files.createSymbolicLink(linkFile.toPath(), target.toPath())
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(linkFile), "text/html"))

        val realSubdir = File(tempDir, "real").apply { mkdirs() }
        val inner = File(realSubdir, "page.html").apply { writeText("<h1>inside</h1>") }
        val symlinkDir = File(tempDir, "linked-dir")
        Files.createSymbolicLink(symlinkDir.toPath(), realSubdir.toPath())
        val throughSymlink = File(symlinkDir, inner.name)
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(throughSymlink), "text/html"))
    }

    @Test
    fun rejectsPrivateAppDirectoriesAndRestrictedSystemPaths() {
        val inFiles = File(context.filesDir, "secret.html").apply {
            parentFile?.mkdirs()
            writeText("<p>private</p>")
        }
        val inCache = File(context.cacheDir, "cached.html").apply {
            parentFile?.mkdirs()
            writeText("<p>cache</p>")
        }
        val inData = File(context.dataDir, "data.html").apply {
            parentFile?.mkdirs()
            writeText("<p>data</p>")
        }
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(inFiles), "text/html"))
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(inCache), "text/html"))
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(inData), "text/html"))
        assertNull(LocalHtmlAccess.read(context, Uri.parse("file://remote-host/share/doc.html"), "text/html"))
        assertNull(LocalHtmlAccess.read(context, Uri.parse("file:///proc/self/environ"), "text/html"))
    }

    @Test
    fun rejectsOversizedFilesDisallowedTypesAndNonLocalSchemes() {
        val tooBig = File(tempDir, "huge.html").apply { writeBytes(ByteArray(LocalHtmlAccess.MAX_BYTES + 1) { 'x'.code.toByte() }) }
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(tooBig), "text/html"))

        val plainText = File(tempDir, "notes.txt").apply { writeText("hello") }
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(plainText), null))
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(plainText), "text/plain"))

        val htmlWrongMime = File(tempDir, "sneaky.html").apply { writeText("<html></html>") }
        assertNull(LocalHtmlAccess.read(context, Uri.fromFile(htmlWrongMime), "image/png"))

        assertNull(LocalHtmlAccess.read(context, Uri.parse("https://example.com/a.html"), "text/html"))
        assertNull(LocalHtmlAccess.read(context, Uri.parse("javascript:alert(1)"), "text/html"))
    }

    @Test
    fun readsContentUrisSafelyAndHandlesProviderErrorsOrOversizedStreams() {
        val authority = "com.ardia.test.htmlprovider"
        val valid = File(tempDir, "shared.html").apply { writeText("<h1>Content</h1>") }
        val oversized = File(tempDir, "oversized.html").apply { writeBytes(ByteArray(LocalHtmlAccess.MAX_BYTES + 5) { 'b'.code.toByte() }) }
        FakeHtmlProvider.files = mapOf("/valid" to valid, "/oversized" to oversized)
        Robolectric.buildContentProvider(FakeHtmlProvider::class.java).create(authority)

        val validUri = Uri.parse("content://$authority/valid")
        val loaded = LocalHtmlAccess.read(context, validUri, null)
        assertNotNull(loaded)
        assertEquals("<h1>Content</h1>", loaded?.html)
        assertEquals("shared.html", loaded?.title)
        assertEquals(LocalHtmlAccess.LOCAL_BASE_URL, loaded?.baseUrl)

        val oversizedUri = Uri.parse("content://$authority/oversized")
        assertNull(LocalHtmlAccess.read(context, oversizedUri, "text/html"))

        val deniedUri = Uri.parse("content://$authority/denied")
        assertNull(LocalHtmlAccess.read(context, deniedUri, "text/html"))
    }

    class FakeHtmlProvider : ContentProvider() {
        override fun onCreate(): Boolean = true

        override fun getType(uri: Uri): String? = when (uri.path) {
            "/valid", "/oversized" -> "text/html"
            else -> null
        }

        override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor? {
            if (uri.path == "/denied") throw SecurityException("denied")
            val file = files[uri.path] ?: return null
            val cols = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
            return MatrixCursor(cols).apply {
                addRow(arrayOf<Any?>(file.name, if (uri.path == "/oversized") null else file.length()))
            }
        }

        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor? {
            if (uri.path == "/denied") throw SecurityException("denied")
            val file = files[uri.path] ?: return null
            return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
        }

        override fun insert(uri: Uri, values: ContentValues?): Uri? = null

        override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

        override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int = 0

        companion object {
            var files: Map<String, File> = emptyMap()
        }
    }
}
