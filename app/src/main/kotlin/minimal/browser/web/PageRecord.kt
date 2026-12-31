package minimal.browser.web

import minimal.browser.core.Answer
import minimal.browser.core.Reason
import java.util.concurrent.ConcurrentLinkedDeque
import java.util.concurrent.atomic.AtomicInteger

/** What happened to a request, for the request log. */
class LogEntry(val url: String, val kind: String, val blocked: Boolean, val reason: Reason?) {
    val time = System.currentTimeMillis()
    /** Number of the same requests in a row. */
    @Volatile var count = 1
}

/** A page shown in a tab, with its requests. Used by several threads. */
class PageRecord(@Volatile var url: String) {
    val blocked = AtomicInteger()
    val requests = AtomicInteger()
    val log = ConcurrentLinkedDeque<LogEntry>()

    fun hasBlocked(url: String) = log.any { it.blocked && it.url == url }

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
