package minimal.browser

import android.app.Application
import android.app.UiModeManager
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Handler
import android.os.Looper
import java.util.concurrent.Executors
import minimal.browser.core.Core
import minimal.browser.core.Folder
import minimal.browser.core.Http
import minimal.browser.core.HttpClient
import minimal.browser.ui.Bookmarks
import minimal.browser.core.Secrets
import minimal.browser.web.Browser
import org.json.JSONObject

/** What exists once, independently of whether anything is shown. */
open class App : Application() {
    /** Tests have no network. */
    protected open fun http(): Http = HttpClient()

    val core: Core by lazy {
        val languages = Resources.getSystem().configuration.locales.let { l -> List(l.size()) { l[it].language } }
        Core(filesDir, languages.distinct(), Folder(contentResolver, http())).apply {
            setKind(if (Resources.getSystem().configuration.smallestScreenWidthDp >= 600) "android-tablet" else "android-phone")
            listeners += {
                bookmarks.refresh()
                applyTheme()
                changed()
                sync.changed()
            }
        }
    }
    val bookmarks by lazy { Bookmarks(core) }
    val secrets by lazy { Secrets(this) }
    val sync by lazy { Sync(this) }

    private val lazyBrowser = lazy {
        applyTheme()
        Browser(this, core, filesDir).apply { start() }
    }
    val browser by lazyBrowser

    /** Something that is visible has changed. Background jobs run without a browser. */
    fun changed() {
        if (lazyBrowser.isInitialized()) browser.changed()
    }

    /** To be called when the app is opened. */
    fun begin() {
        Background.schedule(this)
        if (core.isMissingLists()) updateLists(false)
        // Not while the first page is loading.
        main.postDelayed({ SelfTest.runIfDue(this) }, 10_000)
    }

    private val main = Handler(Looper.getMainLooper())
    private val pool = Executors.newCachedThreadPool()

    /** Runs something slow, then something with its result on the main thread. */
    fun <T> background(work: () -> T, then: (Result<T>) -> Unit = {}) {
        pool.execute {
            val result = runCatching(work)
            main.post { then(result) }
        }
    }

    /** Filter lists are being downloaded. Only for use on the main thread. */
    var updatingLists = false
        private set
    /** Messages by list ID. */
    var listErrors: Map<String, String> = emptyMap()
        private set

    fun updateLists(force: Boolean, then: () -> Unit = {}) {
        if (updatingLists) return then()
        updatingLists = true
        background({ core.updateLists(force) }) { result ->
            updatingLists = false
            val errors = result.getOrElse { JSONObject().put("errors", JSONObject().put("", "${it.message}")) }.getJSONObject("errors")
            listErrors = errors.keys().asSequence().associateWith { errors.getString(it) }
            changed()
            then()
        }
    }

    private var theme: Any? = null

    private fun applyTheme() {
        val wanted = core.setting("theme")
        if (wanted == theme) return
        theme = wanted
        getSystemService(UiModeManager::class.java).setApplicationNightMode(
            when (wanted) {
                "light" -> UiModeManager.MODE_NIGHT_NO
                "dark" -> UiModeManager.MODE_NIGHT_YES
                else -> UiModeManager.MODE_NIGHT_AUTO
            }
        )
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (lazyBrowser.isInitialized()) browser.configurationChanged(newConfig)
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= TRIM_MEMORY_BACKGROUND && lazyBrowser.isInitialized()) browser.freezeOthers()
    }
}
