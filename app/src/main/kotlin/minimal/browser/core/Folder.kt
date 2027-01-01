package minimal.browser.core

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import org.json.JSONArray
import org.json.JSONObject
import java.io.FileNotFoundException

/**
 * Folders that the user has chosen. The core reads and writes them as if they were on a server, see
 * `Folder` in core/browser-core/src/storage.rs. All other requests go to [web].
 */
class Folder(private val resolver: ContentResolver, private val web: Http) : Http {
    override fun send(request: ByteArray): ByteArray {
        val end = request.indexOf('\n'.code.toByte())
        val head = JSONObject(String(request, 0, end))
        val url = head.getString("url")
        if (!url.startsWith("content://")) return web.send(request)
        val headers = head.getJSONArray("headers")
        val name = (0 until headers.length()).map { headers.getJSONArray(it) }.first { it.getString(0) == "Name" }.getString(1)
        return try {
            val content = Tree(Uri.parse(url)).run {
                when (head.getString("method")) {
                    "LIST" -> JSONArray(files().map { JSONObject().put("name", it.name).put("tag", it.tag) }).toString().toByteArray()
                    "GET" -> files().find { it.name == name }?.let { resolver.openInputStream(it.uri) }?.use { it.readBytes() }
                    "PUT" -> write(name, request.copyOfRange(end + 1, request.size))
                    "DELETE" -> files().find { it.name == name }?.let { DocumentsContract.deleteDocument(resolver, it.uri) }?.let { ByteArray(0) }
                    else -> error("unknown method")
                }
            }
            JSONObject().put("status", if (content == null) 404 else 200).put("headers", JSONArray()).toString().toByteArray() + '\n'.code.toByte() + (content ?: ByteArray(0))
        } catch (e: Exception) {
            // Other apps can offer folders, too, and they can throw anything.
            val reason = when (e) {
                is SecurityException -> "the app may not use this folder any more. Please choose it again"
                is FileNotFoundException, is IllegalArgumentException -> "the folder does not exist any more (${e.message})"
                else -> e.message ?: e.javaClass.simpleName
            }
            JSONObject().put("error", reason).toString().toByteArray()
        }
    }

    private class File(val name: String, val tag: String, val uri: Uri)

    private inner class Tree(private val tree: Uri) {
        private val id: String = DocumentsContract.getTreeDocumentId(tree)

        fun files(): List<File> {
            val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_SIZE, Document.COLUMN_MIME_TYPE)
            val cursor = resolver.query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, id), columns, null, null)
                ?: throw FileNotFoundException(id)
            return cursor.use {
                buildList {
                    while (it.moveToNext()) {
                        if (it.getString(4) == Document.MIME_TYPE_DIR) continue
                        add(File(it.getString(1) ?: continue, "${it.getLong(2)} ${it.getLong(3)}", DocumentsContract.buildDocumentUriUsingTree(tree, it.getString(0))))
                    }
                }
            }
        }

        fun write(name: String, content: ByteArray): ByteArray {
            val uri = files().find { it.name == name }?.uri
                ?: DocumentsContract.createDocument(resolver, DocumentsContract.buildDocumentUriUsingTree(tree, id), "application/octet-stream", name)
                ?: throw FileNotFoundException(name)
            // Without "t", the end of a longer old version would stay.
            (resolver.openOutputStream(uri, "wt") ?: throw FileNotFoundException(name)).use { it.write(content) }
            return ByteArray(0)
        }
    }

    companion object {
        /** What the user calls a folder, as far as its address tells. */
        fun name(url: String): String = Uri.parse(url).lastPathSegment.orEmpty().let { it.substringAfter(':').ifEmpty { it } }
    }
}
