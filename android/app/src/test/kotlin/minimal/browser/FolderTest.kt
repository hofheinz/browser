package minimal.browser

import android.content.ContentResolver
import android.content.pm.ProviderInfo
import android.database.MatrixCursor
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.DocumentsProvider
import minimal.browser.core.Account
import minimal.browser.core.Core
import minimal.browser.core.CoreException
import minimal.browser.core.Folder
import minimal.browser.core.Http
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import java.io.File
import java.io.FileNotFoundException

/** A folder "root", as Android's own provider for files would offer it. */
class Documents : DocumentsProvider() {
    override fun onCreate() = true
    override fun queryRoots(projection: Array<String>?) = MatrixCursor(arrayOf("root_id"))
    private fun file(id: String) = if (id == "root") directory else File(directory, id)
    override fun isChildDocument(parent: String, id: String) = true

    private fun cursor(projection: Array<String>?, ids: List<String>) = MatrixCursor(projection!!).apply {
        for (id in ids) {
            val file = file(id)
            if (!file.exists()) throw FileNotFoundException(id)
            addRow(projection.map {
                when (it) {
                    Document.COLUMN_DOCUMENT_ID -> id
                    Document.COLUMN_DISPLAY_NAME -> file.name
                    Document.COLUMN_LAST_MODIFIED -> file.lastModified()
                    Document.COLUMN_SIZE -> file.length()
                    Document.COLUMN_MIME_TYPE -> if (file.isDirectory) Document.MIME_TYPE_DIR else "application/octet-stream"
                    else -> null
                }
            })
        }
    }

    override fun queryDocument(id: String, projection: Array<String>?) = cursor(projection, listOf(id))
    override fun queryChildDocuments(parent: String, projection: Array<String>?, order: String?) =
        cursor(projection, file(parent).list()?.toList() ?: throw FileNotFoundException(parent))
    override fun openDocument(id: String, mode: String, signal: CancellationSignal?): ParcelFileDescriptor =
        ParcelFileDescriptor.open(file(id), ParcelFileDescriptor.parseMode(mode))
    override fun createDocument(parent: String, type: String, name: String) = name.also { File(file(parent), it).createNewFile() }
    override fun deleteDocument(id: String) { file(id).delete() }

    companion object {
        const val AUTHORITY = "minimal.browser.documents"
        lateinit var directory: File
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(application = TestApp::class, sdk = [35])
class FolderTest {
    @get:Rule val temporary = TemporaryFolder()

    private val resolver: ContentResolver get() = RuntimeEnvironment.getApplication().contentResolver
    private val account by lazy {
        Documents.directory = temporary.newFolder()
        Robolectric.buildContentProvider(Documents::class.java).create(ProviderInfo().apply {
            authority = Documents.AUTHORITY
            exported = true
            grantUriPermissions = true
            readPermission = android.Manifest.permission.MANAGE_DOCUMENTS
            writePermission = android.Manifest.permission.MANAGE_DOCUMENTS
        })
        Account(DocumentsContract.buildTreeDocumentUri(Documents.AUTHORITY, "root").toString(), "", "", Account.Kind.FOLDER)
    }

    private fun device() = Core(temporary.newFolder(), emptyList(), Folder(resolver, Http { throw AssertionError("not for the web") })).apply { setKind("android-phone") }

    @Test fun devicesExchangeSettings() {
        val a = device()
        val b = device()
        val first = a.syncConnect(account, "correct horse")
        assertTrue(first.created)
        a.setRulesText("no-scripting: news.example true")
        assertEquals("[]", a.sync(account, first.key).getJSONArray("errors").toString())
        assertEquals(setOf("vault.json", "dev-${a.device}.bin"), Documents.directory.list()!!.toSet())

        // Other things in the folder do not matter.
        File(Documents.directory, "subfolder").mkdir()
        File(Documents.directory, "vault.sync-conflict-20270101-000000-ABCDEFG.json").writeText("{}")
        val second = b.syncConnect(account, "correct horse")
        assertTrue(!second.created && second.key == first.key)
        assertEquals("[]", b.sync(account, first.key).getJSONArray("errors").toString())
        assertEquals("no-scripting: news.example true", b.rulesText().trim())

        // The file becomes shorter.
        a.setUserFilters("||a-long-filter.example^".repeat(100))
        a.sync(account, first.key)
        a.setUserFilters("")
        a.sync(account, first.key)
        assertEquals("[]", b.sync(account, first.key).getJSONArray("errors").toString())
        assertEquals("", b.userFilters().trim())

        Documents.directory.deleteRecursively()
        val error = assertThrows(CoreException::class.java) { a.sync(account, first.key) }.message!!
        assertTrue(error, "does not exist any more" in error)
    }

    @Test fun names() {
        assertEquals("Documents/Browser", Folder.name("content://com.android.externalstorage.documents/tree/primary%3ADocuments%2FBrowser"))
        assertEquals("abc", Folder.name("content://other/tree/abc"))
    }
}
