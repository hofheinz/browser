package minimal.browser.ui

import android.content.Context
import android.net.Uri
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import minimal.browser.R
import minimal.browser.web.Notice
import minimal.browser.web.Tab

/** What is shown if there is no page: bookmarks. */
fun startView(activity: MainActivity): View = ScrollView(activity).apply {
    isFillViewport = true
    setBackgroundColor(context.color(android.R.attr.colorBackground))
    addView(activity.column {
        val tab = activity.browser.current
        if (tab?.isPrivate == true) {
            add(centered(context, R.drawable.ic_private, context.getString(R.string.private_title), context.getString(R.string.private_note)))
        }
        for ((title, text) in WebViewCheck(activity).warnings()) row(title, text, context.tinted(R.drawable.ic_warning, android.R.attr.colorError)) {
            activity.open(DiagnosticsScreen(activity))
        }
        for (b in activity.app.bookmarks.inside(null).take(100)) {
            row(b.name, null, context.tinted(if (b.isFolder) R.drawable.ic_folder else R.drawable.ic_bookmark, android.R.attr.textColorSecondary)) {
                if (b.url != null) activity.load(b.url) else activity.open(BookmarksScreen(activity, b.id))
            }.single()
        }
    })
}

private fun centered(context: Context, icon: Int, title: String, text: String) = context.column {
    gravity = Gravity.CENTER_HORIZONTAL
    setPadding(context.dp(24), context.dp(48), context.dp(24), context.dp(24))
    add(android.widget.ImageView(context).apply { setImageDrawable(context.tinted(icon)) }, context.dp(48), context.dp(48))
    add(context.label(title, 20f).apply {
        gravity = Gravity.CENTER
        setPadding(0, context.dp(16), 0, context.dp(8))
        isAccessibilityHeading = true
    })
    add(context.label(text, 15f, android.R.attr.textColorSecondary).apply {
        gravity = Gravity.CENTER
        setTextIsSelectable(true)
    })
}

/** Shown in place of a page that could not be loaded, or should not be. */
fun noticeView(activity: MainActivity, tab: Tab, notice: Notice): View {
    val url = notice.url
    val host = Uri.parse(url).host ?: url
    val core = activity.core
    val buttons = ArrayList<Pair<Int, () -> Unit>>()
    val retry = R.string.retry to { tab.load(url) }
    val settings = R.string.site_settings to { activity.open(SiteScreen(activity, url)) }
    fun allowHttp(temporarily: Boolean): () -> Unit = {
        activity.attempt { Policy["http"].set(core, url, core.plan(url).host, "true", temporarily) }
        tab.load(url)
    }
    val (icon, title, text) = when (notice) {
        is Notice.Blocked -> {
            buttons += R.string.proceed to { tab.proceed(url) }
            Triple(R.drawable.ic_block, R.string.notice_blocked, activity.getString(R.string.notice_blocked_text, host, listOfNotNull(notice.reason?.text, notice.reason?.list).joinToString("\n")))
        }
        is Notice.Insecure -> {
            buttons += retry
            buttons += R.string.allow_http_once to allowHttp(true)
            buttons += R.string.allow_http_always to allowHttp(false)
            Triple(R.drawable.ic_insecure, R.string.notice_insecure, activity.getString(R.string.notice_insecure_text, host) + notice.error?.let { "\n\n$it" }.orEmpty())
        }
        is Notice.Failed -> {
            buttons += retry
            Triple(R.drawable.ic_warning, R.string.notice_failed, "$host\n\n${notice.error}")
        }
        is Notice.BadCertificate -> {
            buttons += retry
            Triple(R.drawable.ic_warning, R.string.notice_certificate, activity.getString(R.string.notice_certificate_text, host, notice.error))
        }
        is Notice.Crashed -> {
            buttons += R.string.reload to { tab.load(url) }
            Triple(R.drawable.ic_warning, R.string.notice_crashed, activity.getString(R.string.notice_crashed_text))
        }
        is Notice.FormLost -> {
            buttons += R.string.open_page to { tab.load(url) }
            buttons += settings
            Triple(R.drawable.ic_warning, R.string.notice_form, activity.getString(R.string.notice_form_text, host))
        }
        is Notice.Unsupported -> {
            buttons += settings
            Triple(R.drawable.ic_warning, R.string.notice_unsupported, activity.getString(R.string.notice_unsupported_text, notice.feature))
        }
    }
    return ScrollView(activity).apply {
        isFillViewport = true
        setBackgroundColor(context.color(android.R.attr.colorBackground))
        addView(centered(context, icon, context.getString(title), text).apply {
            for ((label, action) in buttons) addButton(label, action)
            if (tab.canGoBack) addButton(R.string.back) { tab.back() }
        })
    }
}

private fun LinearLayout.addButton(label: Int, action: () -> Unit) = add(Button(context).apply {
    setText(label)
    isAllCaps = false
    setOnClickListener { action() }
}, WRAP_CONTENT)
