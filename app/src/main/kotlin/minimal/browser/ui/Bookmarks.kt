package minimal.browser.ui

import android.app.Activity.RESULT_OK
import android.text.InputType
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.TextView
import minimal.browser.R
import minimal.browser.core.Core
import minimal.browser.core.CoreException
import org.json.JSONArray
import org.json.JSONObject

/** A bookmark or, without URL, a folder. At the top level, `parent` is `null`. */
data class Bookmark(val id: String, val title: String, val url: String?, val parent: String?, val depth: Int) {
    val isFolder get() = url == null
    val name get() = title.ifEmpty { url.orEmpty() }
}

/** The bookmarks of the core, kept until something changes. Only for use on the main thread. */
class Bookmarks(private val core: Core) {
    private class Content(val all: List<Bookmark>) {
        val byId = all.associateBy { it.id }
        val byUrl = all.asReversed().filter { !it.isFolder }.associateBy { it.url }
        val byFolder = all.groupBy { it.parent }
    }

    private var content: Content? = null
    private fun content() = content ?: Content(core.bookmarks().let { a ->
        List(a.length()) { a.getJSONObject(it) }.map { o ->
            fun text(name: String) = if (o.isNull(name)) null else o.getString(name)
            Bookmark(o.getString("id"), o.getString("title"), text("url"), text("parent"), o.getInt("depth"))
        }
    }).also { content = it }

    /** To be called when settings have changed. */
    fun refresh() { content = null }

    /** As shown one below the other: folders before their content. */
    val all get() = content().all
    operator fun get(id: String?) = content().byId[id]
    fun of(url: String) = content().byUrl[url]
    fun inside(folder: String?): List<Bookmark> = content().byFolder[folder].orEmpty()

    /** With all folders below it. */
    fun below(folder: Bookmark): List<Bookmark> = all.dropWhile { it.id != folder.id }.drop(1).takeWhile { it.depth > folder.depth }

    /** The names of the folders something is in. */
    fun path(b: Bookmark): String = generateSequence(this[b.parent]) { this[it.parent] }.toList().asReversed().joinToString(" / ") { it.name }

    @Throws(CoreException::class)
    private fun edit(operation: String, vararg arguments: Pair<String, Any?>): String? {
        val edit = JSONObject().put("op", operation)
        for ((name, value) in arguments) if (value != null) edit.put(name, value)
        return core.editBookmarks(edit).also { refresh() }
    }

    /** Returns the ID. Without URL, this makes a folder. */
    fun add(title: String, url: String?, folder: String? = null) = edit("add", "title" to title, "url" to url, "parent" to folder)!!
    fun change(b: Bookmark, title: String, url: String?) { edit("change", "id" to b.id, "title" to title, "url" to url) }
    /** Puts something in front of `before`, or at the end of the folder. */
    fun move(b: Bookmark, folder: String?, before: Bookmark? = null) { edit("move", "ids" to JSONArray().put(b.id), "parent" to folder, "before" to before?.id) }
    fun delete(b: Bookmark) { edit("delete", "ids" to JSONArray().put(b.id)) }
    fun sort(folder: String?) { edit("sort", "parent" to folder) }
}

/** Dialogs that change bookmarks. */
class BookmarkEditor(private val activity: MainActivity) {
    private val bookmarks = activity.app.bookmarks
    private val state = activity.getSharedPreferences("bookmarks", 0)

    /** For the current page. */
    fun addPage() {
        val tab = activity.browser.current ?: return
        val url = tab.url
        bookmarks.of(url)?.let { return edit(it) }
        // Usually, several bookmarks in a row belong to the same folder.
        add(tab.title.ifEmpty { ShownAddress.of(url).host }, url, bookmarks[state.getString("folder", null)]?.id)
    }

    fun add(title: String, url: String, folder: String?) = show(R.string.bookmark_add, title, url, folder, null) { newTitle, newUrl, to ->
        bookmarks.add(newTitle, newUrl!!, to)
        state.edit().putString("folder", to).apply()
        activity.message(activity.getString(R.string.bookmark_added))
    }

    fun addFolder(parent: String?, then: (String) -> Unit = {}) =
        activity.askText(activity.getString(R.string.folder_new), "", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES, R.string.title) { name ->
            if (name.isNotBlank()) activity.attempt { then(bookmarks.add(name, null, parent)) }
        }

    fun edit(b: Bookmark) = show(if (b.isFolder) R.string.folder_edit else R.string.bookmark_edit, b.title, b.url, b.parent, b) { title, url, folder ->
        bookmarks.change(b, title, url)
        if (folder != b.parent) bookmarks.move(b, folder)
    }

    fun delete(b: Bookmark) {
        val content = bookmarks.below(b).size
        if (content == 0) return activity.attempt { bookmarks.delete(b) }
        activity.ask(activity.resources.getQuantityString(R.plurals.folder_delete_question, content, b.name, content), R.string.delete) { activity.attempt { bookmarks.delete(b) } }
    }

    private fun show(heading: Int, title: String, url: String?, folder: String?, old: Bookmark?, save: (String, String?, String?) -> Unit) {
        var parent = folder
        val name = activity.field(title, R.string.title, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES)
        val address = url?.let { activity.field(it, R.string.address, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI) }
        val dialog = activity.dialog(activity.getString(heading)) {
            setView(activity.column {
                setPadding(activity.dp(4), activity.dp(8), activity.dp(4), 0)
                for (field in listOfNotNull(name, address)) add(field).also { (it.layoutParams as LinearLayout.LayoutParams).run { marginStart = activity.dp(16); marginEnd = activity.dp(16) } }
                fun label() = bookmarks[parent]?.let { bookmarks.path(it).let { p -> if (p.isEmpty()) "" else "$p / " } + it.name } ?: activity.getString(R.string.top_level)
                row(activity.getString(R.string.folder), label(), activity.tinted(R.drawable.ic_folder, android.R.attr.textColorSecondary)) { row ->
                    chooseFolder(parent, old) { parent = it; row.summary.text = label() }
                }
            })
            setNegativeButton(android.R.string.cancel, null)
            setPositiveButton(R.string.save, null)
            if (old != null) setNeutralButton(R.string.delete) { _, _ -> delete(old) }
        }
        // The dialog stays open if something is wrong.
        dialog.getButton(android.app.AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val text = address?.text?.toString()?.trim()
            val target = if (text == null || text == url) text else Address.of(text, "")
            if (text != null && target.isNullOrEmpty()) return@setOnClickListener activity.message(activity.getString(R.string.no_address))
            activity.attempt {
                save(name.text.toString(), target, parent)
                dialog.dismiss()
            }
        }
    }

    /** @param without a folder that is to be moved, and thus cannot be the target. */
    private fun chooseFolder(selected: String?, without: Bookmark?, action: (String?) -> Unit) {
        val hidden = if (without == null) emptySet() else (bookmarks.below(without) + without).map { it.id }.toSet()
        val folders = bookmarks.all.filter { it.isFolder && it.id !in hidden }
        val names = listOf(activity.getString(R.string.top_level)) + folders.map { "\u2003".repeat(it.depth + 1) + it.name }
        activity.dialog(activity.getString(R.string.folder)) {
            setSingleChoiceItems(names.toTypedArray(), folders.indexOfFirst { it.id == selected } + 1) { dialog, i ->
                dialog.dismiss()
                action(folders.getOrNull(i - 1)?.id)
            }
            setNegativeButton(android.R.string.cancel, null)
            // Inside of the one selected so far.
            setNeutralButton(R.string.folder_new) { _, _ -> addFolder(selected, action) }
        }
    }
}

/** Shows one folder after the other, in which entries can be dragged, also into other folders. */
class BookmarksScreen(activity: MainActivity, private var folder: String? = null) : ListScreen(activity, activity.getString(R.string.bookmarks)) {
    private val bookmarks = activity.app.bookmarks
    private val editor = BookmarkEditor(activity)
    private var filter = ""
    /** The folders to go back to. */
    private val trail = ArrayDeque<String?>()

    override fun signature() = Triple(bookmarks.all, folder, filter)

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_find, R.string.search) { context.askText(text(R.string.search), filter) { filter = it.trim(); update() } }
        button(R.drawable.ic_folder_add, R.string.folder_new) { editor.addFolder(folder) }
        button(R.drawable.ic_menu, R.string.menu) { menu(it) }
    }

    private fun enter(id: String?) {
        trail += folder
        folder = id
        filter = ""
        update()
    }

    override fun back(): Boolean {
        if (filter.isNotEmpty()) filter = "" else folder = if (trail.isEmpty()) return false else trail.removeLast()
        update()
        return true
    }

    override fun LinearLayout.fill() {
        // Another device may have deleted it.
        if (folder != null && bookmarks[folder]?.isFolder != true) folder = null
        val here = bookmarks[folder]
        setTitle(if (filter.isNotEmpty()) "“$filter”" else here?.name ?: text(R.string.bookmarks))
        setOnDragListener(null)
        if (filter.isNotEmpty()) {
            val found = bookmarks.all.filter { b -> filter.split(' ').all { b.title.contains(it, true) || b.url?.contains(it, true) == true } }
            if (found.isEmpty()) empty(R.string.nothing_found)
            for (b in found) entry(b, listOf(bookmarks.path(b), b.url.orEmpty()).filter { it.isNotEmpty() }.joinToString(" · "), false)
            return
        }
        val entries = bookmarks.inside(folder)
        // Not only a way up, but also a place to drop something.
        val above = if (here == null) null else row(bookmarks[here.parent]?.name ?: text(R.string.bookmarks), text(R.string.folder_above), context.tinted(R.drawable.ic_collapse, android.R.attr.textColorSecondary)) {
            enter(here.parent)
        }.single()
        if (entries.isEmpty()) empty(if (here == null) R.string.no_bookmarks else R.string.folder_empty)
        val rows = entries.map { b -> entry(b, if (b.isFolder) resources.getQuantityString(R.plurals.entries, bookmarks.inside(b.id).size, bookmarks.inside(b.id).size) else b.url, true) }
        fun folderOf(row: View) = entries.getOrNull(rows.indexOf(row))
        dropPlaces(Bookmark::class.java, listOfNotNull(above) + rows, takes = { row, b -> row === above || folderOf(row).let { it != null && it.isFolder && it.id != b.id } }) { b, index, into ->
            activity.attempt {
                when {
                    into != null -> bookmarks.move(b, if (into === above) here!!.parent else folderOf(into)!!.id)
                    else -> {
                        val at = (index - (if (above != null) 1 else 0)).coerceAtLeast(0)
                        // Where it is already.
                        if (entries.getOrNull(at)?.id != b.id && entries.getOrNull(at - 1)?.id != b.id) bookmarks.move(b, folder, entries.getOrNull(at))
                    }
                }
            }
            update()
        }
    }

    private fun LinearLayout.entry(b: Bookmark, summary: String?, canMove: Boolean): Row {
        val handle = if (canMove) context.iconButton(R.drawable.ic_drag, R.string.move) { moveMenu(it, b) } else null
        val end = context.line {
            if (handle != null) add(handle, context.dp(40))
            add(context.iconButton(R.drawable.ic_menu, R.string.menu) { entryMenu(it, b) }, WRAP_CONTENT)
        }
        val row = row(b.name, summary, context.tinted(if (b.isFolder) R.drawable.ic_folder else R.drawable.ic_bookmark, android.R.attr.textColorSecondary), end) {
            if (b.isFolder) return@row enter(b.id)
            close()
            this@BookmarksScreen.activity.load(b.url!!)
        }.single()
        row.setOnLongClickListener { entryMenu(it, b); true }
        handle?.dragHandle(row, b)
        return row
    }

    private fun popup(anchor: View, vararg options: Pair<Int, (() -> Unit)?>) = PopupMenu(activity, anchor, android.view.Gravity.END).run {
        for ((label, action) in options) menu.add(label).apply {
            isEnabled = action != null
            setOnMenuItemClickListener { action?.invoke(); true }
        }
        show()
    }

    private fun menu(anchor: View) = popup(
        anchor,
        R.string.bookmark_add to { editor.add("", "", folder) },
        R.string.sort to if (bookmarks.inside(folder).size < 2) null else ({ activity.ask(text(R.string.sort_question), R.string.sort) { activity.attempt { bookmarks.sort(folder) } } }),
        R.string.bookmarks_import to ::import,
        R.string.bookmarks_export to if (bookmarks.all.isEmpty()) null else ::export,
    )

    private fun entryMenu(anchor: View, b: Bookmark) {
        val edit = R.string.edit to { editor.edit(b) }
        val delete = R.string.delete to { editor.delete(b) }
        val url = b.url ?: return popup(anchor, edit, delete)
        popup(
            anchor,
            R.string.open_new_tab to { close(); browser.open(url); Unit },
            R.string.open_private to { close(); browser.open(url, true); Unit },
            edit,
            R.string.copy_address to { activity.copy(url) },
            R.string.share to { activity.share(url) },
            delete,
        )
    }

    /** For those who cannot drag. */
    private fun moveMenu(anchor: View, b: Bookmark) {
        val all = bookmarks.inside(b.parent)
        val at = all.indexOfFirst { it.id == b.id }
        fun to(before: Bookmark?) = { activity.attempt { bookmarks.move(b, b.parent, before) } }
        val up = at > 0
        val down = at < all.lastIndex
        popup(
            anchor,
            R.string.move_up to if (up) to(all[at - 1]) else null,
            R.string.move_down to if (down) to(all.getOrNull(at + 2)) else null,
            R.string.move_start to if (up) to(all.first()) else null,
            R.string.move_end to if (down) to(null) else null,
        )
    }

    private fun import() = activity.start(openDocument()) { result, data ->
        val uri = data?.data
        if (result != RESULT_OK || uri == null) return@start
        activity.app.background({
            core.importBookmarks(String(activity.contentResolver.openInputStream(uri)!!.use { it.readNBytes(64 shl 20) }))
        }) { imported ->
            bookmarks.refresh()
            activity.message(imported.fold({ text(R.string.bookmarks_imported, it.getInt("added"), it.getInt("skipped")) }, { it.message ?: "$it" }))
            update()
        }
    }

    private fun export() = activity.start(createDocument("bookmarks.html", "text/html")) { result, data ->
        val uri = data?.data
        if (result != RESULT_OK || uri == null) return@start
        activity.app.background({ activity.contentResolver.openOutputStream(uri, "wt")!!.use { it.write(core.exportBookmarks().toByteArray()) } }) {
            activity.message(it.exceptionOrNull()?.message ?: text(R.string.saved))
        }
    }
}
