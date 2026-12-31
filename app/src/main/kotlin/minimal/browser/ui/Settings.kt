package minimal.browser.ui

import android.app.Activity.RESULT_OK
import android.os.Build
import android.text.InputType
import android.webkit.WebView
import android.widget.LinearLayout
import androidx.webkit.WebViewFeature
import minimal.browser.R
import minimal.browser.core.Account
import minimal.browser.core.CoreException
import minimal.browser.web.supports
import org.json.JSONObject
import java.io.IOException
import java.text.DateFormat
import java.util.Date

class SettingsScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.settings)) {
    override fun signature() = listOf(core.get("setting"), core.temporary(), activity.app.sync.isOn, activity.app.sync.running)

    private fun set(name: String, value: Any?) = activity.attempt { core.set("setting", name, value) }

    override fun LinearLayout.fill() {
        val activity = this@SettingsScreen.activity
        heading(R.string.websites)
        row(text(R.string.defaults), text(R.string.defaults_summary), context.tinted(R.drawable.ic_site)) { activity.open(SiteScreen(activity, "")) }
        row(text(R.string.sites), text(R.string.sites_summary), context.tinted(R.drawable.ic_js)) { activity.open(SitesScreen(activity)) }
        row(text(R.string.rules), text(R.string.rules_summary), context.tinted(R.drawable.ic_inline)) { activity.open(RulesScreen(activity)) }
        row(text(R.string.storage_manager), text(R.string.storage_summary), context.tinted(R.drawable.ic_storage)) { activity.open(StorageScreen(activity)) }
        val temporary = core.temporary()
        if (temporary > 0) row(text(R.string.temporary), resources.getQuantityString(R.plurals.settings_count, temporary, temporary), context.tinted(R.drawable.ic_reopen)) {
            context.dialog(text(R.string.temporary)) {
                setPositiveButton(R.string.keep) { _, _ -> core.keepTemporary() }
                setNegativeButton(R.string.discard) { _, _ -> core.clearTemporary() }
            }
        }

        heading(R.string.filters)
        row(text(R.string.filters), text(R.string.filters_summary), context.tinted(R.drawable.ic_shield)) { activity.open(ListsScreen(activity)) }
        row(text(R.string.user_filters), text(R.string.user_filters_summary), context.tinted(R.drawable.ic_inline)) { activity.open(UserFiltersScreen(activity)) }

        heading(R.string.appearance)
        row(text(R.string.toolbars), text(R.string.toolbars_summary), context.tinted(R.drawable.ic_settings)) { activity.open(LayoutScreen(activity)) }
        val themes = listOf(null to R.string.theme_system, "light" to R.string.theme_light, "dark" to R.string.theme_dark)
        val theme = themes.indexOfFirst { it.first == core.setting("theme") }.coerceAtLeast(0)
        row(text(R.string.theme), text(themes[theme].second), context.tinted(R.drawable.ic_dark)) {
            context.choose(text(R.string.theme), themes.map { text(it.second) }, theme) { set("theme", themes[it].first) }
        }

        heading(R.string.general)
        val home = core.setting("home") as? String ?: ""
        row(text(R.string.home_page), home.ifEmpty { text(R.string.none) }, context.tinted(R.drawable.ic_home)) {
            context.askText(text(R.string.home_page), home, InputType.TYPE_TEXT_VARIATION_URI or InputType.TYPE_CLASS_TEXT) { set("home", it.trim().ifEmpty { null }) }
        }
        val search = core.setting("search") as? String ?: Address.SEARCH
        row(text(R.string.search_engine), search.ifEmpty { text(R.string.none) }, context.tinted(R.drawable.ic_find)) { searchEngine(search) }
        val byHost = core.setting("scope") == "host"
        row(text(R.string.scope), text(if (byHost) R.string.scope_host else R.string.scope_site), context.tinted(R.drawable.ic_link)) {
            context.choose(text(R.string.scope), listOf(text(R.string.scope_site), text(R.string.scope_host)), if (byHost) 1 else 0) { set("scope", if (it == 1) "host" else null) }
        }
        toggle(R.string.safe_browsing, R.string.safe_browsing_note, browser.safeBrowsing) { set("safe-browsing", if (it) null else false) }

        heading(R.string.data)
        row(text(R.string.sync), text(if (activity.app.sync.isOn) R.string.on else R.string.off), context.tinted(R.drawable.ic_sync)) { activity.open(SyncScreen(activity)) }
        row(text(R.string.export), text(R.string.export_summary), context.tinted(R.drawable.ic_share)) { export() }
        row(text(R.string.import_), text(R.string.import_summary), context.tinted(R.drawable.ic_download)) { import() }
        row(text(R.string.diagnostics), text(R.string.diagnostics_summary), context.tinted(R.drawable.ic_log)) { activity.open(DiagnosticsScreen(activity)) }
    }

    private fun searchEngine(now: String) {
        val engines = listOf(
            "DuckDuckGo" to Address.SEARCH, "Startpage" to "https://www.startpage.com/do/search?q=%s", "Brave" to "https://search.brave.com/search?q=%s",
            "Google" to "https://www.google.com/search?q=%s", "Bing" to "https://www.bing.com/search?q=%s", "Wikipedia" to "https://en.wikipedia.org/w/index.php?search=%s",
            text(R.string.none) to "",
        )
        val at = engines.indexOfFirst { it.second == now }
        activity.choose(text(R.string.search_engine), engines.map { it.first } + text(R.string.other), if (at < 0) engines.size else at) { i ->
            val engine = engines.getOrNull(i)
            if (engine != null) return@choose set("search", engine.second.takeUnless { it == Address.SEARCH })
            activity.askText(text(R.string.search_address), now) { if ("%s" in it) set("search", it.trim()) else activity.message(text(R.string.search_address)) }
        }
    }

    private fun export() {
        activity.start(createDocument("browser-settings.jsonl", "application/octet-stream")) { result, data ->
            val uri = data?.data
            if (result != RESULT_OK || uri == null) return@start
            activity.app.background({ activity.contentResolver.openOutputStream(uri, "wt")!!.use { it.write(core.export().toByteArray()) } }) {
                activity.message(it.exceptionOrNull()?.message ?: text(R.string.saved))
            }
        }
    }

    private fun import() {
        activity.start(openDocument()) { result, data ->
            val uri = data?.data
            if (result != RESULT_OK || uri == null) return@start
            activity.app.background({
                val text = String(activity.contentResolver.openInputStream(uri)!!.use { it.readNBytes(64 shl 20) })
                text to core.import(text, replace = false, dryRun = true)
            }) { read ->
                val (text, summary) = read.getOrElse { return@background activity.message(it.message ?: "$it") }
                fun lines(name: String) = summary.optJSONObject(name)?.let { o -> o.keys().asSequence().joinToString("\n") { "$it: ${o.getInt(it)}" } }.orEmpty()
                val errors = summary.optJSONArray("errors")?.let { a -> List(minOf(a.length(), 10)) { a.getString(it) } }.orEmpty()
                activity.dialog(text(R.string.import_)) {
                    setMessage(listOf(lines("changed").ifEmpty { text(R.string.import_nothing) }, errors.joinToString("\n")).filter { it.isNotEmpty() }.joinToString("\n\n"))
                    setNegativeButton(android.R.string.cancel, null)
                    setPositiveButton(R.string.import_merge) { _, _ -> apply(text, false) }
                    setNeutralButton(R.string.import_replace) { _, _ -> apply(text, true) }
                }
            }
        }
    }

    private fun apply(text: String, replace: Boolean) = activity.app.background({ core.import(text, replace, dryRun = false) }) {
        activity.message(it.exceptionOrNull()?.message ?: text(R.string.imported))
        update()
    }
}

/** Filter lists: which are on, and how old they are. */
class ListsScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.filters)) {
    private val app = activity.app
    private val open = hashSetOf("default", "custom")

    override fun signature() = listOf(core.lists().toString(), app.updatingLists, app.listErrors, open.toSet())

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_reload, R.string.update_now) { app.updateLists(true); update() }
        button(R.drawable.ic_add, R.string.list_add) {
            context.askText(text(R.string.list_address), "https://", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI) { url ->
                if (!url.trim().startsWith("https://")) return@askText this@ListsScreen.activity.message(text(R.string.list_https))
                set(url.trim(), true)
            }
        }
    }

    private fun set(id: String, on: Boolean) {
        activity.attempt { core.set("list", id, JSONObject().put("on", on)) }
        // Downloads what is missing, and compiles in any case.
        app.updateLists(false)
        update()
    }

    override fun LinearLayout.fill() {
        if (app.updatingLists) note(text(R.string.updating_lists))
        app.listErrors[""]?.let { note(it) }
        val all = core.lists().let { a -> List(a.length()) { a.getJSONObject(it) } }
        val names = mapOf("default" to R.string.group_default, "ads" to R.string.group_ads, "privacy" to R.string.group_privacy, "malware" to R.string.group_malware, "annoyances" to R.string.group_annoyances, "multipurpose" to R.string.group_multipurpose, "regions" to R.string.group_regions, "custom" to R.string.group_custom)
        for ((group, lists) in all.groupBy { it.getString("group") }) {
            val on = lists.count { it.getBoolean("on") }
            row(names[group]?.let { text(it) } ?: group, text(R.string.lists_on, on, lists.size), context.tinted(if (group in open) R.drawable.ic_collapse else R.drawable.ic_expand)) {
                if (!open.remove(group)) open += group
                update()
            }
            if (group !in open) continue
            for (list in lists) {
                val id = list.getString("id")
                val error = app.listErrors[id] ?: list.optString("error").takeUnless { list.isNull("error") || it.isEmpty() }
                val state = when {
                    !list.getBoolean("on") -> null
                    error != null -> error
                    list.getBoolean("downloaded") -> text(R.string.list_checked, DateFormat.getDateInstance().format(Date(list.getLong("checked_ms"))))
                    else -> text(R.string.list_missing)
                }
                val switch = android.widget.CheckBox(context).apply {
                    isChecked = list.getBoolean("on")
                    isClickable = false
                    isFocusable = false
                }
                row(list.getString("title"), state, end = switch) { set(id, !switch.isChecked) }.apply {
                    setPaddingRelative(context.dp(32), paddingTop, paddingEnd, paddingBottom)
                    setOnLongClickListener {
                        details(list, id, group == "custom")
                        true
                    }
                }
            }
        }
    }

    private fun details(list: JSONObject, id: String, custom: Boolean) = activity.dialog(list.getString("title")) {
        val urls = list.getJSONArray("urls").let { a -> List(a.length()) { a.getString(it) } }
        setMessage((urls + list.optString("support")).filter { it.isNotEmpty() }.joinToString("\n\n"))
        if (custom) setNeutralButton(R.string.delete) { _, _ -> activity.attempt { core.set("list", id, null) } }
        setPositiveButton(android.R.string.ok, null)
    }
}

/** Setting up and watching synchronisation. */
class SyncScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.sync)) {
    private val app = activity.app
    private val sync = app.sync
    private var working = false

    override fun signature() = listOf(sync.isOn, sync.running, sync.lastSuccess, sync.lastError, working, core.get("device").toString())

    override fun LinearLayout.fill() {
        val activity = this@SyncScreen.activity
        if (!sync.isOn) {
            note(text(R.string.sync_note))
            if (working) note(text(R.string.sync_connecting))
            else row(text(R.string.sync_set_up), text(R.string.sync_webdav), context.tinted(R.drawable.ic_add)) { askAccount("https://", "") }
            return
        }
        val state = when {
            sync.running -> text(R.string.sync_running)
            sync.lastSuccess == 0L -> text(R.string.sync_never)
            else -> text(R.string.sync_last, DateFormat.getDateTimeInstance().format(Date(sync.lastSuccess)))
        }
        row(text(R.string.sync_now), state, context.tinted(R.drawable.ic_sync)) { sync.run() }
        sync.lastError?.let { row(text(R.string.error), it, context.tinted(R.drawable.ic_warning, android.R.attr.colorError)) }
        sync.account?.let { row(it.url, it.user, context.tinted(R.drawable.ic_link)) }
        heading(R.string.sync_devices)
        val name = sync.deviceName(core.device) ?: core.device
        row(name, text(R.string.sync_this_device)) { context.askText(text(R.string.sync_device_name), name) { sync.name(it) } }
        for ((id, time) in core.syncDevices()) row(sync.deviceName(id) ?: id, if (time > 0) text(R.string.sync_last, DateFormat.getDateTimeInstance().format(Date(time))) else null)
        heading(R.string.security)
        row(text(R.string.sync_change_password), text(R.string.sync_change_password_note)) { changePassword() }
        row(text(R.string.sync_turn_off), text(R.string.sync_turn_off_note)) { context.ask(text(R.string.sync_turn_off), R.string.sync_turn_off, text(R.string.sync_turn_off_note)) { sync.turnOff(); update() } }
    }

    private fun askAccount(url: String, user: String) {
        val address = activity.field(url, R.string.sync_address, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI)
        val name = activity.field(user, R.string.user_name, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)
        val password = activity.field("", R.string.password, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
        activity.dialog(text(R.string.sync_webdav)) {
            setView(activity.column {
                setPadding(activity.dp(20), activity.dp(8), activity.dp(20), 0)
                add(activity.label(text(R.string.sync_account_note), 13f, android.R.attr.textColorSecondary))
                add(address)
                add(name)
                add(password)
            })
            setNegativeButton(android.R.string.cancel, null)
            setPositiveButton(R.string.next) { _, _ -> probe(Account(address.text.toString().trim(), name.text.toString().trim(), password.text.toString())) }
        }
    }

    private fun <T> work(action: () -> T, then: (T) -> Unit, retry: () -> Unit) {
        working = true
        update()
        app.background(action) { result ->
            working = false
            update()
            result.fold(then) { e ->
                if (e !is CoreException) throw e
                activity.dialog(text(R.string.error)) {
                    setMessage(e.message)
                    setNegativeButton(android.R.string.cancel, null)
                    setPositiveButton(R.string.retry) { _, _ -> retry() }
                }
            }
        }
    }

    private fun probe(account: Account) = work({ core.syncProbe(account) }, { vault ->
        when {
            vault == null -> create(account)
            vault.getBoolean("has_password") -> join(account)
            else -> activity.message(text(R.string.sync_no_password))
        }
    }, { askAccount(account.url, account.user) })

    private fun create(account: Account) {
        val first = activity.field("", R.string.sync_password, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
        val second = activity.field("", R.string.sync_password_again, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
        activity.dialog(text(R.string.sync_create)) {
            setView(activity.column {
                setPadding(activity.dp(20), activity.dp(8), activity.dp(20), 0)
                add(activity.label(text(R.string.sync_create_note), 13f, android.R.attr.textColorSecondary))
                add(first)
                add(second)
            })
            setNegativeButton(android.R.string.cancel, null)
            setPositiveButton(R.string.next) { _, _ ->
                val password = first.text.toString()
                if (password != second.text.toString()) {
                    activity.message(text(R.string.passwords_differ))
                    return@setPositiveButton create(account)
                }
                work({ core.syncCreate(account, password) }, { finish(account, it) }, { create(account) })
            }
        }
    }

    private fun join(account: Account) {
        activity.askText(text(R.string.sync_join), "", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD, R.string.sync_password) { password ->
            work({ core.syncJoin(account, password) }, { finish(account, it) }, { join(account) })
        }
    }

    private fun finish(account: Account, key: String) {
        sync.turnOn(account, key)
        update()
    }

    private fun changePassword() {
        val account = sync.account ?: return
        val key = sync.key ?: return
        activity.askText(text(R.string.sync_change_password), "", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD, R.string.sync_password) { password ->
            work({ core.syncChangePassword(account, key, password) }, { activity.message(text(R.string.saved)) }, ::changePassword)
        }
    }
}

/** What the installed WebView can and cannot do. */
class DiagnosticsScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.diagnostics)) {
    override fun signature() = 0

    override fun LinearLayout.fill() {
        val info = WebView.getCurrentWebViewPackage()
        val app = context.packageManager.getPackageInfo(context.packageName, 0)
        row(text(R.string.app_name), "${app.versionName} (${app.longVersionCode})")
        row("Android", "${Build.VERSION.RELEASE}, ${Build.VERSION.SECURITY_PATCH}")
        val installed = info?.lastUpdateTime?.let { DateFormat.getDateInstance().format(Date(it)) }
        row("WebView", "${info?.packageName} ${info?.versionName}" + if (installed != null) "\n" + text(R.string.installed_on, installed) else "")
        heading(R.string.webview_features)
        for ((feature, label) in REQUIRED) {
            val ok = supports(feature)
            row(text(label), text(if (ok) R.string.available else R.string.missing_feature), context.tinted(if (ok) R.drawable.ic_check else R.drawable.ic_warning, if (ok) android.R.attr.textColorPrimary else android.R.attr.colorError))
        }
        heading(R.string.licenses)
        note(text(R.string.licenses_text))
    }

    companion object {
        /** What the browser needs from WebView to keep all promises. */
        val REQUIRED = listOf(
            WebViewFeature.DOCUMENT_START_SCRIPT to R.string.needs_scripts,
            WebViewFeature.MULTI_PROFILE to R.string.needs_profiles,
            WebViewFeature.DELETE_BROWSING_DATA to R.string.needs_deletion,
            WebViewFeature.GET_COOKIE_INFO to R.string.needs_cookies,
            WebViewFeature.SERVICE_WORKER_SHOULD_INTERCEPT_REQUEST to R.string.needs_workers,
            WebViewFeature.CUSTOM_REQUEST_HEADERS to R.string.needs_headers,
            WebViewFeature.ALGORITHMIC_DARKENING to R.string.needs_darkening,
        )
        val isComplete get() = REQUIRED.all { supports(it.first) }
    }
}
