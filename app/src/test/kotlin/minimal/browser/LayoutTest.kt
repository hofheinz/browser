package minimal.browser

import minimal.browser.ui.Address
import minimal.browser.ui.Bar
import minimal.browser.ui.Edge
import minimal.browser.ui.Item
import minimal.browser.ui.Layout
import minimal.browser.ui.LayoutException
import minimal.browser.ui.Policy
import minimal.browser.ui.ShownAddress
import minimal.browser.ui.distribute
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class LayoutTest {
    private val known = setOf("back", "url", "tabs", "menu", "js", "spacer", "tab-next", "share")
    private fun parse(text: String) = Layout.parse(text, known)

    @Test fun text() {
        val text = """
            top(height=40,hide=scroll): js spacer*1 back(width=60,prio=-2)
            bottom: url*1.5(min=120,left=tab-next) menu(long=tabs)
            menu: share
        """.trimIndent()
        val layout = parse("  # comment\n\n$text  # end")
        assertEquals(Bar(Edge.TOP, listOf(Item("js"), Item("spacer", 1f), Item("back", width = 60, priority = -2)), 40, true), layout.bars[0])
        assertEquals(Item("url", 1.5f, 120, 0, mapOf("left" to "tab-next")), layout.bars[1].items[0])
        assertEquals(listOf(Item("share")), layout.menu)
        assertEquals(text, layout.toString())
        assertEquals(layout, parse(layout.toString()))
        assertEquals(parse("top: url*1(min=1,long=tabs)"), parse("top :  url*1( min = 1 , long = tabs )"))
        assertEquals(emptyList<Bar>(), parse("").bars)
    }

    @Test fun errors() {
        for ((text, line) in listOf(
            "left: js" to 1, "top js" to 1, "top: js\nbottom: nothing" to 2, "top: js*" to 1, "top: js(width)" to 1, "top: js(width=-1)" to 1,
            "top: js(color=red)" to 1, "top(height=5): js" to 1, "top(hide=1): js" to 1, "top: js(long=nothing)" to 1, "top: js)" to 1, "top(: js" to 1,
        )) {
            assertEquals(text, line, assertThrows(text, LayoutException::class.java) { parse(text) }.line)
        }
    }

    private fun widths(text: String, available: Int) = distribute(parse("top: $text").bars[0].items, available, { 48 }, { it })

    @Test fun widths() {
        assertEquals(listOf(48, 204, 48), widths("back url*1 menu", 300))
        assertEquals(listOf(48, 104, 100, 48), widths("back url*1 spacer(width=100) menu", 300))
        // In proportion, without gaps from rounding.
        assertEquals(listOf(33, 34, 33), widths("spacer*1 url*1 spacer*1", 100))
        assertEquals(listOf(200, 100), widths("url*2 spacer*1", 300))
        // The minimum of one leaves less for the others.
        assertEquals(listOf(250, 50), widths("url*1(min=250) spacer*1", 300))
        // Not enough space: the last one goes first, unless priorities say otherwise.
        assertEquals(listOf(48, 48, null), widths("back js tabs", 100))
        assertEquals(listOf(null, 48, 48), widths("back(prio=-1) js tabs", 100))
        assertEquals(listOf(52, null, null, 48), widths("url*1(min=40) js tabs menu(prio=9)", 100))
        assertEquals(listOf(null), widths("back", 10))
    }

    @Test fun addresses() {
        fun of(text: String) = Address.of(text, "https://s.example/?q=%s")
        assertEquals("https://example.com", of(" example.com "))
        assertEquals("https://example.com/A?b#c", of("Example.com/A?b#c"))
        assertEquals("https://example.com:8080/x", of("example.com:8080/x"))
        assertEquals("http://example.com/a%20b", of("HTTP://Example.com/a b"))
        assertEquals("https://xn--mnchen-3ya.de/ü", of("münchen.de/ü"))
        assertEquals("https://192.168.1.1", of("192.168.1.1"))
        assertEquals("https://[::1]:80/", of("[::1]:80/"))
        assertEquals("https://localhost:3000", of("localhost:3000"))
        assertEquals("about:blank", of("about:blank"))
        assertEquals("tel:123x", of("tel:123x"))
        for ((text, query) in listOf("what is example.com" to "what+is+example.com", "1.5" to "1.5", "c++" to "c%2B%2B", "word" to "word", "300.1.1.1" to "300.1.1.1", "note: buy milk" to "note%3A+buy+milk", "a.b" to "a.b")) {
            assertEquals("https://s.example/?q=$query", of(text))
        }
        assertNull(Address.of("word", ""))
        assertNull(Address.of("  ", "https://s.example/?q=%s"))
    }

    @Test fun scopes() {
        assertEquals(listOf("a.b.example.com", "b.example.com", "example.com"), Policy.hosts("a.b.example.com", "example.com"))
        assertEquals(listOf("example.com"), Policy.hosts("example.com", "example.com"))
        assertEquals(listOf("example.com", "*"), Policy.hosts("example.com", "*"))
        assertEquals(listOf("*"), Policy.hosts("", "*"))
        assertEquals(listOf("192.168.1.1"), Policy.hosts("192.168.1.1", "192.168.1.1"))
    }

    @Test fun shownAddresses() {
        fun shown(url: String) = ShownAddress.of(url).let { it.host to it.rest }
        assertEquals("a.example:8080" to "/x?y#z", shown("https://user:bank.example@a.example:8080/x?y#z"))
        assertEquals("a.example" to "", shown("http://a.example/"))
        assertEquals("a.example" to "?//bank.example", shown("https://a.example?//bank.example"))
        assertEquals("a.example" to "", shown("blob:https://a.example/https://bank.example/"))
        assertEquals("blob:" to "", shown("blob:null/https://bank.example/"))
        assertEquals("about:" to "", shown("about:blank#https://bank.example/"))
        assertEquals("data:" to "", shown("data:text/html,https://bank.example/"))
        assertEquals("about:blank" to "", shown("about:blank"))
        assertEquals("" to "", shown(""))
    }
}
