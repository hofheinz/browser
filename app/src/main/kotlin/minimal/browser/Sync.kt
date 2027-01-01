package minimal.browser

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.annotation.MainThread
import minimal.browser.core.Account
import minimal.browser.core.Core
import minimal.browser.core.CoreException
import org.json.JSONObject

/**
 * Synchronisation as the user sees it: account, state and when it happens.
 *
 * An account is saved first and tried afterwards, so that mistakes can be corrected without entering
 * everything again.
 */
@MainThread
class Sync(private val app: App) {
    private val state = app.getSharedPreferences("sync", Context.MODE_PRIVATE)
    private val secrets get() = app.secrets
    private val main = Handler(Looper.getMainLooper())

    var running = false
        private set
    /** There is an account, which may not work. */
    val isOn get() = state.getBoolean("on", false)
    /** It has worked at least once, so the key for encryption is known. Version 0.1.0 had no other accounts. */
    val isConnected get() = isOn && state.getBoolean("connected", true)
    val lastSuccess get() = state.getLong("success", 0)
    val lastError: String? get() = state.getString("error", null)

    /** The account as the user has entered it. */
    val account: Account?
        get() = secrets.run {
            val kind = Account.Kind.entries.find { it.name == this["sync-kind"] } ?: Account.Kind.WEBDAV
            Account(this["sync-url"] ?: return null, this["sync-user"] ?: return null, this["sync-password"] ?: return null, kind)
        }
    /** With the address that it has led to. */
    private val resolved get() = account?.let { Account(secrets["sync-place"] ?: it.url, it.user, it.password, it.kind) }
    private val key: String? get() = secrets["sync-key"]
    /** The password for encryption, as long as it has not been used. */
    val encryption: String? get() = secrets["sync-encryption"]

    /** Saves an account. Without [encryption], the storage must be the same as before. */
    @Throws(CoreException::class)
    fun setUp(account: Account, encryption: String?) {
        val old = this.account?.takeIf { isOn }
        if (account.kind == Account.Kind.FOLDER) {
            try {
                app.contentResolver.takePersistableUriPermission(Uri.parse(account.url), PERMISSION)
            } catch (_: SecurityException) {
                throw CoreException(app.getString(R.string.sync_folder_refused))
            }
        }
        if (old != null && old.url != account.url) release(old)
        secrets["sync-kind"] = account.kind.name
        secrets["sync-url"] = account.url
        secrets["sync-user"] = account.user
        secrets["sync-password"] = account.password
        state.edit().apply {
            putBoolean("on", true).remove("error")
            if (encryption != null || !isSameStorage(old, account)) {
                secrets["sync-encryption"] = encryption
                for (name in listOf("sync-key", "sync-place")) secrets[name] = null
                putBoolean("connected", false).remove("success")
            }
        }.apply()
        generation++
        Background.schedule(app, anew = true)
        if (deviceName(app.core.device) == null) name(Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL)
    }

    /** What the user calls a device. */
    fun deviceName(id: String): String? = (app.core.get("device")[id] as? JSONObject)?.optString("name")?.ifEmpty { null }

    /** Names this device. */
    fun name(name: String) = app.core.set("device", app.core.device, JSONObject().put("name", name.trim()).put("client", "android"))

    /** Forgets everything on this device. What is on the server stays. */
    fun turnOff() {
        account?.let(::release)
        for (name in listOf("sync-kind", "sync-url", "sync-user", "sync-password", "sync-encryption", "sync-place", "sync-key")) secrets[name] = null
        state.edit().clear().apply()
        generation++
        Background.schedule(app, anew = true)
    }

    private fun release(account: Account) {
        if (account.kind != Account.Kind.FOLDER) return
        try {
            app.contentResolver.releasePersistableUriPermission(Uri.parse(account.url), PERMISSION)
        } catch (_: SecurityException) {
            // The folder does not exist any more.
        }
    }

    /** Sets a new password for encryption. Blocks. */
    @Throws(CoreException::class)
    fun changePassword(password: String) = app.core.syncChangePassword(resolved ?: lost(), key ?: lost(), password)

    private fun lost(): Nothing = throw CoreException(app.getString(R.string.sync_secrets_lost))

    private val soon = Runnable { run() }

    /** Some setting has changed, possibly by synchronising. */
    fun changed() {
        if (!isConnected || running) return
        main.removeCallbacks(soon)
        // Several changes in a row are uploaded together.
        main.postDelayed({ app.background({ app.core.syncPending() }) { if (it.getOrDefault(false)) main.postDelayed(soon, 20_000) } }, 1000)
    }

    /** Looks for changes of other devices, but not each time the app is opened. */
    fun runIfDue() {
        // Servers may lock accounts after too many attempts with a wrong password.
        if (isConnected && System.currentTimeMillis() - lastSuccess !in 0..INTERVAL) run()
    }

    /** The app disappears, and may not get another chance soon. */
    fun runIfPending() {
        if (isConnected && !running) app.background({ app.core.syncPending() }) { if (it.getOrDefault(false)) run() }
    }

    /** [created] tells whether new storage was made, if the account was not connected before. */
    class Outcome(val error: String?, val created: Boolean?)

    /** Counts accounts, as one can be replaced while another one is in use. */
    private var generation = 0

    /** Synchronises, after connecting if necessary. */
    fun run(then: (Outcome) -> Unit = {}) {
        if (running || !isOn) return
        main.removeCallbacks(soon)
        running = true
        app.changed()
        val current = generation
        val connected = isConnected
        app.background({
            var connection: Core.Connection? = null
            val report = runCatching {
                val entered = account ?: lost()
                if (!connected) connection = app.core.syncConnect(entered, encryption ?: lost())
                val account = connection?.let { Account(it.url, entered.user, entered.password, entered.kind) } ?: resolved ?: lost()
                app.core.sync(account, connection?.key ?: key ?: lost())
            }
            connection to report
        }) { result ->
            val (connection, report) = result.getOrThrow()
            running = false
            if (current != generation) return@background run(then)
            if (connection != null) {
                secrets["sync-key"] = connection.key
                secrets["sync-place"] = connection.url
                secrets["sync-encryption"] = null
                state.edit().putBoolean("connected", true).apply()
            }
            val problems = report.getOrNull()?.getJSONArray("errors")?.let { a -> List(a.length()) { a.getString(it) } }.orEmpty()
            val error = report.exceptionOrNull()?.let { it.message ?: it.javaClass.simpleName } ?: problems.joinToString("\n").ifEmpty { null }
            state.edit().apply {
                if (report.isSuccess) putLong("success", System.currentTimeMillis())
                putString("error", error)
            }.apply()
            app.changed()
            then(Outcome(error, connection?.created))
        }
    }

    companion object {
        private const val INTERVAL = 15 * 60_000L
        private const val PERMISSION = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION

        fun isSameStorage(a: Account?, b: Account) = a != null && a.kind == b.kind && a.url == b.url && a.user == b.user
    }
}
