package minimal.browser.ui

import android.content.Intent
import android.view.View
import android.widget.LinearLayout
import minimal.browser.R
import minimal.browser.core.Lifetime
import minimal.browser.web.DEFAULT_PROFILE
import minimal.browser.web.Place
import java.text.DateFormat
import java.util.Date

/** All settings of one site, or the defaults if `page` is empty. */
class SiteScreen(activity: MainActivity, private val page: String) :
    ListScreen(activity, activity.core.plan(page).host.ifEmpty { activity.getString(R.string.defaults) }) {
    private val plan = core.plan(page)
    private var scope = if (plan.host.isEmpty()) "*" else activity.scope(page)
    private var changed = false

    override fun signature() = core.siteView(page).toString() to scope

    override fun LinearLayout.fill() {
        val view = core.siteView(page)
        if (plan.host.isEmpty()) {
            note(text(R.string.defaults_note))
        } else {
            val scopes = listOf(plan.site, plan.host).distinct()
            row(text(R.string.applies_to), if (scope == plan.site) text(R.string.with_subdomains, scope) else scope) {
                if (scopes.size > 1) context.choose(text(R.string.applies_to), scopes, scopes.indexOf(scope)) { scope = scopes[it]; update() }
            }
        }
        for (policy in Policy.ALL) {
            val value = policy.value(view)
            val source = when (val s = policy.source(view)) {
                null -> text(R.string.source_builtin)
                "*" -> text(R.string.source_default)
                else -> text(R.string.source_site, s)
            }
            val icon = if (policy.icon == 0) View(context) else ElementView(this@SiteScreen.activity, Item(policy.name)).apply {
                isPicture = true
                update(State(null, 0, 0, view, false, false, false, preview = true))
            }
            val name = if (value.label != 0) text(value.label) else value.value
            row(text(policy.label), if (plan.host.isEmpty()) name else "$name · $source", icon) {
                val inherit = plan.host.isNotEmpty()
                val options = policy.values.map { text(it.label) } + if (inherit) listOf(text(R.string.like_default)) else emptyList()
                context.choose(text(policy.label), options, policy.values.indexOfFirst { it.value == value.value }) { i ->
                    this@SiteScreen.activity.attempt { policy.set(core, page, scope, policy.values.getOrNull(i)?.value) }
                    changed = true
                    update()
                }
            }
        }
        val zoom = view.getJSONObject("switches").getJSONObject("zoom").getString("value")
        row(text(R.string.zoom), "$zoom %", context.tinted(R.drawable.ic_zoom)) {
            context.askText(text(R.string.zoom_percent), zoom, android.text.InputType.TYPE_CLASS_NUMBER) { set("zoom", it) }
        }
        val container = view.getJSONObject("switches").getJSONObject("container").getString("value")
        row(text(R.string.container), if (container == "none") text(R.string.container_none) else container, context.tinted(R.drawable.ic_container)) {
            context.askText(text(R.string.container_name), if (container == "none") "" else container, hint = R.string.container_none) {
                set("container", it.trim().lowercase().ifEmpty { "none" })
            }
        }
        if (plan.host.isEmpty()) return
        heading(R.string.data)
        val places = browser.data.places().filter { it.site == plan.site }.ifEmpty { listOf(Place(DEFAULT_PROFILE, plan.site)) }
        for (place in places) {
            row(text(R.string.cookies_and_storage), placeName(place), context.tinted(R.drawable.ic_storage)) { this@SiteScreen.activity.open(PlaceScreen(this@SiteScreen.activity, place)) }
        }
        row(text(R.string.reset_site), null, context.tinted(R.drawable.ic_reopen)) {
            context.ask(text(R.string.reset_site_question, scope), R.string.reset) {
                this@SiteScreen.activity.attempt { resetSite(this@SiteScreen.activity, scope) }
                changed = true
                update()
            }
        }
    }

    private fun placeName(place: Place) = if (place.profile == DEFAULT_PROFILE) null else place.profile

    private fun set(name: String, value: String) {
        activity.attempt { core.set("switch", "$name: $scope", value) }
        changed = true
        update()
    }

    override fun closed() {
        // Settings of a page apply when it is loaded.
        if (changed && plan.host.isNotEmpty() && browser.current?.url == page) browser.current?.reload()
    }
}

/** Removes all rules, switches and exceptions of a host and its subdomains. */
fun resetSite(activity: MainActivity, host: String) {
    val core = activity.core
    val changes = ArrayList<minimal.browser.core.Change>()
    fun inside(h: String) = h == host || h.endsWith(".$host")
    for (collection in listOf("rule", "url-rule")) for (key in core.get(collection).keys) if (inside(key.substringBefore(' '))) changes += minimal.browser.core.Change(collection, key, null)
    for (key in core.get("switch").keys) if (inside(key.substringAfter(": "))) changes += minimal.browser.core.Change("switch", key, null)
    for (key in core.get("trusted").keys) if (inside(key)) changes += minimal.browser.core.Change("trusted", key, null)
    core.apply(changes)
}

/** Sites with settings of their own. */
class SitesScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.sites)) {
    private var filter = ""
    override fun signature() = core.siteList() to filter

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_find, R.string.find) { context.askText(text(R.string.find), filter) { filter = it.trim().lowercase(); update() } }
        button(R.drawable.ic_add, R.string.add) {
            context.askText(text(R.string.host_of_site), "") { text ->
                val url = Address.of(text, "") ?: return@askText
                this@SitesScreen.activity.open(SiteScreen(this@SitesScreen.activity, url))
            }
        }
    }

    override fun LinearLayout.fill() {
        if (filter.isNotEmpty()) note(text(R.string.only_with, filter))
        val sites = core.siteList().filterKeys { filter in it }
        if (sites.isEmpty()) empty(R.string.no_sites)
        // By domain, so that subdomains follow their site.
        for ((host, count) in sites.toSortedMap(compareBy { it.split('.').reversed().joinToString(".") })) {
            row(host, resources.getQuantityString(R.plurals.settings_count, count, count)) { this@SitesScreen.activity.open(SiteScreen(this@SitesScreen.activity, "https://$host/")) }
        }
    }
}

/** Cookies and storage of all sites. */
class StorageScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.storage_manager)) {
    private var filter = ""
    /** Sites with IndexedDB and the like, by profile. */
    private val stored = HashMap<String, Set<String>>()

    init {
        for (profile in browser.data.places().map { it.profile }.distinct()) browser.data.withStorage(profile) {
            stored[profile] = it
            update()
        }
    }

    override fun signature() = browser.data.places().toSet() to filter

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_find, R.string.find) { context.askText(text(R.string.find), filter) { filter = it.trim().lowercase(); update() } }
        button(R.drawable.ic_clear, R.string.delete_unprotected) {
            context.ask(text(R.string.delete_unprotected_question), R.string.delete) {
                // Sites in use are also logged out.
                browser.data.cleanUp(emptySet())
                postDelayed({ update() }, 500)
            }
        }
    }

    override fun LinearLayout.fill() {
        note(text(R.string.storage_note))
        val places = browser.data.places().filter { filter in it.site }
        if (places.isEmpty()) empty(R.string.no_data)
        for (place in places.sortedBy { it.site }) {
            val cookies = browser.data.cookies(place).values.flatten().distinct().size
            val (keepCookies, keepStorage) = browser.data.lifetimes(place)
            val parts = buildList {
                add(resources.getQuantityString(R.plurals.cookies_count, cookies, cookies))
                if (place.site in stored[place.profile].orEmpty()) add(text(R.string.has_storage))
                if (place.profile != DEFAULT_PROFILE) add(place.profile)
                if (keepCookies == Lifetime.ALLOW || keepStorage == Lifetime.ALLOW) add(text(R.string.kept))
            }
            val delete = context.iconButton(R.drawable.ic_delete, R.string.delete) {
                browser.data.delete(place, cookies = true, storage = true) { update() }
            }
            row(place.site, parts.joinToString(" · "), end = delete) { this@StorageScreen.activity.open(PlaceScreen(this@StorageScreen.activity, place)) }
        }
    }
}

/** Cookies of one site. */
class PlaceScreen(activity: MainActivity, private val place: Place) : ListScreen(activity, place.site) {
    override fun signature() = browser.data.cookies(place)

    override fun LinearLayout.fill() {
        val last = browser.data.lastVisit(place)
        if (last > 0) note(text(R.string.last_visit, DateFormat.getDateTimeInstance().format(Date(last))))
        row(text(R.string.delete_all_data), text(R.string.delete_all_data_note, place.site), context.tinted(R.drawable.ic_clear)) {
            browser.data.delete(place, cookies = true, storage = true) { update() }
        }
        row(text(R.string.delete_storage), null, context.tinted(R.drawable.ic_storage)) { browser.data.delete(place, cookies = false, storage = true) { update() } }
        heading(R.string.cookies)
        val cookies = browser.data.cookies(place)
        if (cookies.values.all { it.isEmpty() }) note(text(R.string.no_cookies))
        val seen = HashSet<String>()
        for ((host, lines) in cookies) for (line in lines) {
            // Cookies of the whole domain show up at each host.
            if (!seen.add(if ("domain=" in line.lowercase()) line else "$host $line")) continue
            val name = line.substringBefore('=')
            val attributes = line.substringAfter(';', "").trim()
            val delete = context.iconButton(R.drawable.ic_delete, R.string.delete) {
                browser.data.deleteCookie(place, host, line)
                postDelayed({ update() }, 200)
            }
            row(name, listOf(host, attributes).filter { it.isNotEmpty() }.joinToString("\n"), end = delete) { context.dialog(name) { setMessage(line.substringAfter('=')) } }
        }
    }
}

/** Requests of the current page. */
class LogScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.request_log)) {
    private var onlyBlocked = false
    private var filter = ""
    private val record = browser.current?.record

    override fun signature() = Triple(record?.log?.size, onlyBlocked, filter)

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_find, R.string.find) { context.askText(text(R.string.find), filter) { filter = it.trim(); update() } }
        button(R.drawable.ic_block, R.string.only_blocked) { onlyBlocked = !onlyBlocked; update() }
        button(R.drawable.ic_reload, R.string.reload) { browser.current?.reload(); close() }
    }

    override fun LinearLayout.fill() {
        val entries = record?.log?.filter { (it.blocked || !onlyBlocked) && filter in it.url }.orEmpty()
        note(text(if (onlyBlocked) R.string.log_blocked else R.string.log_all, record?.requests?.get() ?: 0, record?.blocked?.get() ?: 0))
        for (entry in entries.takeLast(300).reversed()) {
            val reason = entry.reason?.let { r -> listOfNotNull(r.text, r.list).joinToString(" · ") }
            val times = if (entry.count > 1) " ×${entry.count}" else ""
            val row = row(entry.url.substringAfter("://").take(200), listOfNotNull("${entry.kind}$times", reason).joinToString(" · ")) { details(entry) }
            row.title.textSize = 14f
            row.title.maxLines = 3
            if (entry.blocked) row.title.setTextColor(context.color(android.R.attr.colorError))
        }
    }

    private fun details(entry: minimal.browser.web.LogEntry) {
        val page = record?.url ?: return
        val scope = activity.scope(page)
        val host = core.plan(entry.url).host
        val site = core.plan(entry.url).site
        val hosts = listOf(site, host).distinct().filter { it.isNotEmpty() }
        val options = hosts.flatMap { h ->
            listOf(
                text(R.string.rule_block, h, scope) to ("$scope $h *" to "block"),
                text(R.string.rule_allow, h, scope) to ("$scope $h *" to "allow"),
                text(R.string.rule_none, h, scope) to ("$scope $h *" to null),
            )
        }
        activity.dialog(entry.url.take(300)) {
            setItems(options.map { it.first }.toTypedArray()) { _, i ->
                activity.attempt { core.set("rule", options[i].second.first, options[i].second.second) }
                activity.message(text(R.string.applies_after_reload))
            }
            setNeutralButton(R.string.copy_address) { _, _ -> activity.copy(entry.url) }
        }
    }
}

/** For intents that lead to a file. */
fun openDocument(type: String = "*/*") = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(type)
fun createDocument(name: String, type: String) = Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(type).putExtra(Intent.EXTRA_TITLE, name)
