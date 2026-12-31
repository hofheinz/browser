package minimal.browser.core

/** The library built from core/browser-jni. Everything is passed as bytes, texts in UTF-8. */
internal object Native {
    init {
        System.loadLibrary("browser_jni")
    }

    @JvmStatic external fun open(directory: ByteArray, languages: ByteArray): ByteArray

    @JvmStatic external fun call(engine: Long, method: ByteArray, argument: ByteArray, http: Http?): ByteArray
}

/** Sends requests for the core. Called by name from native code. */
fun interface Http {
    fun send(request: ByteArray): ByteArray
}
