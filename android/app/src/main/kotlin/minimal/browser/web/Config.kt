package minimal.browser.web

import android.net.Uri
import minimal.browser.core.Lifetime
import minimal.browser.core.PagePlan

/** What a WebView tells pages: always light, like the app, or dark. The last one also darkens pages that are not. */
enum class Shade { LIGHT, AUTO, FORCED }

/**
 * How a WebView is set up. This does not change during its life, so that there is never a doubt
 * which settings a page runs under. The exception are forms sent to a site with other settings:
 * their content could not be carried over to a new WebView.
 */
data class Config(
    val profile: String,
    val javascript: Boolean,
    val thirdPartyCookies: Boolean,
    val domStorage: Boolean,
    val desktop: Boolean,
    val shade: Shade,
    val protectedMedia: Boolean,
) {
    companion object {
        fun of(plan: PagePlan, privateId: String?) = Config(
            profile = profile(plan, privateId),
            javascript = plan.javascript,
            thirdPartyCookies = plan.thirdPartyCookies,
            domStorage = plan.storage != Lifetime.BLOCK,
            desktop = plan.desktopSite,
            shade = when (plan.dark) {
                "off" -> Shade.LIGHT
                "force" -> Shade.FORCED
                // Inverting a page that is already dark would make it bright.
                "css" -> Shade.LIGHT
                else -> Shade.AUTO
            },
            protectedMedia = plan.protectedMedia,
        )
    }
}

const val DEFAULT_PROFILE = "Default"

/** Prefix of profiles that are deleted at the next start. */
const val PRIVATE_PREFIX = "private-"
private const val CONTAINER_PREFIX = "container-"
private const val NO_COOKIES = "no-cookies"

private fun profile(plan: PagePlan, privateId: String?): String = when {
    privateId != null -> PRIVATE_PREFIX + privateId + if (plan.cookies == Lifetime.BLOCK) "-$NO_COOKIES" else ""
    plan.cookies == Lifetime.BLOCK -> NO_COOKIES
    plan.container.isNotEmpty() -> CONTAINER_PREFIX + plan.container
    else -> DEFAULT_PROFILE
}

fun refusesCookies(profile: String) = profile.endsWith(NO_COOKIES) && !profile.startsWith(CONTAINER_PREFIX)

val String.isWeb get() = startsWith("https://", true) || startsWith("http://", true)

/**
 * Whether a URL is loaded without encryption over a network. The device itself does not count, as
 * in all browsers.
 */
fun isInsecure(url: String): Boolean {
    if (!url.startsWith("http://", true)) return false
    val host = Uri.parse(url).host?.lowercase()?.trimEnd('.') ?: return true
    return !(host == "localhost" || host.endsWith(".localhost") || host == "127.0.0.1" || host == "[::1]")
}

/** The same address with encryption. */
fun secured(url: String): String {
    val uri = Uri.parse(url)
    val builder = uri.buildUpon().scheme("https")
    // An explicit port 80 would lead to the wrong server.
    if (uri.port == 80) builder.encodedAuthority(uri.encodedAuthority!!.removeSuffix(":80"))
    return builder.build().toString()
}
