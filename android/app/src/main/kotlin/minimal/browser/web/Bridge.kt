package minimal.browser.web

import android.webkit.JavascriptInterface
import minimal.browser.core.Core
import org.json.JSONException
import org.json.JSONObject
import java.security.SecureRandom

/** A name that pages cannot guess. */
fun randomName() = "x" + SecureRandom().let { r -> CharArray(24) { ALPHABET[r.nextInt(ALPHABET.length)] }.concatToString() }
private const val ALPHABET = "abcdefghijklmnopqrstuvwxyz0123456789"

/**
 * What the page script of one WebView can call. Methods run on a thread of WebView, while the
 * script waits. Arguments are not to be trusted: at worst, they come from the page. In particular,
 * the page could claim here to be another one, so nothing of this may change what the user sees.
 */
class Bridge(private val core: Core, private val owner: Owner) {
    companion object {
        /** Pages can find it in empty frames. If it was not always the same, sites could tell that it is the same tab. */
        const val NAME = "browserBridge"
    }

    interface Owner {
        val url: String
        /** A document starts, in the page itself or in a frame. */
        fun documentStarted(href: String, origin: String)
        /** The policy of the page blocked something. */
        fun policyBlocked(url: String, directive: String)
        fun wasBlocked(url: String): Boolean
    }

    @JavascriptInterface
    fun frame(href: String?, origin: String?, top: String?): String? {
        if (href == null || origin == null || top == null) return null
        owner.documentStarted(href, origin)
        return core.frame(owner.url, href, origin, top)
    }

    @JavascriptInterface
    fun generic(href: String?, origin: String?, top: String?, found: String?): String? {
        if (href == null || origin == null || top == null || found == null) return null
        return core.generic(owner.url, href, origin, top, found)
    }

    @JavascriptInterface
    fun blocked(url: String?): Boolean = url != null && owner.wasBlocked(url)

    @JavascriptInterface
    fun report(json: String?) {
        if (json == null || json.length > 100_000) return
        try {
            val o = JSONObject(json)
            owner.policyBlocked(o.getString("url"), o.getString("directive"))
        } catch (_: JSONException) {
            // Nothing the user could do about it.
        }
    }
}
