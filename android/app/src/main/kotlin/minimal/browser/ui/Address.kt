package minimal.browser.ui

import minimal.browser.web.Segment
import minimal.browser.web.isWeb
import java.net.IDN
import java.net.URLEncoder

/** What the user means by a text in the address bar. */
object Address {
    const val SEARCH = "https://duckduckgo.com/?q=%s"

    private val WEB = Regex("""(?i)(https?)://([^/?#]+)(.*)""", RegexOption.DOT_MATCHES_ALL)
    private val OTHER = Regex("""(?i)[a-z][a-z0-9+.-]*:(?!\d+(?:[/?#]|$)).*""", RegexOption.DOT_MATCHES_ALL)
    private val HOST = Regex("""(?:[^\s/?#:@]+\.)+[^\s/?#:@.]+\.?|localhost|\[[0-9a-fA-F:.]+]""")

    /**
     * @param search address of a search engine with `%s` for the text, or empty.
     * @return `null` if it is no address, and there is no search engine.
     */
    fun of(text: String, search: String): String? {
        val input = text.trim()
        if (input.isEmpty()) return null
        WEB.matchEntire(input)?.let { m ->
            val (scheme, authority, rest) = m.destructured
            return "${scheme.lowercase()}://${ascii(authority)}${rest.replace(" ", "%20")}"
        }
        if (input == "about:blank") return input
        val authority = input.takeWhile { it !in "/?#" }
        val port = authority.substringAfterLast(':', "").takeIf { it.isNotEmpty() && it.all(Char::isDigit) }
        val host = if (port != null) authority.substringBeforeLast(':') else authority
        if (!input.contains(' ') && HOST.matches(host) && isHost(host)) return "https://${ascii(authority)}${input.drop(authority.length)}"
        // Things like "tel:" or "file:", which are refused later with an explanation.
        if (OTHER.matches(input) && ' ' !in input) return input
        if ("%s" !in search) return null
        return search.replace("%s", URLEncoder.encode(input, "UTF-8"))
    }

    /** "1.5" or "e.g" are no hosts. */
    private fun isHost(host: String): Boolean {
        if (host == "localhost" || host.startsWith('[')) return true
        val labels = host.trimEnd('.').split('.')
        if (labels.last().all(Char::isDigit)) return labels.size == 4 && labels.all { (it.toIntOrNull() ?: 256) < 256 }
        return labels.last().length >= 2 && labels.none { it.isEmpty() || it.startsWith('-') || it.endsWith('-') }
    }

    private fun ascii(authority: String): String {
        if (authority.all { it.code < 128 }) return authority.lowercase()
        val user = authority.substringBeforeLast('@', "")
        return try {
            (if (user.isEmpty()) "" else "$user@") + IDN.toASCII(authority.substringAfterLast('@'), IDN.ALLOW_UNASSIGNED).lowercase()
        } catch (_: IllegalArgumentException) {
            authority
        }
    }
}

/**
 * How to show an address: `host` tells who is responsible for the page, `rest` is only information.
 * If nobody is known to be, the page must not be able to pretend otherwise, as `about:blank#bank.example`.
 */
class ShownAddress private constructor(val host: String, val rest: String) {
    override fun toString() = host + rest

    companion object {
        /** Long texts take long to draw. */
        private const val MAX = 1000

        fun of(url: String): ShownAddress = when {
            url.isEmpty() || url == Segment.BLANK -> ShownAddress(url, "")
            url.isWeb -> {
                val authority = url.substringAfter("://").takeWhile { it !in "/?#\\" }
                val rest = url.drop(url.indexOf("://") + 3 + authority.length).take(MAX)
                ShownAddress(authority.substringAfterLast('@').takeLast(MAX), if (rest == "/") "" else rest)
            }
            // Made by a page of that host.
            url.startsWith("blob:", true) && url.drop(5).isWeb -> ShownAddress(of(url.drop(5)).host, "")
            else -> ShownAddress(url.substringBefore(':').take(20) + ":", "")
        }
    }
}
