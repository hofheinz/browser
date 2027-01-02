package minimal.browser

import android.accessibilityservice.AccessibilityServiceInfo
import android.app.Activity
import android.app.Instrumentation
import android.app.UiAutomation
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Rect
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK
import android.view.accessibility.AccessibilityNodeInfo.ACTION_LONG_CLICK
import android.view.accessibility.AccessibilityNodeInfo.ACTION_SET_TEXT
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import minimal.browser.ui.BookmarksScreen
import minimal.browser.ui.LayoutScreen
import minimal.browser.ui.MainActivity
import minimal.browser.ui.SettingsScreen
import minimal.browser.web.Notice
import org.json.JSONObject
import org.junit.After
import org.junit.Before
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Uses the app like a person: looks for texts on the screen and taps on them. */
@RunWith(AndroidJUnit4::class)
class UiTest {
    private val instrumentation: Instrumentation = InstrumentationRegistry.getInstrumentation()
    private val automation: UiAutomation = instrumentation.uiAutomation
    private val app = instrumentation.targetContext.applicationContext as App
    private val server = LocalServer()
    private val core get() = app.core
    private val browser get() = onMain { app.browser }

    private val pages = HashMap<String, LocalServer.Response>()

    init {
        server.handler = { r -> pages[r.file] ?: if (r.file == "/favicon.ico") null else LocalServer.Response(page(r.path)) }
    }

    private fun page(title: String, body: String = "") = """<!DOCTYPE html><html><head><title>$title</title>
        <meta name="viewport" content="width=device-width"><style>:root{color-scheme:light dark}body{font:16px sans-serif}</style></head>
        <body><h1>$title</h1><p id="js">no scripts</p><script>document.getElementById('js').textContent='scripts work'</script>$body</body></html>"""

    private fun put(path: String, body: String) { pages[path] = LocalServer.Response(page(path, body)) }

    @Before fun begin() {
        // To see what a screen reader sees, without what is covered.
        automation.serviceInfo = automation.serviceInfo.apply { flags = flags and AccessibilityServiceInfo.FLAG_INCLUDE_NOT_IMPORTANT_VIEWS.inv() }
        // Otherwise, Android explains how to leave the full screen, on top of everything.
        shell("settings put secure immersive_mode_confirmations confirmed")
    }

    @After fun end() {
        onMain {
            app.browser.run { tabs.toList().forEach { close(it) } }
            (app.browser.ui as? MainActivity)?.finish()
        }
        core.setRulesText("")
        for (collection in listOf("setting", "device", "bookmark", "toolbar/android-phone")) for (name in core.get(collection).keys) core.set(collection, name, null)
        Thread.sleep(700)
        server.close()
    }

    // Looking and tapping.

    private fun nodes(): Sequence<AccessibilityNodeInfo> {
        fun all(node: AccessibilityNodeInfo?): Sequence<AccessibilityNodeInfo> = sequence {
            if (node == null) return@sequence
            yield(node)
            for (i in 0 until node.childCount) yieldAll(all(node.getChild(i)))
        }
        // It can miss that a page has been loaded.
        if (Build.VERSION.SDK_INT >= 34) automation.clearCache()
        return all(automation.rootInActiveWindow)
    }

    /** Some versions of Android write buttons in capitals. */
    private fun AccessibilityNodeInfo.says(text: String) = isVisibleToUser &&
        (this.text?.toString().equals(text, true) || contentDescription?.toString().let { it == text || it?.startsWith("$text: ") == true || it?.startsWith("$text ") == true })

    private fun visible(): List<String> = nodes().filter { it.isVisibleToUser }.mapNotNull { (it.text ?: it.contentDescription)?.toString() }.filter { it.isNotBlank() }.toList()

    private fun <T : Any> wait(what: String, seconds: Int = 20, look: () -> T?): T {
        val end = System.nanoTime() + seconds * 1_000_000_000L
        while (true) {
            look()?.let { return it }
            if (System.nanoTime() > end) {
                screenshot("failure-" + what.filter { it.isLetterOrDigit() }.take(30))
                throw AssertionError("not found: $what; visible: ${visible()}; tabs: ${onMain { app.browser.tabs.map { it.url } }}; requests: ${server.requests}")
            }
            Thread.sleep(100)
        }
    }

    /** If there are several, the one that says nothing else. */
    private fun find(text: String): AccessibilityNodeInfo? {
        val all = nodes().filter { it.says(text) }.toList()
        fun exactly(ignoreCase: Boolean) = all.firstOrNull { (it.text ?: it.contentDescription).toString().equals(text, ignoreCase) }
        return exactly(false) ?: exactly(true) ?: all.firstOrNull()
    }

    private fun see(text: String) = wait(text) { find(text) }
    private fun gone(text: String) = wait("no $text") { true.takeIf { nodes().none { it.says(text) } } }

    private fun act(text: String, action: Int) = wait("$text to touch") {
        generateSequence(find(text)?.takeIf { it.isEnabled }) { it.parent }.firstOrNull { node -> node.actionList.any { it.id == action } }?.performAction(action)?.takeIf { it }
    }

    private fun tap(text: String) = act(text, ACTION_CLICK)
    private fun press(text: String) = act(text, ACTION_LONG_CLICK)

    /** Only what is on the screen can be found. */
    private fun scrollTo(text: String) = wait("$text below") {
        find(text) ?: run {
            nodes().firstOrNull { it.isScrollable }?.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD)
            Thread.sleep(500)
            null
        }
    }

    private fun shownPage() = onMain { app.browser.current?.takeIf { it.notice == null }?.current?.view?.takeIf { it.isShown } }

    /** Until something of it is drawn, a page does not notice touches. Without scripts, there is no way to know. */
    private fun isDrawn() = shownPage() == null || eval("performance.getEntriesByType('paint').length", 3) != "0"

    /** Where something is on the screen. The page is asked itself, as WebView does not always tell what it contains. */
    private fun inPage(text: String): Rect? {
        val view = shownPage() ?: return null
        val parts = eval(
            """(()=>{const e=[...document.querySelectorAll('a,button,input,p,select')].filter(e=>(e.selectedOptions?.[0]?.text||e.textContent||e.value||'').trim()==${JSONObject.quote(text)}).pop();
            if(!e)return'';const r=e.getBoundingClientRect(),v=visualViewport;
            return[(r.left+r.width/2-v.offsetLeft)/v.width,(r.top+r.height/2-v.offsetTop)/v.height].join()})()""", 3
        ).split(',').mapNotNull { it.toFloatOrNull() }
        if (parts.size != 2 || parts.any { it !in 0f..1f }) return null
        return onMain {
            val at = IntArray(2).also(view::getLocationOnScreen)
            val x = at[0] + (parts[0] * view.width).toInt()
            val y = at[1] + (parts[1] * view.height).toInt()
            Rect(x - 1, y - 1, x + 1, y + 1)
        }
    }

    /** With a finger, for things in pages. */
    private fun touch(text: String, milliseconds: Long = 60) {
        val at = wait(text) { if (isDrawn()) inPage(text) ?: find(text)?.place() else null }
        val start = SystemClock.uptimeMillis()
        fun send(action: Int) {
            val event = MotionEvent.obtain(start, SystemClock.uptimeMillis(), action, at.exactCenterX(), at.exactCenterY(), 0)
            event.source = InputDevice.SOURCE_TOUCHSCREEN
            assertTrue(automation.injectInputEvent(event, true))
        }
        send(MotionEvent.ACTION_DOWN)
        Thread.sleep(milliseconds)
        send(MotionEvent.ACTION_UP)
    }

    private fun AccessibilityNodeInfo.place() = Rect().also { getBoundsInScreen(it) }

    /** Drags like a finger that takes its time. */
    private fun drag(from: Rect, x: Float, y: Float, hold: Long = 0) {
        val start = SystemClock.uptimeMillis()
        fun send(action: Int, part: Float) {
            val event = MotionEvent.obtain(
                start, SystemClock.uptimeMillis(), action,
                from.exactCenterX() + (x - from.exactCenterX()) * part, from.exactCenterY() + (y - from.exactCenterY()) * part, 0,
            )
            event.source = InputDevice.SOURCE_TOUCHSCREEN
            assertTrue(automation.injectInputEvent(event, true))
        }
        send(MotionEvent.ACTION_DOWN, 0f)
        Thread.sleep(hold)
        for (i in 1..20) {
            send(MotionEvent.ACTION_MOVE, i / 20f)
            Thread.sleep(40)
        }
        Thread.sleep(300)
        send(MotionEvent.ACTION_UP, 1f)
    }

    /** What moves the line with this text. */
    private fun handle(text: String): Rect {
        val line = see(text).place()
        return nodes().filter { it.says("Move") }.map { it.place() }.minBy { kotlin.math.abs(it.centerY() - line.centerY()) }
    }

    private fun write(text: String) = wait("a field for text") {
        nodes().firstOrNull { it.isEditable }?.performAction(ACTION_SET_TEXT, Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) })?.takeIf { it }
    }

    private fun screenshot(name: String) {
        Thread.sleep(500)
        val full = automation.takeScreenshot() ?: return report("screenshot", "none: $name")
        val width = 400
        val small = Bitmap.createScaledBitmap(full.copy(Bitmap.Config.ARGB_8888, false), width, full.height * width / full.width, true)
        val directory = File(instrumentation.targetContext.getExternalFilesDir(null), "screenshots").apply { mkdirs() }
        File(directory, "$name.jpg").outputStream().use { small.compress(Bitmap.CompressFormat.JPEG, 60, it) }
    }

    private fun start(intent: Intent = Intent(Intent.ACTION_MAIN)): MainActivity {
        intent.setClass(instrumentation.targetContext, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val monitor = instrumentation.addMonitor(MainActivity::class.java.name, null, false)
        instrumentation.targetContext.startActivity(intent)
        val activity: Activity = checkNotNull(monitor.waitForActivityWithTimeout(20_000)) { "no activity" }
        instrumentation.waitForIdleSync()
        return activity as MainActivity
    }

    private fun visit(path: String, host: String = "a") = start(Intent(Intent.ACTION_VIEW, Uri.parse(server.url(host, path)))).also { awaitPage(path) }

    /** The title and the page itself. */
    private fun awaitPage(path: String) = wait("page $path") { onMain { app.browser.current?.takeIf { it.title == path && !it.isLoading } } }

    /** If the WebView is just being replaced, there is no answer. */
    private fun eval(js: String, seconds: Long = 20): String {
        val latch = CountDownLatch(1)
        var result = "timeout"
        onMain { app.browser.current!!.current!!.view.evaluateJavascript(js) { result = it; latch.countDown() } }
        latch.await(seconds, TimeUnit.SECONDS)
        return result.removeSurrounding("\"")
    }

    /**
     * The page is on the screen, and its script has run. Android 17 sometimes leaves out what a script has
     * changed while the page was loading, when it says what a screen reader sees. So the page is asked as well.
     */
    private fun seeScripts() = wait("scripts work") {
        val isShown = onMain { app.browser.current?.current?.view?.isShown == true }
        true.takeIf { find("scripts work") != null || (isShown && eval("document.getElementById('js')?.textContent", 3) == "scripts work") }
    }

    private fun shell(command: String) = ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command)).use { String(it.readBytes()) }

    // Tests.

    @Test fun popups() {
        put("/opener", "<p><a href='/popup' target='_blank'>Another window</a></p>")
        core.setRulesText("no-popups: a.localhost true")
        val activity = visit("/opener")
        touch("Another window")
        wait("log entry") { onMain { app.browser.current!!.record!!.log.any { it.blocked && it.kind == "popup" } }.takeIf { it } }
        Thread.sleep(1500)
        assertEquals(1, onMain { app.browser.tabs.size })
        assertTrue(server.hits("/popup").isEmpty())
        core.setRulesText("")
        touch("Another window")
        awaitPage("/popup")
        assertEquals(2, onMain { app.browser.tabs.size })
        onMain { activity.goBack() }
        awaitPage("/opener")
        assertEquals(1, onMain { app.browser.tabs.size })
    }

    @Test fun bookmarks() {
        val activity = visit("/news")
        val bookmarks = app.bookmarks
        fun names(folder: String? = null) = onMain { bookmarks.inside(folder).map { it.name } }
        tap("Menu")
        tap("Add bookmark")
        see("In no folder")
        screenshot("bookmark-add")
        tap("Save")
        wait("a bookmark") { names().takeIf { it == listOf("/news") } }
        // Once more changes the same one.
        tap("Menu")
        tap("Edit bookmark")
        tap("In no folder")
        tap("New folder")
        write("Reading")
        tap("OK")
        see("Reading")
        tap("Save")
        val folder = wait("a folder") { onMain { bookmarks.inside(null).singleOrNull() }?.takeIf { it.isFolder && it.name == "Reading" } }
        assertEquals(listOf("/news"), names(folder.id))

        onMain { for (name in listOf("One", "Two", "Three")) bookmarks.add(name, server.url("a", "/$name")) }
        tap("Menu")
        tap("Bookmarks")
        // To another place, and into the folder.
        val first = see("Reading").place()
        drag(handle("Three"), first.exactCenterX(), first.top - 20f)
        wait("another order") { names().takeIf { it == listOf("Three", "Reading", "One", "Two") } }
        screenshot("bookmarks")
        val middle = generateSequence(see("Reading")) { it.parent }.first { it.isClickable }.place()
        drag(handle("Two"), middle.exactCenterX(), middle.exactCenterY())
        wait("another folder") { names(folder.id).takeIf { it == listOf("/news", "Two") } }
        tap("Reading")
        see("Folder above")
        press("Two")
        tap("Edit")
        write("Second")
        tap("Save")
        see("Second")
        screenshot("bookmarks-folder")
        tap("Second")
        awaitPage("/Two")
        // A folder is deleted with what is in it.
        onMain { activity.open(BookmarksScreen(activity)) }
        press("Reading")
        tap("Delete")
        wait("question") { visible().firstOrNull { "2 entries" in it } }
        tap("Delete")
        wait("less") { names().takeIf { it == listOf("Three", "One") } }
        assertEquals(2, onMain { bookmarks.all.size })
    }

    @Test fun toolbarsAreArranged() {
        val activity = visit("/news")
        onMain { activity.open(LayoutScreen(activity)) }
        val from = see("Cookies").place()
        val to = see("JavaScript").place()
        drag(from, to.left + 4f, to.exactCenterY(), 1000)
        wait("another order") { core.get(activity.layoutCollection)["bars"]?.toString()?.takeIf { it.startsWith("bottom: back cookies js url") } }
        screenshot("toolbars")
        tap("Back")
        see("Cookies")
    }

    @Test fun pageFillsTheScreen() {
        put("/full-screen", "<p><button onclick='document.documentElement.requestFullscreen()'>Fill the screen</button></p>")
        visit("/full-screen")
        touch("Fill the screen")
        val hint = wait("a hint") { visible().firstOrNull { "fills the screen" in it } }
        assertTrue(hint, hint.startsWith("a.localhost"))
        screenshot("page-fills-the-screen")
        automation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
        wait("the page again") { true.takeIf { eval("''+!document.fullscreenElement", 3) == "true" } }
        see("Fill the screen")
    }

    @Test fun scriptsAreToggled() {
        visit("/news")
        seeScripts()
        screenshot("page")
        tap("JavaScript")
        see("no scripts")
        screenshot("page-without-scripts")
        assertEquals("no-scripting: a.localhost true", core.rulesText().trim())
        see("JavaScript: blocked")
        tap("JavaScript")
        seeScripts()
        assertEquals("", core.rulesText().trim())
    }

    @Test fun policyMenu() {
        visit("/news")
        press("Cookies")
        see("Cookies: kept")
        screenshot("policy-menu")
        tap("Cookies: kept")
        wait("rule") { core.rulesText().trim().takeIf { it == "cookies: a.localhost allow" } }
        press("Cookies")
        tap("Reset")
        wait("no rule") { true.takeIf { core.rulesText().isBlank() } }
        press("Cookies")
        tap("Settings of the site")
        see("Changes apply to")
        screenshot("site")
        tap("Back")
        gone("Changes apply to")
    }

    @Test fun addressIsEntered() {
        start()
        screenshot("start")
        tap("Address")
        write(server.url("b", "/typed"))
        screenshot("address")
        tap("Open")
        awaitPage("/typed")
        seeScripts()
        // Going back from the address does not change anything.
        tap("Address")
        see("Open")
        automation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
        // The first one may only have closed the keyboard.
        wait("page") {
            if (nodes().any { it.says("/typed") } && nodes().none { it.says("Open") }) true
            else { automation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK); Thread.sleep(500); null }
        }
        assertEquals(1, onMain { app.browser.tabs.size })
    }

    @Test fun tabs() {
        put("/one", "<a href='/two'>link</a>")
        visit("/one")
        touch("link", 1200)
        screenshot("link-menu")
        tap("Open in background")
        see("Tab 1 of 2")
        tap("Tab 1 of 2")
        see("Tabs")
        wait("title of the other tab") { nodes().firstOrNull { it.says("/two") } }
        screenshot("tabs")
        tap("/two")
        see("Tab 2 of 2")
        awaitPage("/two")
        tap("Menu")
        screenshot("menu")
        tap("Close tab")
        see("Tab 1 of 1")
        awaitPage("/one")
        tap("Menu")
        tap("Reopen closed tab")
        awaitPage("/two")
        see("Tab 2 of 2")
        tap("Menu")
        tap("New private tab")
        see("Tab 3 of 3")
        assertTrue(onMain { app.browser.current!!.isPrivate })
        screenshot("private")
    }

    @Test fun goingBackLeavesTheApp() {
        visit("/one")
        onMain { app.browser.current!!.load(server.url("b", "/two")) }
        awaitPage("/two")
        automation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
        awaitPage("/one")
        automation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
        // The tab was opened by another app, so it is closed.
        wait("no tab") { true.takeIf { onMain { app.browser.tabs.isEmpty() } } }
    }

    @Test fun blockedPage() {
        core.setUserFilters("||b.localhost^\$document")
        core.compile()
        start(Intent(Intent.ACTION_VIEW, Uri.parse(server.url("b", "/ad"))))
        see("Page blocked")
        screenshot("blocked")
        tap("Show the page anyway")
        awaitPage("/ad")
        seeScripts()
        core.setUserFilters("")
        core.compile()
    }

    @Test fun dialogsOfPages() {
        put("/confirm", "<button onclick=\"document.title=confirm('Really?')?'yes':'no'\">ask</button>")
        visit("/confirm")
        touch("ask")
        see("Really?")
        screenshot("page-dialog")
        wait("OK") { nodes().firstOrNull { it.text?.toString()?.equals("ok", true) == true && it.isClickable }?.performAction(ACTION_CLICK)?.takeIf { it } }
        awaitPage("yes")
    }

    @Test fun choicesInForms() {
        put("/form", "<select onchange='document.title=this.value'><option>first<option>second</select>")
        visit("/form")
        touch("first")
        screenshot("choice")
        tap("second")
        awaitPage("second")
    }

    @Test fun darkTheme() {
        visit("/news")
        assertEquals("false", eval("matchMedia('(prefers-color-scheme: dark)').matches"))
        val before = server.requests.size
        core.set("setting", "theme", "dark")
        // The activity is created anew, but the page stays.
        wait("dark page") { true.takeIf { eval("matchMedia('(prefers-color-scheme: dark)').matches", 3) == "true" } }
        seeScripts()
        screenshot("dark")
        assertEquals(before, server.requests.size)
        // A site that wants to be light.
        press("Dark mode".also { tap("Menu") })
        tap("Dark mode: light")
        wait("light page") { true.takeIf { eval("matchMedia('(prefers-color-scheme: dark)').matches", 3) == "false" } }
        core.set("setting", "theme", null)
    }

    @Test fun activityIsRecreated() {
        val activity = visit("/news")
        eval("window.mark=1")
        val monitor = instrumentation.addMonitor(MainActivity::class.java.name, null, false)
        onMain { activity.recreate() }
        assertNotNull(monitor.waitForActivityWithTimeout(20_000))
        seeScripts()
        assertEquals("1", eval("window.mark"))
        tap("JavaScript")
        see("no scripts")
    }

    @Test fun downloads() {
        val name = "test-${System.nanoTime()}"
        pages["/file"] = LocalServer.Response("content".toByteArray(), "application/octet-stream", headers = listOf("Content-Disposition" to "attachment; filename=\"$name-a.bin\""))
        put("/files", """<a href="/file">file</a> <a download="$name-b.txt" href="data:text/plain;base64,ZGF0YQ==">data</a>
            <a id="blob" download="$name-c.txt">blob</a><script>document.getElementById('blob').href=URL.createObjectURL(new Blob(['x'.repeat(3000000)],{type:'text/plain'}))</script>""")
        start(Intent(Intent.ACTION_VIEW, Uri.parse("http://localhost:${server.port}/files")))
        awaitPage("/files")
        for ((link, end, size) in listOf(Triple("file", "a.bin", 7), Triple("data", "b.txt", 4), Triple("blob", "c.txt", 3_000_000))) {
            touch(link)
            see("Save file?")
            if (link == "file") screenshot("download")
            write("$name-$end")
            tap("Save")
            wait("$name-$end with $size bytes") {
                shell("ls -l /sdcard/${Environment.DIRECTORY_DOWNLOADS}/").lines().firstOrNull { "$name-$end" in it && " $size " in it }
            }
        }
        shell("rm -f /sdcard/${Environment.DIRECTORY_DOWNLOADS}/$name-a.bin")
    }

    @Test fun permissions() {
        put("/camera", "<button onclick=\"navigator.mediaDevices.getUserMedia({audio:true}).then(()=>document.title='granted',e=>document.title=e.name)\">start</button>")
        visit("/camera")
        touch("start")
        see("Microphone")
        screenshot("permission")
        tap("Block")
        awaitPage("NotAllowedError")
        assertEquals("microphone: a.localhost block", core.rulesText().trim())
        // Not asked again.
        touch("start")
        Thread.sleep(500)
        assertTrue(nodes().none { it.says("Once") })
        core.setRulesText("")
        touch("start")
        tap("Once")
        wait("answer") { onMain { app.browser.current?.title }?.takeIf { it != "NotAllowedError" } }.let { report("microphone", it) }
    }

    @Test fun findInPage() {
        put("/find", "<p>needle</p><p>a needle in the haystack</p>")
        visit("/find")
        tap("Menu")
        tap("Find")
        write("needle")
        see("1/2")
        tap("Next match")
        see("2/2")
        screenshot("find")
        tap("Close")
        gone("2/2")
    }

    @Test fun settingsScreens() {
        visit("/news")
        tap("Menu")
        tap("Settings")
        see("Websites")
        screenshot("settings")
        tap("Defaults")
        tap("JavaScript")
        tap("blocked")
        wait("rule") { core.rulesText().trim().takeIf { it == "no-scripting: * true" } }
        tap("Back")
        tap("Rules")
        wait("the rule") { visible().firstOrNull { it.trim() == "no-scripting: * true" } }
        write("no-scripting: * nonsense")
        tap("Save")
        wait("an error") { visible().firstOrNull { it.startsWith("Line 1") } }
        screenshot("rules-error")
        write("")
        tap("Save")
        wait("no rules") { true.takeIf { core.rulesText().isBlank() } }
        tap("Back")
        tap("Cookies and storage")
        see("a.localhost")
        screenshot("storage")
        tap("Back")
        see("Websites")
    }

    /** A minimal WebDAV server with a single directory. */
    private fun webdav(files: java.util.TreeMap<String, ByteArray>) {
        var exists = false
        var version = 0
        val tags = HashMap<String, Int>()
        server.handler = handler@{ r ->
            fun status(text: String) = LocalServer.Response(ByteArray(0), status = text)
            val name = r.file.substringAfterLast('/')
            if (r.headers["authorization"] != "Basic dXNlcjpzZWNyZXQ=") return@handler status("401 Unauthorized")
            synchronized(files) {
                when (r.method) {
                    "MKCOL" -> { exists = true; status("201 Created") }
                    "PUT" -> if (r.headers["if-none-match"] == "*" && name in files) status("412 Precondition Failed") else { files[name] = r.content; tags[name] = ++version; status("201 Created") }
                    "GET" -> files[name]?.let { LocalServer.Response(it, "application/octet-stream") }
                    "PROPFIND" -> if (!exists) status("404 Not Found") else LocalServer.Response(
                        files.keys.joinToString("", "<d:multistatus xmlns:d='DAV:'>", "</d:multistatus>") {
                            "<d:response><d:href>/dav/$it</d:href><d:propstat><d:prop><d:getetag>\"${tags[it]}\"</d:getetag></d:prop></d:propstat></d:response>"
                        }.toByteArray(), "application/xml", "207 Multi-Status",
                    )
                    else -> status("405 Method Not Allowed")
                }
            }
        }
    }

    private fun writeInto(name: String, text: String) = wait("field $name") {
        nodes().firstOrNull { it.isEditable && it.labeledBy?.text?.toString() == name }
            ?.performAction(ACTION_SET_TEXT, Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) })?.takeIf { it }
    }

    private fun synchronised() = wait("end of synchronisation", 60) { true.takeIf { onMain { app.sync.lastSuccess > 0 && !app.sync.running } } }

    @Test fun synchronisation() {
        val files = java.util.TreeMap<String, ByteArray>()
        webdav(files)
        val activity = start()
        core.set("switch", "cookies: x.example", "allow")
        onMain { activity.open(minimal.browser.ui.SyncScreen(activity)) }
        see("What is synchronised")
        tap("Set up")
        writeInto("Address", "http://localhost:${server.port}/dav/")
        writeInto("User name", "user")
        writeInto("Password", "wrong")
        // Nothing has to be entered twice, but it can be looked at.
        writeInto("Password for encryption", "correct horse")
        screenshot("sync-account")
        tap("Save and connect")
        // The account stays, and only what is wrong has to be entered again.
        see("Not connected so far")
        see("the server refused the user name or password")
        screenshot("sync-refused")
        tap("the server refused the user name or password")
        wait("the requests") { visible().find { it.startsWith("PROPFIND http://localhost") && it.endsWith("401") } }
        screenshot("sync-details")
        tap("Change account")
        writeInto("Password", "secret")
        tap("Save and connect")
        see("Synchronise now")
        synchronised()
        assertNull(onMain { app.sync.lastError })
        screenshot("sync")
        assertEquals(setOf("dev-${core.device}.bin", "vault.json"), synchronized(files) { files.keys.toSet() })
        // Nothing can be read there.
        assertTrue(synchronized(files) { files.values.none { "x.example" in String(it) } })

        // Another device with the password gets the settings.
        val other = minimal.browser.core.Core(Bench.freshDirectory(), emptyList(), minimal.browser.core.HttpClient())
        val account = minimal.browser.core.Account("http://localhost:${server.port}/dav/", "user", "secret")
        val connection = other.syncConnect(account, "correct horse")
        assertTrue(!connection.created)
        assertEquals("[]", other.sync(account, connection.key).getJSONArray("errors").toString())
        assertEquals("cookies: x.example allow", other.rulesText().trim())
        assertEquals(1, other.get("device").size)

        // When it happens.
        tap("After changes on this device")
        wait("the switch") { true.takeIf { onMain { !app.sync.isUploading } } }
        see("Once a day")
        tap("To get changes of other devices")
        tap("Other …")
        write("36")
        tap("OK")
        see("Every 36 hours")
        assertEquals(36, onMain { app.sync.hours })
        screenshot("sync-times")

        tap("Rules and permissions of websites")
        tap("Not synchronised")
        wait("the choice") { true.takeIf { "\"group\":\"sites\",\"share\":\"off\"" in core.sharing().toString() } }
        scrollTo("Turn off")
        tap("Turn off")
        wait("question") { nodes().filter { it.says("Turn off") && it.className == "android.widget.Button" }.firstOrNull()?.performAction(ACTION_CLICK)?.takeIf { it } }
        see("Set up")
        assertNull(onMain { app.sync.account })
    }

    /** With Android's own dialog to choose a folder. */
    @Test fun synchronisationWithFolder() {
        shell("rm -rf /sdcard/Documents/sync-test")
        shell("mkdir -p /sdcard/Documents/sync-test")
        val activity = start()
        val place = android.provider.DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Documents/sync-test")
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).putExtra(android.provider.DocumentsContract.EXTRA_INITIAL_URI, place)
        // Images for tests do not have all apps. Apps do not see all others, but the shell does.
        val dialog = shell("cmd package resolve-activity --brief -a ${Intent.ACTION_OPEN_DOCUMENT_TREE} -c ${Intent.CATEGORY_DEFAULT}").trim().lines().last()
        report("folder", "dialog: $dialog")
        org.junit.Assume.assumeTrue('/' in dialog)
        var chosen: Uri? = null
        onMain { activity.start(intent) { _, data -> chosen = data?.data } }
        tap("Use this folder")
        tap("Allow")
        val folder = wait("the folder") { chosen }
        val account = minimal.browser.core.Account(folder.toString(), "", "", minimal.browser.core.Account.Kind.FOLDER)
        onMain {
            activity.open(minimal.browser.ui.SyncScreen(activity))
            app.sync.setUp(account, "correct horse")
            app.sync.run()
        }
        synchronised()
        assertNull(onMain { app.sync.lastError })
        see("Documents/sync-test")
        screenshot("sync-folder")
        assertEquals(setOf("dev-${core.device}.bin", "vault.json"), shell("ls /sdcard/Documents/sync-test").trim().lines().toSet())
        assertEquals(1, app.contentResolver.persistedUriPermissions.size)
        onMain { app.sync.turnOff() }
        assertEquals(0, app.contentResolver.persistedUriPermissions.size)
        shell("rm -rf /sdcard/Documents/sync-test")
    }

    @Test fun selfTest() {
        val activity = start()
        onMain { activity.open(minimal.browser.ui.DiagnosticsScreen(activity)) }
        // The text appears twice: as a heading and as something to tap on.
        tap("Self-test")
        val results = wait("end of the test", 120) { SelfTest(app).run() }
        for (r in results) report("self-test", "${app.getString(r.label)}: ${if (r.passed) "works" else "does not work"}")
        screenshot("about")
        if (minimal.browser.ui.DiagnosticsScreen.isComplete) assertEquals(emptyList<String>(), results.filter { !it.passed }.map { app.getString(it.label) })
    }

    /** A test that cannot fail would be of no use. */
    @Test fun selfTestNotices() {
        start()
        val results = SelfTest(app, "cookies: * allow\nstorage: * allow\n3p-cookies: * allow", "").run()
        onMain { app.browser.data.deleteAll(minimal.browser.web.DEFAULT_PROFILE) }
        // Private tabs are separate, whatever the rules say.
        val expected = setOf(R.string.test_pages) + if (minimal.browser.web.supports(androidx.webkit.WebViewFeature.MULTI_PROFILE)) setOf(R.string.test_private) else emptySet()
        assertEquals(expected.map { app.getString(it) }, results.filter { it.passed }.map { app.getString(it.label) })
    }

    /** With the real lists from the internet. */
    @Test fun filterLists() {
        start()
        val done = CountDownLatch(1)
        onMain { app.updateLists(false) { done.countDown() } }
        done.await(180, TimeUnit.SECONDS)
        wait("end of updates", 180) { true.takeIf { onMain { !app.updatingLists } } }
        core.compile()
        val errors = onMain { app.listErrors }
        report("lists", errors.ifEmpty { "all downloaded" })
        assertTrue("$errors", errors.isEmpty())
        val answer = core.check("https://example.com/", "https://securepubads.g.doubleclick.net/tag/js/gpt.js", "GET", false, emptyMap())
        report("lists", "example: ${answer.reason?.text} of ${answer.reason?.list}")
        assertTrue(answer.block)
        assertFalse(core.check("https://example.com/", "https://example.com/style.css", "GET", false, emptyMap()).block)
        onMain { (app.browser.ui as MainActivity).let { it.open(minimal.browser.ui.ListsScreen(it)) } }
        see("Filter lists")
        screenshot("lists")
    }
}
