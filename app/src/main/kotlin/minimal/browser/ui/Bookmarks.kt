package minimal.browser.ui

import android.widget.LinearLayout
import minimal.browser.R
import minimal.browser.core.Core
import org.json.JSONObject
import java.security.SecureRandom

class Bookmark(val key: String, val title: String, val url: String, val folder: String)

class Bookmarks(private val core: Core) {
    /** Sorted by key, see docs/FORMAT.md. */
    fun all(): List<Bookmark> = core.get("bookmark").mapNotNull { (key, value) ->
        val o = value as? JSONObject ?: return@mapNotNull null
        Bookmark(key, o.optString("title"), o.optString("url").ifEmpty { return@mapNotNull null }, o.optString("folder"))
    }.sortedBy { it.key }

    fun add(title: String, url: String, folder: String = "") {
        val last = all().lastOrNull()?.key?.substringBefore('-')?.toULongOrNull(16) ?: (1UL shl 32)
        put(Bookmark("%016x-%08x".format((last + (1UL shl 32)).toLong(), SecureRandom().nextInt()), title, url, folder))
    }

    fun put(b: Bookmark) {
        val value = JSONObject().put("url", b.url).put("title", b.title)
        if (b.folder.isNotEmpty()) value.put("folder", b.folder)
        core.set("bookmark", b.key, value)
    }

    fun delete(b: Bookmark) = core.set("bookmark", b.key, null)
}

class BookmarksScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.bookmarks)) {
    private val bookmarks = Bookmarks(core)
    private var filter = ""

    override fun signature() = core.get("bookmark").toString() to filter

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_find, R.string.find) { context.askText(text(R.string.find), filter) { filter = it.trim(); update() } }
        button(R.drawable.ic_bookmark_add, R.string.bookmark_add) { this@BookmarksScreen.activity.addBookmark() }
    }

    override fun LinearLayout.fill() {
        val all = bookmarks.all().filter { it.title.contains(filter, true) || it.url.contains(filter, true) }
        if (all.isEmpty()) empty(R.string.no_bookmarks)
        for ((folder, entries) in all.groupBy { it.folder }.toSortedMap()) {
            if (folder.isNotEmpty()) add(context.label(folder, 14f, android.R.attr.colorAccent).apply { setPadding(context.dp(16), context.dp(16), context.dp(16), context.dp(4)) })
            for (b in entries) {
                val more = context.iconButton(R.drawable.ic_menu, R.string.menu) { menu(b) }
                row(b.title.ifEmpty { b.url }, b.url, context.tinted(R.drawable.ic_bookmark, android.R.attr.textColorSecondary), more) {
                    close()
                    this@BookmarksScreen.activity.load(b.url)
                }.summary.maxLines = 1
            }
        }
    }

    private fun menu(b: Bookmark) {
        val options = listOf<Pair<Int, () -> Unit>>(
            R.string.open_new_tab to { close(); browser.open(b.url) },
            R.string.title to { activity.askText(text(R.string.title), b.title) { bookmarks.put(Bookmark(b.key, it, b.url, b.folder)) } },
            R.string.address to { activity.askText(text(R.string.address), b.url) { bookmarks.put(Bookmark(b.key, b.title, it.trim(), b.folder)) } },
            R.string.folder to { activity.askText(text(R.string.folder), b.folder) { bookmarks.put(Bookmark(b.key, b.title, b.url, it.trim())) } },
            R.string.delete to { bookmarks.delete(b) },
        )
        activity.dialog(b.title) { setItems(options.map { text(it.first) }.toTypedArray()) { _, i -> options[i].second() } }
    }
}
