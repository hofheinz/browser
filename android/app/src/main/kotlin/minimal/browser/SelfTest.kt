package minimal.browser

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebView
import androidx.annotation.WorkerThread
import minimal.browser.core.Core
import minimal.browser.core.CoreException
import minimal.browser.core.Http
import minimal.browser.web.Browser
import minimal.browser.web.Download
import minimal.browser.web.Segment
import minimal.browser.web.Tab
import java.io.File
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ExecutionException
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

/**
 * Checks on the device whether the installed WebView does what the browser relies on. WebView
 * changes every few weeks without anybody having tested this app with it.
 *
 * Everything is as in real use, except that pages come from the device itself, and that rules and
 * filters are made for the test.
 */
class SelfTest(private val app: App, private val rules: String = RULES, private val filters: String = FILTERS) {
    class Result(val label: Int, val passed: Boolean)

    private val main = Handler(Looper.getMainLooper())
    private lateinit var server: LocalServer
    private lateinit var browser: Browser

    private object NoUi : Browser.Ui {
        override fun changed() = Unit
        override fun external(tab: Tab, url: String, gesture: Boolean) = Unit
        override fun download(download: Download) = Unit
        override fun popupRefused(tab: Tab) = Unit
        override fun pressedLong(segment: Segment) = false
        override fun scrolled(tab: Tab, now: Int, before: Int) = Unit
        override fun askCredentials(tab: Tab, host: String, realm: String, answer: (Pair<String, String>?) -> Unit) = answer(null)
        override fun confirm(tab: Tab, question: Int, answer: (Boolean) -> Unit) = answer(false)
        override fun askPermission(tab: Tab, origin: String, resources: List<String>, answer: (List<String>) -> Unit) = answer(emptyList())
        override fun chooseFiles(params: WebChromeClient.FileChooserParams, callback: ValueCallback<Array<Uri>>) = callback.onReceiveValue(null)
        override fun fullScreen(tab: Tab, view: View, ended: () -> Unit) = ended()
        override fun endFullScreen() = Unit
    }

    /** Takes several seconds. */
    @WorkerThread
    fun run(): List<Result> = synchronized(SelfTest) {
        val directory = File(app.cacheDir, "self-test").apply { mkdirs() }
        val core = core ?: Core(directory, emptyList(), Http { "{\"error\":\"offline\"}".toByteArray() }).also { core = it }
        server = LocalServer()
        try {
            check(core.setRulesText(rules).isEmpty())
            core.setUserFilters(filters)
            core.compile()
            server.handler = ::answer
            browser = onMain { Browser(app, core, directory, app.browser.profiles).apply { ui = NoUi } }
            listOf(
                // Without this one, others could pass just because nothing works at all.
                Result(R.string.test_pages, passes { visit("plain", "/script") == "ran" }),
                Result(R.string.test_scripts, passes { visit("no-scripts", "/script") == "start" }),
                Result(R.string.test_inline, passes { visit("no-inline", "/script") == "start" }),
                // Those inside of a frame of another site count like its files.
                Result(R.string.test_external, passes { visit("no-external", "/external") == "start" && !asked("other", "/script.js") && visit("no-external", "/frame") == "start" }),
                Result(R.string.test_requests, passes { visit("plain", "/advertisement") == "start" && !asked("ads", "/image.png") }),
                Result(R.string.test_hiding, passes { visit("plain", "/banner") == "none" }),
                Result(R.string.test_cookies, passes { visit("no-cookies", "/data?1") != "" && visit("no-cookies", "/data?2").startsWith("none,") && sent("no-cookies", "/data") == null }),
                Result(R.string.test_third_party, passes { visit("plain", "/frame?1") == "denied" && visit("plain", "/frame?2") == "denied" && sent("other", "/third") == null }),
                Result(R.string.test_storage, passes { visit("no-storage", "/data").endsWith(",denied") }),
                Result(R.string.test_deletion, passes {
                    visit("plain", "/data?1") == "none,none" && visit("plain", "/data?2").let { Thread.sleep(1500); visit("plain", "/data?3") } == "none,none" && sent("plain", "/data") == null
                }),
                Result(R.string.test_private, passes {
                    val other = load("private", "/data", false)
                    try {
                        title(other) == "none,none" && visit("private", "/data", private = true) == "none,none"
                    } finally {
                        onMain { browser.close(other) }
                    }
                }),
            )
        } finally {
            server.close()
            // What the last tabs have stored is only deleted now, with the rules of this test.
            Thread.sleep(1000)
        }
    }

    private fun answer(request: LocalServer.Request): LocalServer.Response? {
        val start = "<!doctype html><title>start</title>"
        val data = """<script>
            let storage; try { storage = localStorage.x || 'none'; localStorage.x = 'stored' } catch { storage = 'denied' }
            const result = (document.cookie || 'none') + ',' + storage; document.cookie = 'y=1'; document.title = result;
            if (parent !== self) parent.postMessage(storage, '*');
            </script>"""
        val cookie = "Set-Cookie" to "x=1; SameSite=None; Secure"
        return when (request.file) {
            "/script" -> LocalServer.Response("$start<script>document.title='ran'</script>")
            "/external" -> LocalServer.Response("$start<script src='${server.url("other", "/script.js")}'></script>")
            "/script.js" -> LocalServer.Response("document.title='ran'", "text/javascript")
            "/advertisement" -> LocalServer.Response("$start<img src='${server.url("ads", "/image.png")}'>")
            "/banner" -> LocalServer.Response("$start<p class=banner>x</p><script>document.title=getComputedStyle(document.querySelector('p')).display</script>")
            "/data" -> LocalServer.Response("$start$data", headers = arrayOf("Set-Cookie" to "x=1; HttpOnly"))
            "/third" -> LocalServer.Response("$start$data", headers = arrayOf(cookie))
            "/frame" -> LocalServer.Response("$start<script>onmessage=e=>document.title=e.data</script><iframe src='${server.url("other", "/third")}'></iframe>")
            else -> null
        }
    }

    private fun asked(host: String, file: String) = server.requests.any { it.host == host && it.file == file }

    /** The cookies of the last request. */
    private fun sent(host: String, file: String) = server.requests.last { it.host == host && it.file == file }.headers["cookie"]

    /** Opens a page in a new tab, and returns its title a moment later. */
    private fun visit(host: String, path: String, private: Boolean = false): String {
        val tab = load(host, path, private)
        try {
            return title(tab)
        } finally {
            onMain { browser.close(tab) }
        }
    }

    private fun load(host: String, path: String, private: Boolean): Tab {
        val tab = onMain { browser.open(server.url(host, path), private) }
        val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
        while (onMain { tab.isLoading || tab.title.isEmpty() }) {
            if (System.nanoTime() > end) throw TimeoutException()
            Thread.sleep(50)
        }
        return tab
    }

    private fun title(tab: Tab): String {
        Thread.sleep(400)
        return onMain { tab.title }
    }

    private fun passes(test: () -> Boolean) = try {
        test()
    } catch (_: TimeoutException) {
        false
    } catch (_: NoSuchElementException) {
        false
    }

    private fun <T> onMain(action: () -> T): T = FutureTask(action).also { main.post(it) }.get(20, TimeUnit.SECONDS)

    companion object {
        /** Cores are never freed, so the same one is used for all tests. */
        private var core: Core? = null

        private val RULES = """
            no-scripting: no-scripts.localhost true
            no-inline.localhost * inline-script block
            no-external.localhost * 3p-script block
            cookies: no-cookies.localhost block
            storage: no-storage.localhost block
        """.trimIndent()
        private const val FILTERS = "||ads.localhost^\nplain.localhost##.banner"

        /** Runs the test if WebView has changed since the last time. Only for use on the main thread. */
        fun runIfDue(app: App) {
            val state = app.getSharedPreferences("webview", Context.MODE_PRIVATE)
            val version = WebView.getCurrentWebViewPackage()?.versionName ?: return
            if (state.getString("tested", null) != "$version ${BuildConfig.VERSION_CODE}") run(app) {}
        }

        /** Runs the test and remembers what has failed. Calls `then` with `null` if it was not possible. */
        fun run(app: App, then: (List<Result>?) -> Unit) = app.background({ SelfTest(app).run() }) { outcome ->
            outcome.exceptionOrNull()?.let { if (it !is IOException && it !is CoreException && it !is TimeoutException && it !is ExecutionException) throw it }
            val results = outcome.getOrNull()
            Log.i("browser", "self-test: " + (results?.let { r -> "${r.count { it.passed }} of ${r.size}" } ?: "impossible"))
            if (results != null) app.getSharedPreferences("webview", Context.MODE_PRIVATE).edit()
                .putString("tested", "${WebView.getCurrentWebViewPackage()?.versionName} ${BuildConfig.VERSION_CODE}")
                .putString("failed", results.filter { !it.passed }.joinToString("\n") { app.getString(it.label) }).apply()
            app.changed()
            then(results)
        }
    }
}
