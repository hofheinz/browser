package minimal.browser.ui

import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import minimal.browser.R

/** Something that covers the page, with a title and a way back. */
abstract class Screen(val activity: MainActivity, private val title: CharSequence) {
    protected val core get() = activity.core
    protected val browser get() = activity.browser
    private lateinit var titleView: TextView

    val view: LinearLayout by lazy {
        activity.column {
            setBackgroundColor(activity.color(android.R.attr.colorBackground))
            isClickable = true
            isFocusable = true
            isFocusableInTouchMode = true
            accessibilityPaneTitle = title
            add(activity.line {
                add(activity.iconButton(R.drawable.ic_back, R.string.back) { if (!back()) close() }, WRAP_CONTENT)
                titleView = add(activity.label(title, 20f).apply {
                    maxLines = 1
                    ellipsize = android.text.TextUtils.TruncateAt.END
                    setPadding(activity.dp(8), 0, activity.dp(8), 0)
                }, 0, weight = 1f)
                buttons()
            }, height = activity.dp(56))
            add(build(), height = 0, weight = 1f)
        }
    }

    protected fun setTitle(text: CharSequence) { titleView.text = text }

    /** Adds buttons to the title. */
    protected open fun LinearLayout.buttons() = Unit

    protected fun LinearLayout.button(icon: Int, label: Int, action: (View) -> Unit) = add(activity.iconButton(icon, label, action), WRAP_CONTENT)

    protected abstract fun build(): View

    /** Something has changed. Called often. */
    open fun refresh() = Unit

    /** Returns whether the screen has handled it. */
    open fun back() = false

    open fun closed() = Unit

    fun close() = activity.close(this)

    protected fun text(id: Int, vararg arguments: Any): String = activity.getString(id, *arguments)
}

/** A list that is built anew if anything has changed. */
abstract class ListScreen(activity: MainActivity, title: CharSequence) : Screen(activity, title) {
    private val list = activity.column { setPadding(0, 0, 0, activity.dp(24)) }
    private var signature: Any? = null

    override fun build(): View {
        update()
        // So that something can also be dropped below the last entry.
        return ScrollView(activity).apply { isFillViewport = true; addView(list) }
    }

    /** What the list depends on; it is only built again if this is different. */
    protected abstract fun signature(): Any?

    protected abstract fun LinearLayout.fill()

    override fun refresh() {
        if (signature() != signature) update()
    }

    fun update() {
        signature = signature()
        list.removeAllViews()
        list.fill()
    }

    protected fun LinearLayout.empty(text: Int) = add(activity.label(activity.getString(text), 15f, android.R.attr.textColorSecondary).apply {
        gravity = Gravity.CENTER
        setPadding(activity.dp(24), activity.dp(48), activity.dp(24), activity.dp(24))
    })
}
