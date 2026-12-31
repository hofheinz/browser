package minimal.browser.core

import okhttp3.CookieJar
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
