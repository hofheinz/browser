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
