package minimal.browser

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.util.Log
import android.webkit.ConsoleMessage
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.test.platform.app.InstrumentationRegistry
import androidx.webkit.WebViewCompat
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** Lines with this tag are collected as the bench report. */
const val BENCH = "BENCH"

fun report(topic: String, text: Any?) = "$text".lines().forEach { Log.i(BENCH, "$topic: $it") }

private val main = Handler(Looper.getMainLooper())

fun <T> onMain(block: () -> T): T {
    if (Looper.myLooper() == Looper.getMainLooper()) return block()
    val task = FutureTask(block)
    main.post(task)
    return task.get(60, TimeUnit.SECONDS)
}

/** A bare WebView with recorded callbacks. */
@SuppressLint("SetJavaScriptEnabled")
class Rig(profile: String? = null, setup: (WebView) -> Unit = {}) : AutoCloseable {
    val events = ConcurrentLinkedQueue<String>()
    private val finished = LinkedBlockingQueue<String>()

    /** Called on a background thread; `null` lets the request through. */
    @Volatile var intercept: (WebResourceRequest) -> WebResourceResponse? = { null }
    @Volatile var override: (WebResourceRequest) -> Boolean = { false }
    var started: () -> Unit = {}
    var newWindow: (() -> WebView)? = null

    val view: WebView = onMain {
        WebView(InstrumentationRegistry.getInstrumentation().targetContext).apply {
            if (profile != null) WebViewCompat.setProfile(this, profile)
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            layout(0, 0, 1080, 1920)
            webViewClient = object : WebViewClient() {
                override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                    events += "intercept ${request.describe()}"
                    return intercept(request)
                }

                override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                    events += "override ${request.describe()} redirect=${request.isRedirect}"
                    return override(request)
                }

                override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
                    events += "started $url"
                    started()
                }

                override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                    events += "renderer gone"
                    report("renderer", "gone, crashed: ${detail.didCrash()}, showing ${view.url}")
                    return true
                }

                override fun onPageCommitVisible(view: WebView, url: String) {
                    events += "visible $url"
                }

                override fun onPageFinished(view: WebView, url: String) {
                    events += "finished $url"
                    finished += url
                }
            }
            webChromeClient = object : WebChromeClient() {
                override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message): Boolean {
                    events += "window gesture=$isUserGesture"
                    val target = newWindow?.invoke() ?: return false
                    (resultMsg.obj as WebView.WebViewTransport).webView = target
                    resultMsg.sendToTarget()
                    return true
                }

                override fun onConsoleMessage(message: ConsoleMessage): Boolean {
                    events += "console ${message.message()}"
                    return true
                }
            }
            setup(this)
        }
    }

    fun load(url: String, wait: String = url) {
        finished.clear()
        onMain { view.loadUrl(url) }
        awaitFinished(wait)
    }

    fun awaitFinished(url: String) {
        val end = System.nanoTime() + 60_000_000_000
        while (true) {
            val done = finished.poll(end - System.nanoTime(), TimeUnit.NANOSECONDS)
                ?: throw AssertionError("not finished: $url\n${events.joinToString("\n")}")
            if (done == url) return
        }
    }

    fun forgetFinished() = finished.clear()

    /** Evaluates an expression and returns its JSON text. */
    fun eval(js: String): String {
        val latch = CountDownLatch(1)
        var result = "timeout"
        onMain {
            view.evaluateJavascript("(function(){try{return ($js)}catch(e){return 'throws '+e.name}})()") {
                result = it
                latch.countDown()
            }
        }
        latch.await(30, TimeUnit.SECONDS)
        return result.removeSurrounding("\"").replace("\\\"", "\"")
    }

    /** Waits until an expression is `true`. */
    fun until(js: String, seconds: Int = 15): Boolean {
        repeat(seconds * 10) {
            if (eval(js) == "true") return true
            Thread.sleep(100)
        }
        return false
    }

    override fun close() = onMain { view.destroy() }
}

fun WebResourceRequest.describe() = "$method $url${if (isForMainFrame) " main" else ""}${if (hasGesture()) " gesture" else ""}"
