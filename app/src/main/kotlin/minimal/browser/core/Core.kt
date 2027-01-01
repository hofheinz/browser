package minimal.browser.core

import android.os.Handler
import android.os.Looper
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit

/** The message is meant for the user. */
class CoreException(message: String) : Exception(message)

/** What the settings mean for a page. See `PagePlan` in core/browser-core/src/policy.rs. */
data class PagePlan(
    val trusted: Boolean,
    val host: String,
    /** Registrable domain, or IP address. */
    val site: String,
    val javascript: Boolean,
    val cookies: Lifetime,
    val storage: Lifetime,
    val thirdPartyCookies: Boolean,
    val container: String,
    val allowHttp: Boolean,
    val autoplay: Boolean,
    val popups: Boolean,
    val dark: String,
    val zoom: Int,
    val desktopSite: Boolean,
    val protectedMedia: Boolean,
)

enum class Lifetime { ALLOW, SESSION, BLOCK }

/** What to do with a request. */
class Answer(
    val block: Boolean,
    val kind: String,
    val reason: Reason?,
    /** URL to load instead. */
    val rewritten: String?,
    val replacement: Replacement?,
)

class Reason(val text: String, val source: Source) {
    enum class Source { TRUSTED, RULE, FILTER }
    var list: String? = null
}

class Replacement(val mime: String, val body: ByteArray)

/** A record of the user's settings. `null` removes it. See docs/FORMAT.md. */
class Change(val collection: String, val key: String, val value: Any?)

/** Rules, settings, filters and synchronisation. All methods can be called on any thread. */
class Core(directory: File, languages: List<String>, private val http: Http) {
    private val engine = String(result(Native.open(directory.path.toByteArray(), languages.joinToString("\n").toByteArray()))).toLong()
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadScheduledExecutor { Thread(it, "core").apply { priority = Thread.MIN_PRIORITY } }
    private var saving: ScheduledFuture<*>? = null

    /** Called on the main thread after settings have changed. */
    val listeners = CopyOnWriteArraySet<() -> Unit>()

    private fun result(bytes: ByteArray): ByteArray {
        val content = bytes.copyOfRange(1, bytes.size)
        if (bytes[0] != 0.toByte()) throw CoreException(String(content))
        return content
    }

    private fun bytes(method: String, argument: String = "", network: Boolean = false) =
        result(Native.call(engine, method.toByteArray(), argument.toByteArray(), if (network) http else null))

    private fun text(method: String, argument: String = "", network: Boolean = false) = String(bytes(method, argument, network))
    private fun json(method: String, argument: String = "", network: Boolean = false) = JSONObject(text(method, argument, network))
    private fun list(method: String, argument: String = "") = JSONArray(text(method, argument))

    // Pages and requests.

    fun plan(page: String): PagePlan {
        val o = json("plan", page)
        fun lifetime(name: String) = Lifetime.valueOf(o.getString(name).uppercase())
        return PagePlan(
            trusted = !o.isNull("trusted"), host = o.getString("host"), site = o.getString("site"),
            javascript = o.getBoolean("javascript"), cookies = lifetime("cookies"), storage = lifetime("storage"),
            thirdPartyCookies = o.getBoolean("third_party_cookies"), container = o.getString("container"),
            allowHttp = o.getBoolean("allow_http"), autoplay = o.getBoolean("autoplay"), popups = o.getBoolean("popups"), dark = o.getString("dark"),
            zoom = o.getInt("zoom"), desktopSite = o.getBoolean("desktop_site"), protectedMedia = o.getBoolean("protected_media"),
        )
    }

    fun check(page: String, url: String, method: String, main: Boolean, headers: Map<String, String>) =
        answer(bytes("check", "${page.line()}\n${url.line()}\n${method.line()}\n${if (main) 1 else 0}\n" +
            headers.entries.joinToString("\n") { "${it.key.line()}: ${it.value.line()}" }))

    fun checkPopup(opener: String, url: String) = answer(bytes("popup", "${opener.line()}\n${url.line()}"))

    private fun answer(bytes: ByteArray): Answer {
        val end = bytes.indexOf('\n'.code.toByte()).let { if (it < 0) bytes.size else it }
        val o = JSONObject(String(bytes, 0, end))
        val reason = o.optJSONObject("reason")?.let { r ->
            when (val source = r.keys().next()) {
                "filter" -> r.getJSONObject(source).let { f -> Reason(f.getString("filter"), Reason.Source.FILTER).apply { list = f.getString("list") } }
                "trusted" -> Reason(r.getString(source), Reason.Source.TRUSTED)
                else -> Reason(r.getString(source), Reason.Source.RULE)
            }
        }
        return Answer(
            block = o.getBoolean("block"), kind = o.getString("kind"), reason = reason,
            rewritten = o.optString("rewritten").ifEmpty { null },
            replacement = if (o.has("mime")) Replacement(o.getString("mime"), bytes.copyOfRange(minOf(end + 1, bytes.size), bytes.size)) else null,
        )
    }

    /** Instructions for the page script, which passes them on unread. */
    fun frame(tab: String, href: String, origin: String, top: String) = text("frame", location(tab, href, origin, top))

    fun generic(tab: String, href: String, origin: String, top: String, found: String) =
        text("generic", "${location(tab, href, origin, top)}\n$found")

    private fun location(vararg parts: String) = parts.joinToString("\n") { it.line() }

    fun pageScript(bridge: String, token: String) = text("page-script", "$bridge\n$token")

    /** The registrable domain of each URL, empty if there is none. */
    fun sites(urls: List<String>): List<String> = text("sites-of", urls.joinToString("\n") { it.line() }).split('\n')
    fun site(url: String) = sites(listOf(url))[0]

    // Settings.

    @Throws(CoreException::class)
    fun apply(changes: List<Change>, temporarily: Boolean = false) {
        val array = JSONArray()
        for (c in changes) array.put(JSONObject().put("c", c.collection).put("k", c.key).put("v", c.value ?: JSONObject.NULL))
        bytes(if (temporarily) "apply-temporarily" else "apply", array.toString())
        changed()
    }

    fun set(collection: String, key: String, value: Any?) = apply(listOf(Change(collection, key, value)))

    fun temporary() = list("temporary").length()
    fun clearTemporary() { bytes("clear-temporary"); changed() }
    fun keepTemporary() { bytes("keep-temporary"); changed() }

    fun get(collection: String): Map<String, Any?> = json("get", collection).let { o -> o.keys().asSequence().associateWith { o.opt(it) } }
    fun setting(name: String): Any? = get("setting")[name]
    fun siteView(page: String) = json("site", page)
    /** Hosts with settings of their own and how many. */
    fun siteList(): Map<String, Int> = json("sites").let { o -> o.keys().asSequence().associateWith { o.getInt(it) } }
    val switches: JSONArray by lazy { list("switches") }

    fun rulesText() = text("rules")
    /** Returns an empty list, or the errors as line number and message, in which case nothing changes. */
    fun setRulesText(text: String): List<Pair<Int, String>> {
        val errors = list("set-rules", text)
        if (errors.length() == 0) changed()
        return List(errors.length()) { i -> errors.getJSONObject(i).let { it.getInt("line") to it.getString("message") } }
    }

    /** In the order in which they are shown. */
    fun bookmarks() = list("bookmarks")
    /** Returns the ID of what was added. What can be done is defined in `bookmarks.rs`. */
    @Throws(CoreException::class)
    fun editBookmarks(edit: JSONObject): String? = text("edit-bookmarks", edit.toString()).also { changed() }.takeIf { it != "null" }?.trim('"')
    /** Adds those of another browser and tells how many. */
    @Throws(CoreException::class)
    fun importBookmarks(html: String) = json("import-bookmarks", html).also { changed() }
    fun exportBookmarks() = text("export-bookmarks")

    fun userFilters() = text("user-filters")
    fun setUserFilters(text: String) { bytes("set-user-filters", text); changed() }

    @Throws(CoreException::class)
    fun import(snapshot: String, replace: Boolean, dryRun: Boolean): JSONObject =
        json("import", "${JSONObject().put("replace", replace).put("dry_run", dryRun)}\n$snapshot").also { if (!dryRun) changed() }

    fun export() = text("export")
    fun notices() = list("notices").let { a -> List(a.length()) { a.getString(it) } }
    val device by lazy { text("device") }

    /** To be called after changes that do not come from here. */
    private fun changed() {
        synchronized(this) {
            saving?.cancel(false)
            saving = worker.schedule({
                bytes("save")
                compile()
            }, 200, TimeUnit.MILLISECONDS)
        }
        main.post { listeners.forEach { it() } }
    }

    /** Writes everything to disk now. */
    fun save() {
        synchronized(this) { saving?.cancel(false) }
        bytes("save")
    }

    // Filter lists.

    fun lists() = list("lists")
    fun isMissingLists() = text("missing-lists") == "true"
    /** Blocks for a while, like all methods below. */
    fun updateLists(force: Boolean) = json("update-lists", if (force) "force" else "", network = true).also { main.post { listeners.forEach { it() } } }
    fun compile() = text("compile") == "true"

    // Synchronisation.

    fun syncPending() = text("sync-pending") == "true"
    /** The other devices, with the time at which they have last written something. */
    fun syncDevices(): Map<String, Long> =
        list("sync-devices").let { a -> List(a.length()) { a.getJSONObject(it) } }.associate { it.getString("id") to it.optLong("written_ms") } - device

    /** A connection to encrypted storage: its [key], whether it was [created] just now, and the [url] to use from now on. */
    class Connection(val key: String, val created: Boolean, val url: String)

    /** Connects to the storage of an account, which is created if there is none. */
    @Throws(CoreException::class)
    fun syncConnect(account: Account, password: String): Connection =
        JSONObject(text("sync-connect", argument(account, password = password), true)).let { Connection(it.getString("key"), it.getBoolean("created"), it.getString("url")) }

    /** Names and addresses of the calendars or address books of an account. */
    @Throws(CoreException::class)
    fun syncPlaces(account: Account): List<Pair<String, String>> =
        JSONArray(text("sync-places", argument(account), true)).let { a -> List(a.length()) { a.getJSONObject(it) } }.map { it.getString("name") to it.getString("url") }

    /** What was requested the last time, and the answers. */
    fun syncRequests(): List<String> = list("sync-requests").let { a -> List(a.length()) { a.getString(it) } }

    /** Tells once whether this is a phone or a tablet. */
    fun setKind(kind: String) { bytes("set-kind", kind) }

    /** The `kind` of this device and the `groups` of settings, each with `share`: `all`, `kind` or `off`. */
    fun sharing() = json("sharing")
    fun share(group: String, share: String) { bytes("share", "$group\n$share"); changed() }

    @Throws(CoreException::class)
    fun syncChangePassword(account: Account, key: String, password: String?) {
        bytes("sync-password", argument(account, key, password), true)
    }

    @Throws(CoreException::class)
    fun sync(account: Account, key: String): JSONObject {
        val report = json("sync", argument(account, key), true)
        if (report.getJSONArray("changed").length() > 0) changed()
        return report
    }

    private fun argument(account: Account, key: String = "", password: String? = null) = JSONObject()
        .put("account", JSONObject().put("kind", account.kind.name.lowercase()).put("url", account.url).put("user", account.user).put("password", account.password))
        .put("key", key).put("password", password ?: JSONObject.NULL).toString()
}

/** Where to synchronise. */
class Account(val url: String, val user: String, val password: String, val kind: Kind = Kind.WEBDAV) {
    enum class Kind { WEBDAV, CALDAV, CARDDAV, FOLDER }
}

/** Arguments are separated by lines, so none may contain a line break. */
private fun String.line() = if (any { it == '\n' || it == '\r' }) replace('\n', ' ').replace('\r', ' ') else this
