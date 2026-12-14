package com.ardia.blocking

import android.content.Context
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.net.SocketTimeoutException
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class BlockingHardeningTest {
    @Test
    fun regexNamedCaptureAndClassBoundsIgnoreMalformedGroups() {
        assertEquals("(?<a)b(?:>c)", ListRegex.withoutCaptures("(?<a)b(>c)"))
        assertEquals("(?P<a)b(?:>c)", ListRegex.withoutCaptures("(?P<a)b(>c)"))
        assertEquals("(?<a)b>c", ListRegex.withoutCaptures("(?<a)b>c"))
        assertEquals("(?P<a)b>c", ListRegex.withoutCaptures("(?P<a)b>c"))
        assertEquals("[(?<a)]", ListRegex.withoutCaptures("[(?<a)]"))
        assertEquals("(?:a)(?:b)", ListRegex.withoutCaptures("(?<first_1>a)(?P<second_2>b)"))
        assertEquals(-1, ListRegex.classEnd("[[:alpha:]", 0, to = 10))
        assertEquals(-1, ListRegex.classEnd("[[:a:]", 0, to = 5))
    }

    @Test
    fun selectorValidationBlocksCssInjectionWhileKeepingValidSelectors() {
        val rejected = listOf(
            ".ad; body",
            ".ad /* comment",
            ".ad */",
            "@import 'x'",
            ".ad, , .banner",
            ".ad,, .banner",
            ".ad:has(:hover)",
            ".ad:has(::before)",
        )
        for (selector in rejected) assertFalse(selector, FilterParser.isValidSelector(selector))
        val valid = listOf(
            "div[title=\"a;b/*c*/@d,,e\"]",
            ".card:is(.a, .b)",
            ".card:has(> .sponsored)",
        )
        for (selector in valid) assertTrue(selector, FilterParser.isValidSelector(selector))
    }

    @Test
    fun bomAndRepeatedWildcardsAreNormalizedAndGlobBudgetCapsUnindexedScans() {
        val bom = "\uFEFF!#if env_chromium\n\uFEFF||ads.example^\n||cdn.example/a****b^\n"
        val parsed = FilterParser.parse(bom, "ublock-filters")
        assertEquals(listOf("^", "/a*b^"), parsed.network.map { it.pattern })
        val streamed = "\uFEFF||ads.example^\n".byteInputStream().bufferedReader().use { FilterParser.parse(it, "test") }
        assertEquals(1, streamed.network.size)

        val unindexedGlobs = (0 until 10_000).joinToString("\n") {
            "/----" + it.toString().padStart(5, '0')
        }
        val engine = engineOf(unindexedGlobs)
        val context = RequestContext.current()
        assertFalse(engine.blocks("https://site.test/path", "https://site.test/"))
        assertTrue("glob steps were charged: ${context.globSteps}", context.globSteps < RequestContext.GLOB_STEPS_PER_REQUEST)
        context.globSteps = 0
        assertFalse(Glob.matches("path", "https://site.test/path".toCharArray(), 0, 22, false, false, context))
        assertEquals(0, context.globSteps)
    }

    @Test
    fun untrustedScriptletsAndPerListUnindexedCapsAreEnforcedAtEngineBuildToo() {
        val hostileTable = ScriptletTable().apply {
            add(listOf("trusted-replace-argument", "Element.prototype.setAttribute", "1", "x"), listOf("evil.example"))
        }
        val forgedUntrusted = ParsedFilterList(
            "custom-forged",
            1,
            0,
            emptyList(),
            emptyList(),
            emptySet(),
            emptyList(),
            emptyList(),
            emptyList(),
            emptyMap(),
            scriptlets = hostileTable,
        )
        val engine = FilterEngine.build(listOf(EngineSource(forgedUntrusted, BlockingCategory.ADS)))
        assertNull(engine.scriptlets(BlockingCategory.ADS.bit or BlockingSettings.OWNER_BIT).script)

        val overList = (0 until 200).map {
            NetworkFilter("/.*q$it/", false, false, false, Party.ANY, RequestType.SUBRESOURCES, Anchor.NONE, false, null, ".*q$it", true, emptyList(), emptyList())
        }
        val forgedRegexes = ParsedFilterList(
            "forged-regexes",
            200,
            0,
            overList,
            emptyList(),
            emptySet(),
            emptyList(),
            emptyList(),
            emptyList(),
            emptyMap(),
        )
        val capped = FilterEngine.build(listOf(EngineSource(forgedRegexes, BlockingCategory.ADS)))
        assertEquals(ListRegex.MAX_UNINDEXED_PER_LIST, capped.stats.unindexedRules)
        assertEquals(200 - ListRegex.MAX_UNINDEXED_PER_LIST, capped.stats.regexRulesOverCap)
    }

    @Test
    fun requestContextSkipsNonWebSchemesAndReclaimsGiantBuffers() {
        val context = RequestContext()
        val dataUrl = "data:text/html," + "a".repeat(200_000)
        assertFalse(context.loadRequest(dataUrl))
        assertEquals(0, context.length)

        val hugeWebUrl = "https://example.test/" + "a".repeat(120_000)
        assertTrue(context.loadRequest(hugeWebUrl))
        assertTrue(context.loadRequest("https://example.test/short"))
        assertEquals("https://example.test/short".length, context.length)
    }

    @Test
    fun scriptletsRejectOverflowPositionsBadChainsAndUnnormalizedRestoredHosts() {
        val badLines = listOf(
            "a.example##+js(trusted-ra, Element.prototype.setAttribute, 999999999999999999999, x)",
            "a.example##+js(trusted-ra, __proto__.setAttribute, 0, x)",
            "a.example##+js(trusted-ra, a..b, 0, x)",
            "a.example##+js(trusted-ra, a b, 0, x)",
        )
        for (line in badLines) {
            val parsed = FilterParser.parse(line, "ublock-filters")
            assertTrue(line, parsed.scriptlets.isEmpty)
            assertEquals(1, parsed.skippedLines)
        }
        assertNull(ScriptletTable.restore(listOf(listOf("trusted-replace-argument", "a.b", "0", "x")), mapOf("__proto__" to listOf(0)), emptyMap()))
        assertNull(ScriptletTable.restore(listOf(listOf("trusted-replace-argument", "a.b", "0", "x")), mapOf("Evil.Example" to listOf(0)), emptyMap()))
        assertNull(ScriptletTable.restore(listOf(emptyList()), emptyMap(), mapOf("__proto__" to listOf(0))))
    }

    @Test
    fun compiledCacheRefusesSymlinksAndMalformedRegexCounts() {
        TempDirectory().use { dir ->
            val real = File(dir.file, "real.bin")
            val link = File(dir.file, "link.bin")
            val parsed = FilterParser.parse("||ads.example^", "easylist")
            CompiledListFile.write(real, parsed, 10, 20)
            Files.createSymbolicLink(link.toPath(), real.toPath())
            assertNull(CompiledListFile.read(link, "easylist", 10, 20))
            val writeThrew = runCatching { CompiledListFile.write(link, parsed, 10, 20) }.isFailure
            assertTrue(writeThrew)
            assertFalse(File(dir.file, "link.bin.tmp").exists())

            val forged = ParsedFilterList(
                "easylist",
                200,
                0,
                (0 until 200).map {
                    NetworkFilter("/.*x$it/", false, false, false, Party.ANY, RequestType.SUBRESOURCES, Anchor.NONE, false, null, ".*x$it", true, emptyList(), emptyList())
                },
                emptyList(),
                emptySet(),
                emptyList(),
                emptyList(),
                emptyList(),
                emptyMap(),
            )
            val over = File(dir.file, "over.bin")
            CompiledListFile.write(over, forged, 10, 20)
            assertNull(CompiledListFile.read(over, "easylist", 10, 20))
        }
    }

    @Test
    fun httpDownloaderRejectsBadSchemesDowngradesAndOversizedBodiesAndHonoursTimeouts(): Unit = runBlocking {
        val server = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
        val port = server.localPort
        val pool = Executors.newCachedThreadPool()
        val dripStarted = CountDownLatch(1)
        val dripGate = CountDownLatch(1)
        pool.execute {
            while (!server.isClosed) {
                val socket = runCatching { server.accept() }.getOrNull() ?: break
                pool.execute {
                    socket.use { client ->
                        val reader = client.getInputStream().bufferedReader(Charsets.US_ASCII)
                        val requestLine = reader.readLine() ?: return@use
                        while (true) {
                            val header = reader.readLine() ?: break
                            if (header.isEmpty()) break
                        }
                        val path = requestLine.split(' ').getOrNull(1).orEmpty()
                        val out = client.getOutputStream()
                        when (path) {
                            "/ok.txt" -> {
                                val body = "! Title: OK\n||ads.example^\n".toByteArray()
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n".toByteArray())
                                out.write(body)
                                out.flush()
                            }
                            "/redir" -> {
                                out.write("HTTP/1.1 302 Found\r\nLocation: /ok.txt\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                                out.flush()
                            }
                            "/loop" -> {
                                out.write("HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                                out.flush()
                            }
                            "/bad-scheme" -> {
                                out.write("HTTP/1.1 302 Found\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                                out.flush()
                            }
                            "/huge-header" -> {
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${FilterLists.MAX_LIST_BYTES + 1}\r\nConnection: close\r\n\r\n".toByteArray())
                                out.flush()
                            }
                            "/slow" -> {
                                dripStarted.countDown()
                                out.write("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".toByteArray())
                                out.flush()
                                repeat(20) {
                                    runCatching {
                                        out.write("! drip\n".toByteArray())
                                        out.flush()
                                        dripGate.await(60, TimeUnit.MILLISECONDS)
                                    }.onFailure { return@use }
                                }
                            }
                        }
                    }
                }
            }
        }
        try {
            val downloader = HttpFilterListDownloader(timeoutMillis = 250)
            assertTrue(runCatching { downloader.fetch("file:///etc/hosts", null, null, true) }.isFailure)
            assertTrue(runCatching { downloader.fetch("http://user:pass@127.0.0.1:$port/ok.txt", null, null, true) }.isFailure)
            val ok = downloader.fetch("http://127.0.0.1:$port/redir", null, null, true)
            assertEquals(200, ok.status)
            assertTrue(ok.body.decodeToString().contains("||ads.example^"))
            assertTrue(runCatching { downloader.fetch("http://127.0.0.1:$port/loop", null, null, true) }.isFailure)
            assertTrue(runCatching { downloader.fetch("http://127.0.0.1:$port/bad-scheme", null, null, true) }.isFailure)
            val tooBig = runCatching { downloader.fetch("http://127.0.0.1:$port/huge-header", null, null, true) }.exceptionOrNull()
            assertTrue(tooBig is ResponseTooLargeException)
            val slow = runCatching { downloader.fetch("http://127.0.0.1:$port/slow", null, null, true) }.exceptionOrNull()
            assertTrue("expected timeout, got $slow", slow is SocketTimeoutException)

            val cancellingDownloader = HttpFilterListDownloader(timeoutMillis = 10_000)
            val job = launch { runCatching { cancellingDownloader.fetch("http://127.0.0.1:$port/slow", null, null, true) } }
            assertTrue(dripStarted.await(5, TimeUnit.SECONDS))
            delay(20)
            val cancelStart = System.nanoTime()
            job.cancelAndJoin()
            assertTrue(System.nanoTime() - cancelStart < TimeUnit.SECONDS.toNanos(2))
        } finally {
            dripGate.countDown()
            runCatching { server.close() }
            pool.shutdownNow()
        }
    }

    @Test
    fun filterListsHandlesOversizedResponsesSymlinksAndConcurrentUpdates(): Unit = runBlocking {
        val entries = listOf(Fixture.entry("easylist"), Fixture.entry("easyprivacy", group = "privacy"))
        Fixture(FilterListCatalog("test", entries)).use { fixture ->
            val tooBig = object : FilterListDownloader {
                override suspend fun fetch(url: String, etag: String?, lastModified: String?, allowExpensive: Boolean): FetchResponse =
                    throw ResponseTooLargeException()
            }
            val listsWithHuge = FilterLists(fixture.directory.file, fixture.store, tooBig, listOf("en-US"), catalog = fixture.catalog, clock = { fixture.clock.now }, scope = fixture.scope)
            listsWithHuge.updateNow()
            assertEquals(FilterListState.TooLarge, listsWithHuge.list("easylist")!!.state)
            assertEquals(FilterListError.TooLarge.message, listsWithHuge.addList("https://lists.test/huge.txt"))
            listsWithHuge.setEnabled("easylist", false).join()
            assertEquals(FilterListState.Ready, listsWithHuge.list("easylist")!!.state)
            listsWithHuge.setEnabled("../escape", true).join()
            assertFalse("../escape" in (fixture.store.strings(FilterLists.KEY_SELECTION) ?: emptyList()))

        }
        Fixture(FilterListCatalog("test", entries)).use { fixture ->
            val lists = fixture.lists()
            fixture.downloader.serve("https://lists.test/easylist.txt", "! Title: EasyList\n||ads.example^")
            fixture.downloader.serve("https://lists.test/easyprivacy.txt", "! Title: EasyPrivacy\n||track.example^")
            assertEquals(FilterListError.InvalidAddress.message, lists.addList("https://localhost/list.txt"))
            assertEquals(FilterListError.InvalidAddress.message, lists.addList("https://user:pass@lists.test/list.txt"))
            assertFalse(FilterLists.looksLikeFilterList("<!doctype html>\n! Title: Oops"))
            assertFalse(FilterLists.looksLikeFilterList("\uFEFF<!doctype html>\n! Title: Oops"))
            assertFalse(FilterLists.looksLikeFilterList("! Title: Binary\u0000Data"))

            val parallel = (1..6).map { async { lists.updateNow() } }
            parallel.awaitAll()
            assertFalse(lists.state.value.isUpdating)
            assertEquals(FilterListState.Ready, lists.list("easylist")!!.state)
            assertTrue(FilterEngine.build(lists.compiled.value!!.sources).blocks("https://ads.example/a", "https://page.test/"))

            val hugeMyFilters = "||ads.example^\n".repeat(1_200_000)
            val hugeMineResult = lists.applyMyFilters(hugeMyFilters)
            assertTrue(hugeMineResult.isTooLarge)
            assertEquals("", lists.state.value.myFilters)
        }
        Fixture(FilterListCatalog("test", entries)).use { fixture ->
            val target = File(fixture.directory.file, "outside.txt").apply { writeText("keep-me") }
            val listsDir = File(fixture.directory.file, "Lists").apply { mkdirs() }
            Files.createSymbolicLink(File(listsDir, "easylist.txt").toPath(), target.toPath())
            val lists = fixture.lists()
            fixture.downloader.serve("https://lists.test/easylist.txt", "! Title: EasyList\n||ads.example^")
            fixture.downloader.serve("https://lists.test/easyprivacy.txt", "! Title: EasyPrivacy\n||track.example^")
            lists.updateNow()
            assertEquals("keep-me", target.readText())
            assertTrue(lists.list("easylist")!!.state is FilterListState.Failed)
            assertTrue(lists.compiled.value!!.sources.none { it.list.id == "easylist" })

            val outsideDir = File(fixture.directory.file, "outside-dir").apply { mkdirs() }
            listsDir.deleteRecursively()
            Files.createSymbolicLink(listsDir.toPath(), outsideDir.toPath())
            val dirSymlinkFailed = runCatching { FilterLists.writeText(File(listsDir, "easyprivacy.txt"), "||evil.example^") }.isFailure
            assertTrue(dirSymlinkFailed)
            assertFalse(File(outsideDir, "easyprivacy.txt").exists())
        }
    }

    @Test
    fun contentBlockerRecoversPrepareIfDirectoryFailsFirstAndStoreHandlesCorruptPrefs(): Unit = runBlocking {
        TempDirectory().use { dir ->
            val blockedPath = File(dir.file, "not-a-dir").apply { writeText("occupied") }
            val store = InMemoryBlockingStore()
            val lists = FilterLists(blockedPath, store, FakeDownloader())
            val blocker = ContentBlocker(BlockingSettings(store), lists)
            blocker.prepare()
            assertTrue(blocker.state.value is ContentBlockerState.Failed)
            blocker.refreshIfDue()
            assertTrue(blocker.state.value is ContentBlockerState.Failed)

            assertTrue(blockedPath.delete())
            blocker.prepare()
            assertTrue(blocker.state.value is ContentBlockerState.Ready)
        }

        val app = RuntimeEnvironment.getApplication()
        val prefs = app.getSharedPreferences("ardia-corrupt-blocking-store", Context.MODE_PRIVATE)
        prefs.edit().clear().putString(BlockingSettings.KEY_ADS, "not-a-boolean").putInt(BlockingSettings.KEY_EXEMPT, 42).commit()
        val settings = BlockingSettings(SharedPreferencesBlockingStore(prefs))
        assertTrue(settings.blocksAds)
        assertTrue(settings.exemptHosts.isEmpty())

        val counter = BlockedResourceCounter()
        counter.add(Int.MAX_VALUE - 5)
        counter.add(100)
        assertEquals(Int.MAX_VALUE, counter.count.value)
        prefs.edit().clear().commit()
    }
}
