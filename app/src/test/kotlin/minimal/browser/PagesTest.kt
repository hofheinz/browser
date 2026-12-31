package minimal.browser

import minimal.browser.web.Pages
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

/** With reports in orders that have been seen with WebView. */
class PagesTest {
    private val pages = Pages("about:blank")
    private val a = "https://a.example/"
    private val b = "https://b.example/"

    @Test fun onePageAfterTheOther() {
        for (url in listOf(a, b)) {
            pages.started(url)
            val next = pages.next!!
            assertEquals(1, next.decided.count)
            pages.committed(url)
            assertSame(next, pages.shown)
            assertEquals(0, next.decided.count)
            assertNull(pages.next)
            pages.finished(url)
            assertSame(next, pages.shown)
        }
    }

    @Test fun lateReports() {
        pages.started(a)
        val first = pages.next
        pages.started(b)
        val second = pages.next
        pages.committed(a)
        assertSame(first, pages.shown)
        assertSame(second, pages.next)
        pages.finished(a)
        assertSame(second, pages.next)
        pages.committed("$b#part")
        assertSame(second, pages.shown)
        assertEquals("$b#part", pages.shown.url)
        assertNull(pages.next)
    }

    @Test fun pagesThatAreNeverShown() {
        pages.started(a)
        pages.committed(a)
        val shown = pages.shown
        // A page without content.
        pages.started(b)
        val next = pages.next!!
        pages.finished(b)
        assertNull(pages.next)
        assertEquals(0, next.decided.count)
        // A download.
        pages.started(b)
        pages.stayed()
        assertNull(pages.next)
        // The same page once more, which is not finished if it is cancelled.
        pages.started(a)
        pages.finished(a)
        assertNull(pages.next)
        assertSame(shown, pages.shown)
    }

    @Test fun redirections() {
        pages.started(a)
        val next = pages.next
        pages.redirected(b)
        assertSame(next, pages.next)
        pages.committed(b)
        assertSame(next, pages.shown)
        // After a form, nobody tells.
        pages.started(a)
        val answer = pages.next
        pages.committed("https://c.example/")
        assertSame(answer, pages.shown)
        assertEquals("https://c.example/", pages.shown.url)
        // An empty page is no answer of a server.
        pages.started(a)
        pages.committed("about:blank")
        assertEquals("about:blank", pages.shown.url)
        assertEquals(a, pages.next!!.url)
    }

    @Test fun manyPages() {
        repeat(100) { pages.started("$a$it") }
        assertEquals("${a}99", pages.next!!.url)
        pages.committed("${a}99")
        assertNull(pages.next)
    }
}
