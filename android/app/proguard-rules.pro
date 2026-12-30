# Keep WebView JavaScript bridge methods called from injected page scripts.
-keepclassmembers class * {
    @android.webkit.JavascriptInterface <methods>;
}
-keepattributes JavascriptInterface
