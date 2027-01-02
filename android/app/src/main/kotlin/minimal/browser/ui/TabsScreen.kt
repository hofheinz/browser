package minimal.browser.ui

import android.widget.LinearLayout
import minimal.browser.R
import minimal.browser.web.Tab

class TabsScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.tabs)) {
    override fun signature() = browser.tabs.map { Triple(it, it.url, it.title) } to browser.current

    override fun LinearLayout.buttons() {
        button(R.drawable.ic_reopen, R.string.tab_reopen) { browser.reopen() }
        button(R.drawable.ic_private, R.string.tab_private) { close(); this@TabsScreen.activity.openTab(true) }
        button(R.drawable.ic_add, R.string.tab_new) { close(); this@TabsScreen.activity.openTab(false) }
    }

    override fun LinearLayout.fill() {
        if (browser.tabs.isEmpty()) empty(R.string.no_tabs)
        val rows = browser.tabs.map { tab ->
            val handle = context.iconButton(R.drawable.ic_drag, R.string.move) { moveMenu(it, tab) }
            val buttons = context.line {
                add(handle, context.dp(40))
                add(context.iconButton(R.drawable.ic_close, R.string.tab_close) { browser.close(tab) }, context.dp(48))
            }
            val icon = tab.current?.icon?.let { android.graphics.drawable.BitmapDrawable(resources, it) }
                ?: context.tinted(if (tab.isPrivate) R.drawable.ic_private else R.drawable.ic_link, android.R.attr.textColorSecondary)
            val row = row(tab.title.ifEmpty { text(R.string.untitled) }, ShownAddress.of(tab.url).host, icon, buttons) {
                browser.select(tab)
                close()
            }
            row.single()
            if (tab === browser.current) {
                row.title.setTextColor(context.color(android.R.attr.colorAccent))
                row.isSelected = true
            }
            handle.dragHandle(row, tab)
            row
        }
        dropPlaces(Tab::class.java, rows) { tab, index, _ ->
            browser.move(tab, moved(browser.tabs.indexOf(tab), index))
            update()
        }
    }

    private fun moveMenu(anchor: android.view.View, tab: Tab) = android.widget.PopupMenu(activity, anchor).run {
        val at = browser.tabs.indexOf(tab)
        for ((label, to) in listOf(R.string.move_up to at - 1, R.string.move_down to at + 1, R.string.move_start to 0, R.string.move_end to browser.tabs.size - 1)) {
            menu.add(label).apply {
                isEnabled = to in browser.tabs.indices && to != at
                setOnMenuItemClickListener { browser.move(tab, to); update(); true }
            }
        }
        show()
    }
}
