package minimal.browser.core

import minimal.browser.web.isInsecure
import okhttp3.CookieJar
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okio.Buffer
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.TimeUnit

/**
 * Requests of the app itself: filter lists and synchronisation. They have nothing to do with the
 * WebView: no cookies, no cache, no redirects (the core decides whether to follow them).
 */
class HttpClient : Http {
    private val client = OkHttpClient.Builder()
        .followRedirects(false).followSslRedirects(false)
        .cookieJar(CookieJar.NO_COOKIES).cache(null)
        .connectTimeout(20, TimeUnit.SECONDS).readTimeout(60, TimeUnit.SECONDS).callTimeout(5, TimeUnit.MINUTES)
        .build()

    override fun send(request: ByteArray): ByteArray = try {
        exchange(request)
    } catch (e: IOException) {
        error(e)
    } catch (e: IllegalArgumentException) {
        error(e)
    }

    private fun error(e: Exception) = JSONObject().put("error", e.message ?: e.javaClass.simpleName).toString().toByteArray()

    /** Where a chain of redirections ends, and what is there. */
    class Target(val url: String, val isInsecure: Boolean, val type: String?, val disposition: String?, val length: Long)

    /**
     * Follows redirections without downloading the content.
     *
     * @param headers what to send to each address on the way.
     */
    fun follow(url: String, headers: (String) -> Map<String, String>): Target {
        var target = url.toHttpUrlOrNull() ?: throw IOException("Invalid address")
        var insecure = false
        repeat(20) {
            if (isInsecure(target.toString())) insecure = true
            val builder = Request.Builder().url(target).header("User-Agent", "Mozilla/5.0")
            for ((name, value) in headers(target.toString())) builder.header(name, value)
            client.newCall(builder.build()).execute().use { response ->
                val to = response.header("Location")
                if (response.code !in setOf(301, 302, 303, 307, 308) || to == null) {
                    if (!response.isSuccessful) throw IOException("${response.code} ${response.message}".trim())
                    return Target(target.toString(), insecure, response.header("Content-Type"), response.header("Content-Disposition"), response.body.contentLength())
                }
                // Only web addresses.
                target = target.resolve(to) ?: throw IOException("Invalid address")
            }
        }
        throw IOException("Too many redirections")
    }

    private fun exchange(request: ByteArray): ByteArray {
        val end = request.indexOf('\n'.code.toByte())
        val head = JSONObject(String(request, 0, end))
        val method = head.getString("method")
        val body = request.copyOfRange(end + 1, request.size)
        val headers = head.getJSONArray("headers")
        // Otherwise OkHttp tells its name and version.
        val builder = Request.Builder().url(head.getString("url")).header("User-Agent", "Mozilla/5.0")
        for (i in 0 until headers.length()) headers.getJSONArray(i).let { builder.header(it.getString(0), it.getString(1)) }
        val withBody = method == "PUT" || method == "POST" || body.isNotEmpty()
        builder.method(method, if (withBody) body.toRequestBody() else null)
        client.newCall(builder.build()).execute().use { response ->
            val limit = head.getLong("limit")
            val content = Buffer()
            val source = response.body.source()
            while (content.size <= limit && source.read(content, 1 shl 16) >= 0) { /* read on */ }
            if (content.size > limit) throw IOException("The answer is too large")
            val names = JSONArray()
            for ((name, value) in response.headers) names.put(JSONArray().put(name).put(value))
            val result = Buffer().writeUtf8(JSONObject().put("status", response.code).put("headers", names).toString()).writeUtf8("\n")
            result.writeAll(content)
            return result.readByteArray()
        }
    }
}
