package minimal.browser.ui

import android.net.Uri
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
        for (tab in browser.tabs) {
            val buttons = context.line {
                add(context.iconButton(R.drawable.ic_drag, R.string.move) { moveMenu(it, tab) }, context.dp(40))
                add(context.iconButton(R.drawable.ic_close, R.string.tab_close) { browser.close(tab) }, context.dp(48))
            }
            val icon = tab.current?.icon?.let { android.graphics.drawable.BitmapDrawable(resources, it) }
                ?: context.tinted(if (tab.isPrivate) R.drawable.ic_private else R.drawable.ic_link, android.R.attr.textColorSecondary)
            val row = row(tab.title.ifEmpty { text(R.string.untitled) }, Uri.parse(tab.url).host ?: tab.url, icon, buttons) {
                browser.select(tab)
                close()
            }
            row.title.maxLines = 1
            row.summary.maxLines = 1
            if (tab === browser.current) {
                row.title.setTextColor(context.color(android.R.attr.colorAccent))
                row.isSelected = true
            }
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
