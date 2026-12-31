package minimal.browser.ui

import android.view.View
import minimal.browser.R
import minimal.browser.web.Tab
import minimal.browser.web.isWeb
import org.json.JSONObject

/** Everything the bars show, computed once for all of them. */
class State(
    val tab: Tab?, val position: Int, val count: Int, val site: JSONObject, val fullScreen: Boolean, val canReopen: Boolean, val syncing: Boolean,
    val isBookmarked: Boolean = false,
    /** To show the settings of a site that is not open. */
    val preview: Boolean = false,
) {
    val url = tab?.url ?: ""
    val blocked = tab?.record?.blocked?.get() ?: 0
    val loading = tab?.isLoading == true
    val hasPage = url.isWeb
}

/** How an element looks at the moment. */
class Appearance(
    val icon: Int,
    val look: Look = Look.NORMAL,
    val enabled: Boolean = true,
    /** The current site has a setting of its own. */
    val dot: Boolean = false,
    val badge: String? = null,
    /** If it is not the usual one. */
    val label: Int = 0,
    /** For people who cannot see the icon. */
    val description: String = "",
)

/** What can be put into bars and the menu. */
class Element(
    val name: String,
    val label: Int,
    val icon: Int,
    val mark: String? = null,
    val policy: Policy? = null,
    private val appearance: (Element.(State) -> Appearance)? = null,
    val long: (MainActivity.(View) -> Unit)? = null,
    val tap: MainActivity.(View) -> Unit,
) {
    fun appearance(activity: MainActivity, state: State): Appearance {
        val label = activity.getString(label)
        if (policy != null) {
            val value = policy.value(state.site)
            val text = if (value.label != 0) activity.getString(value.label) else value.value
            val count = if (name == "filters" && value.look != Look.OFF && state.blocked > 0) state.blocked else 0
            return Appearance(
                icon, value.look, state.hasPage || state.preview, policy.isOwn(state.site), if (count > 999) "999+" else if (count > 0) "$count" else null,
                description = "$label: $text" + if (count > 0) ", " + activity.resources.getQuantityString(R.plurals.requests_blocked, count, count) else "",
            )
        }
        return appearance?.invoke(this, state) ?: Appearance(icon)
    }
}

object Elements {
    /** Elements drawn in a way of their own. */
    const val URL = "url"
    const val TITLE = "title"
    const val TABS = "tabs"
    const val SPACER = "spacer"
    const val SEPARATOR = "separator"
    const val MENU = "menu"

    private fun simple(name: String, label: Int, icon: Int, enabled: (State) -> Boolean = { true }, long: (MainActivity.(View) -> Unit)? = null, tap: MainActivity.(View) -> Unit) =
        Element(name, label, icon, appearance = { Appearance(icon, enabled = enabled(it)) }, long = long, tap = tap)

    val ALL: List<Element> = buildList {
        add(simple("back", R.string.back, R.drawable.ic_back, { it.tab?.canGoBack == true }, { showHistory(it) }) { goBack() })
        add(simple("forward", R.string.forward, R.drawable.ic_forward, { it.tab?.canGoForward == true }, { showHistory(it) }) { browser.current?.forward() })
        add(Element("reload", R.string.reload, R.drawable.ic_reload, appearance = {
            Appearance(if (it.loading) R.drawable.ic_close else icon, enabled = it.hasPage || it.loading)
        }) { browser.current?.let { if (it.isLoading) it.stop() else it.reload() } })
        add(simple("home", R.string.home, R.drawable.ic_home) { goHome() })
        add(simple("top", R.string.page_top, R.drawable.ic_top, { it.hasPage }) { scrollPage(false) })
        add(simple("bottom", R.string.page_bottom, R.drawable.ic_bottom, { it.hasPage }) { scrollPage(true) })

        add(simple(URL, R.string.address, R.drawable.ic_link, long = { showAddressMenu(it) }) { editAddress() })
        add(simple(TITLE, R.string.page_title, R.drawable.ic_font) { editAddress() })

        add(simple("tab-prev", R.string.tab_previous, R.drawable.ic_tab_prev, { it.count > 1 }) { browser.step(-1) })
        add(simple("tab-next", R.string.tab_next, R.drawable.ic_tab_next, { it.count > 1 }) { browser.step(1) })
        add(simple("tab-close", R.string.tab_close, R.drawable.ic_tab_close, { it.count > 0 }) { closeTab() })
        add(simple("tab-new", R.string.tab_new, R.drawable.ic_add, long = { openTab(true) }) { openTab(false) })
        add(simple("tab-private", R.string.tab_private, R.drawable.ic_private) { openTab(true) })
        add(simple("tab-reopen", R.string.tab_reopen, R.drawable.ic_reopen, { it.canReopen }) { browser.reopen() })
        add(simple(TABS, R.string.tabs, R.drawable.ic_tabs, long = { showTabMenu(it) }) { open(TabsScreen(this)) })

        for (p in Policy.ALL) {
            if (p.icon == 0) continue
            add(Element(p.name, p.label, p.icon, p.mark, p, long = { showPolicyMenu(p, it) }) { change(p) })
        }
        add(simple("container", R.string.container, R.drawable.ic_container, { it.hasPage }) { open(SiteScreen(this, currentUrl())) })
        add(simple("zoom", R.string.zoom, R.drawable.ic_zoom, { it.hasPage }) { showZoom(it) })

        add(simple("fullscreen", R.string.full_screen, R.drawable.ic_fullscreen) { toggleFullScreen() })
        add(simple("find", R.string.find, R.drawable.ic_find, { it.hasPage }) { findInPage() })
        add(simple("share", R.string.share, R.drawable.ic_share, { it.hasPage }) { sharePage() })
        add(simple("copy-url", R.string.copy_address, R.drawable.ic_link, { it.hasPage }) { copy(currentUrl()) })
        add(simple("open-in", R.string.open_in_app, R.drawable.ic_open_in, { it.hasPage }) { openInApp() })
        add(Element("bookmark", R.string.bookmark_add, R.drawable.ic_bookmark_add, appearance = {
            if (it.isBookmarked) Appearance(R.drawable.ic_bookmark_filled, Look.MORE, label = R.string.bookmark_edit) else Appearance(icon, enabled = it.hasPage)
        }, long = { open(BookmarksScreen(this)) }) { editBookmark() })
        add(simple("bookmarks", R.string.bookmarks, R.drawable.ic_bookmarks) { open(BookmarksScreen(this)) })
        add(simple("downloads", R.string.downloads, R.drawable.ic_download) { showDownloads() })
        add(simple("log", R.string.request_log, R.drawable.ic_log, { it.hasPage }) { open(LogScreen(this)) })
        add(simple("site", R.string.site_settings, R.drawable.ic_site, { it.hasPage }) { open(SiteScreen(this, currentUrl())) })
        add(simple("clear-site", R.string.clear_site, R.drawable.ic_clear, { it.hasPage }) { clearSite() })
        add(simple("storage-manager", R.string.storage_manager, R.drawable.ic_storage) { open(StorageScreen(this)) })
        add(simple("sync", R.string.sync_now, R.drawable.ic_sync, { !it.syncing }, { open(SyncScreen(this)) }) { syncNow() })
        add(simple("settings", R.string.settings, R.drawable.ic_settings) { open(SettingsScreen(this)) })
        add(simple(MENU, R.string.menu, R.drawable.ic_menu, long = { open(SettingsScreen(this)) }) { showMenu() })

        add(simple(SPACER, R.string.spacer, R.drawable.ic_drag) {})
        add(simple(SEPARATOR, R.string.separator, R.drawable.ic_drag) {})
    }

    private val byName = ALL.associateBy { it.name }
    val names get() = byName.keys
    operator fun get(name: String) = byName.getValue(name)

    const val PHONE = """bottom: back js cookies url*1(min=110,left=tab-next,right=tab-prev) tabs menu(prio=9)
menu: forward reload home tab-new tab-private tab-reopen tab-close bookmark bookmarks share find 3p-js 3p-cookies storage filters dark desktop zoom site log clear-site downloads fullscreen sync settings"""

    const val TABLET = """top: back forward reload url*1(min=200,left=tab-next,right=tab-prev) js 3p-js cookies 3p-cookies storage filters dark tab-prev tabs tab-next tab-close tab-new bookmark menu(prio=9)
menu: home tab-private tab-reopen bookmarks share find desktop zoom site log clear-site downloads fullscreen sync settings"""
}
