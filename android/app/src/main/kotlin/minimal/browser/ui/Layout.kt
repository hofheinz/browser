package minimal.browser.ui

/** Something in a bar. */
data class Item(
    /** Name of an element, see [Elements]. */
    val name: String,
    /** Share of the space that is left. 0 for elements of fixed width. */
    val weight: Float = 0f,
    /** Smallest width of a flexible element, width of a fixed one; in dp. `null` for its natural width. */
    val width: Int? = null,
    /** Those with the lowest value move to the menu first if there is not enough space. */
    val priority: Int = 0,
    /** Elements whose action a gesture triggers, by its name: `tap`, `long`, `up`, `down`, `left`, `right`. */
    val gestures: Map<String, String> = emptyMap(),
) {
    override fun toString() = buildString {
        append(name)
        if (weight > 0) append('*').append(if (weight % 1 == 0f) weight.toInt() else weight)
        val arguments = buildList {
            if (width != null) add("${if (weight > 0) "min" else "width"}=$width")
            if (priority != 0) add("prio=$priority")
            gestures.forEach { (gesture, action) -> add("$gesture=$action") }
        }
        if (arguments.isNotEmpty()) append(arguments.joinToString(",", "(", ")"))
    }
}

enum class Edge { TOP, BOTTOM, MENU }

/** A toolbar, or the menu. */
data class Bar(
    val edge: Edge,
    val items: List<Item>,
    /** In dp. */
    val height: Int = DEFAULT_HEIGHT,
    /** Whether it disappears while the page is scrolled down. */
    val hides: Boolean = false,
) {
    override fun toString() = buildString {
        append(edge.name.lowercase())
        val arguments = buildList {
            if (height != DEFAULT_HEIGHT) add("height=$height")
            if (hides) add("hide=scroll")
        }
        if (arguments.isNotEmpty()) append(arguments.joinToString(",", "(", ")"))
        append(':')
        items.forEach { append(' ').append(it) }
    }

    companion object {
        const val DEFAULT_HEIGHT = 48
        val HEIGHTS = 24..96
    }
}

class LayoutException(val line: Int, message: String) : Exception(message)

/**
 * The arrangement of all bars. As text, each bar is a line:
 *
 * ```
 * top(hide=scroll,height=40): js cookies spacer*1 dark
 * bottom: back url*1(min=120,left=tab-next,right=tab-prev) tabs menu(long=settings)
 * menu: forward reload share
 * ```
 *
 * Bars at the same edge are listed from top to bottom. `#` starts a comment.
 */
data class Layout(val bars: List<Bar>) {
    override fun toString() = bars.joinToString("\n")

    val menu get() = bars.filter { it.edge == Edge.MENU }.flatMap { it.items }

    companion object {
        private val GESTURES = setOf("tap", "long", "up", "down", "left", "right")
        private val HEAD = Regex("""(top|bottom|menu)(?:\(([^()]*)\))?""")
        private val ITEM = Regex("""([a-z0-9-]+)(?:\*(\d{1,3}(?:\.\d{1,2})?))?(?:\(([^()]*)\))?""")

        /** @param known names of elements. */
        fun parse(text: String, known: Set<String>): Layout {
            val bars = ArrayList<Bar>()
            text.lines().forEachIndexed { i, raw ->
                val line = raw.substringBefore('#').trim()
                if (line.isEmpty()) return@forEachIndexed
                fun fail(message: String): Nothing = throw LayoutException(i + 1, message)
                val head = HEAD.matchEntire(line.substringBefore(':').trim()) ?: fail("a line starts with \"top:\", \"bottom:\" or \"menu:\"")
                if (':' !in line) fail("the colon is missing")
                var height = Bar.DEFAULT_HEIGHT
                var hides = false
                for ((key, value) in arguments(head.groupValues[2], ::fail)) when (key) {
                    "height" -> height = value.toIntOrNull()?.takeIf { it in Bar.HEIGHTS } ?: fail("height is a number from ${Bar.HEIGHTS.first} to ${Bar.HEIGHTS.last}")
                    "hide" -> hides = when (value) { "scroll" -> true; "never" -> false; else -> fail("hide is \"scroll\" or \"never\"") }
                    else -> fail("unknown property \"$key\"")
                }
                bars += Bar(Edge.valueOf(head.groupValues[1].uppercase()), items(line.substringAfter(':')).map { item(it, known, ::fail) }, height, hides)
            }
            return Layout(bars)
        }

        /** Splits at spaces, but not inside of parentheses. */
        private fun items(text: String): List<String> {
            var depth = 0
            val result = arrayListOf(StringBuilder())
            for (c in text) {
                if (c == '(') depth++
                if (c == ')') depth--
                if (c.isWhitespace()) {
                    if (depth == 0) result += StringBuilder()
                } else {
                    result.last().append(c)
                }
            }
            return result.map { it.toString() }.filter { it.isNotEmpty() }
        }

        private fun item(text: String, known: Set<String>, fail: (String) -> Nothing): Item {
            val (name, weight, rest) = (ITEM.matchEntire(text) ?: fail("cannot understand \"$text\"")).destructured
            if (name !in known) fail("there is no element \"$name\"")
            var item = Item(name, weight.ifEmpty { "0" }.toFloat())
            for ((key, value) in arguments(rest, fail)) {
                fun number(range: IntRange) = value.toIntOrNull()?.takeIf { it in range } ?: fail("$key is a number from ${range.first} to ${range.last}")
                item = when (key) {
                    "min", "width" -> item.copy(width = number(0..2000))
                    "prio" -> item.copy(priority = number(-99..99))
                    in GESTURES -> {
                        if (value !in known) fail("there is no element \"$value\"")
                        item.copy(gestures = item.gestures + (key to value))
                    }
                    else -> fail("unknown property \"$key\"")
                }
            }
            return item
        }

        private fun arguments(text: String, fail: (String) -> Nothing): List<Pair<String, String>> =
            text.split(',').map { it.trim() }.filter { it.isNotEmpty() }.map {
                if ('=' !in it) fail("\"$it\" has no value")
                it.substringBefore('=').trim() to it.substringAfter('=').trim()
            }
    }
}

/**
 * Widths of the items of a bar. Items for which there is no space get `null`: first those with the
 * lowest priority, among these the last one.
 *
 * @param natural width of each item that has no width of its own, in the same unit as `scale(dp)`.
 */
fun distribute(items: List<Item>, available: Int, natural: (Item) -> Int, scale: (Int) -> Int): List<Int?> {
    val least = items.map { item -> item.width?.let(scale) ?: if (item.weight > 0) 0 else natural(item) }
    val shown = items.indices.toMutableList()
    while (shown.sumOf { least[it] } > available) {
        val candidates = shown.filter { least[it] > 0 }
        shown -= candidates.minWith(compareBy({ items[it].priority }, { -it }))
    }
    // Flexible items share what the fixed ones leave, but none gets less than its minimum. Those
    // that would are treated like fixed ones.
    val flexible = shown.filter { items[it].weight > 0 }.toMutableList()
    val widths = arrayOfNulls<Int>(items.size)
    while (true) {
        val space = available - shown.filter { it !in flexible }.sumOf { least[it] }
        val total = flexible.sumOf { items[it].weight.toDouble() }
        val small = flexible.filter { space * items[it].weight / total < least[it] }
        if (small.isNotEmpty()) {
            flexible -= small.toSet()
            continue
        }
        for (i in shown) widths[i] = least[i]
        var position = 0.0
        for (i in flexible) {
            // Rounding positions instead of widths, so that nothing is left over.
            val end = position + space * items[i].weight / total
            widths[i] = Math.round(end).toInt() - Math.round(position).toInt()
            position = end
        }
        return widths.toList()
    }
}
