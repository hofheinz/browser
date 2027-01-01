package minimal.browser

import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.Context
import android.os.Looper
import android.security.keystore.KeyGenParameterSpec
import minimal.browser.core.Account
import minimal.browser.core.Http
import minimal.browser.ui.MainActivity
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.InputStream
import java.io.OutputStream
import java.security.Key
import java.security.KeyStoreSpi
import java.security.Provider
import java.security.SecureRandom
import java.security.Security
import java.security.cert.Certificate
import java.security.spec.AlgorithmParameterSpec
import java.time.Duration
import java.util.Collections
import java.util.Date
import java.util.TreeMap
import javax.crypto.KeyGenerator
import javax.crypto.KeyGeneratorSpi
import javax.crypto.SecretKey

/** Robolectric does not have Android's own one. */
class KeyStoreForTests : Provider("AndroidKeyStore", 1.0, "") {
    init {
        putService(Service(this, "KeyStore", "AndroidKeyStore", Store::class.java.name, null, null))
        putService(Service(this, "KeyGenerator", "AES", Generator::class.java.name, null, null))
    }

    class Generator : KeyGeneratorSpi() {
        private lateinit var name: String
        override fun engineInit(random: SecureRandom?) = Unit
        override fun engineInit(size: Int, random: SecureRandom?) = Unit
        override fun engineInit(parameters: AlgorithmParameterSpec, random: SecureRandom?) { name = (parameters as KeyGenParameterSpec).keystoreAlias }
        override fun engineGenerateKey(): SecretKey = KeyGenerator.getInstance("AES", "SunJCE").generateKey().also { keys[name] = it }
    }

    class Store : KeyStoreSpi() {
        override fun engineLoad(stream: InputStream?, password: CharArray?) = Unit
        override fun engineStore(stream: OutputStream?, password: CharArray?) = Unit
        override fun engineGetKey(alias: String, password: CharArray?) = keys[alias]
        override fun engineContainsAlias(alias: String) = alias in keys
        override fun engineIsKeyEntry(alias: String) = alias in keys
        override fun engineAliases() = Collections.enumeration(keys.keys)
        override fun engineSize() = keys.size
        override fun engineDeleteEntry(alias: String) { keys.remove(alias) }
        override fun engineGetCertificateChain(alias: String): Array<Certificate>? = null
        override fun engineGetCertificate(alias: String): Certificate? = null
        override fun engineGetCreationDate(alias: String): Date? = null
        override fun engineSetKeyEntry(alias: String, key: Key, password: CharArray?, chain: Array<Certificate>?) = Unit
        override fun engineSetKeyEntry(alias: String, key: ByteArray, chain: Array<Certificate>?) = Unit
        override fun engineSetCertificateEntry(alias: String, certificate: Certificate) = Unit
        override fun engineIsCertificateEntry(alias: String) = false
        override fun engineGetCertificateAlias(certificate: Certificate): String? = null
    }

    companion object {
        private val keys = Collections.synchronizedMap(TreeMap<String, SecretKey>())

        fun install() { if (Security.getProvider("AndroidKeyStore") == null) Security.addProvider(KeyStoreForTests()) }
    }
}

/** A server with a folder `/dav/`, and nothing else on the internet. */
class Server : Http {
    private val files = TreeMap<String, ByteArray>()
    private val tags = HashMap<String, Int>()
    private var version = 0
    val requests: MutableList<String> = Collections.synchronizedList(ArrayList())
    var isOpen = true

    @Synchronized override fun send(request: ByteArray): ByteArray {
        val end = request.indexOf('\n'.code.toByte())
        val head = JSONObject(String(request, 0, end))
        val (method, url) = head.getString("method") to head.getString("url")
        if (!url.startsWith("https://dav.example/dav/")) return JSONObject().put("error", "offline").toString().toByteArray()
        requests += method
        val name = url.substringAfterLast('/')
        fun answer(status: Int, content: ByteArray = ByteArray(0)) = JSONObject().put("status", status).put("headers", JSONArray()).toString().toByteArray() + '\n'.code.toByte() + content
        return when {
            !isOpen -> answer(401)
            method == "PUT" -> { files[name] = request.copyOfRange(end + 1, request.size); tags[name] = ++version; answer(201) }
            method == "GET" -> files[name]?.let { answer(200, it) } ?: answer(404)
            method == "PROPFIND" -> answer(207, files.keys.joinToString("", "<d:multistatus xmlns:d='DAV:'>", "</d:multistatus>") {
                "<d:response><d:href>/dav/$it</d:href><d:propstat><d:prop><d:getetag>\"${tags[it]}\"</d:getetag></d:prop></d:propstat></d:response>"
            }.toByteArray())
            else -> answer(405)
        }
    }
}

class ServerApp : App() {
    val server = Server()
    override fun http() = server
}

/** When the app synchronises by itself. */
@RunWith(RobolectricTestRunner::class)
@Config(application = ServerApp::class, sdk = [35])
class TimesTest {
    init { KeyStoreForTests.install() }

    private val controller = Robolectric.buildActivity(MainActivity::class.java).setup()
    private val app = controller.get().app as ServerApp
    private val core = app.core
    private val sync = app.sync
    private val state = app.getSharedPreferences("sync", Context.MODE_PRIVATE)

    /** Lets a time pass, and returns what was requested in between. */
    private fun after(minutes: Long = 0, action: () -> Unit = {}): List<String> {
        app.server.requests.clear()
        action()
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMinutes(minutes))
        var quiet = 0
        // Work happens on other threads.
        while (quiet < 30) {
            Thread.sleep(10)
            shadowOf(Looper.getMainLooper()).idle()
            quiet = if (sync.running) 0 else quiet + 1
        }
        return app.server.requests.toList()
    }

    private fun past(name: String, minutes: Long) = state.edit().putLong(name, System.currentTimeMillis() - minutes * 60_000).commit()
    private fun leave() { controller.pause().stop() }
    private fun open() { controller.start().resume() }
    private fun zoom(value: Int) = core.set("switch", "zoom: x.example", "$value")
    private fun job(): JobInfo? = app.getSystemService(JobScheduler::class.java).getPendingJob(2)
    private fun hoursOfJob() = job()?.let { it.intervalMillis / 3_600_000 }

    private val check = listOf("PROPFIND")
    private val upload = listOf("PROPFIND", "PUT")
    private val nothing = emptyList<String>()

    @Before fun connect() {
        assertNull(job())
        sync.setUp(Account("https://dav.example/dav/", "user", "secret"), "correct horse")
        after { sync.run() }
        assertNull(sync.lastError)
        assertEquals(check, after { sync.run() })
    }

    @Test fun afterChanges() {
        assertEquals(nothing, after(60))
        assertEquals(nothing, after(1) { zoom(110) })
        assertEquals(nothing, after(1) { zoom(120) })
        assertEquals(upload, after(2))
        assertEquals(nothing, after(60))
        // Nothing waits when the app is left.
        assertEquals(upload, after { zoom(130); leave() })
        assertEquals(nothing, after { open(); leave(); open() })

        // What is not synchronised does not matter.
        assertEquals(upload, after(3) { core.share("sites", "off") })
        assertEquals(nothing, after(3) { core.set("switch", "cookies: x.example", "allow"); leave() })
        assertEquals(upload, after(3) { open(); zoom(140) })

        // It can be turned off, but also then the user can ask for it.
        assertEquals(nothing, after(3) { core.set("setting", Sync.UPLOAD, false); zoom(150); leave(); open() })
        assertEquals(upload, after { sync.run() })
    }

    @Test fun afterSomeTime() {
        fun opened(hours: Long, minutes: Long = 0) = after { leave(); past("success", hours * 60 + minutes); open() }
        assertEquals(nothing, opened(23, 50))
        assertEquals(check, opened(24, 1))
        assertEquals(nothing, after { leave(); open() })
        // Someone has changed the clock.
        assertEquals(check, opened(-5))
        core.set("setting", Sync.HOURS, 1)
        assertEquals(upload, after(3))
        assertEquals(nothing, opened(0, 50))
        assertEquals(check, opened(1, 10))
        core.set("setting", Sync.HOURS, 0)
        assertEquals(upload, after(3))
        assertEquals(nothing, opened(10_000))
    }

    @Test fun afterErrors() {
        app.server.isOpen = false
        assertEquals(check, after { sync.run() })
        assertNotNull(sync.lastError)
        // Otherwise, a server may lock the account.
        assertEquals(nothing, after(3) { zoom(110); leave(); past("success", 10_000); open() })
        assertEquals(check, after { leave(); past("tried", 16); open() })
        app.server.isOpen = true
        assertEquals(nothing, after { leave(); open() })
        assertEquals(upload, after { sync.run() })
        assertNull(sync.lastError)
    }

    @Test fun inTheBackground() {
        fun set(name: String, value: Any?) = after { core.set("setting", name, value) }
        assertEquals(6L, hoursOfJob())
        assertNotNull(job()!!.requiredNetwork)
        set(Sync.HOURS, 1)
        assertEquals(1L, hoursOfJob())
        set(Sync.HOURS, 168)
        assertEquals(6L, hoursOfJob())
        // There may be something that could not be uploaded before.
        set(Sync.HOURS, 0)
        assertEquals(6L, hoursOfJob())
        set(Sync.UPLOAD, false)
        assertNull(job())
        set(Sync.HOURS, null)
        assertEquals(6L, hoursOfJob())
        after { sync.turnOff() }
        assertNull(job())
        // That of the filter lists stays.
        assertEquals(1, app.getSystemService(JobScheduler::class.java).allPendingJobs.size)
    }
}
