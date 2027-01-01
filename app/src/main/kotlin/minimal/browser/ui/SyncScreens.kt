package minimal.browser.ui

import android.app.Activity.RESULT_OK
import android.content.Intent
import android.graphics.Typeface
import android.text.InputType
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import minimal.browser.BuildConfig
import minimal.browser.R
import minimal.browser.Sync
import minimal.browser.core.Account
import minimal.browser.core.CoreException
import minimal.browser.core.Folder
import java.text.DateFormat
import java.util.Date

private val Account.Kind.label get() = when (this) {
    Account.Kind.WEBDAV -> R.string.sync_webdav
    Account.Kind.CALDAV -> R.string.sync_caldav
    Account.Kind.CARDDAV -> R.string.sync_carddav
    Account.Kind.FOLDER -> R.string.sync_folder
}

class SyncScreen(activity: MainActivity) : ListScreen(activity, activity.getString(R.string.sync)) {
    private val app = activity.app
    private val sync = app.sync
    private var working = false

    override fun signature() = listOf(
        sync.isOn, sync.isConnected, sync.running, sync.lastSuccess, sync.lastError, working, core.get("device").toString(), core.sharing().toString(), sync.isUploading, sync.hours,
    )

    override fun LinearLayout.fill() {
        if (!sync.isOn) {
            note(text(R.string.sync_note))
            row(text(R.string.sync_set_up), text(R.string.sync_set_up_note), context.tinted(R.drawable.ic_add)) { edit() }
            return choices()
        }
        val state = when {
            sync.running -> text(if (sync.isConnected) R.string.sync_running else R.string.sync_connecting)
            !sync.isConnected -> text(R.string.sync_not_connected)
            sync.lastSuccess == 0L -> text(R.string.sync_never)
            else -> time(sync.lastSuccess)
        }
        row(text(if (sync.isConnected) R.string.sync_now else R.string.retry), state, context.tinted(R.drawable.ic_sync)) { run() }
        sync.lastError?.let { error -> row(text(R.string.error), error, context.tinted(R.drawable.ic_warning, android.R.attr.colorError)) { details(error) } }
        sync.account?.let {
            val where = if (it.kind == Account.Kind.FOLDER) Folder.name(it.url) else "${it.url}\n${it.user}"
            row(text(it.kind.label), where, context.tinted(if (it.kind == Account.Kind.FOLDER) R.drawable.ic_folder else R.drawable.ic_link)) { edit() }
        }
        times()
        choices()
        heading(R.string.sync_devices)
        val name = sync.deviceName(core.device) ?: core.device
        row(name, text(R.string.sync_this_device)) { context.askText(text(R.string.sync_device_name), name) { sync.name(it) } }
        for ((id, time) in core.syncDevices()) row(sync.deviceName(id) ?: id, if (time > 0) time(time) else null)
        if (sync.isConnected) note(text(R.string.sync_others))
        heading(R.string.security)
        if (sync.isConnected) row(text(R.string.sync_change_password), text(if (working) R.string.sync_connecting else R.string.sync_change_password_note)) { changePassword("") }
        row(text(R.string.sync_turn_off), text(R.string.sync_turn_off_note)) { context.ask(text(R.string.sync_turn_off), R.string.sync_turn_off, text(R.string.sync_turn_off_note)) { sync.turnOff(); update() } }
    }

    private fun time(time: Long) = text(R.string.sync_last, DateFormat.getDateTimeInstance().format(Date(time)))

    private fun LinearLayout.times() {
        heading(R.string.sync_when)
        toggle(R.string.sync_upload, R.string.sync_upload_note, sync.isUploading) { on -> activity.attempt { core.set("setting", Sync.UPLOAD, if (on) null else false) } }
        row(text(R.string.sync_regularly), interval(sync.hours)) {
            val options = (listOf(1, 6, 24, 168, 0) + sync.hours).distinct().sortedBy { if (it == 0) Int.MAX_VALUE else it }
            context.choose(text(R.string.sync_regularly), options.map(::interval) + text(R.string.other), options.indexOf(sync.hours)) { i ->
                if (i < options.size) return@choose setHours(options[i])
                context.askText(text(R.string.sync_hours), sync.hours.toString(), InputType.TYPE_CLASS_NUMBER) { text -> text.trim().toIntOrNull()?.let(::setHours) }
            }
        }
    }

    private fun setHours(hours: Int) = activity.attempt { core.set("setting", Sync.HOURS, hours.takeUnless { it == 24 }) }

    private fun interval(hours: Int) = when (hours) {
        0 -> text(R.string.sync_no)
        24 -> text(R.string.sync_daily)
        168 -> text(R.string.sync_weekly)
        else -> activity.resources.getQuantityString(R.plurals.sync_every, hours, hours)
    }

    /** What is shared with which devices. */
    private fun LinearLayout.choices() {
        heading(R.string.sync_what)
        val sharing = core.sharing()
        val kind = if (sharing.getString("kind").endsWith("tablet")) R.string.sync_tablets else R.string.sync_phones
        val names = mapOf("all" to R.string.sync_all, "kind" to kind, "off" to R.string.sync_off)
        val groups = sharing.getJSONArray("groups")
        for (i in 0 until groups.length()) {
            val group = groups.getJSONObject(i).getString("group")
            val share = groups.getJSONObject(i).getString("share")
            val title = when (group) {
                "bookmarks" -> R.string.bookmarks
                "sites" -> R.string.sync_sites
                "filters" -> R.string.sync_filters
                "settings" -> R.string.sync_settings
                "view" -> R.string.sync_view
                "toolbars" -> R.string.toolbars
                else -> continue
            }
            // Those of phones are of no use on tablets.
            val options = names.keys.filter { group != "toolbars" || it != "all" }
            row(text(title), text(names.getValue(share))) {
                context.choose(text(title), options.map { text(names.getValue(it)) }, options.indexOf(share)) { core.share(group, options[it]); update() }
            }
        }
    }

    private fun edit() = activity.open(SyncAccountScreen(activity, ::run))

    private fun run() {
        sync.run { outcome ->
            when (outcome.created) {
                true -> activity.message(text(R.string.sync_created))
                false -> activity.message(text(R.string.sync_joined))
                null -> Unit
            }
        }
        update()
    }

    /** What exactly went wrong, for those who can do something about it. */
    private fun details(error: String) {
        val requests = core.syncRequests().joinToString("\n")
        activity.dialog(text(R.string.error)) {
            setView(ScrollView(activity).apply {
                addView(activity.column {
                    setPadding(activity.dp(20), activity.dp(8), activity.dp(20), 0)
                    add(activity.label(error, 15f).apply { setTextIsSelectable(true) })
                    if (requests.isNotEmpty()) {
                        add(activity.label(text(R.string.sync_requests), 13f, android.R.attr.textColorSecondary).apply { setPadding(0, activity.dp(16), 0, activity.dp(4)) })
                        add(activity.label(requests, 12f).apply { typeface = Typeface.MONOSPACE; setTextIsSelectable(true) })
                    }
                })
            })
            setNeutralButton(R.string.copy) { _, _ -> activity.copy("$error\n\n$requests\n\n${BuildConfig.VERSION_NAME}") }
            setNegativeButton(R.string.close, null)
            setPositiveButton(R.string.sync_edit) { _, _ -> edit() }
        }
    }

    private fun changePassword(entered: String) {
        val field = PasswordField(activity, entered)
        activity.dialog(text(R.string.sync_change_password)) {
            setView(activity.column {
                setPadding(activity.dp(20), activity.dp(8), activity.dp(20), 0)
                labelled(R.string.sync_password, field, field.field)
            })
            setNegativeButton(android.R.string.cancel, null)
            setPositiveButton(android.R.string.ok) { _, _ ->
                working = true
                update()
                app.background({ sync.changePassword(field.text) }) { result ->
                    working = false
                    update()
                    val e = result.exceptionOrNull() ?: return@background activity.message(text(R.string.saved))
                    if (e !is CoreException) throw e
                    activity.dialog(text(R.string.error)) {
                        setMessage(e.message)
                        setNegativeButton(android.R.string.cancel, null)
                        setPositiveButton(R.string.retry) { _, _ -> changePassword(field.text) }
                    }
                }
            }
        }
    }
}

/** Everything about an account on one page. It is saved whether it works or not. */
class SyncAccountScreen(activity: MainActivity, private val saved: () -> Unit) : Screen(activity, activity.getString(R.string.sync_account)) {
    private val sync = activity.app.sync
    private val old = sync.account
    private var kind = old?.kind ?: Account.Kind.WEBDAV
    private var folder = old?.url?.takeIf { kind == Account.Kind.FOLDER }
    private val address = activity.field(old?.url?.takeIf { folder == null } ?: "https://", type = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI)
    private val user = activity.field(old?.user.orEmpty(), type = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)
        .apply { setAutofillHints(View.AUTOFILL_HINT_USERNAME) }
    // What has worked is not shown again, as it may be someone else who is looking.
    private val password = PasswordField(activity, old?.password?.takeIf { !sync.isConnected }.orEmpty()).apply { field.setAutofillHints(View.AUTOFILL_HINT_PASSWORD) }
    private val encryption = PasswordField(activity, sync.encryption.orEmpty())

    private val online = ArrayList<View>()
    private lateinit var kindRow: Row
    private lateinit var folderRow: Row
    private lateinit var placesRow: Row
    private lateinit var kindNote: View

    override fun build(): View {
        val content = activity.column {
            setPadding(0, 0, 0, activity.dp(24))
            kindRow = row(text(R.string.sync_kind), "", context.tinted(R.drawable.ic_sync)) {
                val kinds = Account.Kind.entries
                context.choose(text(R.string.sync_kind), kinds.map { text(it.label) }, kinds.indexOf(kind)) { kind = kinds[it]; update() }
            }
            kindNote = note("")
            folderRow = row(text(R.string.sync_folder), "", context.tinted(R.drawable.ic_folder)) { pickFolder() }
            add(context.column {
                setPadding(context.dp(12), 0, context.dp(12), 0)
                online += labelled(R.string.sync_address, address)
                online += address
                online += labelled(R.string.user_name, user)
                online += user
                online += labelled(R.string.password, password, password.field)
                online += password
                if (sync.isConnected) password.field.hint = text(R.string.sync_unchanged)
            })
            placesRow = row("", text(R.string.sync_choose_place_note), context.tinted(R.drawable.ic_bookmarks)) { choosePlace() }
            add(context.column {
                setPadding(context.dp(12), 0, context.dp(12), 0)
                labelled(R.string.sync_password, encryption, encryption.field)
                if (sync.isConnected) encryption.field.hint = text(R.string.sync_unchanged)
            })
            note(text(if (sync.isConnected) R.string.sync_password_known else R.string.sync_password_note))
            add(Button(context).apply { text = text(R.string.sync_save); setOnClickListener { save() } }).layoutParams.let {
                (it as LinearLayout.LayoutParams).setMargins(context.dp(12), context.dp(12), context.dp(12), 0)
            }
        }
        update()
        return ScrollView(activity).apply { addView(content) }
    }

    private fun update() {
        kindRow.summary.text = text(kind.label)
        (kindNote as android.widget.TextView).text = text(
            when (kind) {
                Account.Kind.WEBDAV -> R.string.sync_webdav_note
                Account.Kind.CALDAV -> R.string.sync_caldav_note
                Account.Kind.CARDDAV -> R.string.sync_carddav_note
                Account.Kind.FOLDER -> R.string.sync_folder_note
            }
        )
        fun View.showIf(condition: Boolean) { visibility = if (condition) View.VISIBLE else View.GONE }
        val isFolder = kind == Account.Kind.FOLDER
        online.forEach { it.showIf(!isFolder) }
        folderRow.showIf(isFolder)
        folderRow.summary.text = folder?.let(Folder::name) ?: text(R.string.sync_choose_folder)
        placesRow.showIf(kind == Account.Kind.CALDAV || kind == Account.Kind.CARDDAV)
        placesRow.title.text = text(if (kind == Account.Kind.CALDAV) R.string.sync_choose_calendar else R.string.sync_choose_address_book)
    }

    private fun entered(): Account {
        val url = if (kind == Account.Kind.FOLDER) folder.orEmpty() else address.text.toString().trim()
        val name = if (kind == Account.Kind.FOLDER) "" else user.text.toString().trim()
        // An empty field means that the password stays as it was, but only for the same server.
        val known = old?.password?.takeIf { sync.isConnected && password.text.isEmpty() && Sync.isSameStorage(old, Account(url, name, "", kind)) }
        return Account(url, name, if (kind == Account.Kind.FOLDER) "" else known ?: password.text, kind)
    }

    private fun pickFolder() = activity.start(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)) { result, data ->
        if (result == RESULT_OK) data?.data?.let { folder = it.toString(); update() }
    }

    private fun choosePlace() {
        activity.message(text(R.string.sync_connecting))
        activity.app.background({ core.syncPlaces(entered()) }) { result ->
            val places = result.getOrElse { e -> if (e is CoreException) return@background activity.message(e.message!!) else throw e }
            if (places.isEmpty()) return@background activity.message(text(R.string.sync_no_places))
            activity.choose(placesRow.title.text, places.map { it.first }, -1) { address.setText(places[it].second) }
        }
    }

    private fun save() {
        val account = entered()
        if (account.url.isEmpty()) return activity.message(text(R.string.sync_choose_folder))
        val isNew = !sync.isConnected || !Sync.isSameStorage(old, account)
        if (isNew && encryption.text.isEmpty()) {
            encryption.field.error = text(R.string.sync_password_missing)
            encryption.field.requestFocus()
            return
        }
        activity.attempt {
            sync.setUp(account, encryption.text.ifEmpty { null })
            close()
            saved()
        }
    }
}
