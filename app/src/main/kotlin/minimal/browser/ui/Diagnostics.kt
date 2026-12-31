package minimal.browser.ui

import android.content.Context
import android.os.Build
import android.webkit.WebView
import android.widget.LinearLayout
import androidx.webkit.WebViewFeature
import minimal.browser.R
import minimal.browser.SelfTest
import minimal.browser.web.supports
import java.text.DateFormat
import java.util.Date
import java.util.concurrent.TimeUnit

/**
 * The security of the browser is mostly that of WebView. This looks for signs that it is not
 * updated: this app may be the only one that tells.
 */
class WebViewCheck(private val context: Context) {
    /** Titles and explanations. */
    fun warnings(): List<Pair<String, String>> = buildList {
        if (!DiagnosticsScreen.isComplete) add(context.getString(R.string.webview_old) to context.getString(R.string.webview_old_note))
        val info = WebView.getCurrentWebViewPackage() ?: return@buildList
        val name = info.versionName.orEmpty()
        val date = info.lastUpdateTime
        // Chromium has a new version every few weeks. If WebView came with the system, the time is
        // meaningless, but then it is as old as the system.
        val built = if (date < SENSIBLE) Build.TIME else date
        if (System.currentTimeMillis() - built > TimeUnit.DAYS.toMillis(MAX_AGE_DAYS)) {
            add(context.getString(R.string.webview_outdated) to context.getString(R.string.webview_outdated_note, name, DateFormat.getDateInstance().format(Date(built))))
        }
        val failed = context.getSharedPreferences("webview", Context.MODE_PRIVATE).getString("failed", null).orEmpty()
        // Known to fail with old versions, for which there is another warning.
        if (failed.isNotEmpty() && DiagnosticsScreen.isComplete) add(context.getString(R.string.test_failed) to context.getString(R.string.test_failed_note, failed.replace("\n", ", ")))
        val seen = context.getSharedPreferences("webview", Context.MODE_PRIVATE)
        val best = seen.getString("version", null).orEmpty()
        if (compare(name, best) < 0) add(context.getString(R.string.webview_older) to context.getString(R.string.webview_older_note, name, best))
        else if (name != best) seen.edit().putString("version", name).apply()
    }

    companion object {
        private const val MAX_AGE_DAYS = 100L
        private const val SENSIBLE = 1_600_000_000_000L

        /** Of versions like 149.0.7827.5. */
        fun compare(a: String, b: String): Int {
            fun parts(version: String) = version.split('.').map { it.takeWhile(Char::isDigit).toIntOrNull() ?: 0 }
            val (x, y) = parts(a) to parts(b)
            for (i in 0 until maxOf(x.size, y.size)) (x.getOrElse(i) { 0 }).compareTo(y.getOrElse(i) { 0 }).let { if (it != 0) return it }
            return 0
        }
    }
}

/** What the installed WebView can and cannot do. */
class DiagnosticsScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.diagnostics)) {
    private var running = false
    private var results: List<SelfTest.Result>? = null

    override fun signature() = running to results

    private fun test() {
        if (running) return
        running = true
        update()
        SelfTest.run(activity.app) {
            running = false
            results = it
            update()
            if (it == null) activity.message(text(R.string.self_test_impossible))
        }
    }

    private fun mark(ok: Boolean) =
        activity.tinted(if (ok) R.drawable.ic_check else R.drawable.ic_warning, if (ok) android.R.attr.textColorPrimary else android.R.attr.colorError)

    override fun LinearLayout.fill() {
        val info = WebView.getCurrentWebViewPackage()
        val app = context.packageManager.getPackageInfo(context.packageName, 0)
        for ((title, text) in WebViewCheck(context).warnings()) row(title, text, context.tinted(R.drawable.ic_warning, android.R.attr.colorError))
        row(text(R.string.app_name), "${app.versionName} (${app.longVersionCode})")
        row("Android", "${Build.VERSION.RELEASE}, ${Build.VERSION.SECURITY_PATCH}")
        if (info != null) row("WebView", "${info.versionName}\n${info.packageName}, " + text(R.string.installed_on, DateFormat.getDateInstance().format(Date(info.lastUpdateTime))))
        heading(R.string.self_test)
        val results = results
        if (running) note(text(R.string.self_test_running))
        else row(text(R.string.self_test), text(R.string.self_test_note), context.tinted(R.drawable.ic_reload)) { test() }
        for (r in results.orEmpty()) row(text(r.label), text(if (r.passed) R.string.passed else R.string.failed), mark(r.passed))
        heading(R.string.webview_features)
        for ((feature, label) in REQUIRED) {
            val ok = supports(feature)
            row(text(label), text(if (ok) R.string.available else R.string.missing_feature), mark(ok))
        }
        heading(R.string.licenses)
        note(text(R.string.licenses_text))
        row(text(R.string.licenses_all)) { activity.open(LicensesScreen(activity)) }
    }

    companion object {
        /** What the browser needs from WebView to keep all promises. */
        val REQUIRED = listOf(
            WebViewFeature.DOCUMENT_START_SCRIPT to R.string.needs_scripts,
            WebViewFeature.MULTI_PROFILE to R.string.needs_profiles,
            WebViewFeature.DELETE_BROWSING_DATA to R.string.needs_deletion,
            WebViewFeature.GET_COOKIE_INFO to R.string.needs_cookies,
            WebViewFeature.SERVICE_WORKER_SHOULD_INTERCEPT_REQUEST to R.string.needs_workers,
            WebViewFeature.CUSTOM_REQUEST_HEADERS to R.string.needs_headers,
            WebViewFeature.ALGORITHMIC_DARKENING to R.string.needs_darkening,
        )
        val isComplete get() = REQUIRED.all { supports(it.first) }
    }
}

/** See tools/dev/licenses.py. */
class LicensesScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.licenses)) {
    override fun signature() = 0

    override fun LinearLayout.fill() {
        val sections = context.assets.open("licenses.txt").use { String(it.readBytes()) }.split("\n\n" + "=".repeat(40) + "\n\n")
        note(sections[0])
        for (section in sections.drop(1)) {
            val names = section.substringBefore("\n\n")
            row(names) {
                activity.dialog(names.lineSequence().first()) {
                    setMessage(section)
                    setPositiveButton(android.R.string.ok, null)
                }
            }
        }
    }
}
