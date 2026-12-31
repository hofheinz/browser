package minimal.browser

import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.annotation.MainThread
import minimal.browser.core.Account
import minimal.browser.core.CoreException
import org.json.JSONObject

/** Synchronisation as the user sees it: account, state and when it happens. */
@MainThread
class Sync(private val app: App) {
    private val state = app.getSharedPreferences("sync", Context.MODE_PRIVATE)
    private val main = Handler(Looper.getMainLooper())

    var running = false
        private set
    val isOn get() = state.getBoolean("on", false)
    val lastSuccess get() = state.getLong("success", 0)
    val lastError: String? get() = state.getString("error", null)

    val account: Account?
        get() = app.secrets.run {
            Account(this["sync-url"] ?: return null, this["sync-user"] ?: return null, this["sync-password"] ?: return null)
        }
    val key: String? get() = app.secrets["sync-key"]

    fun turnOn(account: Account, key: String) {
        app.secrets["sync-url"] = account.url
        app.secrets["sync-user"] = account.user
        app.secrets["sync-password"] = account.password
        app.secrets["sync-key"] = key
        state.edit().putBoolean("on", true).remove("error").remove("success").apply()
        Background.schedule(app)
        if (deviceName(app.core.device) == null) name(Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL)
        run()
    }

    /** What the user calls a device. */
    fun deviceName(id: String): String? = (app.core.get("device")[id] as? JSONObject)?.optString("name")?.ifEmpty { null }

    /** Names this device. */
    fun name(name: String) = app.core.set("device", app.core.device, JSONObject().put("name", name.trim()).put("client", "android"))

    /** Forgets everything on this device. What is on the server stays. */
    fun turnOff() {
        for (name in listOf("sync-url", "sync-user", "sync-password", "sync-key")) app.secrets[name] = null
        state.edit().clear().apply()
        Background.schedule(app)
    }

    private val soon = Runnable { run() }

    /** Some setting has changed, possibly by synchronising. */
    fun changed() {
        if (!isOn || running) return
        main.removeCallbacks(soon)
        // Several changes in a row are uploaded together.
        main.postDelayed({ app.background({ app.core.syncPending() }) { if (it.getOrDefault(false)) main.postDelayed(soon, 20_000) } }, 1000)
    }

    /** Looks for changes of other devices, but not each time the app is opened. */
    fun runIfDue() {
        if (System.currentTimeMillis() - lastSuccess !in 0..INTERVAL) run()
    }

    /** The app disappears, and may not get another chance soon. */
    fun runIfPending() {
        if (isOn && !running) app.background({ app.core.syncPending() }) { if (it.getOrDefault(false)) run() }
    }

    /** Called with an error, or `null`. */
    fun run(then: (String?) -> Unit = {}) {
        if (running || !isOn) return
        main.removeCallbacks(soon)
        running = true
        app.changed()
        app.background({
            val account = account
            val key = key
            if (account == null || key == null) throw CoreException(app.getString(R.string.sync_secrets_lost))
            app.core.sync(account, key)
        }) { result ->
            running = false
            val problems = result.getOrNull()?.getJSONArray("errors")?.let { a -> List(a.length()) { a.getString(it) } }.orEmpty()
            val error = result.exceptionOrNull()?.let { it.message ?: it.javaClass.simpleName } ?: problems.joinToString("\n").ifEmpty { null }
            state.edit().apply {
                if (result.isSuccess) putLong("success", System.currentTimeMillis())
                putString("error", error)
            }.apply()
            app.changed()
            then(error)
        }
    }

    private companion object {
        const val INTERVAL = 15 * 60_000L
    }
}
