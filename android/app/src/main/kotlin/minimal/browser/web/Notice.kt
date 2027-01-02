package minimal.browser.web

import minimal.browser.core.Reason

/** Something that is shown in place of a page. */
sealed interface Notice {
    val url: String

    /** A filter blocks the page. */
    class Blocked(override val url: String, val reason: Reason?) : Notice

    /** The site cannot be reached with encryption. */
    class Insecure(override val url: String, val error: String?) : Notice

    class Failed(override val url: String, val error: String) : Notice

    class BadCertificate(override val url: String, val error: String) : Notice

    /** The process that showed the page has ended. */
    class Crashed(override val url: String) : Notice

    /** A form was to be sent to a site with separate cookies. */
    class FormLost(override val url: String) : Notice

    /** The installed WebView cannot do what the settings ask for. */
    class Unsupported(override val url: String, val feature: String) : Notice
}
