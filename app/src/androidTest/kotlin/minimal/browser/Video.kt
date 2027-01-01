package minimal.browser

import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import minimal.browser.ui.MainActivity
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Temporary: what stops videos? */
@RunWith(AndroidJUnit4::class)
class Video {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val automation = instrumentation.uiAutomation
    private val app = instrumentation.targetContext.applicationContext as App
    private val core get() = app.core

    private fun eval(js: String): String {
        val latch = CountDownLatch(1)
        var result = ""
        onMain { app.browser.current?.current?.view?.evaluateJavascript(js) { result = it; latch.countDown() } }
        latch.await(10, TimeUnit.SECONDS)
        return result
    }

    private fun screenshot(name: String) {
        val folder = File(instrumentation.targetContext.getExternalFilesDir(null), "screenshots").apply { mkdirs() }
        val full = automation.takeScreenshot() ?: return
        val small = Bitmap.createScaledBitmap(full.copy(Bitmap.Config.ARGB_8888, false), full.width / 3, full.height / 3, true)
        File(folder, "$name.jpg").outputStream().use { small.compress(Bitmap.CompressFormat.JPEG, 60, it) }
    }

    private val look = """(()=>{const v=document.querySelector('video'),p=document.querySelector('.html5-video-player');
        const r=v?.getBoundingClientRect();
        return JSON.stringify({title:document.title,url:location.href,
        video:v&&{paused:v.paused,ready:v.readyState,net:v.networkState,at:v.currentTime,muted:v.muted,error:v.error?.message,src:v.src.slice(0,40),rect:[r.x,r.y,r.width,r.height]},
        player:p?.className,response:typeof ytInitialPlayerResponse!='undefined'&&ytInitialPlayerResponse?.playabilityStatus?.status,
        reason:typeof ytInitialPlayerResponse!='undefined'&&ytInitialPlayerResponse?.playabilityStatus?.reason,
        text:document.body?.innerText.slice(0,400)})})()"""

    private fun tapPlayer() {
        val (x, y) = onMain {
            val view = app.browser.current!!.current!!.view
            val at = IntArray(2).also(view::getLocationOnScreen)
            at[0] + view.width / 2f to at[1] + view.width * 0.42f
        }
        val down = SystemClock.uptimeMillis()
        for ((action, delay) in listOf(MotionEvent.ACTION_DOWN to 0L, MotionEvent.ACTION_UP to 60L)) {
            SystemClock.sleep(delay)
            val e = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0).apply { source = InputDevice.SOURCE_TOUCHSCREEN }
            automation.injectInputEvent(e, true)
            e.recycle()
        }
    }

    private fun variant(name: String, rules: String, trusted: Boolean = false, url: String = "https://m.youtube.com/watch?v=aqz-KE-bpKQ") {
        core.setRulesText(rules)
        core.set("trusted", "youtube.com", if (trusted) true else null)
        app.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).setClass(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        for (step in 1..3) {
            Thread.sleep(12_000)
            report(name, "$step ${eval(look)}")
            screenshot("$name-$step")
            if (step < 3) tapPlayer()
        }
        onMain {
            for (e in app.browser.current!!.current!!.record.log.toList()) if (e.blocked) report(name, "blocked ${e.kind} ${e.url.take(160)} ${e.reason?.text}")
            app.browser.run { tabs.toList().forEach { close(it) } }
        }
        Thread.sleep(1000)
    }

    @Test fun variants() {
        app.startActivity(Intent(Intent.ACTION_MAIN).setClass(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        Thread.sleep(3000)
        val done = CountDownLatch(1)
        onMain { app.updateLists(true) { done.countDown() } }
        done.await(180, TimeUnit.SECONDS)
        core.compile()
        variant("default", "")
        variant("autoplay", "no-autoplay: youtube.com false")
        variant("unfiltered", "", trusted = true)
        variant("free", "no-autoplay: youtube.com false", trusted = true)
        variant("storage", "no-autoplay: youtube.com false\ncookies: youtube.com allow\nstorage: youtube.com allow\n3p-cookies: youtube.com allow", trusted = true)
        variant("home", "", url = "https://m.youtube.com/results?search_query=big+buck+bunny")
    }
}
