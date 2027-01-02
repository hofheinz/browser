package minimal.browser

import android.annotation.SuppressLint
import android.os.Bundle
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.ServiceWorkerClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.webkit.CustomHeader
import androidx.webkit.ProfileStore
import androidx.webkit.WebStorageCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Behaviour of WebView that the design relies on but that is not guaranteed by documentation.
 * WebView updates itself, so this has to be checked again and again.
 */
@SuppressLint("RequiresFeature", "SetJavaScriptEnabled")
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
@RunWith(AndroidJUnit4::class)
class WebViewAssumptions {
    private val server = LocalServer()
    private val any = setOf("*")

    @Before fun up() {
        server.handler = { r ->
            when {
                r.file == "/blank" -> LocalServer.Response("<!doctype html><title>blank</title><body>blank")
                r.file == "/set.js" -> LocalServer.Response("window.${r.path.substringAfter('?')}=1", "text/javascript")
                else -> null
            }
        }
    }

    @After fun down() = server.close()

    private fun page(vararg pages: Pair<String, String>) {
        val fallback = server.handler
        val map = pages.toMap()
        server.handler = { r ->
            map[r.file]?.let {
                val type = when {
                    r.file.endsWith(".js") -> "text/javascript"
                    r.file.endsWith(".css") -> "text/css"
                    else -> "text/html; charset=utf-8"
                }
                LocalServer.Response(it, type)
            } ?: fallback(r)
        }
    }

    @Test fun aEnvironment() {
        val pkg = WebView.getCurrentWebViewPackage()
        report("environment", "WebView ${pkg?.packageName} ${pkg?.versionName}, Android ${android.os.Build.VERSION.SDK_INT}")
        val names = WebViewFeature::class.java.fields.filter { it.type == String::class.java }.map { it.get(null) as String }
        val (yes, no) = names.sorted().partition { runCatching { WebViewFeature.isFeatureSupported(it) }.getOrDefault(false) }
        yes.chunked(6).forEach { report("features yes", it.joinToString(" ")) }
        no.chunked(6).forEach { report("features no", it.joinToString(" ")) }
        repeat(4) {
            val t = System.nanoTime()
            Rig().use { rig ->
                val created = System.nanoTime()
                rig.load(server.url("a", "/blank"))
                report("environment", "new WebView ${(created - t) / 1_000_000} ms, first page ${(System.nanoTime() - created) / 1_000_000} ms")
            }
        }
    }

    /** What we get to see of each kind of request, to infer its type. */
    @Test fun requestHeaders() {
        val b = "http://b.localhost:${server.port}"
        page(
            "/kinds" to """<!doctype html><link rel=stylesheet href="$b/x.css"><link rel=preload as=script href="$b/preload.js">
                <link rel=preload as=font crossorigin href="$b/preload.woff2"><link rel=prefetch href="$b/prefetch"><link rel=icon href="$b/icon.png">
                <link rel=manifest href="/manifest.json">
                <style>@font-face{font-family:F;src:url($b/font.woff2)} body{font-family:F;background:url($b/bg.png)}</style>
                <script src="$b/script.js"></script><script src="$b/script-cors.js" crossorigin></script><script type=module src="$b/module.js"></script>
                <script src="/script1p.js"></script><script async src="$b/script-async"></script>
                <body>text<img src="$b/img.png"><img src="$b/img-cors.png" crossorigin><picture><source srcset="$b/srcset.webp"><img></picture>
                <iframe src="$b/frame"></iframe><video src="$b/video.mp4" preload=auto></video><audio src="$b/audio.mp3" preload=auto></audio><video><track default src="/track.vtt"></video>
                <object data="$b/object"></object><embed src="$b/embed"><svg><image href="$b/svgimage.png"/><use href="/sprite.svg#a"/></svg>
                <script>
                fetch("$b/fetch-cors").catch(()=>0); fetch("$b/fetch-nocors",{mode:"no-cors"}).catch(()=>0); fetch("/fetch1p");
                fetch("$b/fetch-post",{method:"POST",body:"x",mode:"no-cors"}).catch(()=>0); fetch("$b/fetch-put",{method:"PUT",body:"x"}).catch(()=>0);
                for(const u of ["$b/xhr","/xhr1p"]){const x=new XMLHttpRequest();x.open("GET",u);x.send()}
                navigator.sendBeacon("$b/beacon","x"); new Image().src="$b/new-image";
                try{new EventSource("$b/eventsource")}catch(e){} try{new Worker("/worker.js")}catch(e){} import("$b/import.js").catch(()=>0);
                try{new WebSocket("ws://b.localhost:${server.port}/websocket")}catch(e){}
                </script><a id=ping href="/blank" ping="$b/ping">x</a>""",
            "/worker.js" to "fetch('/from-worker');importScripts('/worker-import.js')",
        )
        Rig().use { rig ->
            val seen = ConcurrentLinkedQueue<String>()
            rig.intercept = { r ->
                seen += "${r.method} ${r.url.toString().substringAfter("//").replace(".localhost:${server.port}", "")} main=${r.isForMainFrame} ${r.requestHeaders.toSortedMap()}"
                null
            }
            rig.load(server.url("a", "/kinds"))
            Thread.sleep(5000)
            rig.eval("document.getElementById('ping').click()")
            Thread.sleep(2000)
            seen.sorted().forEach { report("intercepted", it) }
            server.requests.map { "${it.method} ${it.host}${it.path} accept=${it.headers["accept"]} dest=${it.headers["sec-fetch-dest"]} mode=${it.headers["sec-fetch-mode"]} origin=${it.headers["origin"]} referer=${it.headers["referer"]} xrw=${it.headers["x-requested-with"]}" }
                .sorted().forEach { report("server", it) }
            val first = server.hits("/kinds").first()
            report("server", "navigation headers: ${first.headers.toSortedMap()}")
        }
    }

    /** WebView runs document-start scripts when `<html>` already exists, unlike DevTools. */
    private val cspScript = """(()=>{const add=()=>{const h=document.createElement('head'),m=document.createElement('meta');
        m.httpEquiv='Content-Security-Policy';m.content="%s";h.append(m);document.documentElement.prepend(h);h.remove()};
        if(document.documentElement)add();else new MutationObserver((_,o)=>{if(document.documentElement){o.disconnect();add()}}).observe(document,{childList:true})})()"""

    @Test fun cspAtDocumentStartBlocksScripts() {
        val scripts = """<!doctype html><head><script>window.inline=1</script><script src="/set.js?own"></script>
            <script src="http://b.localhost:${server.port}/set.js?foreign"></script></head><body onload="window.handler=1">
            <script>window.bodyInline=1</script><iframe src="/inner"></iframe>"""
        page("/csp" to scripts, "/inner" to "<script>parent.inner=1</script><script src='/set.js?x'></script><script>if(window.x)parent.innerOwn=1</script>")
        val vars = "['inline','own','foreign','handler','bodyInline','inner','innerOwn'].filter(k=>window[k]).join()"
        val policies = mapOf(
            "script-src 'none'" to "",
            "script-src 'self'" to "own",
            "script-src http: https: blob: data: 'unsafe-eval'" to "own,foreign",
            "script-src 'self' 'unsafe-inline' 'unsafe-eval' blob: data:" to "inline,own,handler,bodyInline,inner,innerOwn",
            "worker-src 'none'" to "inline,own,foreign,handler,bodyInline,inner,innerOwn",
        )
        for ((policy, expected) in policies) {
            Rig { WebViewCompat.addDocumentStartJavaScript(it, cspScript.format(policy), any) }.use { rig ->
                rig.load(server.url("a", "/csp"))
                val got = rig.eval(vars)
                report("csp", "$policy -> $got, requests: ${rig.events.count { "set.js" in it }}")
                assertEquals(policy, expected, got)
            }
        }
    }

    /** Scripts chosen per site have to be registered while the navigation is already under way. */
    @Test fun scriptRegisteredDuringNavigationApplies() {
        page("/outer" to "<script>window.sawEarly=!!window.early</script><iframe src='http://b.localhost:${server.port}/inner'></iframe>",
            "/inner" to "<script>window.sawFrame=!!window.early;parent.postMessage(window.sawFrame,'*')</script>")
        Rig().use { rig ->
            var added = 0
            rig.intercept = { r ->
                if (r.url.path == "/outer" && r.isForMainFrame) onMain {
                    WebViewCompat.addDocumentStartJavaScript(rig.view, "window.early=1;window.addEventListener('message',e=>window.frameSaw=e.data)", setOf("http://a.localhost:${server.port}"))
                    added++
                }
                if (r.url.path == "/inner") onMain {
                    WebViewCompat.addDocumentStartJavaScript(rig.view, "window.early=1", setOf("http://b.localhost:${server.port}"))
                    added++
                }
                null
            }
            rig.load(server.url("a", "/outer"))
            rig.until("'frameSaw' in window")
            val got = rig.eval("window.sawEarly+','+window.frameSaw")
            report("late registration", "first page of a WebView: main,frame = $got, added $added")
            assertEquals("true,true", got)
        }
    }

    /** When exactly is a new document-start script still in time for a page? */
    @Test fun scriptRegistrationTiming() {
        page("/early" to "<!doctype html><html><head><script>window.saw=!!window.early</script></head><body><script>window.sawBody=!!window.early</script>",
            "/start" to "<a id=same href='/early?same'>x</a><a id=cross href='http://b.localhost:${server.port}/early?cross'>x</a><a id=redirect href='/hop'>x</a><form id=post method=post action='http://b.localhost:${server.port}/early?post'></form>")
        val fallback = server.handler
        server.handler = { r -> if (r.file == "/hop") LocalServer.Response(status = "302 Found", headers = listOf("Location" to "http://b.localhost:${server.port}/early?redirect")) else fallback(r) }
        fun Rig.register() = onMain { WebViewCompat.addDocumentStartJavaScript(view, "window.early=1", any) }
        fun Rig.result() = "head ${eval("window.saw")} body ${eval("window.sawBody")}"
        for (target in listOf("same", "cross", "redirect", "post")) for (moment in listOf("override", "intercept")) Rig().use { rig ->
            rig.load(server.url("a", "/start"))
            var done = false
            val once = { url: String -> if (!done && ("/early" in url || "/hop" in url && target != "redirect")) { done = true; rig.register() } }
            if (moment == "override") rig.override = { once(it.url.toString()); false } else rig.intercept = { once(it.url.toString()); null }
            rig.forgetFinished()
            onMain { rig.view.evaluateJavascript(if (target == "post") "document.getElementById('post').submit()" else "document.getElementById('$target').click()", null) }
            rig.awaitFinished(if (target == "same") server.url("a", "/early?same") else server.url("b", "/early?$target"))
            report("timing", "$target link, registered in $moment: called=$done ${rig.result()}")
        }
        Rig().use { rig ->
            rig.load(server.url("a", "/start"))
            rig.register()
            rig.load(server.url("b", "/early"))
            report("timing", "before loadUrl: ${rig.result()}")
            assertEquals("head true body true", rig.result())
        }
        for (moment in listOf("intercept", "onPageStarted")) Rig().use { rig ->
            rig.load(server.url("a", "/early")); rig.load(server.url("b", "/start"))
            if (moment == "intercept") rig.intercept = { if (it.isForMainFrame) rig.register(); null }
            else rig.started = { rig.view.evaluateJavascript("window.early=1", null) }
            rig.forgetFinished()
            onMain { rig.view.goBack() }
            rig.awaitFinished(server.url("a", "/early"))
            report("timing", "going back, $moment: ${rig.result()}")
        }
        repeat(5) {
            Rig().use { rig ->
                rig.load(server.url("a", "/start"))
                rig.started = { rig.view.evaluateJavascript("window.early=1", null) }
                rig.load(server.url("b", "/early"))
                report("timing", "evaluateJavascript in onPageStarted: ${rig.result()}")
            }
        }
    }

    @Test fun javaScriptSettingDuringNavigation() {
        page("/js" to "<title>off</title><script>document.title='on'</script><noscript><title>noscript</title></noscript><a id=l href='/js?2'>x</a>")
        fun title(rig: Rig) = onMain { rig.view.title }
        for (moment in listOf("before load", "in shouldInterceptRequest")) Rig().use { rig ->
            rig.load(server.url("a", "/js"))
            assertEquals("on", title(rig))
            if (moment == "before load") onMain { rig.view.settings.javaScriptEnabled = false }
            else rig.intercept = { r -> if (r.isForMainFrame) onMain { rig.view.settings.javaScriptEnabled = false }; null }
            rig.load(server.url("b", "/js"))
            report("javascript off", "$moment: title is '${title(rig)}'")
            report("javascript off", "evaluateJavascript then returns ${rig.eval("1+1")}")
            // And on again, on the way back.
            rig.intercept = { r -> if (r.isForMainFrame) onMain { rig.view.settings.javaScriptEnabled = true }; null }
            rig.forgetFinished()
            onMain { rig.view.goBack() }
            rig.awaitFinished(server.url("a", "/js"))
            report("javascript off", "$moment: after going back to a site with JavaScript: '${title(rig)}'")
        }
        Rig().use { rig ->
            rig.override = { r -> onMain { rig.view.settings.javaScriptEnabled = r.url.host != "b.localhost" }; false }
            rig.load(server.url("a", "/js"))
            onMain { rig.view.evaluateJavascript("location='${server.url("b", "/js")}'", null) }
            rig.awaitFinished(server.url("b", "/js"))
            report("javascript off", "in shouldOverrideUrlLoading: title is '${title(rig)}'")
        }
        Rig { WebViewCompat.addDocumentStartJavaScript(it, "document.addEventListener('DOMContentLoaded',()=>document.title='injected')", any); it.settings.javaScriptEnabled = false }.use { rig ->
            rig.load(server.url("a", "/js"))
            report("javascript off", "document-start script with JavaScript off: title '${title(rig)}'")
        }
    }

    @Test fun profilesSeparateCookies() {
        assumeTrue(WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE))
        page("/js" to "<script>document.cookie='js=1';localStorage.ls=1</script>")
        val fallback = server.handler
        server.handler = { r ->
            if (r.file == "/cookie") LocalServer.Response("<script>document.cookie='js=1'</script>", "text/html", "Set-Cookie" to "http=1; Max-Age=1000") else fallback(r)
        }
        onMain { ProfileStore.getInstance().getOrCreateProfile("nocookies").cookieManager.setAcceptCookie(false) }
        val url = server.url("prof", "/cookie")
        Rig("nocookies").use { rig ->
            rig.load(url); rig.load(url)
            val js = rig.eval("document.cookie")
            val sent = server.hits("/cookie").last().headers["cookie"]
            val stored = onMain { ProfileStore.getInstance().getProfile("nocookies")!!.cookieManager.getCookie(url) }
            report("profiles", "cookies refused: document.cookie='$js' sent=$sent stored=$stored navigator.cookieEnabled=${rig.eval("navigator.cookieEnabled")}")
            assertEquals("", js); assertEquals(null, sent); assertEquals(null, stored)
        }
        Rig().use { rig ->
            rig.load(url); rig.load(url)
            assertEquals("js=1; http=1", rig.eval("document.cookie.split('; ').sort().reverse().join('; ')"))
        }
        Rig("c-other").use { rig ->
            rig.load(server.url("prof", "/js"))
            assertEquals("js=1", rig.eval("document.cookie"))
        }
        report("profiles", "default accepts: ${CookieManager.getInstance().acceptCookie()}, names ${onMain { ProfileStore.getInstance().allProfileNames }}")
        // Cookies already present must not leak into a tab that refuses cookies.
        onMain { ProfileStore.getInstance().getProfile("nocookies")!!.cookieManager.apply { setAcceptCookie(true); setCookie(url, "old=1") } }
        onMain { ProfileStore.getInstance().getProfile("nocookies")!!.cookieManager.setAcceptCookie(false) }
        Rig("nocookies").use { rig ->
            rig.load(url)
            report("profiles", "existing cookie with cookies refused: js='${rig.eval("document.cookie")}' sent=${server.hits("/cookie").last().headers["cookie"]}")
        }
        val deleted = runCatching { onMain { ProfileStore.getInstance().deleteProfile("c-other") } }
        report("profiles", "delete used profile: $deleted")
    }

    @Test fun thirdPartyCookies() {
        val b = "http://b.localhost:${server.port}"
        val fallback = server.handler
        server.handler = { r ->
            when (r.file) {
                "/top" -> LocalServer.Response("<iframe src='$b/third'></iframe><img src='$b/pixel'>")
                "/third", "/pixel" -> LocalServer.Response("<script>document.cookie='tpjs=1; SameSite=None; Secure'; try{localStorage.tp=(+localStorage.tp||0)+1}catch(e){}</script>", "text/html", "Set-Cookie" to "tp=1; Path=/; SameSite=None; Secure", "Set-Cookie" to "chips=1; Path=/; SameSite=None; Secure; Partitioned")
                else -> fallback(r)
            }
        }
        for (accept in listOf(false, true)) Rig { CookieManager.getInstance().setAcceptThirdPartyCookies(it, accept) }.use { rig ->
            CookieManager.getInstance().setCookie("$b/", "first=1; SameSite=None; Secure")
            repeat(2) { rig.load(server.url("a", "/top")); Thread.sleep(500) }
            report("third-party cookies", "accept=$accept: frame ${server.hits("/third").last().headers["cookie"]}, image ${server.hits("/pixel").last().headers["cookie"]}")
            if (!accept) assertTrue("first=1" !in server.hits("/pixel").last().headers["cookie"].orEmpty())
            rig.load(server.url("b", "/blank"))
            report("third-party cookies", "  localStorage written by the frame, read as first party: ${rig.eval("localStorage.tp")}")
        }
    }

    @Test fun deletesOneSite() {
        assumeTrue(WebViewFeature.isFeatureSupported(WebViewFeature.DELETE_BROWSING_DATA))
        page("/store" to """<script>document.cookie='c=1;max-age=1000';localStorage.l=1;sessionStorage.s=1;
            const o=indexedDB.open('db',1);o.onupgradeneeded=()=>o.result.createObjectStore('s');o.onsuccess=()=>{o.result.close();caches.open('x').then(c=>c.put('/k',new Response('v'))).then(()=>window.stored=1)}</script>""",
            "/look" to """<script>(async()=>{const d=(await indexedDB.databases()).map(d=>d.name),k=await caches.keys();window.found='cookie='+document.cookie+' ls='+localStorage.l+' idb='+d+' caches='+k})()</script>""")
        val hosts = listOf("one.del", "two.del", "keep")
        for (h in hosts) Rig().use { rig -> rig.load(server.url(h, "/store")); assertTrue(rig.until("window.stored==1")) }
        for (domain in listOf("del.localhost", "one.del.localhost", "http://one.del.localhost:${server.port}")) {
            val latch = CountDownLatch(1)
            val r = runCatching { onMain { WebStorageCompat.deleteBrowsingDataForSite(android.webkit.WebStorage.getInstance(), domain) { latch.countDown() } } }
            report("delete site", "'$domain' -> $r, done ${latch.await(20, TimeUnit.SECONDS)}")
            for (h in hosts) Rig().use { rig ->
                rig.load(server.url(h, "/look"))
                rig.until("!!window.found")
                report("delete site", "  $h: ${rig.eval("window.found")}")
            }
        }
    }

    @Test fun requestedWithHeader() {
        Rig().use { rig ->
            rig.load(server.url("x", "/blank"))
            report("X-Requested-With", "default: ${server.hits("/blank").last().headers["x-requested-with"]}")
            onMain { rig.view.loadUrl(server.url("x", "/blank?2"), mapOf("X-Requested-With" to "")) }
            rig.awaitFinished(server.url("x", "/blank?2"))
            report("X-Requested-With", "loadUrl with empty extra header: '${server.hits("/blank").last().headers["x-requested-with"]}'")
        }
        val supported = WebViewFeature.isFeatureSupported(WebViewFeature.CUSTOM_REQUEST_HEADERS)
        report("X-Requested-With", "custom headers supported: $supported")
        if (supported && WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) for (value in listOf("", "XMLHttpRequest")) {
            val profile = onMain { ProfileStore.getInstance().getOrCreateProfile("header${value.length}") }
            val r = runCatching { onMain { profile.addCustomHeader(CustomHeader("X-Requested-With", value, any)) } }
            page("/sub" to "<img src='/subimage'>")
            Rig("header${value.length}").use { rig ->
                rig.load(server.url("x", "/sub"))
                report("X-Requested-With", "custom header '$value': $r -> page '${server.hits("/sub").last().headers["x-requested-with"]}' image '${server.hits("/subimage").lastOrNull()?.headers?.get("x-requested-with")}'")
            }
        }
        onMain { report("user agent", android.webkit.WebSettings.getDefaultUserAgent(androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext)) }
    }

    @Test fun stateMovesToNewWebView() {
        page("/one" to "<title>one</title><body style='height:9000px'>one", "/two" to "<title>two</title>two", "/three" to "<title>three</title>three")
        val bundle = Bundle()
        Rig().use { rig ->
            for (p in listOf("/one", "/two", "/three")) rig.load(server.url("s", p))
            onMain { rig.view.goBack() }
            rig.awaitFinished(server.url("s", "/two"))
            onMain { rig.view.saveState(bundle) }
        }
        report("state", "bundle of ${bundle.keySet()}")
        val profile = if (WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) "c-moved" else null
        Rig(profile).use { rig ->
            val list = onMain { rig.view.restoreState(bundle) }
            report("state", "restored ${list?.size} entries at ${list?.currentIndex}")
            rig.awaitFinished(server.url("s", "/two"))
            assertEquals(3, list?.size)
            onMain { rig.view.goBack() }
            rig.awaitFinished(server.url("s", "/one"))
            assertEquals("one", onMain { rig.view.title })
            assertTrue(onMain { rig.view.canGoForward() })
        }
        // Moving a tab whose next page needs another configuration: restore, but load something else.
        Rig(profile).use { rig ->
            val before = server.requests.size
            onMain { rig.view.restoreState(bundle); rig.view.loadUrl(server.url("t", "/three")) }
            rig.awaitFinished(server.url("t", "/three"))
            val entries = onMain { rig.view.copyBackForwardList().let { l -> (0 until l.size).map { l.getItemAtIndex(it).url.substringAfter("//") } } }
            report("state", "restore + load: history $entries, requests ${server.requests.drop(before)}")
        }
    }

    @Test fun redirectsAndPosts() {
        val b = "http://b.localhost:${server.port}"
        val fallback = server.handler
        server.handler = { r ->
            fun to(url: String, status: String = "302 Found") = LocalServer.Response(status = status, headers = listOf("Location" to url))
            when (r.file) {
                "/page" -> LocalServer.Response("<script src='/hop'></script><form id=f method=post action='$b/posted'><input name=q value=1></form>")
                "/hop" -> to("$b/set.js?redirected")
                "/nav" -> to("$b/blank?nav")
                "/posted" -> LocalServer.Response("posted")
                "/form307" -> LocalServer.Response("<form id=f method=post action='/hop307'><input name=q value=1></form>")
                "/hop307" -> to("$b/posted", "307 Temporary Redirect")
                else -> fallback(r)
            }
        }
        Rig().use { rig ->
            rig.load(server.url("a", "/page"))
            report("redirect", "script ran: ${rig.eval("window.redirected")}; seen ${rig.events.filter { "intercept" in it }}")
            rig.events.clear()
            onMain { rig.view.evaluateJavascript("document.getElementById('f').submit()", null) }
            rig.awaitFinished("$b/posted")
            report("post", "cross-site form: ${rig.events}")
            rig.events.clear()
            rig.load(server.url("a", "/form307"))
            rig.events.clear()
            onMain { rig.view.evaluateJavascript("document.getElementById('f').submit()", null) }
            rig.awaitFinished("$b/posted")
            report("post", "307 to another site: ${rig.events}")
            rig.events.clear()
            rig.load(server.url("a", "/nav"), "$b/blank?nav")
            report("redirect", "loadUrl to redirect: ${rig.events}")
            rig.load(server.url("a", "/blank"))
            rig.events.clear()
            onMain { rig.view.evaluateJavascript("location='/nav'", null) }
            rig.awaitFinished("$b/blank?nav")
            report("redirect", "page navigates to redirect: ${rig.events}")
        }
    }

    /** Blocking the main frame's request keeps the old page or shows ours, but never contacts the server. */
    @Test fun blockedRequests() {
        page("/frames" to "<iframe id=i src='http://b.localhost:${server.port}/blank'></iframe><img src='/img' onerror='window.imgError=1'><script src='/set.js?a' onerror='window.scriptError=1'></script>")
        val empty = { WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), "".byteInputStream()) }
        Rig().use { rig ->
            rig.intercept = { r -> if (r.isForMainFrame) null else empty() }
            rig.load(server.url("a", "/frames"))
            report("blocked", "errors img=${rig.eval("window.imgError")} script=${rig.eval("window.scriptError")}; reached server: ${server.requests.map { it.path }}")
            assertEquals(1, server.requests.size)
        }
        Rig().use { rig ->
            rig.load(server.url("a", "/blank"))
            rig.events.clear()
            rig.intercept = { r -> if (r.isForMainFrame) WebResourceResponse("text/html", "utf-8", 403, "Blocked", emptyMap(), "<title>stop</title>".byteInputStream()) else null }
            rig.load(server.url("b", "/blank?blocked"))
            report("blocked", "main frame: ${rig.events} title ${onMain { rig.view.title }} origin ${rig.eval("location.origin")}")
        }
    }

    @Test fun serviceWorkers() {
        page("/sw" to """<script>navigator.serviceWorker.register('/sw.js').then(()=>navigator.serviceWorker.ready).then(()=>window.ready=1).catch(e=>window.ready=''+e)</script>""",
            "/sw.js" to "self.addEventListener('install',e=>{skipWaiting();e.waitUntil(fetch('/from-sw').catch(()=>0))});self.addEventListener('activate',e=>e.waitUntil(clients.claim()));self.addEventListener('fetch',e=>{if(e.request.url.includes('via'))e.respondWith(fetch('http://b.localhost:${server.port}/forwarded'))})")
        for (name in listOf(null, "c-sw")) {
            if (name != null && !WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) continue
            val seen = ConcurrentLinkedQueue<String>()
            onMain {
                val controller = name?.let { ProfileStore.getInstance().getOrCreateProfile(it).serviceWorkerController }
                    ?: android.webkit.ServiceWorkerController.getInstance()
                controller.setServiceWorkerClient(object : ServiceWorkerClient() {
                    override fun shouldInterceptRequest(request: WebResourceRequest): WebResourceResponse? {
                        seen += "${request.describe()} ${request.requestHeaders.toSortedMap()}"
                        return null
                    }
                })
            }
            Rig(name).use { rig ->
                rig.load(server.url("sw", "/sw"))
                rig.until("!!window.ready")
                rig.eval("fetch('/via').catch(()=>0)&&1")
                Thread.sleep(1500)
                report("service worker", "profile $name: ready=${rig.eval("window.ready")}")
                seen.forEach { report("service worker", it) }
            }
        }
    }

    @Test fun webSocketsFollowCsp() {
        page("/ws" to "<script>try{const w=new WebSocket('ws://b.localhost:${server.port}/socket');w.onerror=()=>window.err=1}catch(e){window.err=2}</script>")
        for (policy in listOf("default-src *", "connect-src http: https:", "connect-src *.a.localhost:* a.localhost:*")) {
            val before = server.hits("/socket").size
            Rig { WebViewCompat.addDocumentStartJavaScript(it, cspScript.format("$policy 'unsafe-inline'".replace("connect-src http: https: 'unsafe-inline'", "connect-src http: https:").replace("a.localhost:* 'unsafe-inline'", "a.localhost:*")), any) }.use { rig ->
                rig.load(server.url("a", "/ws"))
                rig.until("!!window.err")
                report("websocket", "$policy -> reached server ${server.hits("/socket").size - before}, intercepted ${rig.events.count { "socket" in it && "intercept" in it }}")
            }
        }
    }

    /** The JavaScript setting has to follow the page even if a form is sent to another site. */
    @Test fun javaScriptSettingDuringPost() {
        page("/form" to "<form id=f method=post action='http://b.localhost:${server.port}/js'><button id=b>x</button></form>", "/js" to "<title>off</title><script>document.title='on'</script>")
        for (on in listOf(true, false)) Rig { it.settings.javaScriptEnabled = true }.use { rig ->
            rig.load(server.url("a", "/form"))
            rig.intercept = { r -> if (r.isForMainFrame) onMain { rig.view.settings.javaScriptEnabled = on }; null }
            rig.forgetFinished()
            onMain { rig.view.evaluateJavascript("document.getElementById('f').submit()", null) }
            rig.awaitFinished(server.url("b", "/js"))
            report("javascript off", "POST with JavaScript $on: ${onMain { rig.view.title }}, method ${server.hits("/js").last().method}")
            assertEquals(if (on) "on" else "off", onMain { rig.view.title })
        }
    }

    /** Object for the fixed script. Methods are called on a background thread while the page waits. */
    private class Bridge(val answer: (String) -> String) {
        val calls = ConcurrentLinkedQueue<String>()
        @Volatile var thread = ""

        @JavascriptInterface fun get(token: String, frame: String): String {
            thread = Thread.currentThread().name
            if (token != "secret") return "wrong token".also { calls += "wrong token" }
            calls += frame
            return answer(frame)
        }
    }

    /**
     * One script for all pages, registered when the WebView is created, that asks the app
     * synchronously what to do in this frame. This has to work for every way to create a frame.
     */
    private val fixedScript = """(()=>{const b=window.appBridge;delete window.appBridge;const t=performance.now();
        let top='';try{const a=location.ancestorOrigins;top=a.length?a[a.length-1]:''}catch(e){}
        const r=b?b.get('secret',[location.href,self.origin,top].join(' ')):'no bridge';window.answer=r;window.took=performance.now()-t;
        const deny=()=>{throw new DOMException('Denied','SecurityError')};
        Object.defineProperty(window,'localStorage',{get:deny,configurable:false});
        if(document.documentElement){const s=new CSSStyleSheet();s.replaceSync('p{display:none!important}');document.adoptedStyleSheets=[s]}
        })()"""

    private fun bridged(answer: (String) -> String): Pair<Rig, Bridge> {
        val bridge = Bridge(answer)
        return Rig {
            it.addJavascriptInterface(bridge, "appBridge")
            WebViewCompat.addDocumentStartJavaScript(it, fixedScript, any)
        } to bridge
    }

    private val probe = "<script>window.saw=window.answer;window.left=typeof appBridge</script>"

    @Test fun fixedScriptInEveryNavigation() {
        page("/start" to "<!doctype html>$probe<p>x</p><a id=same href='/end?same'>x</a><a id=cross href='http://b.localhost:${server.port}/end?cross'>x</a><a id=redirect href='/hop'>x</a><form id=post method=post action='http://b.localhost:${server.port}/end?post'></form>",
            "/end" to "<!doctype html>$probe<p>x</p>")
        val fallback = server.handler
        server.handler = { r -> if (r.file == "/hop") LocalServer.Response(status = "302 Found", headers = listOf("Location" to "http://b.localhost:${server.port}/end?redirect")) else fallback(r) }
        val (rig, bridge) = bridged { "for ${it.substringBefore(' ')}" }
        rig.use {
            for (target in listOf("same", "cross", "redirect", "post")) {
                rig.load(server.url("a", "/start"))
                rig.forgetFinished()
                onMain { rig.view.evaluateJavascript(if (target == "post") "document.getElementById('post').submit()" else "document.getElementById('$target').click()", null) }
                val end = if (target == "same") server.url("a", "/end?same") else server.url("b", "/end?$target")
                rig.awaitFinished(end)
                report("fixed script", "$target: head saw ${rig.eval("window.saw")}, bridge left: ${rig.eval("window.left")}, p hidden: ${rig.eval("getComputedStyle(document.querySelector('p')).display")}")
                assertEquals("for $end", rig.eval("window.saw"))
            }
            rig.load(server.url("a", "/start?1"))
            rig.load(server.url("b", "/end?2"))
            rig.forgetFinished()
            onMain { rig.view.goBack() }
            rig.awaitFinished(server.url("a", "/start?1"))
            assertEquals("for ${server.url("a", "/start?1")}", rig.eval("window.saw"))
            report("fixed script", "answers on thread ${bridge.thread}")
        }
    }

    private val inner = "$probe<script>let d;try{localStorage.x=1;d='BYPASS'}catch(e){d='denied'};parent.postMessage([document.title||location.href,window.saw,window.left,d].join(' | '),'*')</script>"

    @Test fun fixedScriptInFrames() {
        page("/inner" to "<!doctype html><title>cross</title>$inner", "/innersame" to "<!doctype html><title>same</title>$inner",
            "/frames" to """<!doctype html>$probe<script>window.got=[];onmessage=e=>got.push(e.data)</script><body>
                <iframe src="http://b.localhost:${server.port}/inner"></iframe><iframe src="/innersame"></iframe>
                <iframe srcdoc="<title>srcdoc</title>${inner.replace("\"", "&quot;")}"></iframe>
                <iframe sandbox="allow-scripts" srcdoc="<title>sandboxed srcdoc</title>${inner.replace("\"", "&quot;")}"></iframe>
                <iframe sandbox="allow-scripts" src="/innersame?sandboxed"></iframe>
                <iframe src="data:text/html,<title>data</title>${inner.replace("\"", "&quot;")}"></iframe>""")
        val (rig, bridge) = bridged { "ok" }
        rig.use {
            rig.load(server.url("a", "/frames"))
            Thread.sleep(1000)
            rig.eval("got.join(' ;; ')").split(" ;; ").sorted().forEach { report("fixed script in frames", it) }
            bridge.calls.forEach { report("fixed script in frames", "asked: ${it.take(200)}") }
        }
    }

    /** Frames that a page accesses in the same moment it creates them. */
    @Test fun fixedScriptInImmediateFrames() {
        val frames = listOf(
            "about:blank" to "const f=document.createElement('iframe');document.body.append(f)",
            "inserted again" to "const f=document.createElement('iframe');document.body.append(f);f.remove();document.body.append(f)",
            "javascript:" to "const f=document.createElement('iframe');f.src='javascript:1';document.body.append(f)",
            "written" to "const f=document.createElement('iframe');document.body.append(f);f.contentDocument.open();f.contentDocument.write('<p>x');f.contentDocument.close()",
            "blob" to "const f=document.createElement('iframe');f.src=URL.createObjectURL(new Blob(['<p>x'],{type:'text/html'}));document.body.append(f)",
            "with source" to "const f=document.createElement('iframe');f.src='/innersame';document.body.append(f)",
            "insertAdjacentHTML" to "document.body.insertAdjacentHTML('beforeend','<iframe id=ih></iframe>');const f=document.getElementById('ih')",
            "object" to "document.body.insertAdjacentHTML('beforeend','<object id=ob data=\"/innersame?object\"></object>');const f=document.getElementById('ob')",
            "window.open" to "const f={contentWindow:window.open('about:blank')}",
        )
        page("/innersame" to "<!doctype html><p>x", *frames.mapIndexed { i, (_, code) ->
            "/immediate$i" to """<!doctype html><body><script>$code;const w=f.contentWindow;let d;try{w.localStorage.y=1;d='BYPASS'}catch(e){d='denied'}
                window.result=[w.answer,typeof w.appBridge,d].join(' | ')</script>"""
        }.toTypedArray())
        frames.forEachIndexed { i, (name, _) ->
            val (rig, bridge) = bridged { "ok" }
            rig.use {
                runCatching { rig.load(server.url("a", "/immediate$i")) }
                Thread.sleep(300)
                report("immediate frame", "$name: ${rig.eval("window.result")}, asked ${bridge.calls.size} times, gone: ${"renderer gone" in rig.events}")
            }
        }
    }

    @Test fun fixedScriptWithStrictPolicy() {
        page("/strict" to "<!doctype html><meta charset=utf-8><p>x</p>")
        val fallback = server.handler
        server.handler = { r -> if (r.file == "/strict") LocalServer.Response("<!doctype html><p>x</p>", "text/html", "Content-Security-Policy" to "default-src 'none'; require-trusted-types-for 'script'; trusted-types 'none'") else fallback(r) }
        val big = "x".repeat(200_000)
        val (rig, _) = bridged { big }
        rig.use {
            repeat(4) {
                rig.load(server.url("a", "/strict?$it"))
                report("fixed script", "strict policy: ${rig.eval("window.answer.length")} characters in ${rig.eval("window.took")} ms, p hidden: ${rig.eval("getComputedStyle(document.querySelector('p')).display")}")
            }
            assertEquals("none", rig.eval("getComputedStyle(document.querySelector('p')).display"))
        }
        val (small, _) = bridged { "x" }
        small.use {
            repeat(4) {
                small.load(server.url("a", "/strict?$it"))
                report("fixed script", "one character in ${small.eval("window.took")} ms")
            }
        }
    }

    @Test fun popups() {
        page("/opener" to "<a id=l target=_blank href='http://b.localhost:${server.port}/blank?target'>x</a>")
        Rig { it.settings.setSupportMultipleWindows(true); it.settings.javaScriptCanOpenWindowsAutomatically = true }.use { rig ->
            rig.load(server.url("a", "/opener"))
            for (js in listOf("window.open('http://b.localhost:${server.port}/blank?open')", "document.getElementById('l').click()")) {
                rig.events.clear()
                Rig().use { child ->
                    rig.newWindow = { child.view }
                    onMain { rig.view.evaluateJavascript(js, null) }
                    Thread.sleep(2000)
                    report("popup", "$js: opener ${rig.events.filter { "window" in it }}, child ${child.events}")
                }
            }
            if (WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) Rig("c-popup").use { child ->
                rig.newWindow = { child.view }
                val r = runCatching { onMain { rig.view.evaluateJavascript("window.open('/blank?other')", null) }; Thread.sleep(2000) }
                report("popup", "into another profile: $r ${child.events}")
            }
        }
    }

    @Test fun workersFollowCsp() {
        page("/w" to "<script>try{const w=new Worker('/w.js');w.onmessage=()=>window.r='ran';w.onerror=()=>window.r='error'}catch(e){window.r='threw'}; navigator.serviceWorker.register('/w.js').then(()=>window.s='registered',e=>window.s=e.name)</script>", "/w.js" to "self.postMessage&&postMessage(1)")
        for (policy in listOf("default-src *  'unsafe-inline'", "worker-src 'none'")) Rig { WebViewCompat.addDocumentStartJavaScript(it, cspScript.format(policy), any) }.use { rig ->
            rig.load(server.url("wk" + policy.length, "/w"))
            rig.until("!!window.r&&!!window.s", 5)
            report("workers", "$policy -> worker ${rig.eval("window.r")}, service worker ${rig.eval("window.s")}")
        }
    }
}
