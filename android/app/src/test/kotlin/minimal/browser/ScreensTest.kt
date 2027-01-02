package minimal.browser

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import minimal.browser.core.Http
import minimal.browser.ui.BookmarksScreen
import minimal.browser.ui.BookmarkEditor
import minimal.browser.ui.DiagnosticsScreen
import minimal.browser.ui.LayoutScreen
import minimal.browser.ui.LayoutTextScreen
import minimal.browser.ui.ListsScreen
import minimal.browser.ui.MainActivity
import minimal.browser.ui.RulesScreen
import minimal.browser.ui.SettingsScreen
import minimal.browser.ui.SiteScreen
import minimal.browser.ui.SitesScreen
import minimal.browser.ui.StorageScreen
import minimal.browser.ui.SyncAccountScreen
import minimal.browser.ui.SyncScreen
import minimal.browser.ui.TabsScreen
import org.json.JSONObject
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog
import java.io.File

/** Without network. */
class TestApp : App() {
    override fun http() = Http { JSONObject().put("error", "offline").toString().toByteArray() }
}

/**
 * Opens all screens and writes pictures of them to android/app/build/screens. There is no WebView here, so
 * no pages.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = TestApp::class, sdk = [35], qualifiers = "w411dp-h891dp-xhdpi")
class ScreensTest {
    private val activity = Robolectric.buildActivity(MainActivity::class.java).setup().get()
    private val app get() = activity.app
    private val core get() = activity.core

    private fun idle() = shadowOf(Looper.getMainLooper()).idle()

    private fun picture(name: String, view: View = activity.window.decorView) {
        idle()
        val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.GRAY)
        view.draw(Canvas(bitmap))
        val file = File(System.getProperty("screens")!!, "$name.png")
        file.parentFile!!.mkdirs()
        file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    private fun dialog(name: String) {
        idle()
        picture(name, ShadowDialog.getLatestDialog().window!!.decorView)
        ShadowDialog.getLatestDialog().dismiss()
    }

    private fun screens(suffix: String) {
        core.apply(
            listOf(
                minimal.browser.core.Change("switch", "no-scripting: news.example", "true"),
                minimal.browser.core.Change("switch", "cookies: mail.example", "allow"),
                minimal.browser.core.Change("rule", "news.example cdn.example *", "allow"),
                minimal.browser.core.Change("rule", "* * 3p-frame", "block"),
            )
        )
        app.bookmarks.run {
            add("Example News", "https://news.example/")
            val folder = add("Folder", null)
            add("In a folder", "https://folder.example/", add("Another folder", null, folder))
            add("", "https://folder.example/2", folder)
            add("A long title that does not fit into a single line of a phone, for sure", "https://mail.example/inbox?folder=1")
        }
        picture("start$suffix")
        activity.editAddress()
        picture("address$suffix")
        activity.endAddress()
        activity.showMenu()
        dialog("menu$suffix")
        BookmarkEditor(activity).edit(app.bookmarks.all[3])
        dialog("bookmark$suffix")
        val site = "https://www.news.example/article"
        for ((name, screen) in listOf(
            "settings" to { SettingsScreen(activity) }, "defaults" to { SiteScreen(activity, "") }, "site" to { SiteScreen(activity, site) },
            "sites" to { SitesScreen(activity) }, "rules" to { RulesScreen(activity) }, "lists" to { ListsScreen(activity) },
            "toolbars" to { LayoutScreen(activity) }, "toolbars-text" to { LayoutTextScreen(activity) }, "storage" to { StorageScreen(activity) },
            "bookmarks" to { BookmarksScreen(activity) }, "folder" to { BookmarksScreen(activity, app.bookmarks.all[1].id) }, "sync" to { SyncScreen(activity) }, "sync-account" to { SyncAccountScreen(activity) {} }, "about" to { DiagnosticsScreen(activity) }, "tabs" to { TabsScreen(activity) },
        )) {
            val it = screen()
            activity.open(it)
            picture("$name$suffix")
            activity.close(it)
        }
        KeyStoreForTests.install()
        app.sync.setUp(minimal.browser.core.Account("https://cloud.example/files/browser/", "user", "secret"), "correct horse")
        activity.open(SyncScreen(activity))
        picture("sync-on$suffix")
    }

    @Test fun phone() = screens("")

    @Test @Config(qualifiers = "w411dp-h891dp-night-xhdpi") fun dark() = screens("-dark")

    @Test @Config(qualifiers = "sw800dp-w1280dp-h800dp-mdpi") fun tablet() = screens("-tablet")

    private fun texts(view: View): List<String> = when (view) {
        is TextView -> listOf(view.text.toString())
        is ViewGroup -> (0 until view.childCount).flatMap { texts(view.getChildAt(it)) }
        else -> emptyList()
    }
}
