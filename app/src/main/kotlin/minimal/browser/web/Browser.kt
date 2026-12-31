package minimal.browser.web

import android.content.Context
import android.content.ContextWrapper
import android.content.MutableContextWrapper
import android.content.res.Configuration
import android.content.res.Resources
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.AtomicFile
import android.util.Size
import android.view.View
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import minimal.browser.core.Core
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean

/** @param cookies for the request, where they are allowed. */
class Download(
    val tab: Tab, val url: String, val disposition: String?, val type: String?, val length: Long, val referrer: String,
    val cookies: String?, val userAgent: String, val isInsecure: Boolean = isInsecure(url),
)

/**
 * The context of a WebView. Activities come and go, but WebView asks for the theme again and again
 * to find out whether pages should be dark, so this must come from the application.
 */
class PageContext(base: Context, private val application: Context, private val style: Int) : ContextWrapper(base) {
    private var theme: Resources.Theme? = null
    private var mode = 0

    /** A theme does not follow changes between day and night. */
    override fun getTheme(): Resources.Theme {
        val now = application.resources.configuration.uiMode
        theme?.let { if (mode == now) return it }
        mode = now
        return application.resources.newTheme().also {
            it.applyStyle(style, true)
            theme = it
        }
    }

    override fun getResources(): Resources = application.resources
}

/**
 * All tabs. Only for use on the main thread, unless noted otherwise.
 *
 * Profiles exist once in the app, with a single handler for service workers each. So a second
 * browser has to use those of the first, or it would take the service workers away from it.
 */
class Browser(val context: Context, val core: Core, directory: File, shared: Profiles? = null) {
    /** What only an activity can do. */
    interface Ui {
        /** Something about the tabs has changed. */
        fun changed()
        fun external(tab: Tab, url: String, gesture: Boolean)
        fun download(download: Download)
        /** The user tapped something that wanted to open a window, but the settings do not allow it. */
        fun popupRefused(tab: Tab)
        fun pressedLong(segment: Segment): Boolean
        fun scrolled(tab: Tab, now: Int, before: Int)
        fun askCredentials(tab: Tab, host: String, realm: String, answer: (Pair<String, String>?) -> Unit)
        fun confirm(tab: Tab, question: Int, answer: (Boolean) -> Unit)
        /** Answers with the resources that are granted. */
        fun askPermission(tab: Tab, origin: String, resources: List<String>, answer: (List<String>) -> Unit)
        fun chooseFiles(params: WebChromeClient.FileChooserParams, callback: ValueCallback<Array<Uri>>)
        fun fullScreen(tab: Tab, view: View, ended: () -> Unit)
        fun endFullScreen()
    }

    var ui: Ui? = null
        set(value) {
            field = value
            if (value == null) viewContext.baseContext = context
        }

    /** The context of all WebViews. They outlive activities, but need one for dialogs. */
    val viewContext = MutableContextWrapper(context)
    var viewport = Size(1080, 1920)

    private val main = Handler(Looper.getMainLooper())
    val profiles = shared ?: Profiles(::interceptServiceWorker).apply { removeLeftovers() }
    val data = SiteData(File(directory, "sites.json"), core, profiles)
    private val file = AtomicFile(File(directory, "tabs.json"))

    private val list = ArrayList<Tab>()
    val tabs: List<Tab> get() = list
    var current: Tab? = null
        private set
    /** States of closed tabs, the last one at the end. */
    private val closed = ArrayDeque<JSONObject>()
    val canReopen get() = closed.isNotEmpty()
    private var privateId: String? = null

    val safeBrowsing get() = core.setting("safe-browsing") != false

    // Changes.

    private val posted = AtomicBoolean()

    /** On any thread. */
    fun changedInBackground() {
        if (posted.compareAndSet(false, true)) main.post {
            posted.set(false)
            ui?.changed()
        }
    }

    fun changed() = changedInBackground()

    // Tabs.

    fun open(url: String?, private: Boolean = current?.isPrivate == true, select: Boolean = true): Tab {
        if (private && privateId == null) privateId = randomName()
        val tab = Tab(this, if (private) privateId else null)
        list.add(current?.let { list.indexOf(it) + 1 } ?: list.size, tab)
        if (url != null) tab.load(url)
        if (select || current == null) select(tab)
        changed()
        return tab
    }

    /** A page opens a window. It becomes a tab as soon as it is clear that it is no advertisement. */
    fun popup(opener: Segment): Segment {
        val tab = Tab(this, opener.tab.privateId, opener.tab)
        // Pages without address, whose content is written by the opener, are never announced.
        main.postDelayed({ if (tab.isLive) confirm(tab) }, 1000)
        return tab.adopt(opener.config)
    }

    fun confirm(tab: Tab) {
        if (tab.confirmed) return
        tab.confirmed = true
        list.add(list.indexOf(tab.opener) + 1, tab)
        if (tab.opener === current) select(tab)
        changed()
    }

    fun select(tab: Tab) {
        if (tab === current) return
        current?.hide()
        current = tab
        tab.show()
        list.filter { it.isLive && it !== tab }.sortedByDescending { it.lastUse }.drop(MAX_LIVE).forEach { it.freeze() }
        changed()
    }

    fun close(tab: Tab) {
        val at = list.indexOf(tab)
        if (at >= 0) {
            list.removeAt(at)
            val state = tab.save()
            if (!tab.isPrivate && state.getJSONArray("history").length() > 0) {
                closed += state
                while (closed.size > MAX_CLOSED) closed.removeFirst()
            }
        }
        tab.destroy()
        if (tab === current) {
            current = null
            (tab.opener?.takeIf { it in list } ?: list.getOrNull(at) ?: list.lastOrNull())?.let { select(it) }
        }
        if (tab.isPrivate && list.none { it.isPrivate }) endPrivate()
        cleanUpSoon()
        changed()
    }

    fun reopen() {
        val state = closed.removeLastOrNull() ?: return
        val tab = Tab(this, null)
        tab.restore(state)
        list.add(current?.let { list.indexOf(it) + 1 } ?: list.size, tab)
        select(tab)
    }

    /** Selects the tab that is `steps` further, starting over at the end. */
    fun step(steps: Int) {
        val at = list.indexOf(current ?: return)
        select(list[(at + steps).mod(list.size)])
    }

    fun move(tab: Tab, to: Int) {
        if (!list.remove(tab)) return
        list.add(to.coerceIn(0, list.size), tab)
        changed()
    }

    // Data of sites.

    private fun endPrivate() {
        val prefix = PRIVATE_PREFIX + (privateId ?: return)
        privateId = null
        // The WebViews that are being destroyed may still write.
        main.postDelayed({ for (name in profiles.names()) if (name.startsWith(prefix)) data.deleteAll(name) }, 500)
    }

    private val cleanUp = Runnable { data.cleanUp(inUse()) }

    fun inUse(): Set<Place> = list.flatMap { it.places }.toSet()

    private fun cleanUpSoon() {
        main.removeCallbacks(cleanUp)
        main.postDelayed(cleanUp, 500)
    }

    /** On a thread of WebView. */
    private fun interceptServiceWorker(profile: String, request: WebResourceRequest): WebResourceResponse? {
        val url = request.url.toString()
        if (!url.isWeb) return null
        // If it hides where it comes from, only what holds everywhere applies.
        val page = Segment.source(request.requestHeaders) ?: "https://unknown.invalid/"
        return Segment.response(core.check(page, url, request.method, false, request.requestHeaders), request.requestHeaders)
    }

    // Life.

    /** For all tabs, because WebViews without a window, or that get a new one, do not notice that it is night now. */
    fun configurationChanged(configuration: Configuration) = list.forEach { it.configurationChanged(configuration) }

    fun freezeOthers() = list.forEach { if (it !== current) it.freeze() }

    /** Restores the tabs of the last time and removes what sites were only allowed to keep until then. */
    fun start() {
        try {
            val root = JSONObject(String(file.readFully()))
            val states = root.getJSONArray("tabs")
            for (i in 0 until states.length()) list += Tab(this, null).apply { restore(states.getJSONObject(i)) }
            list.getOrNull(root.getInt("current"))?.let { select(it) }
        } catch (_: FileNotFoundException) {
            // First start.
        } catch (_: JSONException) {
            list.clear()
            file.delete()
        }
        cleanUpSoon()
    }

    fun save() {
        val kept = list.filter { !it.isPrivate }
        val states = JSONArray()
        for (tab in kept) states.put(tab.save())
        val root = JSONObject().put("tabs", states).put("current", kept.indexOf(current))
        val out = file.startWrite()
        try {
            out.write(root.toString().toByteArray())
            file.finishWrite(out)
        } catch (_: IOException) {
            file.failWrite(out)
        }
        data.save()
    }

    private companion object {
        /** Tabs other than the current one that keep their WebViews. */
        const val MAX_LIVE = 8
        const val MAX_CLOSED = 20
    }
}
