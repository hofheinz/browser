package minimal.browser.ui

import android.graphics.Typeface
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import minimal.browser.R

/** Edits a text of many lines, and keeps it until it is valid. */
abstract class TextScreen(activity: MainActivity, title: Int, private val help: Int) : Screen(activity, activity.getString(title)) {
    private lateinit var field: EditText
    private lateinit var errors: TextView
    private lateinit var remark: TextView
    private var saved = ""

    protected abstract fun load(): String
    /** Returns errors as line number and message. */
    protected abstract fun save(text: String): List<Pair<Int, String>>

    /** Something the user should know about the text as it is stored. */
    protected open fun remark(text: String): String? = null

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_check, R.string.save) { store() }
    }

    override fun build(): View = activity.column {
        note(text(help))
        remark = note("")
        errors = add(activity.label("", 14f, android.R.attr.colorError).apply {
            setPadding(activity.dp(16), 0, activity.dp(16), activity.dp(8))
            visibility = View.GONE
        })
        saved = load()
        showRemark()
        field = activity.field(saved, type = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS).apply {
            typeface = Typeface.MONOSPACE
            textSize = 13f
            gravity = Gravity.TOP or Gravity.START
            // Technical text is written from left to right in every language.
            textDirection = View.TEXT_DIRECTION_LTR
            setHorizontallyScrolling(true)
            setPadding(activity.dp(16), activity.dp(8), activity.dp(16), activity.dp(8))
            background = null
        }
        add(field, height = 0, weight = 1f)
    }

    private fun showRemark() {
        remark.text = remark(saved)
        remark.visibility = if (remark.text.isEmpty()) View.GONE else View.VISIBLE
    }

    private fun store(): Boolean {
        val text = field.text.toString()
        val problems = save(text)
        errors.visibility = if (problems.isEmpty()) View.GONE else View.VISIBLE
        if (problems.isEmpty()) {
            // As it is stored, for example sorted.
            saved = load()
            field.setText(saved)
            showRemark()
            activity.message(text(R.string.saved))
            return true
        }
        errors.text = problems.take(5).joinToString("\n") { text(R.string.line_error, it.first, it.second) }
        val start = text.lines().take(problems[0].first - 1).sumOf { it.length + 1 }
        field.requestFocus()
        field.setSelection(start.coerceAtMost(text.length), text.indexOf('\n', start.coerceAtMost(text.length)).let { if (it < 0) text.length else it })
        return false
    }

    override fun back(): Boolean {
        if (field.text.toString() == saved) return false
        activity.dialog(null) {
            setMessage(R.string.save_changes)
            setPositiveButton(R.string.save) { _, _ -> if (store()) close() }
            setNegativeButton(R.string.discard) { _, _ -> close() }
        }
        return true
    }
}

class RulesScreen(activity: MainActivity) : TextScreen(activity, R.string.rules, R.string.rules_help) {
    override fun load() = core.rulesText()
    override fun save(text: String) = core.setRulesText(text)
    override fun remark(text: String) = Policy.NOT_ENFORCED.filter { name -> text.lines().any { it.startsWith("$name:") } }
        .ifEmpty { null }?.let { text(R.string.rules_not_enforced, it.joinToString()) }
}

class UserFiltersScreen(activity: MainActivity) : TextScreen(activity, R.string.user_filters, R.string.user_filters_help) {
    override fun load() = core.userFilters()
    override fun save(text: String): List<Pair<Int, String>> {
        core.setUserFilters(text)
        return emptyList()
    }
}

class LayoutTextScreen(activity: MainActivity) : TextScreen(activity, R.string.toolbars_text, R.string.toolbars_help) {
    override fun load() = activity.layoutText()
    override fun save(text: String): List<Pair<Int, String>> = try {
        Layout.parse(text, Elements.names)
        core.set("${activity.layoutCollection}", "bars", text.trim().takeUnless { it == activity.defaultLayout })
        emptyList()
    } catch (e: LayoutException) {
        listOf(e.line to e.message!!)
    }
}

/** Arranges the bars by hand: tap on an element to change or move it. */
class LayoutScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.toolbars)) {
    private var bars = Layout.parse(runCatching { Layout.parse(activity.layoutText(), Elements.names); activity.layoutText() }.getOrDefault(activity.defaultLayout), Elements.names).bars

    override fun signature() = bars

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_inline, R.string.toolbars_text) { close(); this@LayoutScreen.activity.open(LayoutTextScreen(this@LayoutScreen.activity)) }
        button(R.drawable.ic_reopen, R.string.reset) {
            context.ask(text(R.string.toolbars_reset), R.string.reset) {
                bars = Layout.parse(this@LayoutScreen.activity.defaultLayout, Elements.names).bars
                store()
            }
        }
        button(R.drawable.ic_add, R.string.toolbar_add) { edges { edge -> bars = bars + Bar(edge, emptyList()); store() } }
    }

    private fun edges(action: (Edge) -> Unit) =
        activity.choose(text(R.string.toolbar_edge), listOf(R.string.edge_top, R.string.edge_bottom, R.string.menu).map { text(it) }, -1) { action(Edge.entries[it]) }

    private fun store() {
        val text = Layout(bars).toString()
        activity.attempt { core.set(activity.layoutCollection, "bars", text.takeUnless { it == activity.defaultLayout }) }
        update()
    }

    private class Place(val bar: Int, val item: Int)

    private fun move(from: Place, bar: Int, index: Int) {
        val item = bars[from.bar].items[from.item]
        val to = if (from.bar == bar) moved(from.item, index) else index
        val lists = bars.map { it.items.toMutableList() }
        lists[from.bar].removeAt(from.item)
        lists[bar].add(to, item)
        bars = bars.zip(lists) { b, items -> b.copy(items = items) }
        store()
    }

    private fun change(bar: Int, new: Bar) {
        bars = bars.toMutableList().apply { this[bar] = new }
        store()
    }

    private fun name(edge: Edge) = text(when (edge) { Edge.TOP -> R.string.edge_top; Edge.BOTTOM -> R.string.edge_bottom; Edge.MENU -> R.string.menu })

    override fun LinearLayout.fill() {
        note(text(R.string.toolbars_note))
        for ((i, bar) in bars.withIndex()) {
            val details = if (bar.edge == Edge.MENU) null else "${bar.height} dp" + if (bar.hides) " · " + text(R.string.hides_on_scroll) else ""
            row(name(bar.edge), details, context.tinted(R.drawable.ic_settings)) { barMenu(i) }
            add(HorizontalScrollView(context).apply {
                isHorizontalScrollBarEnabled = true
                // So that there is room to drop something behind the last one.
                isFillViewport = true
                addView(context.line {
                    val chips = bar.items.mapIndexed { j, item ->
                        add(chip(item) { itemMenu(i, j) }, WRAP_CONTENT).also { it.setOnLongClickListener { _ -> it.startDragging(Place(i, j)); true } }
                    }
                    dropPlaces(Place::class.java, chips) { from, index, _ -> move(from, i, index) }
                    add(context.iconButton(R.drawable.ic_add, R.string.element_add) { pick { name -> insert(i, bar.items.size, name) } }, WRAP_CONTENT)
                })
            })
        }
    }

    /** Of the defaults. */
    private val state by lazy { State(null, 0, 0, core.siteView(""), false, false, false, preview = true) }

    private fun chip(item: Item, action: () -> Unit) = activity.column {
        val element = Elements[item.name]
        gravity = Gravity.CENTER_HORIZONTAL
        minimumWidth = context.dp(56)
        setPadding(context.dp(4), context.dp(6), context.dp(4), context.dp(6))
        setBackgroundResource(context.resource(android.R.attr.selectableItemBackground))
        contentDescription = text(element.label)
        if (element.policy == null) add(context.picture(context.tinted(element.icon)), context.dp(24), context.dp(32))
        else add(ElementView(this@LayoutScreen.activity, Item(item.name)).apply { isPicture = true; update(state) }, context.dp(48), context.dp(32))
        add(context.label((if (item.weight > 0) "↔ " else "") + text(element.label), 10f, android.R.attr.textColorSecondary).apply {
            gravity = Gravity.CENTER
            maxLines = 2
            ellipsize = android.text.TextUtils.TruncateAt.END
        }, context.dp(64))
        setOnClickListener { action() }
    }

    private fun pick(action: (String) -> Unit) {
        val sorted = Elements.ALL.sortedBy { text(it.label).lowercase() }
        activity.dialog(text(R.string.element_add)) { setItems(sorted.map { text(it.label) }.toTypedArray()) { _, i -> action(sorted[i].name) } }
    }

    private fun insert(bar: Int, at: Int, name: String) {
        // These are of little use with a fixed width.
        val item = if (name in setOf(Elements.URL, Elements.TITLE)) Item(name, 1f, 110) else if (name == Elements.SPACER) Item(name, 1f) else Item(name)
        change(bar, bars[bar].copy(items = bars[bar].items.toMutableList().apply { add(at, item) }))
    }

    private fun barMenu(i: Int) {
        val bar = bars[i]
        val options = buildList<Pair<Int, () -> Unit>> {
            if (bar.edge != Edge.MENU) {
                add(R.string.toolbar_height to {
                    activity.askText(text(R.string.toolbar_height), "${bar.height}", InputType.TYPE_CLASS_NUMBER) { t ->
                        change(i, bar.copy(height = (t.toIntOrNull() ?: bar.height).coerceIn(Bar.HEIGHTS)))
                    }
                })
                add((if (bar.hides) R.string.always_visible else R.string.hide_on_scroll) to { change(i, bar.copy(hides = !bar.hides)) })
            }
            add(R.string.toolbar_edge to { edges { change(i, bar.copy(edge = it)) } })
            if (i > 0) add(R.string.move_up to { bars = bars.toMutableList().apply { add(i - 1, removeAt(i)) }; store() })
            if (i < bars.lastIndex) add(R.string.move_down to { bars = bars.toMutableList().apply { add(i + 1, removeAt(i)) }; store() })
            add(R.string.delete to { bars = bars.filterIndexed { j, _ -> j != i }; store() })
        }
        activity.dialog(name(bar.edge)) { setItems(options.map { text(it.first) }.toTypedArray()) { _, which -> options[which].second() } }
    }

    private fun itemMenu(i: Int, j: Int) {
        val bar = bars[i]
        val item = bar.items[j]
        fun set(new: Item) = change(i, bar.copy(items = bar.items.toMutableList().apply { this[j] = new }))
        fun move(to: Int) = change(i, bar.copy(items = bar.items.toMutableList().apply { add(to, removeAt(j)) }))
        fun number(title: Int, now: Int?, action: (Int?) -> Unit) =
            activity.askText(text(title), now?.toString() ?: "", InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED) { t -> action(t.trim().toIntOrNull()) }
        val options = buildList<Pair<Int, () -> Unit>> {
            if (j > 0) add(R.string.move_left to { move(j - 1) })
            if (j < bar.items.lastIndex) add(R.string.move_right to { move(j + 1) })
            for ((k, other) in bars.withIndex()) if (k != i && other.edge != bar.edge) {
                val label = when (other.edge) { Edge.TOP -> R.string.to_top; Edge.BOTTOM -> R.string.to_bottom; Edge.MENU -> R.string.to_menu }
                if (none { it.first == label }) add(label to {
                    bars = bars.mapIndexed { n, b ->
                        when (n) {
                            i -> b.copy(items = b.items.filterIndexed { m, _ -> m != j })
                            k -> b.copy(items = b.items + item)
                            else -> b
                        }
                    }
                    store()
                })
            }
            if (bar.edge != Edge.MENU) {
                if (item.weight > 0) {
                    add(R.string.width_fixed to { set(item.copy(weight = 0f, width = null)) })
                    add(R.string.width_share to { number(R.string.width_share, item.weight.toInt()) { set(item.copy(weight = (it ?: 1).coerceIn(1, 100).toFloat())) } })
                    add(R.string.width_min to { number(R.string.width_min, item.width) { set(item.copy(width = it?.coerceIn(0, 2000))) } })
                } else {
                    add(R.string.width_flexible to { set(item.copy(weight = 1f, width = null)) })
                    add(R.string.width_number to { number(R.string.width_number, item.width) { set(item.copy(width = it?.coerceIn(0, 2000))) } })
                }
                add(R.string.priority to { number(R.string.priority_help, item.priority) { set(item.copy(priority = (it ?: 0).coerceIn(-99, 99))) } })
                add(R.string.gestures to { gestures(item, ::set) })
            }
            add(R.string.delete to { change(i, bar.copy(items = bar.items.filterIndexed { m, _ -> m != j })) })
        }
        activity.dialog(text(Elements[item.name].label)) { setItems(options.map { text(it.first) }.toTypedArray()) { _, which -> options[which].second() } }
    }

    private fun gestures(item: Item, set: (Item) -> Unit) {
        val names = listOf("tap" to R.string.gesture_tap, "long" to R.string.gesture_long, "up" to R.string.gesture_up, "down" to R.string.gesture_down, "left" to R.string.gesture_left, "right" to R.string.gesture_right)
        val shown = names.map { (name, label) -> text(label) + (item.gestures[name]?.let { ": " + text(Elements[it].label) } ?: "") }
        activity.dialog(text(R.string.gestures)) {
            setItems(shown.toTypedArray()) { _, i ->
                val gesture = names[i].first
                if (gesture in item.gestures) set(item.copy(gestures = item.gestures - gesture)) else pick { set(item.copy(gestures = item.gestures + (gesture to it))) }
            }
        }
    }
}
