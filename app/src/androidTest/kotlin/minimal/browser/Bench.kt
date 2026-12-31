package minimal.browser

import android.net.Uri
import android.view.View
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import androidx.test.platform.app.InstrumentationRegistry
import minimal.browser.core.Change
import minimal.browser.core.Core
import minimal.browser.core.Http
import minimal.browser.web.Browser
import minimal.browser.web.Download
import minimal.browser.web.Segment
import minimal.browser.web.Tab
import org.json.JSONObject
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** The browser without its user interface, with a server to visit. */
class Bench(rules: String = "", filters: String = "", private val directory: File = freshDirectory()) : AutoCloseable {
    val context = InstrumentationRegistry.getInstrumentation().targetContext
    val server = LocalServer()
    val events = CopyOnWriteArrayList<String>()
    var grant: (List<String>) -> List<String> = { emptyList() }

    val core = Core(directory, emptyList(), Http { JSONObject().put("error", "offline").toString().toByteArray() })

    init {
        val errors = core.setRulesText(rules)
        check(errors.isEmpty()) { "rules: $errors" }
        core.setUserFilters(filters)
        core.compile()
    }

    var browser = onMain { newBrowser() }

    fun newBrowser() = Browser(context, core, directory).apply { ui = FakeUi() }

    inner class FakeUi : Browser.Ui {
        override fun changed() = Unit
        override fun external(tab: Tab, url: String, gesture: Boolean) { events += "external $url" }
        override fun download(download: Download) { events += "download ${download.url}" }
        override fun popupRefused(tab: Tab) { events += "popup refused" }
        override fun pressedLong(segment: Segment) = false
        override fun scrolled(tab: Tab, now: Int, before: Int) = Unit
        override fun askCredentials(tab: Tab, host: String, realm: String, answer: (Pair<String, String>?) -> Unit) {
            events += "credentials $realm"
            answer("user" to "secret")
        }
        override fun confirm(tab: Tab, question: Int, answer: (Boolean) -> Unit) = answer(true)
        override fun askPermission(tab: Tab, origin: String, resources: List<String>, answer: (List<String>) -> Unit) = answer(grant(resources))
        override fun chooseFiles(params: WebChromeClient.FileChooserParams, callback: ValueCallback<Array<Uri>>) = callback.onReceiveValue(null)
        override fun fullScreen(tab: Tab, view: View, ended: () -> Unit) = Unit
        override fun endFullScreen() = Unit
    }

    /** Sets switches. */
    fun set(vararg changes: Pair<String, String?>) {
        core.apply(changes.map { (key, value) -> Change("switch", key, value) })
    }

    fun page(vararg pages: Pair<String, String>) = respond(*pages.map { (path, body) ->
        path to LocalServer.Response(body, if (path.endsWith(".js")) "text/javascript" else "text/html; charset=utf-8")
    }.toTypedArray())

    private val responses = java.util.concurrent.ConcurrentHashMap<String, LocalServer.Response>()

    /** By path, or host and path. */
    fun respond(vararg new: Pair<String, LocalServer.Response>) {
        responses += new
        server.handler = { r -> responses[r.host + r.file] ?: responses[r.file] ?: if (r.file == "/favicon.ico") null else LocalServer.Response("<title>${r.path}</title>") }
    }

    init {
        respond()
    }

    fun url(host: String, path: String) = server.url(host, path)

    fun redirect(to: String, status: String = "302 Found", vararg headers: Pair<String, String>) =
        LocalServer.Response(ByteArray(0), status = status, headers = headers.toList() + ("Location" to to))

    fun open(url: String, private: Boolean = false): Tab {
        val tab = onMain { browser.open(url, private) }
        await(tab, url)
        return tab
    }

    fun load(tab: Tab, url: String, end: String = url) {
        onMain { tab.load(url) }
        await(tab, end)
    }

    /** Waits until the tab shows a page completely, or a notice for it. */
    fun await(tab: Tab, url: String) = until("$url in ${describe(tab)}") { tab.url == url && !tab.isLoading }

    fun describe(tab: Tab) = onMain {
        val (entries, index) = tab.history()
        "tab at ${tab.url} (notice ${tab.notice?.javaClass?.simpleName}, loading ${tab.isLoading}, history ${entries.map { it.url }} at $index)"
    }

    fun until(what: String, seconds: Int = 20, condition: () -> Boolean) {
        val end = System.nanoTime() + seconds * 1_000_000_000L
        while (!onMain(condition)) {
            if (System.nanoTime() > end) throw AssertionError("timeout: $what; tabs: ${onMain { browser.tabs.toList() }.map { describe(it) }}, events $events, requests ${server.requests}")
            Thread.sleep(50)
        }
    }

    fun eval(tab: Tab, js: String): String {
        val latch = CountDownLatch(1)
        var result = "timeout"
        onMain {
            tab.current!!.view.evaluateJavascript("(function(){try{return ($js)}catch(e){return 'throws '+e.name}})()") {
                result = it
                latch.countDown()
            }
        }
        latch.await(20, TimeUnit.SECONDS)
        return result.removeSurrounding("\"").replace("\\\"", "\"")
    }

    fun title(tab: Tab) = onMain { tab.title }

    fun awaitTitle(tab: Tab, title: String) = until("title '$title', is '${title(tab)}'") { tab.title == title }

    /** Follows a link as a page does. */
    fun go(tab: Tab, url: String, end: String = url) {
        eval(tab, "location.href='$url'")
        await(tab, end)
    }

    fun submit(tab: Tab, url: String) = eval(tab, "(()=>{const f=document.createElement('form');f.method='post';f.action='$url';document.body.append(f);f.submit()})()")

    fun back(tab: Tab, end: String) {
        onMain { tab.back() }
        await(tab, end)
    }

    override fun close() {
        onMain { browser.tabs.toList().forEach { browser.close(it) } }
        server.close()
        // Data of sites is deleted a little later.
        Thread.sleep(700)
    }

    companion object {
        fun freshDirectory() = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "bench-${System.nanoTime()}").apply { mkdirs() }
    }
}
