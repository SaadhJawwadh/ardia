package com.ardia.browser

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

internal class PageScriptlets(
    private val register: (String) -> (() -> Unit)?,
    private val post: (Runnable) -> Unit,
    private val policyFor: (String) -> String?,
    private val waitMillis: Long = WAIT_MILLIS,
) {
    enum class BeforeRequest { CURRENT, INSTALLED, LATE }

    private var remove: (() -> Unit)? = null
    private var url: String? = null

    @Volatile
    private var installed: String? = null

    private val generation = AtomicLong(0L)

    val isInstalled: Boolean get() = installed != null

    fun navigate(url: String) {
        generation.incrementAndGet()
        show(url)
    }

    fun pageStarted(url: String) {
        generation.incrementAndGet()
        show(url)
    }

    private fun show(url: String) {
        this.url = url
        install(policyFor(url))
    }

    fun refresh() {
        url?.let { install(policyFor(it)) }
    }

    private fun install(script: String?) {
        if (script == installed) return
        val previous = remove
        remove = null
        installed = null
        runCatching { previous?.invoke() }
        if (script == null) return
        remove = register(script) ?: return
        installed = script
    }

    fun beforeRequest(url: String, isCurrent: () -> Boolean): BeforeRequest {
        val asked = generation.get()
        val current = policyFor(url) == installed
        val done = CountDownLatch(1)
        val posted = runCatching {
            post(Runnable {
                try {
                    if (asked == generation.get() && isCurrent()) show(url)
                } finally {
                    done.countDown()
                }
            })
        }.isSuccess
        if (current) return BeforeRequest.CURRENT
        if (!posted) return BeforeRequest.LATE
        return try {
            if (done.await(waitMillis, TimeUnit.MILLISECONDS)) BeforeRequest.INSTALLED else BeforeRequest.LATE
        } catch (interrupted: InterruptedException) {
            Thread.currentThread().interrupt()
            BeforeRequest.LATE
        }
    }

    fun forget() {
        remove = null
        url = null
        installed = null
        generation.incrementAndGet()
    }

    private companion object {
        const val WAIT_MILLIS = 500L
    }
}
