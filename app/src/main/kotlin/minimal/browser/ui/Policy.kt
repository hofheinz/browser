package minimal.browser.ui

import minimal.browser.R
import minimal.browser.core.Change
import minimal.browser.core.Core
import org.json.JSONObject

/** How a button shows a state. */
enum class Look { NORMAL, MORE, OFF }

/**
 * Something that can be set for each site, and how it is stored.
 *
 * @param mark drawn next to the icon, to tell similar ones apart.
 */
class Policy(val name: String, val label: Int, val icon: Int, val mark: String?, private val kind: Kind, val values: List<Value>) {
    sealed interface Kind {
        /** A switch of docs/FORMAT.md. */
        class Switch(val name: String) : Kind
        /** A rule for a type of requests. */
        class Type(val name: String) : Kind
        /** The list of trusted sites. */
        data object Trusted : Kind
    }

    class Value(val value: String, val label: Int, val look: Look)

    /** What applies to the page of a view (see [Core.siteView]). */
    fun value(view: JSONObject): Value {
        val current = when (kind) {
            is Kind.Switch -> view.getJSONObject("switches").getJSONObject(kind.name).getString("value")
            // Whether filters still apply to what is allowed makes no difference here.
            is Kind.Type -> if (view.getJSONObject("types").optJSONObject(kind.name)?.getString("action") == "block") "block" else "noop"
            is Kind.Trusted -> if (view.isNull("trusted")) "false" else "true"
        }
        return values.firstOrNull { it.value == current } ?: Value(current, 0, Look.NORMAL)
    }

    /** The host whose setting applies, `*` for the user's default, or `null` for the built-in one. */
    fun source(view: JSONObject): String? = when (kind) {
        is Kind.Switch -> view.getJSONObject("switches").getJSONObject(kind.name).let { if (it.isNull("from")) null else it.getString("from") }
        is Kind.Type -> view.getJSONObject("types").optJSONObject(kind.name)?.getString("from")
        is Kind.Trusted -> if (view.isNull("trusted")) null else view.getString("trusted")
    }

    fun isOwn(view: JSONObject) = source(view).let { it != null && it != "*" }

    private fun change(host: String, value: String?) = when (kind) {
        is Kind.Switch -> Change("switch", "${kind.name}: $host", value)
        is Kind.Type -> Change("rule", "$host * ${kind.name}", value)
        is Kind.Trusted -> Change("trusted", host, if (value == "true") true else null)
    }

    /**
     * Sets a value for a page.
     *
     * @param scope the host, one of its parents, or `*` for all sites. Settings of more specific
     *   hosts would take precedence, so they are removed.
     * @param value `null` for whatever applies to all sites.
     */
    fun set(core: Core, page: String, scope: String, value: String?, temporarily: Boolean = false) {
        val host = core.plan(page).host
        if (temporarily) return core.apply(listOf(change(host.ifEmpty { "*" }, value)), true)
        core.apply(hosts(host, scope).map { change(it, null) })
        // No setting is better than one that changes nothing: it follows if the default changes.
        if (value == null || value(core.siteView(page)).value == value) return
        core.apply(listOf(change(scope, value)))
    }

    /** The next value when the button is tapped. */
    fun next(view: JSONObject): Value {
        val at = values.indexOfFirst { it.value == value(view).value }
        return values[(at + 1) % values.size]
    }

    companion object {
        /** A host and its parents, up to `scope`. */
        fun hosts(host: String, scope: String): List<String> {
            if (scope == "*") return listOf(host, "*").distinct().filter { it.isNotEmpty() }
            return generateSequence(host) { it.substringAfter('.', "").ifEmpty { null } }
                .takeWhile { it == scope || it.endsWith(".$scope") }.toList().ifEmpty { listOf(scope) }
        }

        private fun switch(name: String, label: Int, icon: Int, switch: String, on: String, off: String, mark: String? = null) =
            Policy(name, label, icon, mark, Kind.Switch(switch), listOf(Value(on, R.string.allowed, Look.NORMAL), Value(off, R.string.blocked, Look.OFF)))

        private fun type(name: String, label: Int, icon: Int, type: String, mark: String? = null) =
            Policy(name, label, icon, mark, Kind.Type(type), listOf(Value("noop", R.string.allowed, Look.NORMAL), Value("block", R.string.blocked, Look.OFF)))

        private fun lifetime(name: String, label: Int, icon: Int) = Policy(
            name, label, icon, null, Kind.Switch(name),
            listOf(Value("session", R.string.until_closed, Look.NORMAL), Value("allow", R.string.kept, Look.MORE), Value("block", R.string.blocked, Look.OFF)),
        )

        private fun permission(name: String, label: Int) = Policy(
            name, label, 0, null, Kind.Switch(name),
            listOf(Value("ask", R.string.ask, Look.NORMAL), Value("allow", R.string.allowed, Look.MORE), Value("block", R.string.blocked, Look.OFF)),
        )

        /** Switches that are kept, but WebView offers no way to follow them. */
        val NOT_ENFORCED = listOf("no-large-media", "no-csp-reports")

        val ALL: List<Policy> = listOf(
            switch("js", R.string.javascript, R.drawable.ic_js, "no-scripting", "false", "true"),
            type("inline-js", R.string.inline_scripts, R.drawable.ic_inline, "inline-script"),
            type("1p-js", R.string.first_party_scripts, R.drawable.ic_js, "1p-script", "1"),
            type("3p-js", R.string.third_party_scripts, R.drawable.ic_js, "3p-script", "3"),
            type("3p-frames", R.string.third_party_frames, R.drawable.ic_frame, "3p-frame", "3"),
            type("3p", R.string.third_party, R.drawable.ic_block, "3p", "3"),
            type("images", R.string.images, R.drawable.ic_image, "image"),
            lifetime("cookies", R.string.cookies, R.drawable.ic_cookie),
            switch("3p-cookies", R.string.third_party_cookies, R.drawable.ic_cookie, "3p-cookies", "allow", "block", "3"),
            lifetime("storage", R.string.storage, R.drawable.ic_storage),
            Policy("filters", R.string.filters, R.drawable.ic_shield, null, Kind.Trusted, listOf(Value("false", R.string.on, Look.NORMAL), Value("true", R.string.off, Look.OFF))),
            Policy("cosmetic", R.string.cosmetic_filters, R.drawable.ic_shield, "#", Kind.Switch("no-cosmetic-filtering"), listOf(Value("false", R.string.on, Look.NORMAL), Value("true", R.string.off, Look.OFF))),
            switch("fonts", R.string.fonts, R.drawable.ic_font, "no-remote-fonts", "false", "true"),
            switch("popups", R.string.popups, R.drawable.ic_popup, "no-popups", "false", "true"),
            switch("autoplay", R.string.autoplay, R.drawable.ic_autoplay, "no-autoplay", "false", "true"),
            switch("http", R.string.unencrypted, R.drawable.ic_insecure, "allow-http", "true", "false"),
            Policy(
                "dark", R.string.dark_mode, R.drawable.ic_dark, null, Kind.Switch("dark"),
                listOf(
                    Value("auto", R.string.dark_auto, Look.NORMAL), Value("force", R.string.dark_force, Look.MORE),
                    Value("css", R.string.dark_css, Look.MORE), Value("off", R.string.dark_off, Look.OFF),
                ),
            ),
            Policy("desktop", R.string.desktop_site, R.drawable.ic_desktop, null, Kind.Switch("desktop-site"), listOf(Value("false", R.string.off, Look.NORMAL), Value("true", R.string.on, Look.MORE))),
            permission("camera", R.string.camera),
            permission("microphone", R.string.microphone),
            permission("location", R.string.location),
            permission("protected-media", R.string.protected_media),
        )

        operator fun get(name: String) = ALL.first { it.name == name }
    }
}
