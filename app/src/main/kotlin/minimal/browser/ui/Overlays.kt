package minimal.browser.ui

import android.annotation.SuppressLint
import android.app.Dialog
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.net.Uri
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.Window
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.WebView
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import minimal.browser.R
import minimal.browser.web.Segment
import minimal.browser.web.Tab
import minimal.browser.web.isWeb

private fun EditText.onChange(action: (String) -> Unit) = addTextChangedListener(object : TextWatcher {
    override fun beforeTextChanged(s: CharSequence, start: Int, count: Int, after: Int) = Unit
    override fun onTextChanged(s: CharSequence, start: Int, before: Int, count: Int) = Unit
    override fun afterTextChanged(s: Editable) = action(s.toString())
})

/** The enter key of hardware keyboards, or the button of others. */
private fun EditText.onEnter(action: () -> Unit) = setOnEditorActionListener { _, _, event ->
    if (event == null || event.action == KeyEvent.ACTION_DOWN) action()
    true
}

private fun View.showKeyboard() {
    requestFocus()
    // The window may not be ready yet.
    post { context.getSystemService(InputMethodManager::class.java).showSoftInput(this, InputMethodManager.SHOW_IMPLICIT) }
}

/** Where the user enters an address, with matching tabs and bookmarks. Nothing is sent while typing. */
@SuppressLint("ViewConstructor")
class AddressEditor(private val activity: MainActivity, atTop: Boolean, text: String) : LinearLayout(activity) {
    private val field = activity.field(text, R.string.address_hint, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI).apply {
        imeOptions = imeOptions or EditorInfo.IME_ACTION_GO or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        setSelectAllOnFocus(true)
        background = null
        onEnter { go(this.text.toString()) }
        onChange { suggest(it) }
    }
    private val found = activity.column()
    private val initial = text

    init {
        orientation = VERTICAL
        setBackgroundColor(context.color(android.R.attr.colorBackground))
        isClickable = true
        accessibilityPaneTitle = context.getString(R.string.address)
        val line = context.line {
            setPadding(context.dp(16), 0, 0, 0)
            add(field, 0, weight = 1f)
            add(context.iconButton(R.drawable.ic_close, R.string.clear) { field.setText("") }, WRAP_CONTENT)
            add(context.iconButton(R.drawable.ic_forward, R.string.open) { go(field.text.toString()) }, WRAP_CONTENT)
        }
        val list = ScrollView(context).apply { addView(found) }
        if (atTop) add(line, height = context.dp(56))
        add(list, height = 0, weight = 1f)
        // Close to the keyboard.
        if (!atTop) {
            found.gravity = Gravity.BOTTOM
            list.isFillViewport = true
            add(line, height = context.dp(56))
        }
    }

    fun start() {
        field.showKeyboard()
        suggest(initial)
    }

    private fun go(text: String) {
        val url = activity.resolve(text) ?: return
        activity.endAddress()
        activity.load(url)
    }

    private fun suggest(text: String) {
        found.removeAllViews()
        val query = if (text == initial) "" else text.trim()
        fun matches(vararg texts: String) = query.split(' ').all { word -> texts.any { it.contains(word, true) } }
        val current = activity.browser.current
        val rows = ArrayList<Row>()
        fun suggestion(icon: Int, title: String, url: String, action: () -> Unit) {
            rows += Row(context, context.tinted(icon, android.R.attr.textColorSecondary), title.ifEmpty { url }, url).onTap {
                activity.endAddress()
                action()
            }.apply {
                this.title.maxLines = 1
                summary.maxLines = 1
            }
        }
        if (query.isEmpty() && initial.isWeb) suggestion(R.drawable.ic_link, context.getString(R.string.copy_address), initial) { activity.copy(initial) }
        if (query.isNotEmpty()) for (tab in activity.browser.tabs) {
            // Private tabs only show up among themselves.
            if (tab === current || tab.isPrivate != (current?.isPrivate == true) || !matches(tab.title, tab.url)) continue
            suggestion(R.drawable.ic_tab_next, tab.title, tab.url) {
                activity.browser.select(tab)
                // A new tab that was only opened to enter this.
                if (current != null && current.url.isEmpty()) activity.browser.close(current)
            }
        }
        for (b in Bookmarks(activity.core).all()) if (matches(b.title, b.url, b.folder)) suggestion(R.drawable.ic_bookmark, b.title, b.url) { activity.load(b.url) }
        rows.take(20).forEach { found.add(it) }
    }
}

/** Searches in the page. */
@SuppressLint("ViewConstructor")
class FindBar(private val activity: MainActivity, private val page: WebView) : LinearLayout(activity) {
    private val count = context.label("", 14f, android.R.attr.textColorSecondary)
    private val field = context.field("", R.string.find, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS).apply {
        imeOptions = imeOptions or EditorInfo.IME_ACTION_SEARCH or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        background = null
        onEnter { page.findNext(true) }
        onChange { page.findAllAsync(it) }
    }

    init {
        gravity = Gravity.CENTER_VERTICAL
        setBackgroundColor(context.color(android.R.attr.colorBackground))
        setPadding(context.dp(16), 0, 0, 0)
        add(field, 0, weight = 1f)
        add(count, WRAP_CONTENT)
        add(context.iconButton(R.drawable.ic_top, R.string.find_previous) { page.findNext(false) }, WRAP_CONTENT)
        add(context.iconButton(R.drawable.ic_bottom, R.string.find_next) { page.findNext(true) }, WRAP_CONTENT)
        add(context.iconButton(R.drawable.ic_close, R.string.close) { activity.endFind() }, WRAP_CONTENT)
        page.setFindListener { index, total, done ->
            if (done) count.text = if (field.length() == 0) "" else if (total == 0) "0" else "${index + 1}/$total"
        }
    }

    fun start() = field.showKeyboard()

    fun end() {
        page.setFindListener(null)
        page.clearMatches()
    }
}

/** The menu: everything that is not in a bar, or for which there was no space. */
class MenuSheet(private val activity: MainActivity, private val items: List<Item>, private val state: State) {
    fun show() {
        val dialog = Dialog(activity)
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
        val width = activity.resources.configuration.screenWidthDp
        val sheet = minOf(width, 600)
        val columns = (sheet / 170).coerceAtLeast(1)
        val content = activity.column {
            setPadding(0, activity.dp(8), 0, activity.dp(8))
            setBackgroundColor(activity.color(android.R.attr.colorBackground))
            var line: LinearLayout? = null
            for (item in items) {
                if (item.name == Elements.SEPARATOR) {
                    add(View(activity).apply { setBackgroundColor(activity.color(android.R.attr.textColorSecondary)); alpha = .3f }, height = activity.dp(1))
                    line = null
                    continue
                }
                if (item.name == Elements.SPACER) continue
                val row = line?.takeIf { it.childCount < columns } ?: add(activity.line()).also { line = it }
                row.add(cell(item, dialog), 0, weight = 1f)
            }
            // The last line is filled up, so that cells are of the same width.
            for (i in 0 until childCount) (getChildAt(i) as? LinearLayout)?.let { while (it.childCount < columns) it.add(View(activity), 0, 0, 1f) }
        }
        dialog.setContentView(ScrollView(activity).apply { addView(content) })
        dialog.window!!.run {
            setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
            setLayout(if (width > 600) activity.dp(sheet) else MATCH_PARENT, WRAP_CONTENT)
            setGravity(Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
        }
        dialog.show()
    }

    private fun cell(item: Item, dialog: Dialog) = activity.line {
        val element = Elements[item.name]
        val icon = ElementView(activity, Item(item.name)).apply {
            isClickable = false
            isLongClickable = false
            isFocusable = false
            background = null
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            setOnTouchListener(null)
            update(state)
        }
        add(icon, activity.dp(48), activity.dp(48))
        add(activity.label(activity.getString(element.label), 14f).apply { maxLines = 2 }, 0, weight = 1f)
        contentDescription = icon.contentDescription
        isEnabled = icon.isEnabled
        alpha = if (icon.isEnabled) 1f else .5f
        setBackgroundResource(activity.resource(android.R.attr.selectableItemBackground))
        setOnClickListener {
            dialog.dismiss()
            element.tap(activity, this)
        }
        setOnLongClickListener {
            val action = element.long ?: return@setOnLongClickListener false
            dialog.dismiss()
            action(activity, this)
            true
        }
    }
}

/** What can be done with a link or an image. */
object LinkMenu {
    fun show(activity: MainActivity, segment: Segment, link: String?, title: String?, image: String?) {
        val tab = segment.tab
        val options = ArrayList<Pair<Int, () -> Unit>>()
        if (link != null && link.isWeb) {
            options += R.string.open_new_tab to { activity.browser.open(link, tab.isPrivate) }
            options += R.string.open_in_background to { activity.browser.open(link, tab.isPrivate, select = false) }
            if (!tab.isPrivate) options += R.string.open_private to { activity.browser.open(link, true) }
        }
        if (link != null) {
            options += R.string.copy_link to { activity.copy(link) }
            if (!title.isNullOrEmpty()) options += R.string.copy_text to { activity.copy(title) }
            options += R.string.share_link to { activity.share(link) }
            if (link.isWeb) options += R.string.download_link to { Downloads(activity).ask(Downloads.of(segment, link)) }
        }
        if (image != null) {
            if (image.isWeb) {
                options += R.string.open_image to { activity.browser.open(image, tab.isPrivate) }
                options += R.string.copy_image_address to { activity.copy(image) }
            }
            options += R.string.save_image to { Downloads(activity).ask(Downloads.of(segment, image)) }
        }
        if (options.isEmpty()) return
        activity.dialog((link ?: image)!!.take(200)) { setItems(options.map { activity.getString(it.first) }.toTypedArray()) { _, i -> options[i].second() } }
    }
}

object CredentialsDialog {
    /** Answers with user name and password, or `null`. */
    fun show(activity: MainActivity, tab: Tab, host: String, realm: String, answer: (Pair<String, String>?) -> Unit) {
        val user = activity.field("", R.string.user_name, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)
        val password = activity.field("", R.string.password, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
        var result: Pair<String, String>? = null
        activity.dialog(activity.getString(R.string.credentials_title, host)) {
            setView(activity.column {
                setPadding(activity.dp(20), activity.dp(8), activity.dp(20), 0)
                val page = Uri.parse(tab.url).host
                // Anyone can put an image of another server into a page.
                if (page != null && page != host) add(activity.label(activity.getString(R.string.credentials_other, page), 14f, android.R.attr.colorError))
                // The text comes from the server, so it is marked as a quotation.
                if (realm.isNotEmpty()) add(activity.label("“${realm.take(200)}”", 14f, android.R.attr.textColorSecondary))
                add(user)
                add(password)
            })
            setPositiveButton(android.R.string.ok) { _, _ -> result = user.text.toString() to password.text.toString() }
            setNegativeButton(android.R.string.cancel, null)
            setOnDismissListener { answer(result) }
        }
    }
}
