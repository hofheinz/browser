package minimal.browser

import minimal.browser.core.HttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.IOException

/** Redirections of downloads. */
@RunWith(RobolectricTestRunner::class)
class HttpClientTest {
    private val server = LocalServer()

    @After fun end() = server.close()

    private fun to(url: String, status: String = "302 Found") = LocalServer.Response(ByteArray(0), status = status, headers = listOf("Location" to url))

    @Test fun cookiesGoWhereTheyBelong() {
        val one = "http://localhost:${server.port}"
        val two = "http://127.0.0.1:${server.port}"
        server.handler = { r ->
            when (r.path) {
                "/start" -> to("$two/hop")
                "/hop" -> to("/file?x", "307 Temporary Redirect")
                "/file?x" -> LocalServer.Response("content", "application/pdf", "Content-Disposition" to "attachment; filename=a.pdf")
                "/loop" -> to("/loop")
                "/elsewhere" -> to("file:///etc/passwd")
                else -> null
            }
        }
        val client = HttpClient()
        fun follow(url: String) = client.follow(url) { mapOf("Cookie" to if (it.startsWith(one)) "of=one" else "of=two") }
        val target = follow("$one/start")
        assertEquals(listOf("$two/file?x", "application/pdf", "attachment; filename=a.pdf", 7L), listOf(target.url, target.type, target.disposition, target.length))
        // The device itself needs no encryption.
        assertFalse(target.isInsecure)
        assertEquals(listOf("/start of=one", "/hop of=two", "/file?x of=two"), server.requests.map { "${it.path} ${it.headers["cookie"]}" })
        assertTrue(server.requests.none { "okhttp" in it.headers["user-agent"].orEmpty() })
        for (path in listOf("/loop", "/elsewhere", "/missing")) assertThrows(IOException::class.java) { follow(one + path) }
        assertThrows(IOException::class.java) { follow("file:///etc/passwd") }
    }
}
