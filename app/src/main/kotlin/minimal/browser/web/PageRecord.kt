package minimal.browser.web

import minimal.browser.core.Answer
import minimal.browser.core.Reason
import java.util.concurrent.ConcurrentLinkedDeque
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger

/** What happened to a request, for the request log. */
class LogEntry(url: String, val kind: String, val blocked: Boolean, val reason: Reason?) {
    /** Only the beginning, because pages can make addresses of megabytes. */
    val url = shortened(url)
    val time = System.currentTimeMillis()
    /** Number of the same requests in a row. */
    @Volatile var count = 1

    companion object {
        fun shortened(url: String) = url.take(2000)
    }
}

/** A page shown in a tab, with its requests. Used by several threads. */
class PageRecord(@Volatile var url: String) {
    val blocked = AtomicInteger()
    val requests = AtomicInteger()
    val log = ConcurrentLinkedDeque<LogEntry>()

    /** Open as soon as it is clear whether this page replaces the one before. */
    val decided = CountDownLatch(1)

    fun hasBlocked(url: String) = LogEntry.shortened(url).let { short -> log.any { it.blocked && it.url == short } }

    fun add(url: String, answer: Answer) = add(LogEntry(url, answer.kind, answer.block, answer.reason))

    fun add(entry: LogEntry) {
        requests.incrementAndGet()
        if (entry.blocked) blocked.incrementAndGet()
        val last = log.peekLast()
        if (last != null && last.url == entry.url && last.kind == entry.kind && last.blocked == entry.blocked) {
            last.count++
            return
        }
        log.add(entry)
        while (log.size > LIMIT) log.pollFirst()
    }

    private companion object {
        const val LIMIT = 1000
    }
}

/**
 * The page a WebView shows, and those it is loading. There can be several, as WebView reports late:
 * that a page has failed may arrive when the next one has already been requested. Used by several
 * threads.
 */
class Pages(blank: String) {
    @Volatile var shown = PageRecord(blank)
        private set
    private val coming = ArrayDeque<PageRecord>()

    /** The one requested last, until it is shown or has ended otherwise. */
    @get:Synchronized val next get() = coming.lastOrNull()

    /** A page has been requested. */
    @Synchronized fun started(url: String) {
        // This decides nothing if the page shown is about to be replaced by one before this one.
        // But that is rare, and whoever waits should not wait for several pages.
        coming.lastOrNull()?.decided?.countDown()
        coming += PageRecord(url)
        if (coming.size > LIMIT) drop(1)
    }

    /** The request has been redirected. */
    @Synchronized fun redirected(url: String) {
        coming.lastOrNull()?.also { it.url = url } ?: started(url)
    }

    /** A page replaces the one shown. */
    @Synchronized fun committed(url: String) {
        if (coming.isEmpty() && shown.url == url) return
        val at = coming.indexOfLast { isSame(it.url, url) }
        when {
            at >= 0 -> {
                shown = coming[at].also { it.url = url }
                drop(at + 1)
            }
            // Reached by a redirection that nobody told us about.
            coming.isNotEmpty() && url.isWeb -> {
                shown = coming.last().also { it.url = url }
                drop(coming.size)
            }
            else -> shown = PageRecord(url)
        }
    }

    /** Loading has ended, whether the page is shown or not. */
    @Synchronized fun finished(url: String) {
        val at = coming.indexOfLast { isSame(it.url, url) }
        if (at >= 0) drop(at + 1) else if (!isSame(url, shown.url)) drop(coming.size)
    }

    /** The page requested last is a download or was cancelled. */
    @Synchronized fun stayed() = drop(coming.size)

    private fun drop(count: Int) = repeat(count) { coming.removeFirst().decided.countDown() }

    companion object {
        private const val LIMIT = 10

        /** Not all reports contain the part after "#". */
        fun isSame(a: String?, b: String?) = a?.substringBefore('#') == b?.substringBefore('#')
    }
}
