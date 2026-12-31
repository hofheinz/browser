package minimal.browser.ui

import android.Manifest
import android.app.Activity
import android.app.DownloadManager
import android.app.SearchManager
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Size
import android.view.Gravity
import android.view.Menu
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.inputmethod.InputMethodManager
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.TextView
import android.widget.Toast
import minimal.browser.App
import minimal.browser.R
import minimal.browser.core.Change
import minimal.browser.core.CoreException
import minimal.browser.web.Browser
import minimal.browser.web.Download
import minimal.browser.web.Segment
import minimal.browser.web.Tab
import minimal.browser.web.isWeb

/** The only window: bars, the page, and screens above them. */
class MainActivity : Activity(), Browser.Ui {
    val app get() = application as App
    val core get() = app.core
    lateinit var browser: Browser
        private set

    private lateinit var root: FrameLayout
    /** Everything below screens. */
    private lateinit var page: View
    private lateinit var topBars: LinearLayout
    private lateinit var bottomBars: LinearLayout
    private lateinit var content: FrameLayout
    private lateinit var progress: View
    private lateinit var chip: TextView
    private val bars = ArrayList<BarView>()
    var layout = Layout(emptyList())
        private set
    private var layoutText: String? = null

    /** What is shown in the content area: a WebView or something of our own. */
    private var shown: View? = null
    private var shownNotice: Any? = null
    private val screens = ArrayList<Screen>()
    private var overlay: View? = null
    private var overlayEnded: (() -> Unit)? = null
    private var overlayTab: Tab? = null
    private var overlayHint: View? = null
    private var immersive = false
    private var address: AddressEditor? = null
    private var finder: FindBar? = null
    private var chipHost: String? = null
    private val main = Handler(Looper.getMainLooper())

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        browser = app.browser
        @Suppress("DEPRECATION") // The default only since Android 15.
        window.setDecorFitsSystemWindows(false)
        root = FrameLayout(this)
        root.setBackgroundColor(color(android.R.attr.colorBackground))
        topBars = column()
        bottomBars = column()
        content = FrameLayout(this)
        page = column {
            add(topBars)
            add(content, height = 0, weight = 1f)
            add(bottomBars)
        }
        root.addView(page, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        progress = View(this).apply { setBackgroundColor(color(android.R.attr.colorAccent)) }
        content.addView(progress, FrameLayout.LayoutParams(0, dp(2), Gravity.BOTTOM or Gravity.START))
        chip = bubble("").apply { visibility = View.GONE }
        content.addView(chip, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { topMargin = dp(8) })
        content.addOnLayoutChangeListener { _, l, t, r, b, _, _, _, _ -> if (r > l && b > t) browser.viewport = Size(r - l, b - t) }
        setContentView(root)

        root.setOnApplyWindowInsetsListener { _, insets ->
            val space = insets.getInsets(
                (if (immersive || overlay != null) 0 else WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()) or WindowInsets.Type.ime()
            )
            root.setPadding(space.left, space.top, space.right, space.bottom)
            WindowInsets.CONSUMED
        }
        window.insetsController?.setSystemBarsAppearance(
            if (isNight) 0 else -1, WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS,
        )
        onBackInvokedDispatcher.registerOnBackInvokedCallback(0) { back() }

        browser.ui = this
        browser.viewContext.baseContext = this
        app.begin()
        for (notice in core.notices()) message(notice)
        if (state == null) handle(intent)
        if (browser.current == null) browser.tabs.firstOrNull()?.let { browser.select(it) }
        changed()
    }

    private fun bubble(text: String) = label(text, 14f).apply {
        setPadding(dp(16), dp(8), dp(16), dp(8))
        background = tinted(R.drawable.chip, android.R.attr.colorBackground)
        elevation = dp(4).toFloat()
    }

    private val isNight get() = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        changed()
    }

    override fun onStart() {
        super.onStart()
        app.sync.runIfDue()
        browser.current?.show()
    }

    override fun onStop() {
        super.onStop()
        browser.current?.hide()
        browser.save()
        app.background({ core.save() }) { app.sync.runIfPending() }
    }

    override fun onDestroy() {
        if (browser.ui === this) browser.ui = null
        endFullScreen()
        content.removeAllViews()
        super.onDestroy()
    }

    override fun onConfigurationChanged(new: Configuration) {
        super.onConfigurationChanged(new)
        layoutText = null
        changed()
    }

    private fun handle(intent: Intent) {
        val text = when (intent.action) {
            Intent.ACTION_VIEW -> intent.dataString
            Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)?.let { text ->
                // Apps like to add something to the address.
                text.split(Regex("\\s+")).lastOrNull { it.isWeb } ?: text
            }
            Intent.ACTION_WEB_SEARCH -> intent.getStringExtra(SearchManager.QUERY)
            else -> null
        } ?: return
        val url = if (intent.action == Intent.ACTION_VIEW) text.takeIf { it.isWeb } else resolve(text)
        if (url == null) return
        closeScreens()
        browser.open(url, private = false).external = true
    }

    // Showing things.

    override fun changed() {
        val tab = browser.current
        updateBars()
        val view = tab?.current?.view
        val notice = tab?.notice
        if (overlay != null && tab !== overlayTab) endFullScreen()
        // The page stays below, invisible, so that it can come back.
        val wanted: Any = notice ?: view ?: if (tab?.isLoading == true) tab else tab to core.get("bookmark").toString()
        if (wanted != shownNotice) {
            shownNotice = wanted
            shown?.let { content.removeView(it) }
            shown = when {
                notice != null -> noticeView(this, tab, notice)
                view != null -> view.also { (it.parent as? ViewGroup)?.removeView(it) }
                tab?.isLoading == true -> View(this)
                else -> startView(this)
            }
            content.addView(shown, 0, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
            if (view != null && notice == null && screens.isEmpty() && address == null) view.requestFocus()
        }
        val percent = tab?.progress ?: 100
        progress.visibility = if (percent < 100 && tab?.isLoading == true) View.VISIBLE else View.INVISIBLE
        progress.layoutParams = progress.layoutParams.apply { width = content.width * percent.coerceAtLeast(5) / 100 }
        val state = state()
        bars.forEach { it.update(state) }
        announceHost(state)
        screens.lastOrNull()?.refresh()
        val secure = tab?.isPrivate == true
        // Private tabs do not appear in the overview of apps.
        window.setFlags(if (secure) SECURE else 0, SECURE)
    }

    private fun state(): State {
        val tab = browser.current
        return State(tab, browser.tabs.indexOf(tab), browser.tabs.size, core.siteView(tab?.url.orEmpty()), immersive, browser.canReopen, app.sync.running)
    }

    private val formFactor get() = if (resources.configuration.smallestScreenWidthDp >= 600) "tablet" else "phone"
    val layoutCollection get() = "toolbar/android-$formFactor"
    val defaultLayout get() = if (formFactor == "tablet") Elements.TABLET else Elements.PHONE

    /** The user's own arrangement as text, or the default one. */
    fun layoutText(): String = core.get(layoutCollection)["bars"] as? String ?: defaultLayout

    private fun updateBars() {
        val text = layoutText()
        if (text == layoutText) return
        layoutText = text
        layout = try {
            Layout.parse(text, Elements.names)
        } catch (_: LayoutException) {
            // Written by a newer version, for example.
            message(getString(R.string.layout_not_understood))
            Layout.parse(defaultLayout, Elements.names)
        }
        topBars.removeAllViews()
        bottomBars.removeAllViews()
        bars.clear()
        for (bar in layout.bars) {
            if (bar.edge == Edge.MENU) continue
            val view = BarView(this, bar)
            bars += view
            (if (bar.edge == Edge.TOP) topBars else bottomBars).add(view)
        }
        // Without any way to the settings, a mistake could not be corrected.
        val reachable = layout.bars.flatMap { b -> b.items.flatMap { listOf(it.name) + it.gestures.values } }
        if (reachable.none { it == Elements.MENU || it == "settings" }) {
            bars += BarView(this, Bar(Edge.BOTTOM, listOf(Item(Elements.SPACER, 1f), Item(Elements.MENU)), 32)).also { bottomBars.add(it) }
        }
        (progress.layoutParams as FrameLayout.LayoutParams).gravity = Gravity.START or
            if (layout.bars.any { b -> b.edge == Edge.TOP && b.items.any { it.name == Elements.URL } }) Gravity.TOP else Gravity.BOTTOM
    }

    /**
     * Without an address on the screen, any page could claim to be the user's bank. So its host is
     * shown for a moment whenever it changes.
     */
    private fun announceHost(state: State) {
        val host = if (state.url == Segment.BLANK && state.tab?.opener == null) "" else ShownAddress.of(state.url).host
        // Before that, nothing counts as shown.
        if (!content.isAttachedToWindow || host == chipHost) return
        chipHost = host
        val visible = bars.any { b -> b.isShown && b.bar.items.any { it.name == Elements.URL } }
        main.removeCallbacksAndMessages(chip)
        if (visible || host.isEmpty()) {
            chip.visibility = View.GONE
            return
        }
        chip.text = host
        chip.visibility = View.VISIBLE
        main.postDelayed({ chip.visibility = View.GONE }, chip, 4000)
    }

    override fun scrolled(tab: Tab, now: Int, before: Int) {
        if (tab !== browser.current) return
        val hide = when {
            now <= 0 || now < before - dp(8) -> View.VISIBLE
            now > before + dp(8) -> View.GONE
            else -> return
        }
        for (bar in bars) if (bar.bar.hides && bar.visibility != hide) bar.visibility = hide
    }

    fun message(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

    // Screens.

    fun open(screen: Screen) {
        hideKeyboard()
        screens.lastOrNull()?.view?.visibility = View.INVISIBLE
        screens += screen
        root.addView(screen.view, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        // It is covered, but still visible as far as Android knows.
        page.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        screen.view.requestFocus()
    }

    fun close(screen: Screen) {
        if (!screens.remove(screen)) return
        hideKeyboard()
        root.removeView(screen.view)
        screen.closed()
        screens.lastOrNull()?.let {
            it.view.visibility = View.VISIBLE
            it.refresh()
        }
        if (screens.isEmpty()) {
            page.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
            shown?.requestFocus()
        }
    }

    fun closeScreens() {
        while (screens.isNotEmpty()) close(screens.last())
        endAddress()
        endFind()
    }

    fun hideKeyboard() {
        getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(root.windowToken, 0)
    }

    private fun back() {
        when {
            overlay != null -> endFullScreen()
            screens.isNotEmpty() -> screens.last().let { if (!it.back()) close(it) }
            address != null -> endAddress()
            finder != null -> endFind()
            immersive -> toggleFullScreen()
            else -> goBack()
        }
    }

    // Commands of elements.

    fun goBack() {
        val tab = browser.current
        when {
            tab?.canGoBack == true -> tab.back()
            // Back to where the link was.
            tab?.opener != null -> browser.close(tab)
            tab?.external == true -> {
                browser.close(tab)
                moveTaskToBack(true)
            }
            else -> moveTaskToBack(true)
        }
    }

    fun currentUrl() = browser.current?.url.orEmpty()

    /** The address the user means, or `null` after telling that there is none. */
    fun resolve(text: String): String? = Address.of(text, core.setting("search") as? String ?: Address.SEARCH).also {
        if (it == null && text.isNotBlank()) message(getString(R.string.no_address))
    }

    private val home get() = (core.setting("home") as? String)?.ifBlank { null }?.let { resolve(it) }

    fun goHome() {
        val url = home ?: return editAddress()
        browser.current?.load(url) ?: browser.open(url)
    }

    fun openTab(private: Boolean) {
        val url = home
        browser.open(url, private)
        if (url == null) editAddress()
    }

    fun closeTab() {
        browser.current?.let { browser.close(it) }
    }

    fun load(url: String) {
        browser.current?.load(url) ?: browser.open(url)
    }

    fun editAddress(text: String? = null) {
        if (address != null) return
        endFind()
        val atTop = layout.bars.any { b -> b.edge == Edge.TOP && b.items.any { it.name == Elements.URL } }
        address = AddressEditor(this, atTop, text ?: currentUrl().takeUnless { it == Segment.BLANK }.orEmpty()).also {
            root.addView(it, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
            it.start()
        }
    }

    fun endAddress() {
        val editor = address ?: return
        address = null
        hideKeyboard()
        root.removeView(editor)
        shown?.requestFocus()
    }

    fun scrollPage(end: Boolean) {
        val view = browser.current?.current?.view ?: return
        if (end) view.pageDown(true) else view.pageUp(true)
    }

    fun findInPage() {
        val view = browser.current?.current?.view ?: return
        if (finder != null) return
        finder = FindBar(this, view).also {
            bottomBars.add(it)
            it.start()
        }
    }

    fun endFind() {
        val bar = finder ?: return
        finder = null
        bar.end()
        hideKeyboard()
        bottomBars.removeView(bar)
    }

    fun toggleFullScreen() {
        immersive = !immersive
        applyFullScreen()
        for (view in listOf(topBars, bottomBars)) view.visibility = if (immersive) View.GONE else View.VISIBLE
        if (immersive) message(getString(R.string.full_screen_hint))
        chipHost = null
        changed()
    }

    private fun applyFullScreen() {
        window.insetsController?.run {
            if (immersive || overlay != null) {
                systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                hide(WindowInsets.Type.systemBars())
            } else {
                show(WindowInsets.Type.systemBars())
            }
        }
        root.requestApplyInsets()
    }

    fun copy(text: String) {
        val clip = ClipData.newPlainText(getString(R.string.address), text)
        if (browser.current?.isPrivate == true) clip.description.extras = android.os.PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
        try {
            getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
        } catch (_: RuntimeException) {
            message(getString(R.string.too_long))
        }
    }

    fun pasted(): String? = getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString()

    fun share(text: String) = try {
        startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), null))
    } catch (_: RuntimeException) {
        message(getString(R.string.too_long))
    }

    fun sharePage() = share(currentUrl().ifEmpty { return })

    fun openInApp() {
        val url = currentUrl().ifEmpty { return }
        try {
            // Without this browser in the list.
            startActivity(Intent.createChooser(Intent(Intent.ACTION_VIEW, Uri.parse(url)), null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, arrayOf(componentName)))
        } catch (_: RuntimeException) {
            message(getString(R.string.no_app))
        }
    }

    fun addBookmark() {
        val tab = browser.current ?: return
        if (!tab.url.isWeb) return
        val url = tab.url
        askText(getString(R.string.bookmark_add), tab.title.ifEmpty { Uri.parse(url).host.orEmpty() }) { title ->
            Bookmarks(core).add(title, url)
            message(getString(R.string.bookmark_added))
        }
    }

    fun showDownloads() {
        try {
            startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
        } catch (_: ActivityNotFoundException) {
            message(getString(R.string.no_app))
        }
    }

    fun clearSite() {
        val tab = browser.current ?: return
        val site = core.site(tab.url).ifEmpty { return }
        ask(getString(R.string.clear_site_question, site), R.string.delete) {
            val place = minimal.browser.web.Place(tab.current?.config?.profile ?: return@ask, site)
            browser.data.delete(place, cookies = true, storage = true) {
                message(getString(R.string.deleted))
                tab.reload()
            }
        }
    }

    fun syncNow() {
        if (!app.sync.isOn) return open(SyncScreen(this))
        app.sync.run { error -> message(error ?: getString(R.string.sync_done)) }
    }

    /** The level at which buttons change settings: the whole site or only the host. */
    fun scope(url: String): String {
        val plan = core.plan(url)
        return if (core.setting("scope") == "host") plan.host else plan.site
    }

    fun attempt(action: () -> Unit) {
        try {
            action()
        } catch (e: CoreException) {
            message(e.message!!)
        }
    }

    /** Taps on the button of a policy. */
    fun change(policy: Policy) {
        val tab = browser.current ?: return
        val url = tab.url
        if (core.plan(url).host.isEmpty()) return
        attempt {
            policy.set(core, url, scope(url), policy.next(core.siteView(url)).value)
            tab.reload()
        }
    }

    // Menus.

    private fun menu(anchor: View, build: Menu.() -> Unit) {
        val popup = PopupMenu(this, listOf(anchor, bottomBars, content).first { it.isShown })
        popup.menu.build()
        if (popup.menu.size() > 0) popup.show()
    }

    private fun Menu.item(text: CharSequence, checked: Boolean = false, action: () -> Unit) {
        add(text).apply {
            if (checked) {
                isCheckable = true
                isChecked = true
            }
            setOnMenuItemClickListener {
                action()
                true
            }
        }
    }

    fun showPolicyMenu(policy: Policy, anchor: View) {
        val tab = browser.current ?: return
        val url = tab.url
        val view = core.siteView(url)
        val plan = core.plan(url)
        if (plan.host.isEmpty()) return
        fun set(scope: String, value: String?, temporarily: Boolean = false) = attempt {
            policy.set(core, url, scope, value, temporarily)
            tab.reload()
        }
        menu(anchor) {
            val current = policy.value(view).value
            val scope = scope(url)
            for (v in policy.values) item("${getString(policy.label)}: ${getString(v.label)}", v.value == current) { set(scope, v.value) }
            addSubMenu(getString(R.string.scope_more)).run {
                val scopes = listOf(plan.host, plan.site, "*").distinct()
                for (v in policy.values) for (s in scopes) {
                    item(getString(R.string.value_for, getString(v.label), if (s == "*") getString(R.string.all_sites) else s)) { set(s, v.value) }
                }
                for (v in policy.values) item(getString(R.string.value_temporarily, getString(v.label))) { set(plan.host, v.value, true) }
            }
            if (policy.isOwn(view)) item(getString(R.string.reset)) { set(plan.site, null) }
            item(getString(R.string.site_settings)) { open(SiteScreen(this@MainActivity, url)) }
        }
    }

    fun showHistory(anchor: View) {
        val tab = browser.current ?: return
        val (entries, index) = tab.history()
        menu(anchor) {
            for ((i, entry) in entries.withIndex().reversed().take(30)) item(entry.title.ifEmpty { entry.url }.take(60), i == index) { tab.travelTo(i) }
        }
    }

    fun showTabMenu(anchor: View) = menu(anchor) {
        item(getString(R.string.tab_new)) { openTab(false) }
        item(getString(R.string.tab_private)) { openTab(true) }
        if (browser.canReopen) item(getString(R.string.tab_reopen)) { browser.reopen() }
        if (browser.current != null) item(getString(R.string.tab_close)) { closeTab() }
        if (browser.tabs.size > 1) item(getString(R.string.tab_close_others)) {
            browser.tabs.filter { it !== browser.current }.forEach { browser.close(it) }
        }
    }

    fun showAddressMenu(anchor: View) = menu(anchor) {
        val url = currentUrl()
        if (url.isNotEmpty()) {
            item(getString(R.string.copy_address)) { copy(url) }
            item(getString(R.string.share)) { sharePage() }
        }
        item(getString(R.string.paste_and_go)) { pasted()?.let { resolve(it) }?.let { load(it) } }
    }

    fun showZoom(anchor: View) {
        val url = currentUrl()
        if (core.plan(url).host.isEmpty()) return
        val now = core.plan(url).zoom
        menu(anchor) {
            for (percent in listOf(75, 90, 100, 110, 125, 150, 175, 200, 250)) item("$percent %", percent == now) {
                attempt { core.set("switch", "zoom: ${scope(url)}", if (percent == 100) null else "$percent") }
                browser.current?.current?.view?.settings?.textZoom = percent
            }
        }
    }

    fun showMenu() {
        val hidden = bars.flatMap { it.overflow }.filter { it.name !in setOf(Elements.SPACER, Elements.SEPARATOR, Elements.MENU) }
        MenuSheet(this, (hidden + layout.menu).distinctBy { it.name }, state()).show()
    }

    // What pages ask for.

    override fun pressedLong(segment: Segment): Boolean {
        val result = segment.view.hitTestResult
        val isImage = result.type == android.webkit.WebView.HitTestResult.IMAGE_TYPE || result.type == android.webkit.WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE
        val isLink = result.type == android.webkit.WebView.HitTestResult.SRC_ANCHOR_TYPE || result.type == android.webkit.WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE
        if (!isImage && !isLink) return false
        val handler = Handler(Looper.getMainLooper()) { message ->
            val link = message.data.getString("url")?.takeIf { isLink }
            val image = (message.data.getString("src") ?: result.extra)?.takeIf { isImage }
            LinkMenu.show(this, segment, link, message.data.getString("title")?.trim(), image)
            true
        }
        segment.view.requestFocusNodeHref(handler.obtainMessage())
        return true
    }

    override fun external(tab: Tab, url: String, gesture: Boolean) {
        // Without a tap, this could go on forever.
        if (!gesture || tab !== browser.current) return
        val intent = try {
            Intent.parseUri(url, Intent.URI_INTENT_SCHEME)
        } catch (_: java.net.URISyntaxException) {
            return
        }
        // Pages may only reach what is meant for browsers, and cannot choose the app.
        intent.addCategory(Intent.CATEGORY_BROWSABLE)
        intent.component = null
        intent.selector = null
        intent.flags = Intent.FLAG_ACTIVITY_NEW_TASK
        // Files are none of their business.
        if (intent.scheme?.lowercase() in setOf("file", "content")) return
        val fallback = intent.getStringExtra("browser_fallback_url")
        val question = getString(R.string.open_app_question, ShownAddress.of(tab.url).host, if (url.length > 200) url.take(200) + "…" else url)
        ask(question, R.string.open) {
            try {
                startActivity(intent)
            } catch (_: ActivityNotFoundException) {
                if (fallback != null && fallback.isWeb) tab.load(fallback) else message(getString(R.string.no_app))
            } catch (_: RuntimeException) {
                // Not allowed, or too large, and so on. Pages must not be able to crash the browser.
                message(getString(R.string.no_app))
            }
        }
    }

    override fun popupRefused(tab: Tab) {
        if (tab === browser.current) message(getString(R.string.popup_refused))
    }

    override fun download(download: Download) = Downloads(this).ask(download)

    override fun askCredentials(tab: Tab, host: String, realm: String, answer: (Pair<String, String>?) -> Unit) = CredentialsDialog.show(this, tab, host, realm, answer)

    override fun confirm(tab: Tab, question: Int, answer: (Boolean) -> Unit) {
        var result = false
        dialog(null) {
            setMessage(question)
            setPositiveButton(android.R.string.ok) { _, _ -> result = true }
            setNegativeButton(android.R.string.cancel, null)
            setOnDismissListener { answer(result) }
        }
    }

    private var requests = 0
    private val results = HashMap<Int, (Int, Intent?) -> Unit>()
    private val grants = HashMap<Int, () -> Unit>()

    fun start(intent: Intent, then: (Int, Intent?) -> Unit) {
        val code = ++requests and 0x7fff
        results[code] = then
        try {
            startActivityForResult(intent, code)
        } catch (_: ActivityNotFoundException) {
            results.remove(code)
            message(getString(R.string.no_app))
            then(RESULT_CANCELED, null)
        }
    }

    @Deprecated("The replacement needs a library")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        results.remove(requestCode)?.invoke(resultCode, data)
    }

    /** Asks Android for permissions of the app; whether they were given is to be checked afterwards. */
    fun obtain(permissions: List<String>, then: () -> Unit) {
        val missing = permissions.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (missing.isEmpty()) return then()
        val code = ++requests and 0x7fff
        grants[code] = then
        requestPermissions(missing.toTypedArray(), code)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<String>, grantResults: IntArray) {
        grants.remove(requestCode)?.invoke()
    }

    override fun askPermission(tab: Tab, origin: String, resources: List<String>, answer: (List<String>) -> Unit) {
        val known = mapOf(
            PermissionRequest.RESOURCE_VIDEO_CAPTURE to ("camera" to listOf(Manifest.permission.CAMERA)),
            PermissionRequest.RESOURCE_AUDIO_CAPTURE to ("microphone" to listOf(Manifest.permission.RECORD_AUDIO)),
            PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID to ("protected-media" to emptyList()),
            Segment.LOCATION to ("location" to listOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)),
        )
        val view = core.siteView(origin)
        val values = resources.filter { it in known }.associateWith { Policy[known.getValue(it).first].value(view).value }
        val open = values.filterValues { it == "ask" }.keys
        fun finish(granted: Collection<String>) = obtain(granted.flatMap { known.getValue(it).second }) {
            answer(granted.filter { r -> known.getValue(r).second.let { p -> p.isEmpty() || p.any { checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED } } })
        }
        val allowed = values.filterValues { it == "allow" }.keys
        if (open.isEmpty()) return finish(allowed)
        val names = open.joinToString { getString(Policy[known.getValue(it).first].label) }
        fun remember(value: String) = attempt { core.apply(open.map { Change("switch", "${known.getValue(it).first}: ${core.plan(origin).host}", value) }) }
        var done = false
        dialog(names) {
            setMessage(getString(R.string.permission_question, Uri.parse(origin).host.orEmpty()))
            setPositiveButton(R.string.allow_once) { _, _ -> done = true; finish(values.keys.filter { it in open || it in allowed }) }
            setNeutralButton(R.string.allow_always) { _, _ -> done = true; remember("allow"); finish(open + allowed) }
            setNegativeButton(R.string.block) { _, _ -> done = true; remember("block"); finish(allowed) }
            setOnDismissListener { if (!done) finish(allowed) }
        }
    }

    override fun chooseFiles(params: WebChromeClient.FileChooserParams, callback: ValueCallback<Array<Uri>>) {
        val types = params.acceptTypes.flatMap { it.split(',') }.map { it.trim() }.filter { '/' in it }
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(types.singleOrNull() ?: "*/*")
        if (types.size > 1) intent.putExtra(Intent.EXTRA_MIME_TYPES, types.toTypedArray())
        if (params.mode == WebChromeClient.FileChooserParams.MODE_OPEN_MULTIPLE) intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        start(intent) { result, data ->
            val clip = data?.clipData
            callback.onReceiveValue(
                when {
                    result != RESULT_OK || data == null -> null
                    clip != null -> Array(clip.itemCount) { clip.getItemAt(it).uri }
                    else -> data.data?.let { arrayOf(it) }
                }
            )
        }
    }

    override fun fullScreen(tab: Tab, view: View, ended: () -> Unit) {
        endFullScreen()
        if (tab !== browser.current) return ended()
        overlay = view.apply { setBackgroundColor(Color.BLACK) }
        overlayTab = tab
        overlayEnded = ended
        root.addView(view, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        // Otherwise, the page could pretend to be something else, even with an address bar.
        val hint = bubble(getString(R.string.page_full_screen, ShownAddress.of(tab.url).host))
        overlayHint = hint
        root.addView(hint, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { topMargin = dp(24) })
        main.postDelayed({ hint.visibility = View.GONE }, hint, 5000)
        applyFullScreen()
    }

    override fun endFullScreen() {
        val view = overlay ?: return
        overlay = null
        overlayTab = null
        root.removeView(view)
        root.removeView(overlayHint)
        overlayHint = null
        overlayEnded?.invoke()
        overlayEnded = null
        applyFullScreen()
    }

    private companion object {
        const val SECURE = android.view.WindowManager.LayoutParams.FLAG_SECURE
    }
}
