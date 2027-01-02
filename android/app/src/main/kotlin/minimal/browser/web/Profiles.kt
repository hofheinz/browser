package minimal.browser.web

import android.annotation.SuppressLint
import android.webkit.CookieManager
import android.webkit.ServiceWorkerClient
import android.webkit.ServiceWorkerController
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebStorage
import androidx.webkit.CustomHeader
import androidx.webkit.ProfileStore
import androidx.webkit.WebViewFeature

/** Whether the installed WebView can do something. */
fun supports(feature: String) = WebViewFeature.isFeatureSupported(feature)

/**
 * Separate cookies, storage and renderer processes. Only to be used on the main thread.
 *
 * WebView remembers profiles, but not how they were set up.
 */
@SuppressLint("RequiresFeature") // Checked once, in `separate`.
class Profiles(private val interceptServiceWorker: (profile: String, WebResourceRequest) -> WebResourceResponse?) {
    class Data(val cookies: CookieManager, val storage: WebStorage)

    val separate = supports(WebViewFeature.MULTI_PROFILE)
    private val ready = HashMap<String, Data>()

    /** Removes what is left of private tabs. Only possible before a profile is used. */
    fun removeLeftovers() {
        if (!separate) return
        val store = ProfileStore.getInstance()
        for (name in store.allProfileNames) {
            if (!name.startsWith(PRIVATE_PREFIX)) continue
            try {
                store.deleteProfile(name)
            } catch (_: IllegalStateException) {
                // Still in use. The next start will do.
            }
        }
    }

    fun names(): List<String> = if (separate) ProfileStore.getInstance().allProfileNames else listOf(DEFAULT_PROFILE)

    /** Prepares a profile, which must happen before any WebView uses it. */
    operator fun get(name: String): Data = ready.getOrPut(name) {
        if (!separate) {
            check(name == DEFAULT_PROFILE)
            prepare(name, ServiceWorkerController.getInstance())
            return@getOrPut Data(CookieManager.getInstance(), WebStorage.getInstance())
        }
        val profile = ProfileStore.getInstance().getOrCreateProfile(name)
        profile.cookieManager.setAcceptCookie(!refusesCookies(name))
        prepare(name, profile.serviceWorkerController)
        if (supports(WebViewFeature.CUSTOM_REQUEST_HEADERS)) {
            // Otherwise every site is told which app this is.
            profile.addCustomHeader(CustomHeader("X-Requested-With", "", setOf("*")))
        }
        Data(profile.cookieManager, profile.webStorage)
    }

    private fun prepare(name: String, workers: ServiceWorkerController) {
        workers.serviceWorkerWebSettings.apply {
            allowContentAccess = false
            allowFileAccess = false
        }
        workers.setServiceWorkerClient(object : ServiceWorkerClient() {
            override fun shouldInterceptRequest(request: WebResourceRequest) = interceptServiceWorker(name, request)
        })
    }
}
