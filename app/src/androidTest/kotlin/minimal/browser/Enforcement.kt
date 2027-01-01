package minimal.browser

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.webkit.WebViewFeature
import minimal.browser.core.Reason
import minimal.browser.web.Bridge
import minimal.browser.web.Notice
import minimal.browser.web.Place
import minimal.browser.web.Tab
import minimal.browser.web.supports
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters

/** That the settings are enforced, in an actual WebView. */
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
@RunWith(AndroidJUnit4::class)
class Enforcement {
    private var bench: Bench? = null

    private fun bench(rules: String = "", filters: String = "") = Bench(rules, filters).also { bench = it }

    @After fun down() {
        bench?.close()
    }

    private val script = "<title>off</title><script>document.title='on'</script>"
    private fun needProfiles() = assumeTrue(supports(WebViewFeature.MULTI_PROFILE))

    @Test fun scriptsBySite() = with(bench("no-scripting: off.localhost true")) {
        page("/s" to script)
        val on = url("on", "/s")
        val off = url("off", "/s")
        val tab = open(on)
        assertEquals("on", title(tab))
        // By a link, by a redirection, by a form, by the user and back again.
        go(tab, off)
        assertEquals("off", title(tab))
        back(tab, on)
        assertEquals("on", title(tab))
        respond("/to" to redirect(off))
        go(tab, url("on", "/to"), off)
        assertEquals("off", title(tab))
        load(tab, on)
        assertEquals("on", title(tab))
        submit(tab, off)
        await(tab, off)
        assertEquals("off", title(tab))
        back(tab, on)
        assertEquals("on", title(tab))
        // A form with a redirection.
        respond("/post" to redirect(off, "303 See Other"))
        submit(tab, url("on", "/post"))
        await(tab, off)
        assertEquals("off", title(tab))
        respond("/post" to redirect(off, "307 Temporary Redirect"))
        load(tab, on)
        submit(tab, url("on", "/post"))
        await(tab, off)
        assertEquals("off", title(tab))
    }

    @Test fun settingsApplyAfterReload() = with(bench()) {
        page("/s" to script)
        val a = url("a", "/s")
        val tab = open(url("b", "/s"))
        go(tab, a)
        set("no-scripting: a.localhost" to "true")
        onMain { tab.reload() }
        awaitTitle(tab, "off")
        assertEquals(listOf(url("b", "/s"), a) to 1, onMain { tab.history().let { (e, i) -> e.map { it.url } to i } })
        set("no-scripting: a.localhost" to null)
        onMain { tab.reload() }
        awaitTitle(tab, "on")
        // Pages in the history get the new settings as well.
        set("no-scripting: b.localhost" to "true")
        back(tab, url("b", "/s"))
        assertEquals("off", title(tab))
        assertTrue(onMain { tab.canGoForward })
        onMain { tab.forward() }
        await(tab, a)
        assertEquals("on", title(tab))
    }

    @Test fun externalAndInlineScripts() = with(bench("strict.localhost * 1p-script block\nstrict.localhost * inline-script block\nthird.localhost * 3p-script block")) {
        page(
            "/p" to "<script>window.inline=1</script><script src='/own.js'></script><script src='${url("other", "/foreign.js")}'></script><body onload='window.handler=1'>",
            "/own.js" to "window.own=1", "/foreign.js" to "window.foreign=1",
        )
        val seen = "[window.inline,window.own,window.foreign,window.handler].join()"
        val tab = open(url("free", "/p"))
        assertEquals("1,1,1,1", eval(tab, seen))
        load(tab, url("third", "/p"))
        assertEquals("1,1,,1", eval(tab, seen))
        val log = onMain { tab.record!!.log.toList() }
        assertTrue(log.any { it.blocked && it.url.endsWith("/foreign.js") && it.reason?.source == Reason.Source.RULE })
        load(tab, url("strict", "/p"))
        assertEquals(",,1,", eval(tab, seen))
        assertEquals(2, server.hits("/own.js").size)
        assertEquals(2, server.hits("/foreign.js").size)
    }

    @Test fun scriptsBehindRedirections() = with(bench("a.localhost * 3p-script block")) {
        page("/p" to "<script src='/hop'></script>", "/foreign.js" to "window.foreign=1")
        respond("/hop" to redirect(url("other", "/foreign.js")))
        val tab = open(url("a", "/p"))
        val seen = eval(tab, "typeof foreign")
        report("scripts behind redirections", seen)
        // WebView 109 runs it: it seems to begin loading before the policy is there.
        if (supports(WebViewFeature.MULTI_PROFILE)) assertEquals("undefined", seen)
    }

    @Test fun cookiesBlocked() = with(bench("cookies: none.localhost block")) {
        needProfiles()
        val cookie = "Set-Cookie" to "id=1; Max-Age=1000"
        respond("/c" to LocalServer.Response("<script>document.cookie='js=1'</script>", headers = arrayOf(cookie)))
        val none = url("none", "/c")
        val some = url("some", "/c")
        val tab = open(some)
        load(tab, some)
        assertEquals("id=1; js=1", server.hits("/c").last().headers["cookie"])
        go(tab, none)
        assertEquals("", eval(tab, "document.cookie"))
        onMain { tab.reload() }
        until("second request") { server.hits("/c").count { it.host == "none" } == 2 }
        assertNull(server.hits("/c").last().headers["cookie"])
        // A form cannot take its content along, and must not be sent with the wrong cookies.
        load(tab, some)
        submit(tab, none)
        until("notice") { tab.notice is Notice.FormLost }
        assertTrue(server.requests.none { it.method == "POST" })
        onMain { tab.back() }
        await(tab, some)
        // The other way round.
        go(tab, none)
        respond("/c2" to redirect(some))
        go(tab, url("none", "/c2"), some)
        assertEquals("id=1; js=1", eval(tab, "document.cookie"))
    }

    @Test fun containersAreSeparate() = with(bench("container: bank.localhost bank")) {
        needProfiles()
        page("/set" to "<script>document.title=document.cookie+','+localStorage.x;document.cookie='x=1';localStorage.x=1</script>")
        val tab = open(url("bank", "/set"))
        assertEquals("container-bank", onMain { tab.current!!.config.profile })
        set("container: bank.localhost" to null)
        onMain { tab.reload() }
        until("other profile") { tab.current?.config?.profile == "Default" && !tab.isLoading }
        assertEquals(",undefined", title(tab))
        onMain { tab.reload() }
        awaitTitle(tab, "x=1,1")
    }

    @Test fun thirdPartyCookies() = with(bench("3p-cookies: open.localhost allow")) {
        val store = "<script>let r;try{localStorage.x=1;r='stored'}catch(e){r=e.name}document.title=r;parent.postMessage(r,'*')</script>"
        respond("/frame" to LocalServer.Response(store, headers = arrayOf("Set-Cookie" to "third=1")))
        page("/p" to "<script>onmessage=e=>document.title=e.data</script><iframe src='${url("tracker", "/frame")}'></iframe>")
        val tab = open(url("shut", "/p"))
        awaitTitle(tab, "SecurityError")
        load(tab, url("shut", "/p?2"))
        assertNull(server.hits("/frame").last().headers["cookie"])
        load(tab, url("open", "/p"))
        awaitTitle(tab, "stored")
        // A cookie without SameSite=None is not for frames, whatever the settings. What counts is
        // that the site is remembered for deletion.
        assertTrue(onMain { Place("Default", "tracker.localhost") in tab.places })
    }

    @Test fun storageBlocked() = with(bench("storage: none.localhost block")) {
        page("/s" to """<iframe></iframe><script>
            const t = f => { try { return String(f()) } catch (e) { return e.name } };
            window.r = [t(() => localStorage.x), t(() => sessionStorage.x), t(() => indexedDB), t(() => frames[0].localStorage.x),
                t(() => document.querySelector('iframe').contentWindow.localStorage.x), t(() => document.querySelector('iframe').contentWindow.indexedDB)].join()
            </script>""")
        val tab = open(url("some", "/s"))
        assertEquals("undefined,undefined,[object IDBFactory],undefined,undefined,[object IDBFactory]", eval(tab, "r"))
        load(tab, url("none", "/s"))
        val r = eval(tab, "r").split(',')
        report("storage blocked", r)
        assertEquals(listOf("SecurityError", "SecurityError", "undefined"), r.take(3))
        assertTrue(r[3], r[3] != "undefined" && r[4] != "undefined")
        assertEquals("undefined", r[5])
        assertEquals("rejected", promise(tab, "navigator.serviceWorker.register('/sw.js')"))
    }

    private fun Bench.promise(tab: Tab, js: String): String {
        eval(tab, "(window.p='pending',$js.then(()=>p='resolved',()=>p='rejected'),0)")
        until("promise") { true }
        repeat(50) { if (eval(tab, "p") == "pending") Thread.sleep(50) }
        return eval(tab, "p")
    }

    private val remember = """<script>
        document.title = [document.cookie, localStorage.x, sessionStorage.x].join();
        document.cookie = 'c=1; Max-Age=1000'; localStorage.x = 1; sessionStorage.x = 1;
        const q = indexedDB.open('db'); q.onupgradeneeded = e => document.title += ',new'; q.onsuccess = e => document.title += ',db';
        </script>"""

    @Test fun dataIsDeletedWithTheLastTab() = with(bench("cookies: keep.localhost allow\nstorage: keep.localhost allow\ncookies: login.localhost allow\nstorage: local.localhost allow")) {
        page("/r" to remember)
        val hosts = listOf("forget", "keep", "login", "local")
        val first = hosts.map { open(url(it, "/r")) }
        first.forEach { awaitTitle(it, ",,,new,db") }
        // A second tab keeps the data alive.
        val other = open(url("forget", "/x"))
        onMain { browser.close(first[0]) }
        Thread.sleep(1500)
        val again = open(url("forget", "/r"))
        awaitTitle(again, "c=1,1,,db")
        onMain { (first + other + again).forEach { browser.close(it) } }
        until("deletion") { browser.data.hosts(Place("Default", "forget.localhost")).isEmpty() }
        Thread.sleep(1500)
        val expected = mapOf("forget" to ",,,new,db", "keep" to "c=1,1,,db", "login" to "c=1,,,new,db", "local" to ",1,,db")
        for (host in hosts) {
            if (!supports(WebViewFeature.DELETE_BROWSING_DATA) && host != "keep") continue
            val tab = open(url(host, "/r"))
            until("$host: '${title(tab)}'") { tab.title.endsWith("db") }
            assertEquals(host, expected[host], title(tab))
        }
    }

    @Test fun dataIsDeletedAtTheNextStart() = with(bench()) {
        page("/r" to remember)
        val site = url("crash", "/r")
        val tab = open(site)
        awaitTitle(tab, ",,,new,db")
        onMain { browser.data.save() }
        // Without saving the tabs, as if the app had been killed.
        val old = browser
        browser = onMain { newBrowser().apply { start() } }
        Thread.sleep(1500)
        onMain { old.close(tab) }
        // That one is still there, unlike after a real start, and deletes the data as well.
        Thread.sleep(1500)
        val again = open(site)
        until("title") { again.title.endsWith("db") }
        if (supports(WebViewFeature.DELETE_BROWSING_DATA)) assertEquals(",,,new,db", title(again))
    }

    @Test fun privateTabs() = with(bench()) {
        needProfiles()
        page("/r" to remember)
        val normal = open(url("p", "/r"))
        awaitTitle(normal, ",,,new,db")
        val private = open(url("p", "/r"), private = true)
        awaitTitle(private, ",,,new,db")
        assertTrue(onMain { private.current!!.config.profile }.startsWith("private-"))
        onMain { browser.close(private) }
        Thread.sleep(1500)
        val next = open(url("p", "/r"), private = true)
        awaitTitle(next, ",,,new,db")
        onMain { browser.save() }
        val restored = onMain { newBrowser().apply { start() } }
        assertEquals(1, onMain { restored.tabs.size })
        onMain { restored.close(restored.tabs[0]) }
    }

    /** Logging in at another site must work although it has other settings. */
    @Test fun sessionStorageSurvivesALogin() = with(bench("3p-cookies: login.localhost allow")) {
        page("/app" to "<script>document.title=sessionStorage.state||'none';sessionStorage.state='remembered'</script>")
        val app = url("app", "/app")
        respond("/authorize" to redirect("$app?code=1"))
        val tab = open(app)
        assertEquals("none", title(tab))
        // With a page in between.
        go(tab, url("login", "/form"))
        go(tab, "$app?code=2")
        assertEquals("remembered", title(tab))
        // Without.
        go(tab, url("login", "/authorize"), "$app?code=1")
        assertEquals("remembered", title(tab))
        assertEquals(listOf(app, "$app?code=2", "$app?code=1"), onMain { tab.history().first.map { it.url } })
    }

    @Test fun historyAcrossSegments() = with(bench("no-scripting: b.localhost true\nno-scripting: d.localhost true")) {
        val urls = listOf(url("a", "/1"), url("a", "/2"), url("b", "/3"), url("c", "/4"), url("d", "/5"), url("e", "/6"), url("e", "/7"))
        val tab = open(urls[0])
        for (u in urls.drop(1)) load(tab, u)
        fun state() = onMain { tab.history().let { (e, i) -> e.map { it.url } to i } }
        assertEquals(urls to 6, state())
        for (i in 5 downTo 0) {
            back(tab, urls[i])
            assertEquals(urls to i, state())
        }
        assertFalse(onMain { tab.canGoBack })
        for (i in 1..6) {
            onMain { tab.forward() }
            await(tab, urls[i])
            assertEquals(urls to i, state())
        }
        onMain { tab.travelTo(1) }
        await(tab, urls[1])
        // A new page ends the way forward, also across WebViews.
        go(tab, url("a", "/new"))
        assertEquals(listOf(urls[0], urls[1], url("a", "/new")) to 2, state())
        // Restored from its saved state.
        val saved = onMain { tab.save() }
        val other = onMain { Tab(browser, null).apply { restore(saved) } }
        assertEquals(url("a", "/new"), onMain { other.url })
        onMain { other.show(); other.back() }
        until("restored page") { other.url == urls[1] && other.current != null && !other.isLoading }
        onMain { other.destroy() }
    }

    @Test fun pagesBlockedByFilters() = with(bench(filters = "||bad.localhost^\n/param.html\$removeparam=utm")) {
        val bad = url("bad", "/x")
        val good = url("good", "/x")
        val tab = open(good)
        eval(tab, "location.href='$bad'")
        until("notice") { tab.notice is Notice.Blocked }
        assertEquals(bad, onMain { tab.url })
        assertEquals(0, server.requests.count { it.host == "bad" })
        onMain { tab.back() }
        assertEquals(good, onMain { tab.url })
        // The target of a redirection.
        respond("/to" to redirect(bad))
        eval(tab, "location.href='${url("good", "/to")}'")
        until("notice") { tab.notice is Notice.Blocked }
        assertEquals(0, server.requests.count { it.host == "bad" })
        onMain { tab.proceed(bad) }
        await(tab, bad)
        until("page") { tab.notice == null }
        go(tab, url("good", "/param.html?a=1&utm=2"), url("good", "/param.html?a=1"))
    }

    @Test fun requestsElementsAndScriptlets() = with(bench(filters = """
            ||ads.localhost^
            ||good.localhost/api$${'$'}xhr
            good.localhost##.banner
            ##.generic-ad
            good.localhost##div:has-text(Sponsored)
            good.localhost##+js(set-constant, adblock, false)
        """.trimIndent().replace("$$", "$"))) {
        page("/p" to """<script>window.early=window.adblock</script><img id=i src='${url("ads", "/i.png")}' onerror='window.failed=1'>
            <p class=banner>1</p><p class=generic-ad>2</p><div>Sponsored</div><p id=rest>3</p>""")
        val tab = open(url("good", "/p"))
        Thread.sleep(500)
        val shown = "[...document.body.querySelectorAll('p,div')].filter(e=>getComputedStyle(e).display!='none').map(e=>e.textContent).join()"
        assertEquals("3", eval(tab, shown))
        assertEquals("false,1", eval(tab, "early+','+window.failed"))
        // No empty space is left where the image would be.
        assertEquals("none", eval(tab, "getComputedStyle(document.getElementById('i')).display"))
        assertEquals(0, server.requests.count { it.host == "ads" })
        val entry = onMain { tab.record!!.log.first { it.blocked } }
        assertEquals("||ads.localhost^", entry.reason!!.text)
        assertEquals(1, onMain { tab.record!!.blocked.get() })
        // Not on trusted sites.
        core.set("trusted", "good.localhost", true)
        onMain { tab.reload() }
        until("ad") { server.requests.any { it.host == "ads" } }
        Thread.sleep(500)
        assertEquals("1,2,Sponsored,3", eval(tab, shown))
    }

    @Test fun encryptionFirst() = with(bench("allow-http: plain.invalid true")) {
        val tab = open(url("a", "/x"))
        onMain { tab.load("http://site.invalid/path") }
        until("notice") { tab.notice is Notice.Insecure && !tab.isLoading }
        assertEquals("http://site.invalid/path", onMain { tab.url })
        onMain { tab.load("http://plain.invalid/path") }
        until("notice") { tab.notice is Notice.Failed && !tab.isLoading }
        assertEquals("http://plain.invalid/path", onMain { tab.url })
        onMain { tab.back() }
        // Not earlier: WebView 109 ignores the first form after a way back that did not lead anywhere.
        until("notice again") { tab.notice is Notice.Insecure && !tab.isLoading }
        assertEquals("http://site.invalid/path", onMain { tab.url })
        // A form.
        load(tab, url("a", "/y"))
        submit(tab, "http://site.invalid/form")
        until("notice") { tab.notice is Notice.Insecure }
    }

    @Test fun aPageRightAfterOneThatFailed() = with(bench()) {
        val tab = open(url("a", "/x"))
        for (i in 1..10) {
            onMain { tab.load("http://site.invalid/$i") }
            until("notice $i") { tab.notice is Notice.Insecure }
            // WebView is not done yet with the page before.
            load(tab, url("a", "/$i"))
            assertNull(onMain { tab.notice })
            assertEquals("/$i", onMain { tab.title })
        }
    }

    @Test fun invertedColours() = with(bench("dark: a.localhost css")) {
        page("/p" to "<body style='background:#fff'><img id=i src=/i.png>")
        val tab = open(url("a", "/p"))
        val filter = "['html','img'].map(s=>getComputedStyle(document.querySelector(s)).filter).join()"
        assertEquals("invert(1) hue-rotate(180deg),invert(1) hue-rotate(180deg)", eval(tab, filter))
        load(tab, url("b", "/p"))
        assertEquals("none,none", eval(tab, filter))
    }

    @Test fun otherAddresses() = with(bench()) {
        val tab = open(url("a", "/x"))
        eval(tab, "location.href='mailto:x@example.com'")
        until("external") { "external mailto:x@example.com" in events }
        for (u in listOf("file:///data/data/minimal.browser/files/records.jsonl", "content://x/y", "javascript:alert(1)")) {
            onMain { tab.load(u) }
            until("notice") { tab.notice is Notice.Failed }
            onMain { tab.back() }
        }
        assertEquals("a.localhost", eval(tab, "location.hostname"))
    }

    @Test fun downloads() = with(bench("no-scripting: files.localhost true")) {
        respond("/f" to LocalServer.Response("data", "application/octet-stream", "Content-Disposition" to "attachment; filename=f.bin"))
        val tab = open(url("a", "/x"))
        // From a site with other settings, whose WebView is then superfluous.
        eval(tab, "location.href='${url("files", "/f")}'")
        until("download") { events.any { it.startsWith("download") } && !tab.isLoading }
        assertEquals(url("a", "/x"), onMain { tab.url })
        eval(tab, "location.href='${url("a", "/f")}'")
        until("download") { events.count { it.startsWith("download") } == 2 }
        assertEquals(url("a", "/x"), onMain { tab.url })
        assertEquals("x", eval(tab, "location.pathname.slice(1)"))
    }

    @Test fun popups() = with(bench()) {
        page("/p" to "<script>window.w=window.open('${url("ad", "/popup")}')</script>")
        val tab = open(url("a", "/p"))
        Thread.sleep(1500)
        assertEquals("true", eval(tab, "w===null"))
        assertEquals(1, onMain { browser.tabs.size })
    }

    @Test fun credentials() = with(bench()) {
        respond("/a" to LocalServer.Response(ByteArray(0), status = "401 Unauthorized", headers = listOf("WWW-Authenticate" to "Basic realm=\"r\"")))
        onMain { browser.open(url("a", "/a")) }
        until("question") { "credentials r" in events }
        until("answer") { server.hits("/a").any { it.headers["authorization"] == "Basic dXNlcjpzZWNyZXQ=" } }
    }

    @Test fun identification() = with(bench("desktop-site: big.localhost true")) {
        page("/p" to "<img src=/i.png>")
        val tab = open(url("a", "/p"))
        load(tab, url("big", "/p"))
        val (small, big) = listOf("a", "big").map { h -> server.requests.first { it.host == h && it.file == "/p" }.headers }
        report("identification", small)
        report("identification", big)
        assertTrue("Android 10; K)" in small["user-agent"]!! && "wv" !in small["user-agent"]!! && "Version/" !in small["user-agent"]!!)
        assertTrue("X11; Linux" in big["user-agent"]!! && "Mobile" !in big["user-agent"]!!)
        if (supports(WebViewFeature.CUSTOM_REQUEST_HEADERS)) {
            assertTrue(server.requests.all { it.headers["x-requested-with"].isNullOrEmpty() })
        }
    }

    /** Pages cannot have the device and the app attested, unless a site is trusted with protected media. */
    @Test fun noAttestation() = with(bench("protected-media: drm.localhost allow")) {
        page("/p" to """<script>
            const w = window.android?.webview;
            (w ? w.getExperimentalMediaIntegrityTokenProvider({ cloudProjectNumber: 1 }) : Promise.reject({ mediaIntegrityErrorName: 'none' }))
                .then(() => 'given', e => e.mediaIntegrityErrorName || String(e)).then(r => document.title = 'result ' + r);
            </script>""")
        val tab = open(url("a", "/p"))
        fun result(): String {
            until("result") { tab.title.startsWith("result") }
            return title(tab).removePrefix("result ").also { report("attestation", "${tab.url}: $it") }
        }
        val supported = supports(WebViewFeature.WEBVIEW_MEDIA_INTEGRITY_API_STATUS)
        assertEquals(if (supported) "api-disabled-by-application" else "none", result())
        load(tab, url("drm", "/p"))
        // What the answer is depends on the device.
        if (supported) assertNotEquals("api-disabled-by-application", result())
    }

    /**
     * Requests that a page may send to other sites without asking them first. Sites that serve
     * videos from another address rely on it.
     */
    @Test fun simpleRequestsToOtherSites() = with(bench(filters = "*\$ping,third-party")) {
        val allow = arrayOf("Access-Control-Allow-Origin" to "*")
        respond(
            "/data" to LocalServer.Response("data", "text/plain", *allow),
            "/image" to LocalServer.Response("<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'/>", "image/svg+xml", *allow),
            "/own" to LocalServer.Response("data", "text/plain", "Access-Control-Allow-Origin" to url("a", ""), "Access-Control-Allow-Credentials" to "true"),
            "/worker.js" to LocalServer.Response("onmessage=e=>fetch(e.data).then(r=>postMessage(r.status),e=>postMessage('worker '+e))", "text/javascript"),
        )
        val b = url("b", "/data")
        page("/p" to """<script>
            const image = () => new Promise((done, failed) => { const i = new Image(); i.crossOrigin = 'anonymous'; i.onload = () => done(200); i.onerror = () => failed('image'); i.src = '${url("b", "/image")}' });
            const xhr = () => new Promise((done, failed) => { const x = new XMLHttpRequest(); x.open('GET', '$b?xhr'); x.responseType = 'arraybuffer'; x.onload = () => done(x.status); x.onerror = () => failed('xhr'); x.send() });
            const worker = () => new Promise(done => { const w = new Worker('/worker.js'); w.onmessage = e => done(e.data); w.postMessage('$b?worker') });
            const get = (name, options) => fetch('$b?' + name, options).then(r => r.status, e => name + ' ' + e);
            onload = async () => {
                const all = [get('get'), get('post', { method: 'POST', body: new Uint8Array(9) }), get('range', { headers: { Range: 'bytes=0-3' } }),
                    fetch('${url("b", "/own")}', { method: 'POST', body: new Uint8Array(9), credentials: 'include' }).then(r => r.status), image(), xhr(), worker()];
                document.title = 'results ' + (await Promise.all(all.map(p => p.catch(String)))).join();
            };
            </script>""")
        val tab = open(url("a", "/p"))
        until("results") { tab.title.startsWith("results") }
        report("simple requests", "${title(tab)} ${server.requests.filter { it.host == "b" }.map { "$it '${it.headers["x-requested-with"]}' ${it.headers["access-control-request-headers"]}" }}")
        assertEquals("results 200,200,200,200,200,200,200", title(tab))
        assertEquals(emptyList<String>(), server.requests.filter { it.method == "OPTIONS" }.map { it.toString() })
    }

    /** What the page script tells can come from the page. */
    @Test fun pagesCannotChooseTheirAddress() = with(bench()) {
        val here = url("a", "/x")
        val tab = open(here)
        onMain { tab.current!! }.documentStarted("https://bank.example/login", "https://bank.example")
        page("/attack" to """<script>
            const f = document.createElement('iframe'); f.src = '/x'; document.documentElement.append(f);
            const w = window[0], usual = new Set(Object.getOwnPropertyNames(window)), stolen = [];
            const spy = (object, name) => { const old = object[name]; object[name] = function (...all) { stolen.push(name + all.map(String)); return old.apply(this, all) } };
            spy(w.EventTarget.prototype, 'addEventListener'); spy(w.Object, 'defineProperty');
            const json = w.JSON; Object.defineProperty(w, 'JSON', { get() { look(); return json } }); spy(json, 'parse'); spy(json, 'stringify');
            const look = () => { for (const name of Object.getOwnPropertyNames(w)) if (!usual.has(name)) stolen.push(name + typeof w[name]?.frame) };
            look(); f.onload = () => setTimeout(() => { look(); document.title = (f.contentWindow === w) + ' ' + [...new Set(stolen)].sort().join() }, 300);
            </script>""")
        load(tab, url("a", "/attack"))
        // Before that, it is the address.
        until("frame") { tab.title.startsWith("true ") || tab.title.startsWith("false ") }
        val seen = title(tab)
        report("what a page can learn from the page script", seen)
        assertEquals(url("a", "/attack"), onMain { tab.url })
        // Nothing of it tells sites that it is the same browser.
        assertTrue(seen, seen.startsWith("true ") && Bridge.NAME in seen && "addEventListener" in seen)
        val other = open(url("a", "/attack"))
        until("frame") { other.title.startsWith("true ") || other.title.startsWith("false ") }
        assertEquals(seen, title(other))
    }

    @Test fun dotsAtTheEndOfHosts() = with(bench("no-scripting: off.localhost true")) {
        page("/s" to script)
        val tab = open(url("on", "/s"))
        go(tab, url("off", "/s").replace(".localhost", ".localhost."), url("off", "/s"))
        assertEquals("off", title(tab))
    }

    @Test fun documentsOtherThanHtml() = with(bench("strict.localhost * inline-script block")) {
        val code = "document.documentElement.setAttribute('ran','')"
        respond(
            "/image" to LocalServer.Response("<svg xmlns='http://www.w3.org/2000/svg'><script>$code</script><rect/></svg>", "image/svg+xml"),
            "/xml" to LocalServer.Response("<x><script xmlns='http://www.w3.org/1999/xhtml'>$code</script></x>", "application/xml"),
        )
        val tab = open(url("a", "/x"))
        for (file in listOf("/image", "/xml")) {
            load(tab, url("free", file))
            assertEquals("true", eval(tab, "document.documentElement.hasAttribute('ran')"))
            load(tab, url("strict", file))
            assertEquals("false", eval(tab, "document.documentElement.hasAttribute('ran')"))
        }
    }

    @Test fun workersInFrames() = with(bench("3p-cookies: open.localhost allow")) {
        page(
            "/frame" to """<script>try{const w=new Worker('/worker.js');w.onmessage=e=>parent.postMessage(e.data,'*');w.onerror=e=>parent.postMessage('error','*')}catch(e){parent.postMessage(e.name,'*')}</script>""",
            "/worker.js" to "postMessage([typeof indexedDB,typeof caches,typeof navigator.storage].join())",
            "/p" to "<script>onmessage=e=>document.title=e.data</script><iframe src='${url("tracker", "/frame")}'></iframe>",
        )
        val tab = open(url("open", "/p"))
        awaitTitle(tab, "object,object,object")
        load(tab, url("shut", "/p"))
        awaitTitle(tab, "undefined,undefined,undefined")
    }

    /** Downloads, for example. */
    @Test fun navigationsWithoutPage() = with(bench("a.localhost cdn.localhost * block\n3p-cookies: b.localhost allow")) {
        respond("/none" to LocalServer.Response(ByteArray(0), status = "204 No Content"))
        val here = url("a", "/x")
        val tab = open(here)
        val ask = { file: String -> eval(tab, "(fetch('${url("cdn", "")}$file',{mode:'no-cors',referrerPolicy:'no-referrer'}).catch(()=>0),0)") }
        // A page without particular settings. Later requests still belong to the first one.
        eval(tab, "location.href='${url("c", "/none")}'")
        until("request") { server.hits("/none").size == 1 }
        ask("/1")
        Thread.sleep(1000)
        ask("/2")
        // One with others.
        submit(tab, url("b", "/none"))
        until("request") { server.hits("/none").size == 2 }
        until("old settings") { !tab.current!!.config.thirdPartyCookies }
        ask("/3")
        Thread.sleep(1000)
        assertEquals(here, onMain { tab.url })
        assertEquals(emptyList<LocalServer.Request>(), server.requests.filter { it.host == "cdn" })
        assertEquals(3, onMain { tab.record!!.log.count { it.blocked } })
        // With a page, they do not.
        submit(tab, url("b", "/x"))
        await(tab, url("b", "/x"))
        assertTrue(onMain { tab.current!!.config.thirdPartyCookies })
    }

    @Test fun serviceWorkers() = with(bench("* * 3p block")) {
        page(
            "/p" to "<script>onmessage=0;navigator.serviceWorker.register('/sw.js').then(()=>navigator.serviceWorker.ready).then(r=>{r.active.postMessage(1);document.title='ready'},e=>document.title=''+e)</script>",
            "/sw.js" to """onmessage=e=>e.waitUntil(Promise.allSettled([
                fetch('${url("cdn", "/with")}',{mode:'no-cors'}),fetch('${url("cdn", "/without")}',{mode:'no-cors',referrerPolicy:'no-referrer'}),fetch('/own')
            ]).then(()=>fetch('/end')))""",
        )
        val tab = open(url("a", "/p"))
        awaitTitle(tab, "ready")
        until("end") { server.hits("/end").isNotEmpty() }
        report("request for a service worker", server.hits("/sw.js").first().headers)
        assertEquals(emptyList<LocalServer.Request>(), server.requests.filter { it.host == "cdn" })
        assertEquals(1, server.hits("/own").size)
    }

    @Test fun rendererCrash() = with(bench()) {
        val tab = open(url("a", "/x"))
        onMain { tab.current!!.view.loadUrl("chrome://crash") }
        until("crash") { tab.notice is Notice.Crashed }
        onMain { tab.reload() }
        await(tab, url("a", "/x"))
        assertNull(onMain { tab.notice })
    }
}
