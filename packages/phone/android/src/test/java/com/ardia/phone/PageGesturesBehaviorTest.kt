package com.ardia.phone

import android.app.Activity
import android.graphics.Bitmap
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import android.widget.FrameLayout
import com.ardia.browser.FindResult
import com.ardia.browser.FullscreenVideo
import com.ardia.browser.Page
import com.ardia.browser.PageEvent
import com.ardia.browser.PageRequest
import com.ardia.browser.PageState
import com.ardia.browser.PageTone
import com.ardia.browser.ReadableContent
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.time.Duration

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PageGesturesBehaviorTest {
    private class FakePage(initial: PageState = PageState()) : Page {
        override val id = "tab-1"
        override val isPrivate = false
        override val state = MutableStateFlow(initial)
        override val view = MutableStateFlow<View?>(null)
        override val request = MutableStateFlow<PageRequest?>(null)
        override val find = MutableStateFlow<FindResult?>(null)
        override val fullscreen = MutableStateFlow<FullscreenVideo?>(null)
        override val events = MutableSharedFlow<PageEvent>()
        var reloads = 0
        var backs = 0
        var forwards = 0

        override fun load(url: String) = Unit
        override fun reload() { reloads += 1 }
        override fun stop() = Unit
        override fun goBack(): Boolean { backs += 1; return true }
        override fun goForward(): Boolean { forwards += 1; return true }
        override fun find(text: String) = Unit
        override fun findNext() = Unit
        override fun findPrevious() = Unit
        override fun endFind() = Unit
        override fun setPageZoom(zoom: Double) = Unit
        override fun zoomIn() = Unit
        override fun zoomOut() = Unit
        override fun setDesktopSite(enabled: Boolean) = Unit
        override fun download(url: String, fileName: String?) = Unit
        override suspend fun readableContent(): ReadableContent = throw UnsupportedOperationException()
        override suspend fun snapshot(maxWidth: Int, windowCopy: Boolean): Bitmap? = null
        override suspend fun sampleTone(topInset: Int, bottomInset: Int): PageTone? = null
        override fun saveState(): ByteArray? = null
        override fun close() = Unit
    }

    private fun harness(state: PageState = PageState(canGoBack = true, canGoForward = true)): Triple<FrameLayout, View, Pair<PageGestures, FakePage>> {
        val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
        val owner = FrameLayout(activity)
        val host = View(activity)
        owner.addView(host)
        val page = FakePage(state)
        val gestures = PageGestures(owner, host).apply {
            this.page = page
            mode = SwipeMode.Anywhere
            pullToRefresh = true
            install()
            owner.measure(View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(2400, View.MeasureSpec.EXACTLY))
            owner.layout(0, 0, 1080, 2400)
            host.layout(0, 0, 1080, 2400)
            layout(1080, 2400)
        }
        return Triple(owner, host, gestures to page)
    }

    private fun pointerEvent(downTime: Long, eventTime: Long, action: Int, ids: IntArray, xs: FloatArray, ys: FloatArray): MotionEvent {
        val props = Array(ids.size) { index -> MotionEvent.PointerProperties().apply { id = ids[index] } }
        val coords = Array(ids.size) { index -> MotionEvent.PointerCoords().apply { x = xs[index]; y = ys[index] } }
        return MotionEvent.obtain(downTime, eventTime, action, ids.size, props, coords, 0, 0, 1f, 1f, 0, 0, 0, 0)
    }

    @Test
    fun pullRefreshDoesNotBlockBackSwipeWhileReloadIsInFlight() {
        val (_, host, pair) = harness()
        val (gestures, page) = pair
        var t = 100L
        assertFalse(gestures.intercepts(MotionEvent.obtain(t, t, MotionEvent.ACTION_DOWN, 500f, 300f, 0)))
        assertTrue(gestures.intercepts(MotionEvent.obtain(t, t + 20, MotionEvent.ACTION_MOVE, 500f, 380f, 0)))
        assertTrue(gestures.touch(MotionEvent.obtain(t, t + 40, MotionEvent.ACTION_MOVE, 500f, 900f, 0)))
        assertTrue(gestures.touch(MotionEvent.obtain(t, t + 60, MotionEvent.ACTION_UP, 500f, 900f, 0)))
        assertEquals(1, page.reloads)
        assertFalse(gestures.isDragging)

        t = 200L
        assertFalse(gestures.intercepts(MotionEvent.obtain(t, t, MotionEvent.ACTION_DOWN, 100f, 600f, 0)))
        assertFalse(gestures.intercepts(MotionEvent.obtain(t, t + 20, MotionEvent.ACTION_MOVE, 160f, 600f, 0)))
        assertTrue(gestures.intercepts(MotionEvent.obtain(t, t + 120, MotionEvent.ACTION_MOVE, 300f, 600f, 0)))
        assertTrue(gestures.touch(MotionEvent.obtain(t, t + 140, MotionEvent.ACTION_MOVE, 700f, 600f, 0)))
        assertTrue(gestures.touch(MotionEvent.obtain(t, t + 160, MotionEvent.ACTION_UP, 700f, 600f, 0)))
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(300))
        assertEquals(1, page.backs)
        assertEquals(0f, host.translationY, 0.01f)
    }

    @Test
    fun consecutiveBackSwipesWorkDuringTargetFadeOut() {
        val (_, _, pair) = harness()
        val (gestures, page) = pair
        for (attempt in 1..2) {
            val t = attempt * 1000L
            assertFalse(gestures.intercepts(MotionEvent.obtain(t, t, MotionEvent.ACTION_DOWN, 100f, 600f, 0)))
            assertFalse(gestures.intercepts(MotionEvent.obtain(t, t + 20, MotionEvent.ACTION_MOVE, 160f, 600f, 0)))
            assertTrue(gestures.intercepts(MotionEvent.obtain(t, t + 120, MotionEvent.ACTION_MOVE, 300f, 600f, 0)))
            assertTrue(gestures.touch(MotionEvent.obtain(t, t + 140, MotionEvent.ACTION_MOVE, 750f, 600f, 0)))
            assertTrue(gestures.touch(MotionEvent.obtain(t, t + 160, MotionEvent.ACTION_UP, 750f, 600f, 0)))
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(500))
            assertEquals(attempt, page.backs)
        }
    }

    @Test
    fun multiTouchPointerHandoffKeepsSwipeTranslationContinuousWithoutJumping() {
        val (_, host, pair) = harness()
        val (gestures, _) = pair
        val t = 100L
        assertFalse(gestures.intercepts(pointerEvent(t, t, MotionEvent.ACTION_DOWN, intArrayOf(0), floatArrayOf(100f), floatArrayOf(600f))))
        assertFalse(gestures.intercepts(pointerEvent(t, t + 20, MotionEvent.ACTION_MOVE, intArrayOf(0), floatArrayOf(160f), floatArrayOf(600f))))
        assertTrue(gestures.intercepts(pointerEvent(t, t + 120, MotionEvent.ACTION_MOVE, intArrayOf(0), floatArrayOf(300f), floatArrayOf(600f))))
        assertTrue(gestures.touch(pointerEvent(t, t + 140, MotionEvent.ACTION_MOVE, intArrayOf(0), floatArrayOf(500f), floatArrayOf(600f))))
        val beforeLift = host.translationX
        assertTrue(beforeLift > 100f)

        val secondDown = MotionEvent.ACTION_POINTER_DOWN or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)
        assertTrue(gestures.touch(pointerEvent(t, t + 150, secondDown, intArrayOf(0, 1), floatArrayOf(500f, 950f), floatArrayOf(600f, 600f))))
        val firstUp = MotionEvent.ACTION_POINTER_UP or (0 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)
        assertTrue(gestures.touch(pointerEvent(t, t + 160, firstUp, intArrayOf(0, 1), floatArrayOf(500f, 950f), floatArrayOf(600f, 600f))))
        assertTrue(gestures.touch(pointerEvent(t, t + 170, MotionEvent.ACTION_MOVE, intArrayOf(1), floatArrayOf(950f), floatArrayOf(600f))))
        assertEquals(beforeLift, host.translationX, 1f)
    }

    @Test
    fun pendingSwipeYieldsWhenUserTurnsVerticalOrReverses() {
        val (_, _, pair) = harness()
        val (gestures, _) = pair
        val t = 100L
        assertFalse(gestures.intercepts(MotionEvent.obtain(t, t, MotionEvent.ACTION_DOWN, 200f, 600f, 0)))
        assertFalse(gestures.intercepts(MotionEvent.obtain(t, t + 20, MotionEvent.ACTION_MOVE, 240f, 600f, 0)))
        assertFalse(gestures.intercepts(MotionEvent.obtain(t, t + 120, MotionEvent.ACTION_MOVE, 240f, 800f, 0)))
        assertFalse(gestures.isDragging)
    }
}
