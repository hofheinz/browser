package minimal.browser.ui

import android.app.DownloadManager
import android.content.ContentValues
import android.net.Uri
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.text.format.Formatter
import android.util.Base64
import android.webkit.URLUtil
import android.webkit.WebView
import android.widget.EditText
import minimal.browser.R
import minimal.browser.core.HttpClient
import minimal.browser.web.Download
import minimal.browser.web.Segment
import minimal.browser.web.isWeb
import minimal.browser.web.randomName
import org.json.JSONException
import org.json.JSONTokener
import java.io.IOException
import java.io.OutputStream

/** Saves files into the public folder for downloads, after asking. */
class Downloads(private val activity: MainActivity) {
    fun ask(download: Download) {
        val url = download.url
        val scheme = url.substringBefore(':').lowercase()
        if (!url.isWeb && scheme != "data" && scheme != "blob") return activity.message(activity.getString(R.string.download_impossible))
        val type = download.type?.ifEmpty { null } ?: if (scheme == "data") DataUrl.type(url) else null
        val suggestion = clean(if (url.isWeb) URLUtil.guessFileName(url, download.disposition, type) else URLUtil.guessFileName("https://localhost/download", download.disposition, type))
        val field: EditText = activity.field(suggestion, R.string.file_name).apply { setSelection(0, text.lastIndexOf('.').takeIf { it > 0 } ?: length()) }
        val source = if (url.isWeb) ShownAddress.of(url).host else ShownAddress.of(download.referrer).host
        val size = if (download.length > 0) Formatter.formatFileSize(activity, download.length) else null
        activity.dialog(activity.getString(R.string.download_question)) {
            setView(activity.column {
                setPadding(activity.dp(20), activity.dp(8), activity.dp(20), 0)
                add(activity.label(listOfNotNull(source, type, size).joinToString(" · "), 14f, android.R.attr.textColorSecondary))
                if (download.isInsecure) add(activity.label(activity.getString(R.string.download_insecure), 14f, android.R.attr.colorError))
                add(field)
            })
            setNegativeButton(android.R.string.cancel, null)
            setPositiveButton(R.string.save) { _, _ ->
                val name = clean(field.text.toString())
                when {
                    url.isWeb -> enqueue(download, name, type)
                    scheme == "data" -> saveData(url, name, type)
                    else -> BlobReader(activity, download, name, type).start()
                }
            }
        }
    }

    /**
     * Downloads something the user has chosen in a page. This follows redirections itself, because
     * Android would send the cookies for the first address to all the others as well.
     */
    fun follow(segment: Segment, url: String, isImage: Boolean) {
        val page = segment.url
        val agent = segment.view.settings.userAgentString
        if (!url.isWeb) return ask(Download(segment.tab, url, null, null, -1, page, null, agent))
        val core = activity.core
        // Images were loaded as part of the page, links would lead to a new one.
        fun cookies(to: String) = if (!isImage || segment.config.thirdPartyCookies || core.site(to) == core.site(page)) segment.cookies(to) else null
        activity.app.background({
            val target = HttpClient().follow(url) { to ->
                buildMap {
                    put("User-Agent", agent)
                    put("Accept", "*/*")
                    cookies(to)?.let { put("Cookie", it) }
                    referrer(page, to)?.let { put("Referer", it) }
                }
            }
            Download(segment.tab, target.url, target.disposition, target.type, target.length, page, cookies(target.url), agent, target.isInsecure)
        }) { result ->
            if (activity.isDestroyed) return@background
            result.fold(::ask) { activity.message("${activity.getString(R.string.download_failed)}\n${it.message.orEmpty()}") }
        }
    }

    /** Only the origin, as browsers do it for other sites. */
    private fun referrer(page: String, to: String) = if (page.isWeb && !to.startsWith("http:", true)) Segment.origin(page) + "/" else null

    /** Names come from sites, so they must not lead anywhere else, or hide the file. */
    private fun clean(name: String) = name.map { if (it.isISOControl() || it in "/\\:*?\"<>|" || it in BIDI) '_' else it }
        .joinToString("").trim().trimStart('.').takeLast(120).ifEmpty { "download" }

    private fun enqueue(download: Download, name: String, type: String?) {
        val request = DownloadManager.Request(Uri.parse(download.url))
            .setTitle(name)
            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
            .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
        if (type != null) request.setMimeType(type)
        request.addRequestHeader("User-Agent", download.userAgent)
        download.cookies?.let { request.addRequestHeader("Cookie", it) }
        referrer(download.referrer, download.url)?.let { request.addRequestHeader("Referer", it) }
        try {
            activity.getSystemService(DownloadManager::class.java).enqueue(request)
            activity.message(activity.getString(R.string.download_started))
        } catch (e: IllegalStateException) {
            activity.message("${e.message}")
        }
    }

    private fun saveData(url: String, name: String, type: String?) = activity.app.background({
        val data = DataUrl.content(url)
        store(activity, name, type) { it.write(data) }
    }) { done(activity, it.isSuccess) }

    companion object {
        /** Characters that reverse the direction of text, so that "gpj.exe" looks like "exe.jpg". */
        private const val BIDI = "\u200e\u200f\u202a\u202b\u202c\u202d\u202e\u2066\u2067\u2068\u2069"

        fun done(activity: MainActivity, success: Boolean) = activity.message(activity.getString(if (success) R.string.download_saved else R.string.download_failed))

        /** Not on the main thread. */
        fun store(activity: MainActivity, name: String, type: String?, write: (OutputStream) -> Unit) {
            val resolver = activity.contentResolver
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, name)
                if (type != null) put(MediaStore.Downloads.MIME_TYPE, type)
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: throw IOException()
            try {
                (resolver.openOutputStream(uri) ?: throw IOException()).use(write)
                resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
            } catch (e: Exception) {
                resolver.delete(uri, null, null)
                throw e
            }
        }
    }
}

/** Addresses that contain a file: `data:type;base64,content`. */
object DataUrl {
    fun type(url: String): String? = url.substringAfter(':').substringBefore(',').substringBefore(';').trim().lowercase().ifEmpty { null }

    /** @throws IllegalArgumentException if it is malformed. */
    fun content(url: String): ByteArray {
        require(',' in url)
        val base64 = url.substringBefore(',').trimEnd().endsWith(";base64", true)
        val bytes = percentDecoded(url.substringAfter(',').substringBefore('#'))
        return if (base64) Base64.decode(bytes, Base64.DEFAULT) else bytes
    }

    private fun percentDecoded(text: String): ByteArray {
        val input = text.toByteArray()
        val output = java.io.ByteArrayOutputStream(input.size)
        var i = 0
        while (i < input.size) {
            val code = if (input[i] == '%'.code.toByte() && i + 2 < input.size) String(input, i + 1, 2).toIntOrNull(16) else null
            output.write(code ?: input[i].toInt())
            i += if (code != null) 3 else 1
        }
        return output.toByteArray()
    }
}

/**
 * Saves files that only exist in the memory of a page. There is no other way to them than a script
 * in the page, which is asked for one part after the other.
 */
private class BlobReader(private val activity: MainActivity, private val download: Download, private val name: String, private val type: String?) {
    private val view: WebView? = download.tab.current?.view
    private val variable = randomName()
    private val main = Handler(Looper.getMainLooper())
    private val parts = java.util.concurrent.LinkedBlockingQueue<ByteArray>(4)
    private var size = -1L
    private var read = 0L
    private var tries = 0
    @Volatile private var failed = false

    fun start() {
        val url = org.json.JSONObject.quote(download.url)
        run(
            """(()=>{const s=window.$variable={};fetch($url).then(r=>r.blob()).then(b=>{s.blob=b;s.state=''+b.size},()=>{s.state='failed'});
            s.next=()=>{s.state='';const f=new FileReader;f.onload=()=>{s.state=f.result.slice(f.result.indexOf(',')+1)||'failed'};f.onerror=()=>{s.state='failed'};
            f.readAsDataURL(s.blob.slice(s.at=s.at||0,s.at+=$PART))}})()"""
        ) { poll() }
    }

    private fun run(script: String, then: (String) -> Unit) {
        (view ?: return fail()).evaluateJavascript(script, then)
    }

    private fun poll(): Unit = run("window.$variable&&window.$variable.state||''") { json ->
        val state = try {
            JSONTokener(json).nextValue() as? String
        } catch (_: JSONException) {
            null
        }
        when {
            state == null || state == "failed" -> fail()
            state.isEmpty() -> if (++tries > 600) fail() else main.postDelayed(::poll, 50)
            size < 0 -> {
                size = state.toLongOrNull()?.takeIf { it in 0..MAX } ?: return@run fail()
                activity.app.background({ Downloads.store(activity, name, type, ::write) }) {
                    run("delete window.$variable") {}
                    Downloads.done(activity, it.isSuccess)
                }
                if (size > 0) run("window.$variable.next()") { poll() }
            }
            else -> {
                val part = try {
                    Base64.decode(state, Base64.DEFAULT)
                } catch (_: IllegalArgumentException) {
                    return@run fail()
                }
                read += part.size
                if (part.isEmpty() || read > size) return@run fail()
                tries = 0
                deliver(part)
            }
        }
    }

    private fun deliver(part: ByteArray) {
        if (failed) return
        // The writer is slower.
        if (!parts.offer(part)) {
            main.postDelayed({ deliver(part) }, 50)
            return
        }
        if (read < size) run("window.$variable.next()") { poll() }
    }

    private fun write(out: OutputStream) {
        var left = size
        while (left > 0) {
            val part = parts.poll(30, java.util.concurrent.TimeUnit.SECONDS)
            if (part == null || failed) throw IOException()
            out.write(part)
            left -= part.size
        }
    }

    private fun fail() {
        val first = !failed
        failed = true
        // Otherwise the writer tells it.
        if (size < 0 && first) Downloads.done(activity, false) else parts.offer(ByteArray(0))
    }

    private companion object {
        const val PART = 1 shl 20
        const val MAX = 4L shl 30
    }
}
