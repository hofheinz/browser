package minimal.browser.web

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.net.Uri
import android.net.http.SslError
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.view.View
import android.view.ViewGroup
import android.webkit.ConsoleMessage
import android.webkit.GeolocationPermissions
import android.webkit.HttpAuthHandler
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.SslErrorHandler
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import androidx.webkit.WebViewMediaIntegrityApiStatusConfig
import androidx.webkit.WebViewMediaIntegrityApiStatusConfig.WEBVIEW_MEDIA_INTEGRITY_API_DISABLED
import androidx.webkit.WebViewMediaIntegrityApiStatusConfig.WEBVIEW_MEDIA_INTEGRITY_API_ENABLED_WITHOUT_APP_IDENTITY
import minimal.browser.R
import minimal.browser.core.Answer
import minimal.browser.core.PagePlan
import minimal.browser.core.Reason
import java.io.ByteArrayInputStream
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** One WebView, which shows a part of a tab's history. */
@SuppressLint("SetJavaScriptEnabled")
class Segment(val tab: Tab, config: Config) : HistoryItem, Bridge.Owner {
    private val browser = tab.browser
    private val core = browser.core
    private val main = Handler(Looper.getMainLooper())

    @Volatile var config = config
        private set

    /** Whether this is what the tab shows or is about to show. Others may not go anywhere. */
    @Volatile var active = true

    private val pages = Pages(BLANK)
    val record get() = pages.shown
    /** What to return to if a form that needed other settings does not lead to another page. */
    private var before: Config? = null

    override val url get() = record.url
    var title = ""
        private set
    var icon: Bitmap? = null
        private set
    /** In percent, 100 if nothing is loading. */
    var progress = 100
        private set
    /** Shown in place of the page. */
    @Volatile var notice: Notice? = null
        private set
    /** The address the notice is about, as WebView gives it. */
    private var failure: String? = null
    /** What to load as soon as WebView has put its own error page in place. Before, it might forget it. */
    private var queued: (() -> Unit)? = null
    private var settling = false
    var gone = false
        private set
    /** The address this was last told to load. */
    var requested = ""
        private set
    /** Position in the history when the page changed last. */
    private var last = 0
    var travelling = false

    val view: WebView
    private val settings: WebSettings

    init {
        val theme = when (config.shade) {
            Shade.LIGHT -> R.style.Page_Light
            Shade.AUTO -> R.style.Page_Auto
            Shade.FORCED -> R.style.Page_Dark
        }
        val data = browser.profiles[config.profile]
        view = WebView(PageContext(browser.viewContext, browser.context, theme))
        if (config.profile != DEFAULT_PROFILE) WebViewCompat.setProfile(view, config.profile)
        settings = view.settings.apply {
            javaScriptEnabled = config.javascript
            domStorageEnabled = config.domStorage
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            // Without a tap, pages get the same answer as in other browsers.
            javaScriptCanOpenWindowsAutomatically = false
            setSupportMultipleWindows(true)
            useWideViewPort = true
            loadWithOverviewMode = true
            builtInZoomControls = true
            displayZoomControls = false
            safeBrowsingEnabled = browser.safeBrowsing
        }
        UserAgent.apply(settings, browser.context, config.desktop)
        if (supports(WebViewFeature.ALGORITHMIC_DARKENING)) {
            WebSettingsCompat.setAlgorithmicDarkeningAllowed(settings, config.shade == Shade.FORCED)
        }
        if (!Hooks.integrity && supports(WebViewFeature.WEBVIEW_MEDIA_INTEGRITY_API_STATUS)) {
            // By default, every page can have Google attest which app and device this is. Players
            // that ask for it wait for the answer.
            val status = if (config.protectedMedia) WEBVIEW_MEDIA_INTEGRITY_API_ENABLED_WITHOUT_APP_IDENTITY else WEBVIEW_MEDIA_INTEGRITY_API_DISABLED
            WebSettingsCompat.setWebViewMediaIntegrityApiStatus(settings, WebViewMediaIntegrityApiStatusConfig.Builder(status).build())
        }
        data.cookies.setAcceptThirdPartyCookies(view, config.thirdPartyCookies)

        val name = randomName()
        val token = randomName()
        view.addJavascriptInterface(Bridge(core, token, this), name)
        Hooks.script?.let { WebViewCompat.addDocumentStartJavaScript(view, it, setOf("https://m.youtube.com", "https://www.youtube.com")) }
        WebViewCompat.addDocumentStartJavaScript(view, core.pageScript(name, token), setOf("*"))
        @Suppress("ClickableViewAccessibility")
        view.setOnTouchListener { _, event ->
            if (Hooks.relaxed && event.actionMasked == android.view.MotionEvent.ACTION_DOWN) settings.mediaPlaybackRequiresUserGesture = false
            false
        }

        view.webViewClient = Client()
        view.webChromeClient = Chrome()
        view.setDownloadListener { url, _, disposition, type, length ->
            pages.stayed()
            stayed()
            tab.downloading(this)
            browser.ui?.download(Download(tab, url, disposition, type, length, record.url, cookies(url), settings.userAgentString))
        }
        view.setOnLongClickListener { browser.ui?.pressedLong(this) ?: false }
        view.setOnScrollChangeListener { _, _, y, _, old -> browser.ui?.scrolled(tab, y, old) }
        view.layout(0, 0, browser.viewport.width, browser.viewport.height)
    }

    /** What this would send. On any thread. */
    fun cookies(url: String): String? = if (url.isWeb) browser.profiles[config.profile].cookies.getCookie(url) else null

    // History.

    private val history get() = view.copyBackForwardList()
    override val size get() = history.size
    override val index get() = history.currentIndex
    override fun entry(offset: Int): HistoryEntry {
        val item = history.getItemAtIndex(offset)
        // Until the page has set it, WebView gives the address as title.
        return HistoryEntry(item.url, item.title?.takeUnless { it == item.url || "https://$it" == item.url } ?: "")
    }

    fun travel(steps: Int) {
        notice = null
        whenSettled {
            travelling = true
            view.goBackOrForward(steps)
        }
    }

    /** Loads a page that has been checked. */
    fun load(url: String) {
        notice = null
        progress = 0
        requested = url
        whenSettled { view.loadUrl(url) }
    }

    fun stop() {
        if (queued != null) progress = 100
        queued = null
        view.stopLoading()
    }

    private fun whenSettled(action: () -> Unit) {
        if (settling) queued = action else action()
    }

    private val settled = Runnable {
        settling = false
        val action = queued
        queued = null
        if (!gone) action?.invoke()
    }

    /** The page has failed. WebView will replace it by an error page, which is not visible. */
    private fun failed(url: String, notice: Notice) {
        this.notice = notice
        failure = url
        settling = true
        main.removeCallbacks(settled)
        // In case that it never tells.
        main.postDelayed(settled, 1000)
        tab.failed(this)
    }

    /** Settings that make no difference to the safety of a page. */
    private fun adjust(plan: PagePlan) {
        settings.textZoom = plan.zoom
        settings.mediaPlaybackRequiresUserGesture = !plan.autoplay
    }

    fun destroy() {
        if (gone) return
        gone = true
        active = false
        (view.parent as? ViewGroup)?.removeView(view)
        view.stopLoading()
        // WebView does not like to be destroyed by its own callbacks.
        main.post { view.destroy() }
    }

    // Which page is this?

    /** The target of a redirection, which the interceptor does not see. */
    fun redirected(url: String) {
        requested = url
        pages.redirected(url)
    }

    private fun committed(url: String) {
        pages.committed(url)
        // The failure of the page before can have been reported after this one was requested.
        if (!Pages.isSame(failure, url)) notice = null
        synchronized(this) { if (pages.next == null) before = null }
    }

    /** What was loading does not replace the page: it is a download, was cancelled, or is nothing. */
    @Synchronized private fun stayed() {
        if (pages.next != null) return
        val old = before ?: return
        before = null
        settings.javaScriptEnabled = old.javascript
        settings.domStorageEnabled = old.domStorage
        browser.profiles[old.profile].cookies.setAcceptThirdPartyCookies(view, old.thirdPartyCookies)
        config = old
    }

    /**
     * The page a request belongs to. The new page can already load something before we are told
     * that it has replaced the old one. As their settings can differ, better wait than guess.
     */
    private fun recordOf(headers: Map<String, String>): PageRecord {
        val old = record
        val next = pages.next ?: return record
        val source = source(headers)
        if (source != null && origin(source) == origin(old.url) && source != next.url.substringBefore('#')) return old
        if (next.decided.await(500, TimeUnit.MILLISECONDS)) return record
        return if (source != null && origin(source) == origin(next.url)) next else old
    }

    override fun documentStarted(href: String, origin: String) {
        // Frames are the way for others to store something.
        val source = if (href.isWeb) href else origin
        if (source.isWeb) tab.touch(config.profile, source)
    }

    override fun wasBlocked(url: String) = record.hasBlocked(url) || pages.next?.hasBlocked(url) == true

    override fun policyBlocked(url: String, directive: String) {
        val kind = when (directive.substringBefore("-src")) {
            "script" -> "script"
            "img" -> "image"
            "frame", "child" -> "sub_frame"
            "font" -> "font"
            "style" -> "stylesheet"
            "connect" -> "xmlhttprequest"
            "worker" -> "worker"
            else -> "other"
        }
        record.add(LogEntry(url, kind, true, Reason(directive, Reason.Source.RULE)))
        tab.changedInBackground()
    }

    // Requests. These methods run on threads of WebView.

    private fun intercept(request: WebResourceRequest): WebResourceResponse? {
        val url = request.url.toString()
        if (!url.isWeb) return null
        if (request.url.host?.endsWith("googlevideo.com") == true) android.util.Log.i("BENCH", "stream: ${request.method} ${request.url.path} ${request.url.query?.split('&')?.filter { it.substringBefore('=') in setOf("expire", "sabr", "itag", "mime", "c", "ctier", "rn", "alr", "pot") }?.joinToString("&") { it.take(40) }}")
        Hooks.video?.let { video ->
            if (request.url.host?.endsWith("googlevideo.com") == true && request.url.path == "/videoplayback") {
                android.util.Log.i("BENCH", "videoplayback ${request.method} ${request.requestHeaders["Range"]} ${url.takeLast(60)}")
                val from = Regex("bytes=(\\d+)-").find(request.requestHeaders["Range"].orEmpty())?.groupValues?.get(1)?.toInt() ?: 0
                val headers = mapOf("Access-Control-Allow-Origin" to "*", "Accept-Ranges" to "bytes", "Content-Length" to "${video.size - from}", "Content-Range" to "bytes $from-${video.size - 1}/${video.size}")
                return WebResourceResponse("video/mp4", null, 206, "Partial Content", headers, video.inputStream(from, video.size - from))
            }
        }
        if (request.isForMainFrame) return interceptPage(url, request.method)
        val record = recordOf(request.requestHeaders)
        val answer = core.check(record.url, url, request.method, false, request.requestHeaders)
        record.add(url, answer)
        if (answer.block) tab.changedInBackground()
        else if (config.thirdPartyCookies) tab.touch(config.profile, url)
        return response(answer, request.requestHeaders)
    }

    /**
     * Links and redirections have already been checked. What only comes by here are forms, and
     * steps through the history by the page.
     */
    private fun interceptPage(url: String, method: String): WebResourceResponse? {
        if (!active) return nothing()
        val get = method.equals("GET", true)
        var verdict: Verdict = tab.judge(url, get, config)
        if (verdict is Verdict.Move && !get) {
            if (verdict.config.profile == config.profile) {
                adopt(verdict.config)
                verdict = Verdict.Load
            } else {
                verdict = Verdict.Show(Notice.FormLost(url))
            }
        }
        if (verdict == Verdict.Load) {
            pages.started(url)
            tab.touch(config.profile, url)
            val plan = core.plan(url)
            main.post {
                if (gone) return@post
                adjust(plan)
                tab.changed()
            }
            return null
        }
        main.post { if (!gone) tab.handle(verdict, this) }
        return nothing()
    }

    /** Changes the settings before a form is sent. */
    private fun adopt(new: Config) {
        synchronized(this) { if (before == null) before = config }
        settings.javaScriptEnabled = new.javascript
        settings.domStorageEnabled = new.domStorage
        val done = CountDownLatch(1)
        main.post {
            if (!gone) browser.profiles[config.profile].cookies.setAcceptThirdPartyCookies(view, new.thirdPartyCookies)
            done.countDown()
        }
        done.await(5, TimeUnit.SECONDS)
        config = config.copy(javascript = new.javascript, domStorage = new.domStorage, thirdPartyCookies = new.thirdPartyCookies)
    }

    private inner class Client : WebViewClient() {
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest) = intercept(request)

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url.toString()
            if (request.url.scheme?.lowercase() in setOf("about", "blob", "data")) return false
            if (!url.isWeb) {
                browser.ui?.external(tab, url, request.hasGesture())
                tab.leaving(this@Segment)
                return true
            }
            if (!request.isForMainFrame) return false
            if (!active) return true
            return tab.navigating(this@Segment, url, request.isRedirect)
        }

        override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
            if (gone) return
            committed(url)
            title = ""
            icon = favicon
            if (url.isWeb) adjust(core.plan(url))
            tab.committed(this@Segment)
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
            if (gone) return
            // Also called when a script changes the address.
            if (pages.next == null || origin(url) == origin(record.url)) record.url = url
            val list = history
            val new = !travelling && !isReload && list.currentIndex == list.size - 1 && list.currentIndex != last
            travelling = false
            last = list.currentIndex
            if (new) tab.advanced(this@Segment)
            if (settling && Pages.isSame(url, failure)) {
                main.removeCallbacks(settled)
                settled.run()
            }
            tab.changed()
        }

        override fun onPageFinished(view: WebView, url: String) {
            if (gone) return
            if (queued == null) progress = 100
            // This is called for the page that is shown, but also for one that never will be.
            pages.finished(url)
            stayed()
            tab.finished(this@Segment, url)
        }

        override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
            if (!request.isForMainFrame || gone || notice is Notice.BadCertificate) return
            failed(request.url.toString(), error.description.toString())
        }

        @SuppressLint("WebViewClientOnReceivedSslError") // Never proceeds.
        override fun onReceivedSslError(view: WebView, handler: SslErrorHandler, error: SslError) {
            handler.cancel()
            if (gone || error.url != (pages.next ?: record).url) return
            val text = browser.context.getString(
                when (error.primaryError) {
                    SslError.SSL_DATE_INVALID, SslError.SSL_EXPIRED -> R.string.certificate_expired
                    SslError.SSL_NOTYETVALID -> R.string.certificate_not_yet_valid
                    SslError.SSL_IDMISMATCH -> R.string.certificate_mismatch
                    SslError.SSL_UNTRUSTED -> R.string.certificate_untrusted
                    else -> R.string.certificate_invalid
                }
            )
            if (tab.wasUpgraded(error.url)) return failed(error.url, text)
            failed(error.url, Notice.BadCertificate(error.url, text))
        }

        private fun failed(url: String, error: String) =
            failed(url, if (tab.wasUpgraded(url)) Notice.Insecure(url.replaceFirst("https:", "http:"), error) else Notice.Failed(url, error))

        override fun onReceivedHttpAuthRequest(view: WebView, handler: HttpAuthHandler, host: String, realm: String) {
            val ui = browser.ui ?: return handler.cancel()
            ui.askCredentials(tab, host, realm) { answer ->
                if (answer == null) handler.cancel() else handler.proceed(answer.first, answer.second)
            }
        }

        override fun onFormResubmission(view: WebView, dontResend: Message, resend: Message) {
            val ui = browser.ui ?: return dontResend.sendToTarget()
            ui.confirm(tab, R.string.send_form_again) { (if (it) resend else dontResend).sendToTarget() }
        }

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            if (!gone) {
                notice = Notice.Crashed(record.url)
                tab.crashed(this@Segment)
            }
            return true
        }
    }

    private inner class Chrome : WebChromeClient() {
        override fun onProgressChanged(view: WebView, percent: Int) {
            // This is still about the page before.
            if (queued != null) return
            progress = percent
            tab.changed()
        }

        override fun onReceivedTitle(view: WebView, text: String?) {
            // WebView gives the address if there is no title.
            title = text.orEmpty().takeUnless { it == record.url || "https://$it" == record.url }.orEmpty()
            tab.changed()
        }

        override fun onReceivedIcon(view: WebView, bitmap: Bitmap?) {
            icon = bitmap
            tab.changed()
        }

        override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message): Boolean {
            val allowed = core.plan(record.url).popups
            if (!active || !isUserGesture || !allowed) {
                record.add(LogEntry(record.url, "popup", true, null))
                // The user did something and would wonder.
                if (active && isUserGesture) browser.ui?.popupRefused(tab)
                tab.changed()
                return false
            }
            val popup = browser.popup(this@Segment)
            (resultMsg.obj as WebView.WebViewTransport).webView = popup.view
            resultMsg.sendToTarget()
            return true
        }

        override fun onCloseWindow(window: WebView) {
            if (tab.opener != null) browser.close(tab)
        }

        override fun onConsoleMessage(message: ConsoleMessage): Boolean { android.util.Log.i("BENCH", "console: ${message.messageLevel()} ${message.message().take(300)} ${message.sourceId().take(80)}:${message.lineNumber()}"); return true }

        override fun onPermissionRequest(request: PermissionRequest) {
            val ui = browser.ui
            if (ui == null || !active) return request.deny()
            ui.askPermission(tab, request.origin.toString(), request.resources.toList()) { granted ->
                if (granted.isEmpty()) request.deny() else request.grant(granted.toTypedArray())
            }
        }

        override fun onGeolocationPermissionsShowPrompt(origin: String, callback: GeolocationPermissions.Callback) {
            val ui = browser.ui
            if (ui == null || !active) return callback.invoke(origin, false, false)
            ui.askPermission(tab, origin, listOf(LOCATION)) { callback.invoke(origin, it.isNotEmpty(), false) }
        }

        override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
            val ui = browser.ui ?: return false
            ui.chooseFiles(params, callback)
            return true
        }

        override fun onShowCustomView(view: View, callback: CustomViewCallback) {
            val ui = browser.ui
            if (ui == null || !active) return callback.onCustomViewHidden()
            ui.fullScreen(tab, view) { callback.onCustomViewHidden() }
        }

        override fun onHideCustomView() {
            browser.ui?.endFullScreen()
        }
    }

    companion object {
        const val BLANK = "about:blank"
        const val LOCATION = "location"

        fun origin(url: String) = Uri.parse(url).let { "${it.scheme}://${it.encodedAuthority}" }

        /** The page or frame a request comes from, or at least its origin. */
        fun source(headers: Map<String, String>): String? {
            fun header(name: String) = headers.entries.firstOrNull { it.key.equals(name, true) }?.value?.takeIf { it.isWeb }
            return header("Referer") ?: header("Origin")
        }

        private fun response(mime: String, status: Int, phrase: String, headers: Map<String, String>, body: ByteArray) =
            WebResourceResponse(mime, "utf-8", status, phrase, headers, ByteArrayInputStream(body))

        /** Lets a navigation end without effect. */
        fun nothing() = response("text/plain", 204, "No Content", emptyMap(), ByteArray(0))

        fun response(answer: Answer, request: Map<String, String>): WebResourceResponse? {
            if (!answer.block) return null
            val origin = request.entries.firstOrNull { it.key.equals("Origin", true) }?.value
            val headers = buildMap {
                put("Cache-Control", "no-store")
                if (origin != null) {
                    put("Access-Control-Allow-Origin", origin)
                    put("Access-Control-Allow-Credentials", "true")
                }
            }
            val replacement = answer.replacement ?: return response("text/plain", 403, "Blocked", headers, ByteArray(0))
            return response(replacement.mime, 200, "OK", headers, replacement.body)
        }
    }
}
