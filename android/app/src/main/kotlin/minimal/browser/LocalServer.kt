package minimal.browser

import java.io.BufferedInputStream
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException

/**
 * A small HTTP server for tests, also for those that the app does itself. Only the device can reach
 * it. Chromium resolves every host below `localhost` to the device, so `http://a.localhost:port`
 * and `http://b.localhost:port` are different sites.
 */
class LocalServer : AutoCloseable {
    class Request(val method: String, val host: String, val path: String, val headers: Map<String, String>, val content: ByteArray) {
        val body get() = String(content)
        val file get() = path.substringBefore('?')
        override fun toString() = "$method $host$path"
    }

    class Response(
        val body: ByteArray = ByteArray(0),
        val type: String = "text/html; charset=utf-8",
        val status: String = "200 OK",
        val headers: List<Pair<String, String>> = emptyList(),
    ) {
        constructor(body: String, type: String = "text/html; charset=utf-8", vararg headers: Pair<String, String>) :
            this(body.toByteArray(), type, headers = headers.toList())
    }

    private val socket = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    private val pool = Executors.newCachedThreadPool()
    val port get() = socket.localPort
    val requests = ConcurrentLinkedQueue<Request>()

    @Volatile var handler: (Request) -> Response? = { null }

    init {
        pool.execute {
            while (true) {
                val client = try { socket.accept() } catch (_: SocketException) { break }
                try {
                    pool.execute { client.use { runCatching { serve(it) } } }
                } catch (_: RejectedExecutionException) {
                    break
                }
            }
        }
    }

    fun url(host: String, path: String) = "http://$host.localhost:$port$path"

    fun hits(file: String) = requests.filter { it.file == file }

    override fun close() {
        socket.close()
        pool.shutdownNow()
    }

    private fun serve(client: Socket) {
        val input = BufferedInputStream(client.getInputStream())
        val (method, path) = (input.line() ?: return).split(' ')
        val headers = generateSequence { input.line()?.takeIf { it.isNotEmpty() } }
            .associate { it.substringBefore(':').lowercase() to it.substringAfter(':').trim() }
        val length = headers["content-length"]?.toIntOrNull() ?: 0
        val body = input.readNBytes(length)
        val request = Request(method, headers["host"].orEmpty().substringBefore(".localhost"), path, headers, body)
        requests += request
        val response = handler(request) ?: Response(ByteArray(0), status = "404 Not Found")
        val out = client.getOutputStream()
        val head = buildString {
            append("HTTP/1.1 ${response.status}\r\n")
            append("Content-Type: ${response.type}\r\nContent-Length: ${response.body.size}\r\nConnection: close\r\n")
            if (response.headers.none { it.first.equals("cache-control", true) }) append("Cache-Control: no-store\r\n")
            response.headers.forEach { append("${it.first}: ${it.second}\r\n") }
            append("\r\n")
        }
        out.write(head.toByteArray())
        out.write(response.body)
        out.flush()
    }

    private fun InputStream.line(): String? {
        val sb = StringBuilder()
        while (true) {
            val c = read()
            if (c < 0) return if (sb.isEmpty()) null else sb.toString()
            if (c == '\n'.code) return sb.toString().trimEnd('\r')
            sb.append(c.toChar())
        }
    }
}
