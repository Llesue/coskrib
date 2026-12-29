package com.writer.app

import android.annotation.SuppressLint
import android.app.Activity
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Color as AndroidColor
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            WriterApp(activity = this)
        }
    }
}

// ---------------------------------------------------------------------------
// Palette — mirrors the web app's warm paper / ink / terracotta theme.
// ---------------------------------------------------------------------------

private data class WriterPalette(
    val dark: Boolean,
    val background: Color,
    val surface: Color,
    val surface2: Color,
    val ink: Color,
    val inkSoft: Color,
    val inkFaint: Color,
    val accent: Color,
    val line: Color,
    val lineStrong: Color,
    val danger: Color,
)

private val LightPalette = WriterPalette(
    dark = false,
    background = Color(0xFFF1ECDF),
    surface = Color(0xFFFFFDF7),
    surface2 = Color(0xFFF7F1E5),
    ink = Color(0xFF211C16),
    inkSoft = Color(0xFF5F5548),
    inkFaint = Color(0xFF938777),
    accent = Color(0xFFC25430),
    line = Color(0x1A211C16),
    lineStrong = Color(0x2E211C16),
    danger = Color(0xFFB3261E),
)

private val DarkPalette = WriterPalette(
    dark = true,
    background = Color(0xFF13110F),
    surface = Color(0xFF1D1A16),
    surface2 = Color(0xFF26221D),
    ink = Color(0xFFF2EBDE),
    inkSoft = Color(0xFFC6BBAB),
    inkFaint = Color(0xFF928777),
    accent = Color(0xFFEE7F58),
    line = Color(0x1AF2EBDE),
    lineStrong = Color(0x33F2EBDE),
    danger = Color(0xFFFF8E82),
)

private fun paletteFor(dark: Boolean): WriterPalette = if (dark) DarkPalette else LightPalette

private const val DEFAULT_SERVER = "http://192.0.2.1:3100"
private const val PREFS_NAME = "writer_prefs"
private const val PREF_SERVER = "server_url"

// ---------------------------------------------------------------------------
// Root app: WebView + native bottom bar + server settings overlay.
// ---------------------------------------------------------------------------

@Composable
private fun WriterApp(activity: ComponentActivity) {
    val prefs = remember { activity.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE) }
    var serverUrl by remember { mutableStateOf(prefs.getString(PREF_SERVER, null) ?: DEFAULT_SERVER) }
    var hasSavedServer by remember { mutableStateOf(prefs.contains(PREF_SERVER)) }
    var showSettings by remember { mutableStateOf(!hasSavedServer) }
    var webDark by remember { mutableStateOf(false) }
    var webView by remember { mutableStateOf<WebView?>(null) }
    var loading by remember { mutableStateOf(true) }
    var pageError by remember { mutableStateOf<String?>(null) }
    var canGoBack by remember { mutableStateOf(false) }
    var pendingFileCallback by remember { mutableStateOf<ValueCallback<Array<Uri>>?>(null) }

    val palette = paletteFor(webDark)

    val filePicker = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        val callback = pendingFileCallback
        pendingFileCallback = null
        callback?.onReceiveValue(if (uris.isNullOrEmpty()) null else uris.toTypedArray())
    }

    LaunchedEffect(webDark) {
        val controller = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
        controller.isAppearanceLightStatusBars = !webDark
        controller.isAppearanceLightNavigationBars = !webDark
    }

    BackHandler(enabled = showSettings || canGoBack) {
        if (showSettings) {
            if (hasSavedServer) {
                showSettings = false
            } else {
                activity.finish()
            }
        } else if (webView?.canGoBack() == true) {
            webView?.goBack()
        }
    }

    MaterialTheme(
        colorScheme = if (webDark) {
            darkColorScheme(
                primary = palette.accent,
                onPrimary = Color(0xFF2A0C09),
                background = palette.background,
                onBackground = palette.ink,
                surface = palette.surface,
                onSurface = palette.ink,
                surfaceVariant = palette.surface2,
                onSurfaceVariant = palette.inkSoft,
                outline = palette.lineStrong,
            )
        } else {
            lightColorScheme(
                primary = palette.accent,
                onPrimary = Color(0xFFFFF8F0),
                background = palette.background,
                onBackground = palette.ink,
                surface = palette.surface,
                onSurface = palette.ink,
                surfaceVariant = palette.surface2,
                onSurfaceVariant = palette.inkSoft,
                outline = palette.lineStrong,
            )
        },
    ) {
        Box(Modifier.fillMaxSize().background(palette.background)) {
            Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing)) {
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    key(serverUrl) {
                        WriterWebView(
                            baseUrl = serverUrl,
                            modifier = Modifier.fillMaxSize(),
                            onThemeChange = { dark -> webDark = dark },
                            onLoadingChange = { value -> loading = value },
                            onErrorChange = { message -> pageError = message },
                            onCanGoBackChange = { value -> canGoBack = value },
                            onWebViewReady = { view -> webView = view },
                            onOpenUrlRequest = { url -> handleOpenUrl(activity, serverUrl, url, webView) },
                            onDownloadRequest = { url, preferredName, userAgent, mimeType ->
                                handleDownload(activity, serverUrl, url, preferredName, userAgent, mimeType, webView)
                            },
                            onPickFile = { callback ->
                                pendingFileCallback?.onReceiveValue(null)
                                pendingFileCallback = callback
                                try {
                                    filePicker.launch("image/*")
                                } catch (error: Throwable) {
                                    pendingFileCallback = null
                                    callback.onReceiveValue(null)
                                    Toast.makeText(activity, "无法打开图片选择器", Toast.LENGTH_SHORT).show()
                                }
                            },
                        )
                    }

                    if (loading && pageError == null) {
                        LinearProgressIndicator(
                            modifier = Modifier.fillMaxWidth().height(2.dp).align(Alignment.TopStart),
                            color = palette.accent,
                            trackColor = Color.Transparent,
                        )
                    }

                    val error = pageError
                    if (error != null) {
                        ConnectionErrorOverlay(
                            palette = palette,
                            serverUrl = serverUrl,
                            message = error,
                            onRetry = {
                                pageError = null
                                loading = true
                                val target = webView?.url?.takeIf { it.startsWith("http") } ?: "$serverUrl/"
                                webView?.loadUrl(target)
                            },
                            onOpenSettings = { showSettings = true },
                        )
                    }
                }

                HorizontalDivider(thickness = 1.dp, color = palette.line)
                WriterBottomBar(
                    palette = palette,
                    canGoBack = canGoBack,
                    onBack = { webView?.goBack() },
                    onHome = {
                        pageError = null
                        loading = true
                        webView?.loadUrl("$serverUrl/")
                    },
                    onReload = {
                        if (pageError != null) {
                            pageError = null
                            loading = true
                            val target = webView?.url?.takeIf { it.startsWith("http") } ?: "$serverUrl/"
                            webView?.loadUrl(target)
                        } else {
                            webView?.reload()
                        }
                    },
                    onSettings = { showSettings = true },
                )
            }

            if (showSettings) {
                Box(
                    Modifier
                        .fillMaxSize()
                        .background(palette.background)
                        .windowInsetsPadding(WindowInsets.safeDrawing),
                ) {
                    ServerSettingsScreen(
                        palette = palette,
                        initialUrl = serverUrl,
                        hasSavedServer = hasSavedServer,
                        onSave = { normalized ->
                            val changed = normalized != serverUrl
                            prefs.edit().putString(PREF_SERVER, normalized).apply()
                            hasSavedServer = true
                            showSettings = false
                            if (changed) {
                                serverUrl = normalized
                                pageError = null
                                loading = true
                                canGoBack = false
                            }
                        },
                        onCancel = { if (hasSavedServer) showSettings = false },
                        onOpenInBrowser = { openExternal(activity, Uri.parse("$serverUrl/")) },
                        onClearBrowsingData = {
                            CookieManager.getInstance().removeAllCookies(null)
                            CookieManager.getInstance().flush()
                            WebStorage.getInstance().deleteAllData()
                        },
                    )
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// WebView wrapper
// ---------------------------------------------------------------------------

private const val BRIDGE_NAME = "WriterAndroid"

private val BRIDGE_SCRIPT = """
(function () {
  function report() {
    try {
      window.WriterAndroid.setTheme(document.documentElement.classList.contains('dark') ? 'dark' : 'light');
    } catch (err) {}
  }
  if (!window.__writerBridgeReady) {
    window.__writerBridgeReady = true;
    document.addEventListener('click', function (e) {
      var el = e.target;
      var a = el && el.closest ? el.closest('a[href]') : null;
      if (!a) return;
      var href = a.getAttribute('href') || '';
      if (!href) return;
      var resolved;
      try { resolved = new URL(href, location.href).href; } catch (err) { return; }
      if (href.indexOf('/export?') !== -1 || href.indexOf('download=1') !== -1 || a.hasAttribute('download')) {
        e.preventDefault();
        e.stopPropagation();
        try { window.WriterAndroid.download(resolved, a.getAttribute('download') || ''); } catch (err) {}
        return;
      }
      if (a.target === '_blank') {
        e.preventDefault();
        e.stopPropagation();
        try { window.WriterAndroid.openUrl(resolved); } catch (err) {}
      }
    }, true);
    try {
      new MutationObserver(report).observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
    } catch (err) {}
  }
  report();
})();
""".trimIndent()

private class WriterBridge(
    private val onTheme: (String) -> Unit,
    private val onDownload: (String, String) -> Unit,
    private val onOpenUrl: (String) -> Unit,
) {
    @JavascriptInterface
    fun setTheme(theme: String?) {
        onTheme(if (theme == "dark") "dark" else "light")
    }

    @JavascriptInterface
    fun download(url: String?, filename: String?) {
        if (!url.isNullOrBlank()) onDownload(url, filename.orEmpty())
    }

    @JavascriptInterface
    fun openUrl(url: String?) {
        if (!url.isNullOrBlank()) onOpenUrl(url)
    }
}

@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun WriterWebView(
    baseUrl: String,
    modifier: Modifier = Modifier,
    onThemeChange: (Boolean) -> Unit,
    onLoadingChange: (Boolean) -> Unit,
    onErrorChange: (String?) -> Unit,
    onCanGoBackChange: (Boolean) -> Unit,
    onWebViewReady: (WebView?) -> Unit,
    onOpenUrlRequest: (String) -> Unit,
    onDownloadRequest: (String, String, String?, String?) -> Unit,
    onPickFile: (ValueCallback<Array<Uri>>) -> Unit,
) {
    val context = LocalContext.current
    val currentBaseUrl by rememberUpdatedState(baseUrl)
    val currentOnTheme by rememberUpdatedState(onThemeChange)
    val currentOnLoading by rememberUpdatedState(onLoadingChange)
    val currentOnError by rememberUpdatedState(onErrorChange)
    val currentOnCanGoBack by rememberUpdatedState(onCanGoBackChange)
    val currentOnWebViewReady by rememberUpdatedState(onWebViewReady)
    val currentOnOpenUrl by rememberUpdatedState(onOpenUrlRequest)
    val currentOnDownload by rememberUpdatedState(onDownloadRequest)
    val currentOnPickFile by rememberUpdatedState(onPickFile)
    val mainHandler = remember { Handler(Looper.getMainLooper()) }

    AndroidView(
        modifier = modifier,
        factory = { ctx ->
            currentOnLoading(true)
            currentOnError(null)
            WebView(ctx).apply {
                layoutParams = ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                )
                setBackgroundColor(AndroidColor.TRANSPARENT)
                settings.apply {
                    javaScriptEnabled = true
                    domStorageEnabled = true
                    javaScriptCanOpenWindowsAutomatically = false
                    setSupportMultipleWindows(false)
                    loadWithOverviewMode = true
                    allowFileAccess = false
                    allowContentAccess = true
                    useWideViewPort = true
                    builtInZoomControls = false
                    displayZoomControls = false
                    cacheMode = WebSettings.LOAD_DEFAULT
                    mediaPlaybackRequiresUserGesture = true
                }
                CookieManager.getInstance().setAcceptCookie(true)
                CookieManager.getInstance().setAcceptThirdPartyCookies(this, false)

                addJavascriptInterface(
                    WriterBridge(
                        onTheme = { theme ->
                            mainHandler.post { currentOnTheme(theme == "dark") }
                        },
                        onDownload = { url, filename ->
                            mainHandler.post {
                                currentOnDownload(url, filename, null, null)
                            }
                        },
                        onOpenUrl = { url ->
                            mainHandler.post { currentOnOpenUrl(url) }
                        },
                    ),
                    BRIDGE_NAME,
                )

                webViewClient = object : WebViewClient() {
                    private fun updateNav(view: WebView) {
                        currentOnCanGoBack(view.canGoBack())
                    }

                    override fun shouldOverrideUrlLoading(
                        view: WebView,
                        request: WebResourceRequest,
                    ): Boolean {
                        val uri = request.url
                        val scheme = uri.scheme?.lowercase()
                        if (scheme == "http" || scheme == "https") {
                            return if (sameOrigin(uri, Uri.parse(currentBaseUrl))) {
                                false
                            } else {
                                currentOnOpenUrl(uri.toString())
                                true
                            }
                        }
                        if (scheme == "mailto") {
                            currentOnOpenUrl(uri.toString())
                            return true
                        }
                        return true
                    }

                    override fun onPageStarted(view: WebView, url: String?, favicon: android.graphics.Bitmap?) {
                        currentOnLoading(true)
                        currentOnError(null)
                        updateNav(view)
                    }

                    override fun onPageFinished(view: WebView, url: String?) {
                        currentOnLoading(false)
                        updateNav(view)
                        view.evaluateJavascript(BRIDGE_SCRIPT, null)
                    }

                    override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
                        updateNav(view)
                    }

                    override fun onReceivedError(
                        view: WebView,
                        request: WebResourceRequest,
                        error: WebResourceError,
                    ) {
                        if (request.isForMainFrame) {
                            currentOnLoading(false)
                            currentOnError(error.description?.toString()?.takeIf { it.isNotBlank() } ?: "无法连接到服务器")
                        }
                    }
                }

                webChromeClient = object : WebChromeClient() {
                    override fun onShowFileChooser(
                        webView: WebView?,
                        filePathCallback: ValueCallback<Array<Uri>>?,
                        fileChooserParams: FileChooserParams?,
                    ): Boolean {
                        if (filePathCallback == null) return false
                        return try {
                            currentOnPickFile(filePathCallback)
                            true
                        } catch (error: Throwable) {
                            filePathCallback.onReceiveValue(null)
                            false
                        }
                    }
                }

                setDownloadListener { url, userAgent, _contentDisposition, mimetype, _ ->
                    currentOnDownload(url, "", userAgent, mimetype)
                }

                loadUrl("$baseUrl/")
                currentOnWebViewReady(this)
            }
        },
        onRelease = { view ->
            currentOnWebViewReady(null)
            view.removeJavascriptInterface(BRIDGE_NAME)
            view.stopLoading()
            view.destroy()
        },
    )
}

// ---------------------------------------------------------------------------
// Native bottom bar
// ---------------------------------------------------------------------------

@Composable
private fun WriterBottomBar(
    palette: WriterPalette,
    canGoBack: Boolean,
    onBack: () -> Unit,
    onHome: () -> Unit,
    onReload: () -> Unit,
    onSettings: () -> Unit,
) {
    Surface(color = palette.surface) {
        Row(
            modifier = Modifier.fillMaxWidth().height(54.dp).padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BottomBarItem(
                icon = Icons.AutoMirrored.Filled.ArrowBack,
                label = "后退",
                enabled = canGoBack,
                palette = palette,
                onClick = onBack,
                modifier = Modifier.weight(1f),
            )
            BottomBarItem(
                icon = Icons.Filled.Home,
                label = "主页",
                enabled = true,
                palette = palette,
                onClick = onHome,
                modifier = Modifier.weight(1f),
            )
            BottomBarItem(
                icon = Icons.Filled.Refresh,
                label = "刷新",
                enabled = true,
                palette = palette,
                onClick = onReload,
                modifier = Modifier.weight(1f),
            )
            BottomBarItem(
                icon = Icons.Filled.Settings,
                label = "设置",
                enabled = true,
                palette = palette,
                onClick = onSettings,
                modifier = Modifier.weight(1f),
            )
        }
    }
}

@Composable
private fun BottomBarItem(
    icon: ImageVector,
    label: String,
    enabled: Boolean,
    palette: WriterPalette,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .fillMaxHeight()
            .alpha(if (enabled) 1f else 0.32f)
            .clickable(enabled = enabled, onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = label,
            tint = palette.inkSoft,
            modifier = Modifier.size(21.dp),
        )
        Spacer(Modifier.height(1.dp))
        Text(
            text = label,
            color = palette.inkFaint,
            fontSize = 10.sp,
            fontWeight = FontWeight.SemiBold,
            lineHeight = 12.sp,
        )
    }
}

// ---------------------------------------------------------------------------
// Connection error overlay
// ---------------------------------------------------------------------------

@Composable
private fun ConnectionErrorOverlay(
    palette: WriterPalette,
    serverUrl: String,
    message: String,
    onRetry: () -> Unit,
    onOpenSettings: () -> Unit,
) {
    Box(
        modifier = Modifier.fillMaxSize().background(palette.background).padding(28.dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
            BrandMark(palette, size = 54.dp)
            Spacer(Modifier.height(20.dp))
            Text(
                text = "没能连上 Writer",
                fontFamily = FontFamily.Serif,
                fontWeight = FontWeight.Bold,
                fontSize = 26.sp,
                color = palette.ink,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(10.dp))
            Text(
                text = message,
                color = palette.inkSoft,
                fontSize = 14.sp,
                lineHeight = 21.sp,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(6.dp))
            Text(
                text = serverUrl,
                color = palette.inkFaint,
                fontFamily = FontFamily.Monospace,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(24.dp))
            Button(
                onClick = onRetry,
                colors = ButtonDefaults.buttonColors(containerColor = palette.ink, contentColor = palette.surface),
                shape = RoundedCornerShape(999.dp),
                modifier = Modifier.height(46.dp),
            ) {
                Text("重试", fontWeight = FontWeight.Bold)
            }
            Spacer(Modifier.height(8.dp))
            TextButton(onClick = onOpenSettings) {
                Text("服务器设置", color = palette.accent, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Server settings / first-run screen
// ---------------------------------------------------------------------------

@Composable
private fun ServerSettingsScreen(
    palette: WriterPalette,
    initialUrl: String,
    hasSavedServer: Boolean,
    onSave: (String) -> Unit,
    onCancel: () -> Unit,
    onOpenInBrowser: () -> Unit,
    onClearBrowsingData: () -> Unit,
) {
    var input by remember { mutableStateOf(initialUrl) }
    var error by remember { mutableStateOf<String?>(null) }
    var cleared by remember { mutableStateOf(false) }

    fun submit() {
        val normalized = normalizeServerUrl(input)
        if (normalized == null) {
            error = "请输入有效的服务器地址，例如 http://192.0.2.1:3100 或 https://writer.example.com"
            return
        }
        error = null
        onSave(normalized)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.background)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp, vertical = 28.dp),
    ) {
        BrandHeader(palette)
        Spacer(Modifier.height(34.dp))
        Text(
            text = "SERVER · 服务器",
            color = palette.accent,
            fontFamily = FontFamily.Monospace,
            fontWeight = FontWeight.Bold,
            fontSize = 11.sp,
            letterSpacing = 1.6.sp,
        )
        Spacer(Modifier.height(10.dp))
        Text(
            text = if (hasSavedServer) "服务器设置" else "连接到你的 Writer",
            fontFamily = FontFamily.Serif,
            fontWeight = FontWeight.Bold,
            fontSize = 34.sp,
            lineHeight = 40.sp,
            color = palette.ink,
        )
        Spacer(Modifier.height(10.dp))
        Text(
            text = "填入 Writer 服务的地址。客户端使用系统 WebView 加载完整的实时编辑体验：多人同时编辑、Anon 光标、图片上传与灯箱、下载、PIN 门与文章设置。",
            color = palette.inkSoft,
            fontSize = 14.sp,
            lineHeight = 22.sp,
        )
        Spacer(Modifier.height(26.dp))

        Text(
            text = "服务器地址",
            color = palette.ink,
            fontSize = 13.sp,
            fontWeight = FontWeight.Bold,
        )
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = input,
            onValueChange = {
                input = it
                error = null
            },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            isError = error != null,
            placeholder = { Text("http://192.0.2.1:3100", color = palette.inkFaint) },
            shape = RoundedCornerShape(14.dp),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = { submit() }),
            colors = OutlinedTextFieldDefaults.colors(
                focusedTextColor = palette.ink,
                unfocusedTextColor = palette.ink,
                focusedContainerColor = palette.surface,
                unfocusedContainerColor = palette.surface,
                focusedBorderColor = palette.accent,
                unfocusedBorderColor = palette.lineStrong,
                errorBorderColor = palette.danger,
                cursorColor = palette.accent,
            ),
        )
        Spacer(Modifier.height(8.dp))
        if (error != null) {
            Text(
                text = error ?: "",
                color = palette.danger,
                fontSize = 12.5.sp,
                lineHeight = 18.sp,
                fontWeight = FontWeight.SemiBold,
            )
        } else {
            Text(
                text = "默认地址是局域网里的 Writer 服务；如果换了网络环境或绑定了域名，可以在这里修改。",
                color = palette.inkFaint,
                fontSize = 12.sp,
                lineHeight = 18.sp,
            )
        }

        Spacer(Modifier.height(24.dp))
        Button(
            onClick = { submit() },
            modifier = Modifier.fillMaxWidth().height(48.dp),
            shape = RoundedCornerShape(999.dp),
            colors = ButtonDefaults.buttonColors(containerColor = palette.ink, contentColor = palette.surface),
        ) {
            Text(
                text = if (hasSavedServer) "保存并进入" else "进入 Writer",
                fontWeight = FontWeight.Bold,
                fontSize = 15.sp,
            )
        }
        if (hasSavedServer) {
            Spacer(Modifier.height(10.dp))
            OutlinedButton(
                onClick = onCancel,
                modifier = Modifier.fillMaxWidth().height(46.dp),
                shape = RoundedCornerShape(999.dp),
                colors = ButtonDefaults.outlinedButtonColors(contentColor = palette.ink),
            ) {
                Text("取消", fontWeight = FontWeight.SemiBold)
            }
        }

        Spacer(Modifier.height(28.dp))
        HorizontalDivider(color = palette.line)
        Spacer(Modifier.height(18.dp))
        Text(
            text = "其他操作",
            color = palette.ink,
            fontSize = 13.sp,
            fontWeight = FontWeight.Bold,
        )
        Spacer(Modifier.height(6.dp))
        TextButton(onClick = onOpenInBrowser, contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 0.dp)) {
            Text("在浏览器中打开当前地址", color = palette.accent, fontWeight = FontWeight.SemiBold)
        }
        TextButton(
            onClick = {
                onClearBrowsingData()
                cleared = true
            },
            contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 0.dp),
        ) {
            Text("清除登录状态（Cookie 与本地存储）", color = palette.danger, fontWeight = FontWeight.SemiBold)
        }
        if (cleared) {
            Text(
                text = "已清除 Cookie 与本地存储；重新进入或刷新页面后会生成新的 Anon 身份。",
                color = palette.inkFaint,
                fontSize = 12.sp,
                lineHeight = 18.sp,
            )
        }

        Spacer(Modifier.weight(1f))
        Spacer(Modifier.height(28.dp))
        HorizontalDivider(color = palette.line)
        Spacer(Modifier.height(14.dp))
        Text(
            text = "Writer v${BuildConfig.VERSION_NAME} · 单 Rust 后端 · 实时共享文档",
            color = palette.inkFaint,
            fontFamily = FontFamily.Monospace,
            fontSize = 10.5.sp,
            letterSpacing = 0.3.sp,
            modifier = Modifier.fillMaxWidth(),
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(6.dp))
    }
}

@Composable
private fun BrandHeader(palette: WriterPalette) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        BrandMark(palette, size = 40.dp)
        Spacer(Modifier.width(11.dp))
        Text(
            text = "Writer",
            fontFamily = FontFamily.Serif,
            fontWeight = FontWeight.Bold,
            fontSize = 22.sp,
            color = palette.ink,
        )
    }
}

@Composable
private fun BrandMark(palette: WriterPalette, size: androidx.compose.ui.unit.Dp) {
    Box(
        modifier = Modifier.size(size).clip(RoundedCornerShape(size * 0.31f)).background(palette.ink),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = "w",
            color = palette.surface,
            fontFamily = FontFamily.Serif,
            fontStyle = FontStyle.Italic,
            fontWeight = FontWeight.Bold,
            fontSize = (size.value * 0.68f).sp,
        )
        Box(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(top = size * 0.17f, end = size * 0.18f)
                .size(size * 0.16f)
                .clip(CircleShape)
                .background(Color(0xFFE26842)),
        )
    }
}

// ---------------------------------------------------------------------------
// URL / downloads / external intents
// ---------------------------------------------------------------------------

private fun normalizeServerUrl(raw: String): String? {
    var value = raw.trim()
    if (value.isEmpty()) return null
    if (!value.startsWith("http://", ignoreCase = true) && !value.startsWith("https://", ignoreCase = true)) {
        value = "http://$value"
    }
    val uri = runCatching { Uri.parse(value) }.getOrNull() ?: return null
    val scheme = uri.scheme?.lowercase()
    if (scheme != "http" && scheme != "https") return null
    val host = uri.host
    if (host.isNullOrBlank()) return null
    val portPart = if (uri.port != -1) ":${uri.port}" else ""
    return "$scheme://$host$portPart"
}

private fun effectivePort(uri: Uri): Int {
    if (uri.port != -1) return uri.port
    return if (uri.scheme.equals("https", ignoreCase = true)) 443 else 80
}

private fun sameOrigin(a: Uri, b: Uri): Boolean {
    return a.scheme.equals(b.scheme, ignoreCase = true) &&
        a.host.equals(b.host, ignoreCase = true) &&
        effectivePort(a) == effectivePort(b)
}

private fun openExternal(context: Context, uri: Uri) {
    try {
        val intent = Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(context, "没有可以打开这个链接的应用", Toast.LENGTH_SHORT).show()
    } catch (_: Throwable) {
        Toast.makeText(context, "无法打开链接", Toast.LENGTH_SHORT).show()
    }
}

private fun handleOpenUrl(activity: Activity, serverUrl: String, url: String, webView: WebView?) {
    val uri = runCatching { Uri.parse(url) }.getOrNull() ?: return
    when (uri.scheme?.lowercase()) {
        "http", "https" -> {
            if (sameOrigin(uri, Uri.parse(serverUrl))) {
                webView?.loadUrl(url)
            } else {
                openExternal(activity, uri)
            }
        }
        "mailto" -> openExternal(activity, uri)
    }
}

private fun handleDownload(
    activity: Activity,
    serverUrl: String,
    url: String,
    preferredName: String?,
    userAgent: String?,
    mimeType: String?,
    webView: WebView?,
) {
    val uri = runCatching { Uri.parse(url) }.getOrNull() ?: return
    if (!sameOrigin(uri, Uri.parse(serverUrl))) return
    val cookie = CookieManager.getInstance().getCookie(url)
    val ua = userAgent ?: webView?.settings?.userAgentString
    enqueueDownload(activity, uri, preferredName, ua, mimeType, cookie)
}

private fun enqueueDownload(
    context: Context,
    uri: Uri,
    preferredName: String?,
    userAgent: String?,
    mimeType: String?,
    cookie: String?,
) {
    val path = uri.path ?: ""
    val slugMatch = Regex("/api/articles/([^/]+)/export").find(path)
    val format = uri.getQueryParameter("format")?.lowercase()
    var filename = preferredName?.trim().orEmpty()
    if (filename.isNotEmpty()) {
        filename = filename.substringAfterLast('/').substringAfterLast('\\')
    }
    if (filename.isEmpty() && slugMatch != null) {
        val slug = slugMatch.groupValues[1]
        filename = "$slug.${if (format == "txt") "txt" else "md"}"
    }
    if (filename.isEmpty() && (uri.getQueryParameter("download") == "1" || path.contains("/attachments/"))) {
        val extension = when (mimeType?.lowercase()) {
            "image/png" -> "png"
            "image/jpeg" -> "jpg"
            "image/gif" -> "gif"
            "image/webp" -> "webp"
            else -> null
        }
        val id = path.substringAfterLast('/').ifBlank { "image" }
        filename = if (extension != null) "writer-$id.$extension" else "writer-$id"
    }
    if (filename.isEmpty()) filename = "writer-download-${System.currentTimeMillis()}"
    filename = filename.replace(Regex("[\\\\/:*?\"<>|\\u0000-\\u001F]"), "_").take(120)
    if (filename.isEmpty()) filename = "writer-download"

    try {
        val request = DownloadManager.Request(uri)
            .setTitle(filename)
            .setDescription("Writer 下载")
            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
            .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, "Writer/$filename")
            .setAllowedOverMetered(true)
            .setAllowedOverRoaming(false)
        if (!cookie.isNullOrBlank()) request.addRequestHeader("Cookie", cookie)
        if (!userAgent.isNullOrBlank()) request.addRequestHeader("User-Agent", userAgent)
        val manager = context.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
        manager.enqueue(request)
        Toast.makeText(context, "开始下载 $filename", Toast.LENGTH_SHORT).show()
    } catch (error: Throwable) {
        Toast.makeText(context, "下载失败：${error.message ?: "未知错误"}", Toast.LENGTH_LONG).show()
    }
}
