package minimal.browser.web

/** Temporary, for experiments. */
object Hooks {
    @Volatile var script: String? = null
    @Volatile var video: ByteArray? = null
    /** Sound is allowed after the first touch. */
    @Volatile var relaxed = false
    /** As if the app did not care about attestation. */
    @Volatile var integrity = false
}
