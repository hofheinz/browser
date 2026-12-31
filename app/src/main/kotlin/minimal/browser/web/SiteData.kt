package minimal.browser.web

import android.os.Handler
import android.os.Looper
import android.util.AtomicFile
import android.webkit.ValueCallback
import androidx.webkit.CookieManagerCompat
import androidx.webkit.WebStorageCompat
import androidx.webkit.WebViewFeature
import minimal.browser.core.Core
import minimal.browser.core.Lifetime
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.FileNotFoundException

/** A site as far as its data is concerned: a registrable domain in one profile. */
data class Place(val profile: String, val site: String)

/**
 * Cookies and storage of sites, and their deletion.
 *
 * WebView can neither list cookies nor tell which sites have stored something. So this keeps an
 * index of all hosts that had the opportunity. The index never leaves the device.
 *
 * WebView can only delete the data of a registrable domain as a whole. A site therefore keeps its
 * data if this is allowed for any of its hosts.
 */
class SiteData(file: File, private val core: Core, private val profiles: Profiles) {
    private val file = AtomicFile(file)
    private val main = Handler(Looper.getMainLooper())

    /** Hosts with the time of the last visit, by site. */
    private val index = HashMap<Place, MutableMap<String, Long>>()
    private var dirty = false

    init {
        try {
            val root = JSONObject(String(this.file.readFully()))
            for (profile in root.keys()) {
                if (profile.startsWith(PRIVATE_PREFIX)) continue
                val hosts = root.getJSONObject(profile)
                val names = hosts.keys().asSequence().toList()
                for ((host, site) in names.zip(core.sites(names.map { "https://$it/" }))) {
                    if (site.isNotEmpty()) index.getOrPut(Place(profile, site), ::HashMap)[host] = hosts.getLong(host)
                }
            }
        } catch (_: FileNotFoundException) {
            // First start.
        } catch (_: JSONException) {
            this.file.delete()
        }
    }

    @Synchronized fun save() {
        if (!dirty) return
        val root = JSONObject()
        for ((place, hosts) in index) {
            if (place.profile.startsWith(PRIVATE_PREFIX)) continue
            val o = root.optJSONObject(place.profile) ?: JSONObject().also { root.put(place.profile, it) }
            for ((host, time) in hosts) o.put(host, time)
        }
        val out = file.startWrite()
        try {
            out.write(root.toString().toByteArray())
            file.finishWrite(out)
            dirty = false
        } catch (e: java.io.IOException) {
            file.failWrite(out)
        }
    }

    /** A document of this host, or a request with cookies to it. */
    @Synchronized fun touched(profile: String, host: String): Place? {
        val site = core.site("https://$host/").ifEmpty { return null }
        val place = Place(profile, site)
        index.getOrPut(place, ::HashMap)[host] = System.currentTimeMillis()
        dirty = true
        return place
    }

    @Synchronized fun places(): List<Place> = index.keys.toList()
    @Synchronized fun hosts(place: Place): Set<String> = index[place]?.keys?.toSet() ?: emptySet()
    @Synchronized fun lastVisit(place: Place): Long = index[place]?.values?.maxOrNull() ?: 0

    /** How long the site may keep data. */
    fun lifetimes(place: Place): Pair<Lifetime, Lifetime> {
        val plans = (hosts(place) + place.site).map { core.plan("https://$it/") }
        // The first is the most permissive.
        return plans.minOf { it.cookies } to plans.minOf { it.storage }
    }

    /** Deletes data of sites that are not in use and may not keep it. */
    fun cleanUp(inUse: Set<Place>) {
        for (place in places()) {
            if (place in inUse) continue
            val (cookies, storage) = lifetimes(place)
            val private = place.profile.startsWith(PRIVATE_PREFIX)
            delete(place, private || cookies != Lifetime.ALLOW, private || storage != Lifetime.ALLOW)
        }
    }

    /** Set-Cookie lines (or just names and values, for old versions) by the host they apply to. */
    fun cookies(place: Place): Map<String, List<String>> {
        val manager = profiles[place.profile].cookies
        return (hosts(place) + place.site).associateWith { host ->
            val url = "https://${bracketed(host)}/"
            if (supports(WebViewFeature.GET_COOKIE_INFO)) CookieManagerCompat.getCookieInfo(manager, url).map(::normalized)
            else manager.getCookie(url)?.split("; ").orEmpty()
        }
    }

    /**
     * WebView writes `domain=example.com` for cookies of this very host, and `domain=.example.com`
     * for those that extend to its subdomains. In a Set-Cookie line, both would mean the latter.
     */
    private fun normalized(line: String) =
        line.split("; ").filterIndexed { i, part -> i == 0 || !part.startsWith("domain=") || part.startsWith("domain=.") }.joinToString("; ")

    /** Asks which sites have data in IndexedDB, caches or file systems. */
    fun withStorage(profile: String, then: (Set<String>) -> Unit) {
        profiles[profile].storage.getOrigins(ValueCallback { found ->
            val urls = found?.keys?.filterIsInstance<String>().orEmpty()
            then(if (urls.isEmpty()) emptySet() else core.sites(urls).filter { it.isNotEmpty() }.toSet())
        })
    }

    fun deleteCookie(place: Place, host: String, line: String) {
        val manager = profiles[place.profile].cookies
        val name = line.substringBefore('=').trim()
        for (attributes in attributes(host, line)) {
            manager.setCookie("https://${bracketed(host)}/", "$name=; Max-Age=0$attributes")
        }
        manager.flush()
    }

    /** Domain and path identify a cookie. Old versions of WebView do not tell them. */
    private fun attributes(host: String, line: String): List<String> {
        val parts = line.split(';').drop(1).map { it.trim() }
        // Names with these prefixes require it.
        val secure = "; Secure"
        if (parts.isNotEmpty()) {
            return listOf(parts.filter { it.startsWith("domain=", true) || it.startsWith("path=", true) || it.equals("partitioned", true) }
                .joinToString("") { "; $it" } + secure)
        }
        val domains = generateSequence(host) { it.substringAfter('.', "").ifEmpty { null } }.map { "; Domain=$it" }
        return (sequenceOf("") + domains).map { "$it; Path=/$secure" }.toList()
    }

    fun delete(place: Place, cookies: Boolean, storage: Boolean, done: () -> Unit = {}) {
        if (!cookies && !storage) return done()
        val data = profiles[place.profile]
        val found = cookies(place)
        val finished = {
            if (cookies && storage) synchronized(this) {
                index.remove(place)
                dirty = true
            }
            data.cookies.flush()
            done()
        }
        if (!storage) {
            for ((host, lines) in found) for (line in lines) deleteCookie(place, host, line)
            return finished()
        }
        if (supports(WebViewFeature.DELETE_BROWSING_DATA)) {
            WebStorageCompat.deleteBrowsingDataForSite(data.storage, place.site) {
                // There is no way to delete storage alone.
                if (!cookies) for ((host, lines) in found) for (line in lines) data.cookies.setCookie("https://${bracketed(host)}/", line)
                finished()
            }
            return
        }
        if (cookies) for ((host, lines) in found) for (line in lines) deleteCookie(place, host, line)
        for (host in hosts(place)) for (scheme in listOf("https", "http")) data.storage.deleteOrigin("$scheme://$host")
        main.post(finished)
    }

    /** Everything in a profile, whether known or not. */
    fun deleteAll(profile: String, done: () -> Unit = {}) {
        val data = profiles[profile]
        synchronized(this) {
            index.keys.removeAll { it.profile == profile }
            dirty = true
        }
        data.cookies.removeAllCookies(null)
        if (supports(WebViewFeature.DELETE_BROWSING_DATA)) {
            WebStorageCompat.deleteBrowsingData(data.storage) { done() }
        } else {
            data.storage.deleteAllData()
            main.post(done)
        }
    }

    private fun bracketed(host: String) = if (':' in host) "[${host.trim('[', ']')}]" else host
}
