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
class Bridge(private val core: Core, private val token: String, private val owner: Owner) {
    interface Owner {
        val url: String
        /** A document starts, in the page itself or in a frame. */
        fun documentStarted(href: String, origin: String)
        /** The policy of the page blocked something. */
        fun policyBlocked(url: String, directive: String)
        fun wasBlocked(url: String): Boolean
    }

    @JavascriptInterface
    fun frame(token: String?, href: String?, origin: String?, top: String?): String? {
        if (token != this.token || href == null || origin == null || top == null) return null
        owner.documentStarted(href, origin)
        return core.frame(owner.url, href, origin, top)
    }

    @JavascriptInterface
    fun generic(token: String?, href: String?, origin: String?, top: String?, found: String?): String? {
        if (token != this.token || href == null || origin == null || top == null || found == null) return null
        return core.generic(owner.url, href, origin, top, found)
    }

    @JavascriptInterface
    fun blocked(token: String?, url: String?): Boolean = token == this.token && url != null && owner.wasBlocked(url)

    @JavascriptInterface
    fun report(token: String?, json: String?) {
        if (token != this.token || json == null || json.length > 100_000) return
        try {
            val o = JSONObject(json)
            owner.policyBlocked(o.getString("url"), o.getString("directive"))
        } catch (_: JSONException) {
            // Nothing the user could do about it.
        }
    }
}
