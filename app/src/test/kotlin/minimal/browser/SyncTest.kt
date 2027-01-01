package minimal.browser

import android.os.Looper
import minimal.browser.core.Account
import minimal.browser.core.Core
import minimal.browser.core.CoreException
import minimal.browser.core.HttpClient
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * Several devices and real servers, where the user "user" has the password "secret":
 * `-Pwebdav=http://localhost:8099/ -Pcaldav=http://localhost:8098/`. Several addresses of servers
 * with calendars and address books are separated by commas.
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = TestApp::class, sdk = [35])
class SyncTest {
    @get:Rule val folder = TemporaryFolder()

    private fun servers(name: String) = System.getProperty(name).orEmpty().split(',').filter { it.isNotEmpty() }.also { assumeTrue(it.isNotEmpty()) }

    private fun device(kind: String = "android-phone") = Core(folder.newFolder(), emptyList(), HttpClient()).apply { setKind(kind) }

    private fun Core.synchronise(account: Account, key: String) {
        val report = sync(account, key)
        assertEquals("[]", report.getJSONArray("errors").toString())
        shadowOf(Looper.getMainLooper()).idle()
    }

    /** What happens with the storage of an account that nobody has used before. */
    private fun exchange(entered: Account) {
        val a = device()
        val b = device()
        val first = a.syncConnect(entered, "correct horse")
        println("${entered.kind} ${entered.url}: ${first.url}\n  ${a.syncRequests().joinToString("\n  ")}")
        assertTrue(first.created)
        val key = first.key
        val account = Account(first.url, entered.user, entered.password, entered.kind)
        a.setRulesText("no-scripting: news.example true\nnews.example cdn.example * noop")
        a.synchronise(account, key)

        println("wrong password: ${assertThrows(CoreException::class.java) { b.syncConnect(entered, "wrong horse") }.message}")
        b.syncConnect(entered, "correct horse").let { assertTrue(!it.created && it.key == key && it.url == first.url) }
        // What b already had stays.
        val folder = b.editBookmarks(JSONObject().put("op", "add").put("title", "Folder"))
        b.editBookmarks(JSONObject().put("op", "add").put("title", "B").put("url", "https://b.example/").put("parent", folder))
        b.synchronise(account, key)
        assertTrue("no-scripting: news.example true" in b.rulesText())
        a.synchronise(account, key)
        assertEquals(b.bookmarks().toString(), a.bookmarks().toString())
        assertEquals(2, a.bookmarks().length())
        assertEquals(setOf(b.device), a.syncDevices().keys)

        // Changes at the same time: the later one wins on both, others are not affected.
        a.set("switch", "zoom: x.example", "120")
        Thread.sleep(20)
        b.set("switch", "zoom: x.example", "150")
        a.set("switch", "no-scripting: news.example", null)
        for (device in listOf(a, b, a)) device.synchronise(account, key)
        for (device in listOf(a, b)) assertEquals("news.example cdn.example * noop\nzoom: x.example 150".lines().sorted(), device.rulesText().trim().lines().sorted())
        assertTrue(!a.syncPending() && !b.syncPending())

        // Large files have to survive, too.
        val filters = (1..9000).joinToString("\n") { "||host-${(it * 7919L).toString(36)}-${it.toString(16)}.example^" }
        a.setUserFilters(filters)
        a.synchronise(account, key)
        b.synchronise(account, key)
        assertEquals(filters.length, b.userFilters().trim().length)
        a.setUserFilters("")
        a.synchronise(account, key)
        b.synchronise(account, key)
        assertEquals("", b.userFilters().trim())

        // Another kind of device, which has its own zoom.
        val tablet = device("android-tablet")
        tablet.syncConnect(account, "correct horse")
        tablet.synchronise(account, key)
        assertEquals("news.example cdn.example * noop", tablet.rulesText().trim())

        // A new password for new devices, while old ones stay connected.
        a.syncChangePassword(account, key, "battery staple")
        val c = device()
        assertThrows(CoreException::class.java) { c.syncConnect(account, "correct horse") }
        assertEquals(key, c.syncConnect(account, "battery staple").key)
        c.synchronise(account, key)
        b.synchronise(account, key)
        assertEquals(a.rulesText(), c.rulesText())
    }

    /** Neither the folder nor those above exist. */
    @Test fun files() = servers("webdav").forEach { exchange(Account("${it}new ${System.nanoTime()}/folder/", "user", "secret")) }

    /** Nothing may be left from an earlier run. */
    @Test fun calendars() = servers("caldav").forEach { exchange(Account(it, "user", "secret", Account.Kind.CALDAV)) }

    @Test fun addressBooks() = servers("caldav").forEach { exchange(Account(it, "user", "secret", Account.Kind.CARDDAV)) }

    @Test fun errorsAreExplained() {
        val a = device()
        val url = servers("webdav")[0] + "errors/"
        for (wrong in listOf(Account(url, "user", "wrong"), Account("http://localhost:1/", "user", "secret"), Account("http://example.com/", "user", "secret"), Account("nonsense ", "", "", Account.Kind.CALDAV))) {
            println("${wrong.url}: ${assertThrows(CoreException::class.java) { a.syncConnect(wrong, "correct horse") }.message}\n  ${a.syncRequests()}")
        }
    }
}
