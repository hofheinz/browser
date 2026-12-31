# Called from native code.
-keep class minimal.browser.core.Native { *; }
-keep interface minimal.browser.core.Http { *; }

# Called from the page script.
-keepclassmembers class * {
    @android.webkit.JavascriptInterface <methods>;
}
