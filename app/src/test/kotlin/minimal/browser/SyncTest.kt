package minimal.browser

import android.os.Looper
import minimal.browser.core.Account
import minimal.browser.core.Core
import minimal.browser.core.CoreException
import minimal.browser.core.HttpClient
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * Several devices and a real WebDAV server, given by `-Pwebdav=http://localhost:8099/`, where the
 * user "user" has the password "secret".
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = TestApp::class, sdk = [35])
class SyncTest {
    @get:Rule val folder = TemporaryFolder()
    private val server = System.getProperty("webdav").orEmpty()
    private val account by lazy { Account("${server}sync-${System.nanoTime()}/", "user", "secret") }

    @Before fun serverIsThere() = assumeTrue(server.isNotEmpty())

    private fun device() = Core(folder.newFolder(), emptyList(), HttpClient())

    private fun Core.synchronise(key: String) {
        val report = sync(account, key)
        assertEquals("[]", report.getJSONArray("errors").toString())
        shadowOf(Looper.getMainLooper()).idle()
    }

    @Test fun devicesExchangeSettings() {
        val a = device()
        val b = device()
        assertNull(a.syncProbe(account))
        val key = a.syncCreate(account, "correct horse")
        a.setRulesText("no-scripting: news.example true\nnews.example cdn.example * noop")
        a.synchronise(key)

        assertTrue(b.syncProbe(account)!!.getBoolean("has_password"))
        assertThrows(CoreException::class.java) { b.syncJoin(account, "wrong horse") }.let { println("wrong password: ${it.message}") }
        assertEquals(key, b.syncJoin(account, "correct horse"))
        // What b already had stays.
        val folder = b.editBookmarks(JSONObject().put("op", "add").put("title", "Folder"))
        b.editBookmarks(JSONObject().put("op", "add").put("title", "B").put("url", "https://b.example/").put("parent", folder))
        b.synchronise(key)
        assertTrue("no-scripting: news.example true" in b.rulesText())
        a.synchronise(key)
        assertEquals(b.bookmarks().toString(), a.bookmarks().toString())
        assertEquals(2, a.bookmarks().length())
        assertEquals(setOf(b.device), a.syncDevices().keys)

        // Changes at the same time: the later one wins on both, others are not affected.
        a.set("switch", "zoom: x.example", "120")
        Thread.sleep(20)
        b.set("switch", "zoom: x.example", "150")
        a.set("switch", "no-scripting: news.example", null)
        for (device in listOf(a, b, a)) device.synchronise(key)
        for (device in listOf(a, b)) assertEquals("news.example cdn.example * noop\nzoom: x.example 150".lines().sorted(), device.rulesText().trim().lines().sorted())
        assertTrue(!a.syncPending() && !b.syncPending())

        // A new password for new devices, while old ones stay connected.
        a.syncChangePassword(account, key, "battery staple")
        val c = device()
        assertThrows(CoreException::class.java) { c.syncJoin(account, "correct horse") }
        assertEquals(key, c.syncJoin(account, "battery staple"))
        c.synchronise(key)
        b.synchronise(key)
        assertEquals(a.rulesText(), c.rulesText())
    }

    @Test fun errorsAreExplained() {
        val a = device()
        for (wrong in listOf(Account(account.url, "user", "wrong"), Account("http://localhost:1/", "user", "secret"), Account("http://example.com/", "user", "secret"), Account("nonsense", "", ""))) {
            println("${wrong.url}: ${assertThrows(CoreException::class.java) { a.syncProbe(wrong) }.message}")
        }
    }
}
