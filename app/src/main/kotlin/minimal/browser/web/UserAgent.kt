package minimal.browser.web

import android.content.Context
import android.webkit.WebSettings
import androidx.webkit.UserAgentMetadata
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewFeature

/**
 * How the browser identifies itself. The default of WebView tells the model of the device in old
 * versions, and that it is an app, which some sites refuse to log in.
 */
object UserAgent {
    private var version = "0"
    private var mobile = ""

    fun version(context: Context): String {
        if (version == "0") {
            val default = WebSettings.getDefaultUserAgent(context)
            version = Regex("""Chrome/(\d+)""").find(default)?.groupValues?.get(1) ?: "0"
            mobile = if ("Mobile" in default) " Mobile" else ""
        }
        return version
    }

    fun text(context: Context, desktop: Boolean): String {
        val version = version(context)
        val (system, kind) = if (desktop) "X11; Linux x86_64" to "" else "Linux; Android 10; K" to mobile
        return "Mozilla/5.0 ($system) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/$version.0.0.0$kind Safari/537.36"
    }

    fun apply(settings: WebSettings, context: Context, desktop: Boolean) {
        settings.userAgentString = text(context, desktop)
        if (!supports(WebViewFeature.USER_AGENT_METADATA)) return
        val version = version(context)
        val brands = listOf("Chromium" to version, "Not_A Brand" to "24").map { (name, v) ->
            UserAgentMetadata.BrandVersion.Builder().setBrand(name).setMajorVersion(v).setFullVersion("$v.0.0.0").build()
        }
        WebSettingsCompat.setUserAgentMetadata(
            settings,
            UserAgentMetadata.Builder().setBrandVersionList(brands).setFullVersion("$version.0.0.0")
                .setMobile(!desktop && mobile.isNotEmpty())
                .setPlatform(if (desktop) "Linux" else "Android").setPlatformVersion("").setArchitecture("").setModel("")
                .build(),
        )
    }
}
