package minimal.browser.web

import android.content.res.Configuration
import android.net.Uri
import java.util.concurrent.ConcurrentHashMap
import minimal.browser.core.Lifetime
import org.json.JSONArray
import org.json.JSONObject

class HistoryEntry(val url: String, val title: String)

/** A part of a tab's history: a WebView with several entries, or a single one of which only the address is left. */
sealed interface HistoryItem {
    val size: Int
    val index: Int
    fun entry(offset: Int): HistoryEntry
}

class Stored(private val entry: HistoryEntry) : HistoryItem {
    override val size get() = 1
    override val index get() = 0
    override fun entry(offset: Int) = entry
}

/** A place in the history: an entry of an item. */
class Spot(val item: HistoryItem, val offset: Int) {
    val entry get() = item.entry(offset)
}

/** What to do with a page that is about to be loaded. */
sealed interface Verdict {
    data object Load : Verdict
    class Show(val notice: Notice) : Verdict
    /** Load another address instead. */
    class Other(val url: String, val upgrade: Boolean) : Verdict
    /** The page needs a WebView with other settings. */
    class Move(val url: String, val config: Config) : Verdict
}

/**
 * A tab. WebViews keep their settings for life, so a tab that visits sites with different settings
 * consists of several, one after the other. Those left behind stay as they are for some time, so
 * that going back is immediate.
 *
 * Unless noted otherwise, only for use on the main thread.
 *
 * @param privateId of the private session, or `null` for normal tabs.
 */
class Tab(val browser: Browser, val privateId: String?, val opener: Tab? = null) {
    private val core = browser.core
    private val items = ArrayList<HistoryItem>()
    private var position = -1

    /** Loads a page, but does not show it yet. */
    private var pending: Segment? = null
    /** Which entry the pending page replaces; none if it is a new one. */
    private var pendingSpot: Spot? = null

    /** Shown in place of the page. */
    private var message: Notice? = null

    /** Hosts for which the user wants to see pages despite the filters. */
    private val proceed: MutableSet<String> = ConcurrentHashMap.newKeySet()
    private val touched: MutableSet<Pair<String, String>> = ConcurrentHashMap.newKeySet()
    /** Sites that may have left data because of this tab. */
    val places: MutableSet<Place> = ConcurrentHashMap.newKeySet()

    /** Addresses changed from http to https, with the time. */
    private val upgrades = ArrayDeque<Pair<String, Long>>()

    /** For popups: whether it is clear that it is wanted. */
    var confirmed = opener == null
    /** Opened by another app, to which it leads back. */
    var external = false
    var lastUse = 0L
    private var visible = false

    val current get() = items.getOrNull(position) as? Segment
    val isPrivate get() = privateId != null
    val isLive get() = pending != null || items.any { it is Segment }
    val notice get() = message ?: current?.notice
    val isLoading get() = pending != null || (current?.progress ?: 100) < 100
    val progress get() = pending?.progress ?: current?.progress ?: 100
    val record get() = current?.record

    /** The address of what is shown. Not of what is loading, because pages could abuse that. */
    val url: String
        get() = notice?.url ?: current?.url ?: items.getOrNull(position)?.entry(0)?.url ?: pending?.requested ?: ""
    val title: String
        get() = current?.title?.ifEmpty { null } ?: items.getOrNull(position)?.let { if (it is Stored) it.entry(0).title else null } ?: ""

    fun changed() = browser.changed()
    /** On any thread. */
    fun changedInBackground() = browser.changedInBackground()

    // Decisions.

    /** What to do with a page. On any thread. */
    fun judge(url: String, get: Boolean, config: Config?): Verdict {
        if (!url.isWeb && url != Segment.BLANK) return Verdict.Show(Notice.Failed(url, browser.context.getString(minimal.browser.R.string.address_not_supported)))
        val plan = core.plan(url)
        if (isInsecure(url) && !plan.allowHttp) {
            return if (get) Verdict.Other(secured(url), true) else Verdict.Show(Notice.Insecure(url, null))
        }
        if (url.isWeb && plan.host !in proceed) {
            val answer = core.check(url, url, if (get) "GET" else "POST", true, emptyMap())
            if (answer.block) return Verdict.Show(Notice.Blocked(url, answer.reason))
            if (get && answer.rewritten != null && answer.rewritten != url) return Verdict.Other(answer.rewritten, false)
        }
        val wanted = Config.of(plan, privateId)
        if (wanted.profile != DEFAULT_PROFILE && !browser.profiles.separate) {
            val feature = if (isPrivate) minimal.browser.R.string.feature_private
                else if (plan.cookies == Lifetime.BLOCK) minimal.browser.R.string.feature_no_cookies
                else minimal.browser.R.string.feature_container
            return Verdict.Show(Notice.Unsupported(url, browser.context.getString(feature)))
        }
        return if (wanted == config) Verdict.Load else Verdict.Move(url, wanted)
    }

    /** Whether a site keeps leading back from https to http. */
    private fun loops(url: String): Boolean {
        val now = System.currentTimeMillis()
        upgrades.removeAll { it.second < now - 10_000 }
        upgrades += url to now
        return upgrades.count { it.first == url } > 2
    }

    fun wasUpgraded(url: String) = upgrades.any { it.first == url }

    // Navigation.

    /** Loads an address given by the user. */
    fun load(url: String) {
        dropPending()
        message = null
        go(url)
    }

    /** Shows a page although a filter blocks it. */
    fun proceed(url: String) {
        Uri.parse(url).host?.let { proceed += it.lowercase() }
        load(url)
    }

    private fun go(url: String) {
        val segment = pending ?: current
        var target = url
        repeat(5) {
            when (val verdict = judge(target, true, segment?.config)) {
                is Verdict.Load -> {
                    segment!!.load(target)
                    return changed()
                }
                is Verdict.Other -> {
                    if (verdict.upgrade && loops(verdict.url)) return show(Notice.Insecure(target, null))
                    target = verdict.url
                }
                is Verdict.Show -> return show(verdict.notice)
                is Verdict.Move -> return move(verdict)
            }
        }
        show(Notice.Failed(url, browser.context.getString(minimal.browser.R.string.too_many_redirects)))
    }

    private fun show(notice: Notice) {
        dropPending()
        message = notice
        changed()
    }

    /** Acts on a verdict about a page that `segment` wanted to load, and which has been cancelled. */
    fun handle(verdict: Verdict, segment: Segment) {
        if (!segment.active) return
        when (verdict) {
            is Verdict.Load -> Unit
            is Verdict.Show -> show(verdict.notice)
            is Verdict.Other -> if (verdict.upgrade && loops(verdict.url)) show(Notice.Insecure(verdict.url.replaceFirst("https:", "http:"), null)) else go(verdict.url)
            is Verdict.Move -> move(verdict)
        }
    }

    private fun move(to: Verdict.Move) {
        // Logging in often leads to another site and back. The page before must be continued then,
        // because its session storage exists only there.
        val candidate = if (pending != null) current else items.getOrNull(position - 1) as? Segment
        if (candidate != null && candidate.config == to.config && core.sites(listOf(candidate.url, to.url)).let { it[0].isNotEmpty() && it[0] == it[1] }) {
            dropPending()
            switchTo(items.indexOf(candidate))
            message = null
            candidate.load(to.url)
            return changed()
        }
        val spot = pendingSpot
        dropPending()
        open(to.url, to.config, spot)
    }

    private fun open(url: String, config: Config, spot: Spot?) {
        val segment = Segment(this, config)
        pending = segment
        pendingSpot = spot
        segment.load(url)
        changed()
    }

    /** Takes the WebView of a popup, which WebView itself will navigate. */
    fun adopt(config: Config): Segment = Segment(this, config).also { pending = it }

    private fun dropPending() {
        pending?.destroy()
        pending = null
        pendingSpot = null
    }

    /** A page wants to go to another address. Returns whether to cancel that. */
    fun navigating(segment: Segment, url: String, redirect: Boolean): Boolean {
        if (!confirmed) {
            val opener = opener!!
            val answer = core.checkPopup(opener.url, url)
            if (answer.block) {
                opener.record?.add(url, answer)
                browser.close(this)
                return true
            }
            browser.confirm(this)
        }
        if (redirect) touch(segment.config.profile, url)
        val verdict = judge(url, true, segment.config)
        if (verdict is Verdict.Load) {
            if (redirect) segment.redirected(url)
            message = null
            changed()
            return false
        }
        handle(verdict, segment)
        return true
    }

    // Reports of segments.

    /** The segment shows a new page. */
    fun committed(segment: Segment) {
        if (segment === pending) {
            val spot = pendingSpot
            pending = null
            pendingSpot = null
            val at = if (spot == null) -1 else items.indexOf(spot.item)
            if (at < 0) {
                dropAfter(position)
                items += segment
                switchTo(items.lastIndex)
            } else {
                val parts: MutableList<HistoryItem> = stored(spot!!.item).toMutableList()
                val old = items.removeAt(at)
                val offset = spot.offset.coerceAtMost(parts.lastIndex)
                parts[offset] = segment
                items.addAll(at, parts)
                (old as? Segment)?.destroy()
                switchTo(at + offset)
            }
            trim()
        }
        if (segment === current) {
            message = null
            // Reached by a redirection that nobody told us about, after a form.
            val verdict = if (segment.url.isWeb) judge(segment.url, true, segment.config) else Verdict.Load
            if (verdict is Verdict.Move && verdict.config.profile != segment.config.profile) {
                segment.view.stopLoading()
                message = Notice.FormLost(segment.url)
            }
        }
        changed()
    }

    /** The segment has a new entry in its history, so that the way forward is lost. */
    fun advanced(segment: Segment) {
        if (segment === current) dropAfter(position)
    }

    fun finished(segment: Segment, url: String) {
        if (segment === pending) {
            // The page never began.
            if (url == Segment.BLANK && opener != null) committed(segment)
            else if (url == segment.requested) dropPending()
        }
        changed()
    }

    fun failed(segment: Segment) {
        if (segment === pending) committed(segment)
        message = null
        changed()
    }

    /** What was to be loaded is a download, or something for another app. */
    fun leaving(segment: Segment) {
        if (segment !== pending) return
        dropPending()
        if (items.isEmpty() && opener != null) browser.close(this)
        changed()
    }

    fun downloading(segment: Segment) = leaving(segment)

    fun crashed(segment: Segment) {
        val notice = segment.notice
        if (segment === pending) dropPending()
        val at = items.indexOf(segment)
        if (at >= 0) {
            val shown = at == position
            store(at)
            if (shown) message = notice
        }
        segment.destroy()
        changed()
    }

    // History.

    private fun spots(): List<Spot> = items.flatMap { item -> List(item.size) { Spot(item, it) } }

    /** All entries and the position among them. */
    fun history(): Pair<List<HistoryEntry>, Int> = spots().map { it.entry } to flatPosition()

    private fun flatPosition() = if (position < 0) -1 else items.take(position).sumOf { it.size } + items[position].index

    /** Where in the history the tab is, or will be as soon as what is loading is shown. */
    private fun target(): Int {
        val spot = pendingSpot
        val at = if (spot == null) -1 else items.indexOf(spot.item)
        return if (at < 0) flatPosition() else items.take(at).sumOf { it.size } + spot!!.offset
    }

    /** A new page is loading while another one is still shown. */
    private val leaves get() = pending != null && pendingSpot == null && current != null

    val canGoBack get() = message != null && current != null || leaves || target() > 0
    val canGoForward get() = target().let { it >= 0 && it < items.sumOf { i -> i.size } - 1 }

    fun back() {
        if (message != null && current != null) {
            message = null
            return changed()
        }
        if (leaves) {
            dropPending()
            return changed()
        }
        travelTo(target() - 1)
    }

    fun forward() = travelTo(target() + 1)

    fun travelTo(target: Int) {
        dropPending()
        message = null
        val spot = spots().getOrNull(target) ?: return changed()
        val item = spot.item
        val url = spot.entry.url
        val verdict = judge(url, true, (item as? Segment)?.config)
        if (verdict is Verdict.Load && item is Segment) {
            switchTo(items.indexOf(item))
            val steps = spot.offset - item.index
            if (steps != 0) item.travel(steps)
            return changed()
        }
        when (verdict) {
            is Verdict.Move -> open(url, verdict.config, spot)
            is Verdict.Show -> show(verdict.notice)
            is Verdict.Other -> go(verdict.url)
            is Verdict.Load -> Unit
        }
    }

    fun reload() {
        val shown = message
        if (shown != null) return load(shown.url)
        if (pending != null) return
        val here = current ?: return travelTo(flatPosition())
        val failed = here.notice
        if (failed != null) return load(failed.url)
        when (val verdict = judge(here.url, true, here.config)) {
            is Verdict.Load -> here.view.reload()
            is Verdict.Move -> open(here.url, verdict.config, Spot(here, here.index))
            else -> handle(verdict, here)
        }
        changed()
    }

    fun stop() {
        if (pending != null) dropPending() else current?.view?.stopLoading()
        changed()
    }

    private fun switchTo(index: Int) {
        position = index
        for ((i, item) in items.withIndex()) if (item is Segment) {
            item.active = i == index
            if (item.active && visible) item.view.onResume() else item.view.onPause()
        }
    }

    private fun dropAfter(index: Int) {
        while (items.size > index + 1) (items.removeAt(items.lastIndex) as? Segment)?.destroy()
    }

    private fun stored(item: HistoryItem): List<Stored> = List(maxOf(item.size, 1)) { i ->
        Stored(if (i < item.size) item.entry(i) else HistoryEntry(Segment.BLANK, ""))
    }

    /** Replaces a segment by the addresses it contains. */
    private fun store(at: Int) {
        val segment = items[at] as? Segment ?: return
        val index = segment.index.coerceAtLeast(0)
        val parts = stored(segment)
        items.removeAt(at)
        items.addAll(at, parts)
        if (at < position) position += parts.size - 1 else if (at == position) position += index
        segment.destroy()
    }

    /** Keeps only the nearest WebViews. */
    private fun trim() {
        for (direction in listOf(-1, 1)) {
            val live = generateSequence(position + direction) { it + direction }.takeWhile { it in items.indices }
                .filter { items[it] is Segment }.map { items[it] }.toList()
            for (item in live.drop(KEEP)) store(items.indexOf(item))
        }
    }

    /** Releases all memory. The page is loaded again when the tab is shown. */
    fun freeze() {
        if (visible) return
        dropPending()
        while (true) {
            val at = items.indexOfFirst { it is Segment }
            if (at < 0) break
            store(at)
        }
    }

    // Life.

    fun show() {
        visible = true
        lastUse = System.currentTimeMillis()
        if (current == null && pending == null && position >= 0 && message == null) travelTo(flatPosition())
        current?.view?.onResume()
    }

    fun configurationChanged(configuration: Configuration) =
        (items + pending).forEach { (it as? Segment)?.view?.dispatchConfigurationChanged(configuration) }

    fun hide() {
        visible = false
        current?.view?.onPause()
    }

    fun destroy() {
        dropPending()
        for (item in items) (item as? Segment)?.destroy()
        items.clear()
        position = -1
    }

    /** A site may store something in this tab. On any thread. */
    fun touch(profile: String, url: String) {
        val host = Uri.parse(url).host?.lowercase()?.trim('[', ']') ?: return
        if (!touched.add(profile to host)) return
        browser.data.touched(profile, host)?.let { places += it }
    }

    fun save(): JSONObject {
        val (entries, index) = history()
        val list = JSONArray()
        for (entry in entries.takeLast(MAX_ENTRIES)) {
            // Pages can make addresses of megabytes, and many of them.
            val url = if (entry.url.length > MAX_LENGTH) Segment.BLANK else entry.url
            list.put(JSONObject().put("u", url).put("t", entry.title.take(500)))
        }
        val sites = JSONArray()
        for (place in places) sites.put(JSONArray().put(place.profile).put(place.site))
        return JSONObject().put("history", list).put("index", index - (entries.size - list.length())).put("sites", sites)
    }

    fun restore(state: JSONObject) {
        val list = state.getJSONArray("history")
        for (i in 0 until list.length()) list.getJSONObject(i).let { items += Stored(HistoryEntry(it.getString("u"), it.optString("t"))) }
        position = state.getInt("index").coerceIn(-1, items.lastIndex)
        val sites = state.getJSONArray("sites")
        for (i in 0 until sites.length()) sites.getJSONArray(i).let { places += Place(it.getString(0), it.getString(1)) }
    }

    private companion object {
        /** WebViews to keep in each direction. */
        const val KEEP = 2
        const val MAX_ENTRIES = 50
        const val MAX_LENGTH = 1 shl 16
    }
}
