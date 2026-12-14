package com.ardia.browser.android

import com.ardia.browser.android.share.ShareSheetModel
import com.ardia.browser.android.share.SharedPage
import com.ardia.browser.android.system.SystemDevice
import com.ardia.browser.android.system.SystemSnapshot
import com.ardia.browser.android.system.SystemSpace
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
@OptIn(ExperimentalCoroutinesApi::class)
class ShareSheetTest {
    private val mac = SystemDevice("mac-1", "MacBook Pro", SystemDevice.MAC)
    private val studio = SystemDevice("mac-2", "Mac Studio", SystemDevice.MAC)
    private val personal = SystemSpace("personal", "Personal", isDefault = true, sendTargets = listOf("mac-1"))
    private val work = SystemSpace("work", "Work", isDefault = false, sendTargets = listOf("mac-2"))
    private val synced = SystemSnapshot(isSyncEnabled = true, sendTargets = listOf(mac))
    private val multiSpaceSnapshot = SystemSnapshot(
        isSyncEnabled = true,
        sendTargets = listOf(mac, studio),
        spaces = listOf(personal, work),
        selectedSpaceId = "personal",
        macSpaces = listOf(personal, work),
    )

    @Test
    fun aSharedLinkKeepsItsSubjectAsTheTitle() {
        val page = SharedPage.from("https://en.wikipedia.org/wiki/Lisbon", "Lisbon - Wikipedia")
        assertEquals("https://en.wikipedia.org/wiki/Lisbon", page.url)
        assertEquals("Lisbon - Wikipedia", page.displayTitle)
        assertEquals("en.wikipedia.org", page.host)
    }

    @Test
    fun aLinkInsideTextIsFoundAndTheTextBecomesTheTitle() {
        val page = SharedPage.from("Look at this: https://www.swift.org/blog/.", null)
        assertEquals("https://www.swift.org/blog/", page.url)
        assertEquals("Look at this: https://www.swift.org/blog/.", page.title)
    }

    @Test
    fun aBareLinkHasNoTitleAndFallsBackToItsHost() {
        val page = SharedPage.from("https://www.swift.org/", "https://www.swift.org/")
        assertEquals("", page.title)
        assertEquals("swift.org", page.displayTitle)
    }

    @Test
    fun plainTextSearchesAndOffersNoSending() {
        val opened = ArrayList<String>()
        val model = model(SharedPage.from("best tapas in lisbon", null), synced, opened)
        assertFalse(model.opensPage)
        assertTrue(model.sendTargets.isEmpty())
        model.openInArdia()
        assertEquals(listOf("ardia://search?q=best%20tapas%20in%20lisbon"), opened)
    }

    @Test
    fun aPageOpensThroughTheOpenLink() {
        val opened = ArrayList<String>()
        model(SharedPage.from("https://example.com/a?b=1", null), synced, opened).openInArdia()
        assertEquals("ardia://open?url=https%3A%2F%2Fexample.com%2Fa%3Fb%3D1", opened.single())
    }

    @Test
    fun sendTargetsAppearOnlyWithSyncOnAndAPage() {
        val page = SharedPage.from("https://example.com", null)
        assertEquals(listOf(mac), model(page, synced).sendTargets)
        assertTrue(model(page, SystemSnapshot.empty).sendTargets.isEmpty())
        assertTrue(model(page, SystemSnapshot.empty).offersSyncHint)
        assertFalse(model(page, synced).offersSyncHint)
    }

    @Test
    fun aBuildThatDoesNotOfferSyncNeverOffersSendOrTheSyncHint() {
        val page = SharedPage.from("https://example.com", null)
        val hidden = { snapshot: SystemSnapshot -> ShareSheetModel(page, snapshot, TestScope(), { true }, { _, _ -> true }, {}, {}, syncOffered = false) }
        assertTrue("a connected phone still gets no Send to Your Mac", hidden(synced).sendTargets.isEmpty())
        assertFalse(hidden(synced).offersSyncHint)
        assertFalse("nor the hint to turn sync on", hidden(SystemSnapshot.empty).offersSyncHint)
        assertTrue("Open in Ardia stays", hidden(synced).opensPage)
    }

    @Test
    fun nothingSharedHasNoContent() {
        val page = SharedPage.from("   ", null)
        assertNull(page.url)
        assertFalse(model(page, synced).hasContent)
    }

    @Test
    fun sendingConfirmsThenFinishes() {
        val scope = TestScope(StandardTestDispatcher())
        var finished = 0
        val model = ShareSheetModel(SharedPage.from("https://example.com", "Example"), synced, scope, { true }, { _, _ -> true }, { finished++ }, {})
        model.send(mac)
        assertEquals(ShareSheetModel.Phase.Sending(mac), model.phase)
        scope.runCurrent()
        assertEquals(ShareSheetModel.Phase.Done(ShareSheetModel.Message.Sent("MacBook Pro"), true), model.phase)
        assertEquals(1, model.completions)
        scope.advanceTimeBy(ShareSheetModel.CONFIRMATION_DELAY_MILLIS + 1)
        assertEquals(1, finished)
    }

    @Test
    fun aFailedSendSaysSoAndCountsAFailure() {
        val scope = TestScope(StandardTestDispatcher())
        val model = ShareSheetModel(SharedPage.from("https://example.com", null), synced, scope, { true }, { _, _ -> false }, {}, {})
        model.send(mac)
        scope.runCurrent()
        assertEquals(ShareSheetModel.Phase.Done(ShareSheetModel.Message.CouldNotSend("MacBook Pro"), false), model.phase)
        assertEquals(1, model.failures)
    }

    @Test
    fun extractsMultipleDeduplicatedLinksAndAllowsPickingSingleOrAll() {
        val page = SharedPage.from("Read https://a.example/one, https://b.example/two?x=1 and https://a.example/one.", "Links")
        assertTrue(page.hasMultipleLinks)
        assertEquals(listOf("https://a.example/one", "https://b.example/two?x=1"), page.urls)

        val openedBatches = ArrayList<Pair<List<String>, String?>>()
        val model = ShareSheetModel(
            page = page,
            snapshot = multiSpaceSnapshot,
            scope = TestScope(),
            open = { true },
            send = { _, _ -> true },
            finish = {},
            cancel = {},
            openBatch = { urls, space -> openedBatches.add(urls to space); true },
        )
        assertTrue(model.selectAllLinks)
        assertEquals(listOf("https://a.example/one", "https://b.example/two?x=1"), model.activeUrls)

        model.pickLink("https://b.example/two?x=1")
        assertFalse(model.selectAllLinks)
        assertEquals(listOf("https://b.example/two?x=1"), model.activeUrls)

        model.pickAllLinks()
        assertTrue(model.selectAllLinks)
        model.selectPhoneSpace(work)
        model.openInArdia()
        assertEquals(listOf(listOf("https://a.example/one", "https://b.example/two?x=1") to "work"), openedBatches)
    }

    @Test
    fun saveForLaterUsesChosenPhoneSpaceAndConfirmsWithoutOpening() {
        val scope = TestScope(StandardTestDispatcher())
        val savedCalls = ArrayList<Triple<List<String>, String, String?>>()
        var finished = 0
        val model = ShareSheetModel(
            page = SharedPage.from("https://one.example/ and https://two.example/", "Bundle"),
            snapshot = multiSpaceSnapshot,
            scope = scope,
            open = { false },
            send = { _, _ -> true },
            finish = { finished++ },
            cancel = {},
            saveLater = { urls, title, space -> savedCalls.add(Triple(urls, title, space)); true },
        )
        model.selectPhoneSpace(work)
        model.saveForLater()
        assertEquals(ShareSheetModel.Phase.Saving, model.phase)
        scope.runCurrent()
        assertEquals(listOf(Triple(listOf("https://one.example/", "https://two.example/"), "Bundle", "work")), savedCalls)
        assertEquals(ShareSheetModel.Phase.Done(ShareSheetModel.Message.Saved(2, "Work"), true), model.phase)
        scope.advanceTimeBy(ShareSheetModel.CONFIRMATION_DELAY_MILLIS + 1)
        assertEquals(1, finished)
    }

    @Test
    fun macSpacePickerFiltersSendTargetsAndPassesSpaceToSend() {
        val scope = TestScope(StandardTestDispatcher())
        val sentCalls = ArrayList<Triple<List<String>, String, String?>>()
        val model = ShareSheetModel(
            page = SharedPage.from("https://work.example/doc", "Doc"),
            snapshot = multiSpaceSnapshot,
            scope = scope,
            open = { true },
            send = { _, _ -> true },
            finish = {},
            cancel = {},
            sendToSpace = { page, device, spaceId -> sentCalls.add(Triple(page.urls, device.id, spaceId)); true },
        )
        assertEquals(listOf(mac), model.sendTargets)
        model.selectMacSpace(work)
        assertEquals(listOf(studio), model.sendTargets)
        model.send(studio)
        scope.runCurrent()
        assertEquals(listOf(Triple(listOf("https://work.example/doc"), "mac-2", "work")), sentCalls)
        assertEquals(ShareSheetModel.Phase.Done(ShareSheetModel.Message.Sent("Mac Studio", 1, "Work"), true), model.phase)
    }

    private fun model(page: SharedPage, snapshot: SystemSnapshot, opened: MutableList<String> = ArrayList()) =
        ShareSheetModel(page, snapshot, TestScope(), { opened.add(it); true }, { _, _ -> true }, {}, {})
}
