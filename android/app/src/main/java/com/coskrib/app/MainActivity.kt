package com.coskrib.app

import android.annotation.SuppressLint
import android.app.Activity
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color as AndroidColor
import android.graphics.Matrix
import android.graphics.drawable.ColorDrawable
import android.media.ExifInterface
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.print.PrintAttributes
import android.print.PrintManager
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
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imeAnimationSource
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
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
import androidx.core.content.FileProvider
import androidx.core.view.WindowCompat
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.drawable.Icon as AndroidIcon
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import org.json.JSONObject
import java.io.File

private data class PendingLink(
    val serverUrl: String?,
    val path: String?,
)

private data class NavigationRequest(
    val id: Int,
    val path: String,
)

private data class PendingServerConfirm(
    val serverUrl: String,
    val path: String,
)

private enum class Tab { HOME, MINE, SETTINGS }

private data class Palette(
    val dark: Boolean,
    val bg: Color,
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

private val LightPalette = Palette(
    dark = false,
    bg = Color(0xFFF1ECDF),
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

private val DarkPalette = Palette(
    dark = true,
    bg = Color(0xFF0A0907),
    surface = Color(0xFF231F1A),
    surface2 = Color(0xFF2D2822),
    ink = Color(0xFFF2EBDE),
    inkSoft = Color(0xFFC6BBAB),
    inkFaint = Color(0xFF928777),
    accent = Color(0xFFEE7F58),
    line = Color(0x1AF2EBDE),
    lineStrong = Color(0x33F2EBDE),
    danger = Color(0xFFFF8E82),
)

class MainActivity : ComponentActivity() {
    private lateinit var store: ServerStore
    private var pendingLink by mutableStateOf<PendingLink?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        store = ServerStore(applicationContext)
        handleIntent(intent)
        setContent {
            CoskribShell(store = store, pendingLink = pendingLink, onConsumeLink = { pendingLink = null })
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        updateShortcuts()
    }

    override fun onPause() {
        super.onPause()
        val servers = store.loadServers()
        val current = store.loadCurrentServerId()
        servers.firstOrNull { it.id == current }?.let { server ->
            snapshotServerCookies(store, server)
        }
        CookieManager.getInstance().flush()
    }

    private fun currentServerUrl(): String? {
        val servers = store.loadServers()
        val current = store.loadCurrentServerId()
        return servers.firstOrNull { it.id == current }?.url ?: servers.firstOrNull()?.url
    }

    private fun handleIntent(intent: Intent?) {
        if (intent == null) return
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val text = intent.getStringExtra(Intent.EXTRA_TEXT) ?: return
                val (serverUrl, path) = extractSlugOrUrl(text, currentServerUrl())
                if (serverUrl != null || path != null) {
                    pendingLink = PendingLink(serverUrl, path)
                }
            }
            Intent.ACTION_VIEW -> {
                val data = intent.data ?: return
                when (data.scheme?.lowercase()) {
                    "writer" -> {
                        val host = data.host?.lowercase().orEmpty()
                        when (host) {
                            "new" -> pendingLink = PendingLink(null, "/new")
                            "recent" -> pendingLink = PendingLink(null, "/me")
                            "server" -> {
                                val url = data.getQueryParameter("url")
                                pendingLink = PendingLink(url, "/library")
                            }
                            "open", "article" -> {
                                val url = data.getQueryParameter("url")
                                if (!url.isNullOrBlank()) {
                                    val (serverUrl, path) = extractSlugOrUrl(url, currentServerUrl())
                                    pendingLink = PendingLink(serverUrl, path)
                                } else {
                                    val slug = data.getQueryParameter("slug")
                                    if (!slug.isNullOrBlank()) pendingLink = PendingLink(null, "/$slug")
                                }
                            }
                            else -> Unit
                        }
                    }
                    "http", "https" -> {
                        val origin = "${data.scheme}://${data.host}${if (data.port > 0) ":${data.port}" else ""}"
                        val path = (data.path?.takeIf { it.isNotBlank() } ?: "/library") +
                            (data.query?.let { "?$it" } ?: "")
                        pendingLink = PendingLink(origin, path)
                    }
                }
            }
        }
    }

    private fun updateShortcuts() {
        val manager = getSystemService(ShortcutManager::class.java) ?: return
        val max = manager.maxShortcutCountPerActivity
        if (max <= 0) return
        val icon = AndroidIcon.createWithResource(this, R.mipmap.ic_shortcut)
        val shortcuts = buildList {
            add(
                ShortcutInfo.Builder(this@MainActivity, "new_article")
                    .setShortLabel("新建文章")
                    .setLongLabel("新建 Coskrib 文章")
                    .setIcon(icon)
                    .setIntent(
                        Intent(this@MainActivity, MainActivity::class.java).apply {
                            action = Intent.ACTION_VIEW
                            data = Uri.parse("writer://new")
                        },
                    )
                    .build(),
            )
            add(
                ShortcutInfo.Builder(this@MainActivity, "recent_articles")
                    .setShortLabel("个人设置")
                    .setLongLabel("打开个人设置")
                    .setIcon(icon)
                    .setIntent(
                        Intent(this@MainActivity, MainActivity::class.java).apply {
                            action = Intent.ACTION_VIEW
                            data = Uri.parse("writer://recent")
                        },
                    )
                    .build(),
            )
        }
        manager.dynamicShortcuts = shortcuts.take(max)
    }
}

internal fun imeAwareContentHeight(
    containerHeightPx: Int,
    bottomBarHeightPx: Int,
    imeHeightPx: Int,
): Int = (containerHeightPx - maxOf(bottomBarHeightPx, imeHeightPx)).coerceAtLeast(0)

internal fun imeAwareContentChildHeight(
    containerHeightPx: Int,
    bottomBarHeightPx: Int,
    currentImePx: Int,
    sourceImePx: Int,
    targetImePx: Int,
): Int {
    if (targetImePx > sourceImePx && currentImePx < targetImePx) {
        // IME showing: keep the WebView laid out at its pre-keyboard size while
        // the container clips it, so Chromium does not reflow every frame.
        return imeAwareContentHeight(containerHeightPx, bottomBarHeightPx, sourceImePx)
    }
    if (targetImePx < sourceImePx && currentImePx > targetImePx) {
        // IME hiding: lay the WebView out at its final size once so the area
        // revealed by the sliding keyboard is already painted.
        return imeAwareContentHeight(containerHeightPx, bottomBarHeightPx, targetImePx)
    }
    return imeAwareContentHeight(containerHeightPx, bottomBarHeightPx, currentImePx)
}

@Composable
private fun Modifier.imeAwareContent(bottomBarHeightPx: Int): Modifier {
    val density = androidx.compose.ui.platform.LocalDensity.current
    val imeInsets = WindowInsets.ime
    val imeSourceInsets = WindowInsets.imeAnimationSource
    val imeTargetInsets = WindowInsets.imeAnimationTarget
    return layout { measurable, constraints ->
        val ime = imeInsets.getBottom(density)
        val sourceIme = imeSourceInsets.getBottom(density)
        val targetIme = imeTargetInsets.getBottom(density)
        val height = imeAwareContentHeight(constraints.maxHeight, bottomBarHeightPx, ime)
        val childHeight = imeAwareContentChildHeight(
            constraints.maxHeight,
            bottomBarHeightPx,
            ime,
            sourceIme,
            targetIme,
        )
        val placeable = measurable.measure(
            constraints.copy(minHeight = 0, maxHeight = childHeight),
        )
        layout(constraints.maxWidth, height) {
            placeable.placeRelative(0, 0)
        }
    }
}

@Composable
private fun CoskribShell(store: ServerStore, pendingLink: PendingLink?, onConsumeLink: () -> Unit) {
    val servers = remember { mutableStateListOf<ServerEntry>().apply { addAll(store.loadServers()) } }
    var currentId by remember {
        mutableStateOf(
            store.loadCurrentServerId()?.takeIf { id -> servers.any { it.id == id } }
                ?: servers.firstOrNull()?.id,
        )
    }
    val activeServer = servers.firstOrNull { it.id == currentId } ?: servers.firstOrNull()
    var tab by remember { mutableStateOf(Tab.HOME) }
    var tabBeforeSettings by remember { mutableStateOf(Tab.HOME) }
    var navCounter by remember { mutableIntStateOf(1) }
    var navRequest by remember { mutableStateOf<NavigationRequest?>(null) }
    var pendingServerConfirm by remember { mutableStateOf<PendingServerConfirm?>(null) }
    var bottomBarHeightPx by remember { mutableIntStateOf(0) }
    var webRoute by remember { mutableStateOf("/library") }
    val systemDark = isSystemInDarkTheme()
    var themeMode by remember { mutableStateOf(store.loadThemeMode()) }
    val effectiveDark = when (themeMode) {
        "dark" -> true
        "light" -> false
        else -> systemDark
    }
    var webDark by remember { mutableStateOf(effectiveDark) }
    val palette = if (webDark) DarkPalette else LightPalette

    LaunchedEffect(effectiveDark) {
        webDark = effectiveDark
    }

    fun refreshServers(selectId: String? = currentId) {
        val previous = servers.firstOrNull { it.id == currentId }
        val refreshed = store.loadServers()
        val nextId = selectId?.takeIf { id -> refreshed.any { it.id == id } } ?: refreshed.firstOrNull()?.id
        val next = refreshed.firstOrNull { it.id == nextId }
        if (previous != null && previous.id != nextId) {
            snapshotServerCookies(store, previous)
            if (next != null) restoreServerCookies(store, next)
        }
        servers.clear()
        servers.addAll(refreshed)
        currentId = nextId
        store.saveCurrentServerId(currentId)
    }

    fun goTab(next: Tab) {
        if (next == Tab.SETTINGS) {
            if (tab != Tab.SETTINGS) tabBeforeSettings = tab
            tab = Tab.SETTINGS
            return
        }
        if (tab == Tab.SETTINGS) {
            if (next == Tab.HOME) {
                tab = Tab.HOME
                if (webRoute == "/me" || webRoute.startsWith("/me?")) {
                    navCounter += 1
                    navRequest = NavigationRequest(navCounter, "/library")
                }
                return
            }
            tab = Tab.MINE
            navCounter += 1
            navRequest = NavigationRequest(navCounter, "/me")
            return
        }
        if (next == tab) {
            if (next == Tab.HOME && webRoute != "/library") {
                navCounter += 1
                navRequest = NavigationRequest(navCounter, "/library")
            }
            return
        }
        tab = next
        navCounter += 1
        navRequest = NavigationRequest(navCounter, if (next == Tab.MINE) "/me" else "/library")
    }

    fun openPath(path: String) {
        tab = Tab.HOME
        navCounter += 1
        navRequest = NavigationRequest(navCounter, path)
    }

    fun openTarget(raw: String): Boolean {
        val text = raw.trim()
        if (text.isEmpty()) return false
        if (Regex("^[a-fA-F0-9]{48}$").matches(text)) {
            if (activeServer == null) return false
            openPath("/library?pair=$text")
            return true
        }
        val (serverUrl, path) = extractSlugOrUrl(text, activeServer?.url)
        if (serverUrl == null || path == null) return false
        val entry = store.addOrSelect(serverUrl) ?: return false
        refreshServers(entry.id)
        openPath(path)
        return true
    }

    LaunchedEffect(pendingLink) {
        val link = pendingLink ?: return@LaunchedEffect
        val path = link.path?.ifBlank { "/library" } ?: "/library"
        val rawServer = link.serverUrl?.trim().orEmpty()
        if (rawServer.isNotEmpty()) {
            val normalized = normalizeServerUrl(rawServer)
            if (normalized == null) {
                onConsumeLink()
                return@LaunchedEffect
            }
            val knownServers = store.loadServers()
            if (!isKnownServer(knownServers, normalized)) {
                pendingServerConfirm = PendingServerConfirm(normalized, path)
                onConsumeLink()
                return@LaunchedEffect
            }
            knownServers.firstOrNull { it.url == normalized }?.let { refreshServers(it.id) }
        }
        openPath(path)
        onConsumeLink()
    }

    LaunchedEffect(tab, activeServer?.id) {
        if (activeServer == null) return@LaunchedEffect
        // If setting changes when there is no active tab request yet, ensure
        // the web view loads the correct root on first display.
        if (navRequest == null) {
            navCounter += 1
            navRequest = NavigationRequest(navCounter, "/library")
        }
    }

    val appContext = LocalContext.current
    LaunchedEffect(webDark) {
        val activity = (appContext as? Activity) ?: return@LaunchedEffect
        val window = activity.window
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.isAppearanceLightStatusBars = !webDark
        controller.isAppearanceLightNavigationBars = !webDark
        window.setBackgroundDrawable(ColorDrawable((if (webDark) DarkPalette.bg else LightPalette.bg).toArgb()))
    }

    MaterialTheme(
        colorScheme = if (webDark) {
            darkColorScheme(
                primary = palette.accent,
                onPrimary = Color(0xFF2A0C09),
                background = palette.bg,
                onBackground = palette.ink,
                surface = palette.surface,
                onSurface = palette.ink,
                surfaceVariant = palette.surface2,
                onSurfaceVariant = palette.inkSoft,
                outline = palette.lineStrong,
                error = palette.danger,
            )
        } else {
            lightColorScheme(
                primary = palette.accent,
                onPrimary = Color(0xFFFFF8F0),
                background = palette.bg,
                onBackground = palette.ink,
                surface = palette.surface,
                onSurface = palette.ink,
                surfaceVariant = palette.surface2,
                onSurfaceVariant = palette.inkSoft,
                outline = palette.lineStrong,
                error = palette.danger,
            )
        },
    ) {
        Surface(modifier = Modifier.fillMaxSize(), color = palette.bg) {
          Box(
            Modifier
                .fillMaxSize()
                .windowInsetsPadding(
                    WindowInsets.systemBars.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal),
                ),
          ) {
            if (activeServer == null) {
                Box(Modifier.clipToBounds().imeAwareContent(0).fillMaxSize()) {
                    SetupScreen(
                        palette = palette,
                        store = store,
                        onReady = { entry -> refreshServers(entry.id); openPath("/library") },
                        onOpenTarget = { raw -> openTarget(raw) },
                    )
                }
            } else {
                BackHandler(enabled = tab == Tab.SETTINGS) { goTab(tabBeforeSettings) }
                Box(Modifier.fillMaxSize()) {
                    Box(Modifier.clipToBounds().imeAwareContent(bottomBarHeightPx).fillMaxSize()) {
                        key(activeServer.id) {
                            WebContainer(
                                server = activeServer,
                                initialPath = navRequest?.path ?: "/library",
                                navRequest = navRequest,
                                palette = palette,
                                desiredDark = effectiveDark,
                                backEnabled = tab != Tab.SETTINGS,
                                onTheme = { dark -> webDark = dark },
                                onRoute = { route ->
                                    webRoute = route
                                    if (tab != Tab.SETTINGS) {
                                        val nextTab = if (route == "/me" || route.startsWith("/me?")) Tab.MINE else Tab.HOME
                                        if (nextTab != tab) tab = nextTab
                                    }
                                },
                            )
                        }
                        if (tab == Tab.SETTINGS) {
                            SettingsScreen(
                                palette = palette,
                                store = store,
                                servers = servers,
                                activeServer = activeServer,
                                onRefresh = { selectId -> refreshServers(selectId) },
                                onSwitch = { entry ->
                                    refreshServers(entry.id)
                                    goTab(Tab.HOME)
                                },
                                onOpenPath = { path -> openPath(path) },
                                onOpenTarget = { raw -> openTarget(raw) },
                                themeMode = themeMode,
                                onThemeModeChange = { mode ->
                                    store.saveThemeMode(mode)
                                    themeMode = mode
                                },
                            )
                        }
                    }
                    BottomNavigationBar(
                        palette = palette,
                        selected = tab,
                        onSelect = { next -> goTab(next) },
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .onSizeChanged { bottomBarHeightPx = it.height },
                    )
                }
            }
          }
        }
        val confirmServer = pendingServerConfirm
        if (confirmServer != null) {
            AlertDialog(
                onDismissRequest = { pendingServerConfirm = null },
                title = { Text("添加并打开新服务器？") },
                text = {
                    Text("外部链接请求打开尚未添加的服务器：\n${confirmServer.serverUrl}\n\n仅在你信任该地址时继续。")
                },
                confirmButton = {
                    TextButton(
                        onClick = {
                            val entry = store.addOrSelect(confirmServer.serverUrl)
                            if (entry != null) {
                                refreshServers(entry.id)
                                openPath(confirmServer.path)
                            }
                            pendingServerConfirm = null
                        },
                    ) { Text("添加并打开") }
                },
                dismissButton = {
                    TextButton(onClick = { pendingServerConfirm = null }) { Text("取消") }
                },
            )
        }
    }
}

@Composable
private fun BottomNavigationBar(
    palette: Palette,
    selected: Tab,
    onSelect: (Tab) -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .background(palette.surface)
            .border(1.dp, palette.line)
            .navigationBarsPadding()
            .height(58.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BottomBarItem(
            icon = Icons.Filled.Edit,
            label = "文稿",
            active = selected == Tab.HOME,
            palette = palette,
            modifier = Modifier.weight(1f),
            onClick = { onSelect(Tab.HOME) },
        )
        BottomBarItem(
            icon = Icons.Filled.Person,
            label = "我的",
            active = selected == Tab.MINE,
            palette = palette,
            modifier = Modifier.weight(1f),
            onClick = { onSelect(Tab.MINE) },
        )
        BottomBarItem(
            icon = Icons.Filled.Settings,
            label = "设置",
            active = selected == Tab.SETTINGS,
            palette = palette,
            modifier = Modifier.weight(1f),
            onClick = { onSelect(Tab.SETTINGS) },
        )
    }
}

@Composable
private fun BottomBarItem(
    icon: ImageVector,
    label: String,
    active: Boolean,
    palette: Palette,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Column(
        modifier = modifier
            .fillMaxSize()
            .clickable(onClick = onClick)
            .padding(vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        if (active) {
            Box(
                modifier = Modifier
                    .size(width = 44.dp, height = 26.dp)
                    .clip(CircleShape)
                    .background(palette.accent.copy(alpha = 0.16f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(icon, contentDescription = label, tint = palette.accent, modifier = Modifier.size(19.dp))
            }
        } else {
            Box(Modifier.height(26.dp), contentAlignment = Alignment.Center) {
                Icon(icon, contentDescription = label, tint = palette.inkFaint, modifier = Modifier.size(19.dp))
            }
        }
        Spacer(Modifier.height(2.dp))
        Text(
            text = label,
            color = if (active) palette.accent else palette.inkFaint,
            fontSize = 10.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

@Composable
private fun SetupScreen(
    palette: Palette,
    store: ServerStore,
    onReady: (ServerEntry) -> Unit,
    onOpenTarget: (String) -> Boolean,
) {
    val context = LocalContext.current
    var url by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    val launchScan = rememberQrScanner { result ->
        when {
            result == null -> Toast.makeText(context, "没有识别到二维码，请重试", Toast.LENGTH_SHORT).show()
            !onOpenTarget(result) -> Toast.makeText(context, "二维码不是 Coskrib 服务器或配对链接", Toast.LENGTH_LONG).show()
        }
    }

    fun submit() {
        val entry = store.addOrSelect(url, name)
        if (entry == null) {
            error = "请输入有效的服务器地址，例如 http://192.0.2.1:3100 或 https://writer.example.com"
        } else {
            error = null
            onReady(entry)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .navigationBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp, vertical = 32.dp),
    ) {
        BrandHeader(palette, large = true)
        Spacer(Modifier.height(30.dp))
        Text(
            text = "SERVER · 开始使用",
            color = palette.accent,
            fontFamily = FontFamily.Monospace,
            fontWeight = FontWeight.Bold,
            fontSize = 11.sp,
            letterSpacing = 1.5.sp,
        )
        Spacer(Modifier.height(10.dp))
        Text(
            text = "连接你的 Coskrib",
            fontFamily = FontFamily.Serif,
            fontWeight = FontWeight.Bold,
            fontSize = 34.sp,
            lineHeight = 40.sp,
            color = palette.ink,
        )
        Spacer(Modifier.height(10.dp))
        Text(
            text = "Android 客户端使用系统 WebView 加载完整的 Coskrib 网页版，界面、实时协作、评论、历史与设置都和 Web 完全一致；原生外壳只负责多服务器、底栏、下载、图片选择与系统集成。",
            color = palette.inkSoft,
            fontSize = 14.sp,
            lineHeight = 22.sp,
        )
        Spacer(Modifier.height(26.dp))
        Text("服务器地址", color = palette.ink, fontSize = 13.sp, fontWeight = FontWeight.Bold)
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = url,
            onValueChange = { url = it; error = null },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            isError = error != null,
            placeholder = { Text("http://192.0.2.1:3100", color = palette.inkFaint) },
            shape = RoundedCornerShape(14.dp),
            keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(
                autoCorrectEnabled = false,
                capitalization = androidx.compose.ui.text.input.KeyboardCapitalization.None,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Done,
            ),
            colors = fieldColors(palette),
        )
        Spacer(Modifier.height(14.dp))
        Text("显示名称（可选）", color = palette.ink, fontSize = 13.sp, fontWeight = FontWeight.Bold)
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = name,
            onValueChange = { name = it },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            placeholder = { Text("例如：我的 Coskrib", color = palette.inkFaint) },
            shape = RoundedCornerShape(14.dp),
            colors = fieldColors(palette),
        )
        Spacer(Modifier.height(8.dp))
        if (error != null) {
            Text(error ?: "", color = palette.danger, fontSize = 12.5.sp, lineHeight = 18.sp)
        } else {
            Text(
                text = "局域网 HTTP 地址可直接使用；公网部署建议使用 HTTPS，客户端只信任系统 CA。",
                color = palette.inkFaint,
                fontSize = 12.sp,
                lineHeight = 18.sp,
            )
        }
        Spacer(Modifier.height(22.dp))
        Button(
            onClick = { submit() },
            modifier = Modifier.fillMaxWidth().height(48.dp),
            shape = RoundedCornerShape(999.dp),
            colors = ButtonDefaults.buttonColors(containerColor = palette.ink, contentColor = palette.surface),
        ) {
            Text("进入 Coskrib", fontWeight = FontWeight.Bold, fontSize = 15.sp)
        }
        Spacer(Modifier.height(10.dp))
        OutlinedButton(
            onClick = { launchScan() },
            modifier = Modifier.fillMaxWidth().height(46.dp),
            shape = RoundedCornerShape(999.dp),
            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        ) {
            Text("扫描配对二维码", color = palette.ink, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
        }
        Spacer(Modifier.height(22.dp))
        HorizontalDivider(color = palette.line)
        Spacer(Modifier.height(18.dp))
        Text(
            text = "Coskrib v${BuildConfig.VERSION_NAME} · 原生外壳 + WebView · 单 Rust 后端",
            color = palette.inkFaint,
            fontFamily = FontFamily.Monospace,
            fontSize = 10.5.sp,
            modifier = Modifier.fillMaxWidth(),
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun fieldColors(palette: Palette) = OutlinedTextFieldDefaults.colors(
    focusedTextColor = palette.ink,
    unfocusedTextColor = palette.ink,
    focusedContainerColor = palette.surface,
    unfocusedContainerColor = palette.surface,
    focusedBorderColor = palette.accent,
    unfocusedBorderColor = palette.lineStrong,
    errorBorderColor = palette.danger,
    cursorColor = palette.accent,
)

@Composable
private fun BrandHeader(palette: Palette, large: Boolean = false) {
    val boxSize = if (large) 44.dp else 36.dp
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(
            modifier = Modifier
                .size(boxSize)
                .clip(RoundedCornerShape(if (large) 14.dp else 11.dp))
                .background(palette.ink),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = "Co",
                color = palette.surface,
                fontFamily = FontFamily.Serif,
                fontStyle = FontStyle.Italic,
                fontWeight = FontWeight.Bold,
                fontSize = if (large) 26.6.sp else 21.8.sp,
                letterSpacing = if (large) (-2.1).sp else (-1.7).sp,
                modifier = Modifier.offset(
                    x = if (large) (-2.3).dp else (-1.9).dp,
                    y = if (large) (-1.2).dp else (-1.0).dp,
                ),
            )
            Box(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(top = if (large) 8.1.dp else 6.6.dp, end = if (large) 8.1.dp else 6.6.dp)
                    .size(if (large) 7.dp else 5.7.dp)
                    .clip(CircleShape)
                    .background(palette.accent),
            )
        }
        Spacer(Modifier.width(11.dp))
        Column {
            Text(
                text = "Coskrib",
                fontFamily = FontFamily.Serif,
                fontWeight = FontWeight.Bold,
                fontSize = if (large) 25.sp else 21.sp,
                color = palette.ink,
            )
            if (large) {
                Text("一张实时的共享纸", color = palette.inkFaint, fontSize = 12.sp)
            }
        }
    }
}

@Composable
private fun SettingsScreen(
    palette: Palette,
    store: ServerStore,
    servers: List<ServerEntry>,
    activeServer: ServerEntry,
    onRefresh: (String?) -> Unit,
    onSwitch: (ServerEntry) -> Unit,
    onOpenPath: (String) -> Unit,
    onOpenTarget: (String) -> Boolean,
    themeMode: String,
    onThemeModeChange: (String) -> Unit,
) {
    val context = LocalContext.current
    var page by remember { mutableStateOf<String?>(null) }
    var showAdd by remember { mutableStateOf(false) }
    var showOpenTarget by remember { mutableStateOf(false) }
    var renameTarget by remember { mutableStateOf<ServerEntry?>(null) }
    var removeTarget by remember { mutableStateOf<ServerEntry?>(null) }
    val launchScan = rememberQrScanner { result ->
        when {
            result == null -> Toast.makeText(context, "没有识别到二维码，请重试", Toast.LENGTH_SHORT).show()
            !onOpenTarget(result) -> Toast.makeText(context, "二维码不是 Coskrib 服务器或配对链接", Toast.LENGTH_LONG).show()
        }
    }
    val themeLabel = when (themeMode) {
        "light" -> "浅色"
        "dark" -> "深色"
        else -> "跟随系统"
    }

    BackHandler(enabled = page != null) { page = null }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 20.dp),
    ) {
        if (page == null) {
            BrandHeader(palette)
            Spacer(Modifier.height(22.dp))
            Text(
                text = "SETTINGS · 设置",
                color = palette.accent,
                fontFamily = FontFamily.Monospace,
                fontWeight = FontWeight.Bold,
                fontSize = 11.sp,
                letterSpacing = 1.4.sp,
            )
            Spacer(Modifier.height(8.dp))
            Text(
                text = "设置",
                fontFamily = FontFamily.Serif,
                fontWeight = FontWeight.Bold,
                fontSize = 30.sp,
                color = palette.ink,
            )
            Spacer(Modifier.height(18.dp))

            SectionCard(palette) {
                SettingsNavRow("外观", themeLabel, palette) { page = "appearance" }
                HorizontalDivider(color = palette.line)
                SettingsNavRow("服务器", activeServer.name, palette) { page = "servers" }
                HorizontalDivider(color = palette.line)
                SettingsNavRow("加入与配对", "文稿地址 / 二维码", palette) { page = "join" }
                HorizontalDivider(color = palette.line)
                SettingsNavRow("数据与隐私", "本机 Cookie 与存储", palette) { page = "data" }
                HorizontalDivider(color = palette.line)
                SettingsNavRow("关于", "v${BuildConfig.VERSION_NAME}", palette) { page = "about" }
            }

            Spacer(Modifier.height(22.dp))
            Text(
                text = "Coskrib v${BuildConfig.VERSION_NAME}",
                color = palette.inkFaint,
                fontFamily = FontFamily.Monospace,
                fontSize = 10.5.sp,
                modifier = Modifier.fillMaxWidth(),
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(20.dp))
        } else {
            SettingsSubpageHeader(
                title = when (page) {
                    "appearance" -> "外观"
                    "servers" -> "服务器"
                    "join" -> "加入与配对"
                    "data" -> "数据与隐私"
                    else -> "关于"
                },
                palette = palette,
                onBack = { page = null },
            )
            Spacer(Modifier.height(16.dp))

            when (page) {
                "appearance" -> {
                    SectionCard(palette) {
                        Text("主题", color = palette.ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                        Spacer(Modifier.height(10.dp))
                        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            ThemeModeChip("跟随系统", themeMode == "system", palette, Modifier.weight(1f)) { onThemeModeChange("system") }
                            ThemeModeChip("浅色", themeMode == "light", palette, Modifier.weight(1f)) { onThemeModeChange("light") }
                            ThemeModeChip("深色", themeMode == "dark", palette, Modifier.weight(1f)) { onThemeModeChange("dark") }
                        }
                        Spacer(Modifier.height(10.dp))
                        Text(
                            "跟随系统会随手机深浅色自动切换页面与外壳主题；手动选择后保持固定。",
                            color = palette.inkFaint,
                            fontSize = 11.5.sp,
                            lineHeight = 17.sp,
                        )
                    }
                }
                "servers" -> {
                    SectionCard(palette) {
                        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                            Column(Modifier.weight(1f)) {
                                Text("已加入的服务器", color = palette.ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                                Text("每台服务器 Cookie 独立加密与隔离", color = palette.inkFaint, fontSize = 11.5.sp)
                            }
                            TextButton(onClick = { showAdd = true }) {
                                Text("添加服务器", color = palette.accent, fontWeight = FontWeight.Bold)
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                        servers.forEach { entry ->
                            val active = entry.id == activeServer.id
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 6.dp)
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(if (active) palette.surface2 else Color.Transparent)
                                    .padding(10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(Modifier.weight(1f)) {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Text(entry.name, color = palette.ink, fontWeight = FontWeight.Bold, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        if (active) {
                                            Spacer(Modifier.width(6.dp))
                                            Text(
                                                "当前",
                                                color = palette.accent,
                                                fontSize = 10.sp,
                                                fontWeight = FontWeight.Bold,
                                                modifier = Modifier
                                                    .clip(RoundedCornerShape(999.dp))
                                                    .background(palette.accent.copy(alpha = 0.14f))
                                                    .padding(horizontal = 7.dp, vertical = 2.dp),
                                            )
                                        }
                                    }
                                    Text(
                                        entry.url,
                                        color = palette.inkFaint,
                                        fontSize = 11.5.sp,
                                        fontFamily = FontFamily.Monospace,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                if (!active) {
                                    TextButton(
                                        onClick = { onSwitch(entry) },
                                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                                    ) { Text("切换", color = palette.accent, fontSize = 13.sp) }
                                }
                                TextButton(
                                    onClick = { renameTarget = entry },
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                                ) { Text("重命名", color = palette.inkSoft, fontSize = 13.sp) }
                                if (!active || servers.size > 1) {
                                    TextButton(
                                        onClick = { removeTarget = entry },
                                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                                    ) { Text("移除", color = palette.danger, fontSize = 13.sp) }
                                }
                            }
                            HorizontalDivider(color = palette.line)
                        }
                    }
                    Spacer(Modifier.height(14.dp))
                    SectionCard(palette) {
                        Text("当前服务器", color = palette.ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                        Spacer(Modifier.height(6.dp))
                        Text(activeServer.name, color = palette.ink, fontSize = 18.sp, fontFamily = FontFamily.Serif, fontWeight = FontWeight.Bold)
                        Text(activeServer.url, color = palette.inkFaint, fontSize = 11.5.sp, fontFamily = FontFamily.Monospace)
                        if (activeServer.url.startsWith("http://")) {
                            Spacer(Modifier.height(8.dp))
                            Text(
                                "当前使用 HTTP 明文连接，仅建议在可信局域网使用；公网请使用 HTTPS。",
                                color = palette.accent,
                                fontSize = 11.5.sp,
                                lineHeight = 17.sp,
                            )
                        }
                    }
                }
                "join" -> {
                    SectionCard(palette) {
                        Text("打开或配对", color = palette.ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "输入文稿地址（如 test、/test 或完整链接）直接打开；扫描 Web 端生成的 Owner 配对二维码，可在本机继承 Owner 身份并把该服务器加入列表。",
                            color = palette.inkSoft,
                            fontSize = 12.5.sp,
                            lineHeight = 19.sp,
                        )
                        Spacer(Modifier.height(14.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedButton(
                                onClick = { showOpenTarget = true },
                                shape = RoundedCornerShape(999.dp),
                                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
                            ) { Text("打开文稿地址", color = palette.ink, fontSize = 12.5.sp) }
                            OutlinedButton(
                                onClick = { launchScan() },
                                shape = RoundedCornerShape(999.dp),
                                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
                            ) { Text("扫描二维码", color = palette.ink, fontSize = 12.5.sp) }
                        }
                    }
                }
                "data" -> {
                    SectionCard(palette) {
                        Text("本机数据", color = palette.ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "清除 Cookie 与本地存储会退出当前所有站点的登录状态、重置本机匿名身份（新的 AnonNNNN）；聊天记录与文档本身仍保存在服务器。",
                            color = palette.inkSoft,
                            fontSize = 12.5.sp,
                            lineHeight = 19.sp,
                        )
                        Spacer(Modifier.height(12.dp))
                        OutlinedButton(
                            onClick = {
                                store.removeCookies(activeServer.id)
                                CookieManager.getInstance().removeAllCookies(null)
                                CookieManager.getInstance().flush()
                                WebStorage.getInstance().deleteAllData()
                                Toast.makeText(context, "已清除 Cookie 与本地存储", Toast.LENGTH_SHORT).show()
                                onSwitch(activeServer)
                            },
                            shape = RoundedCornerShape(999.dp),
                            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
                        ) { Text("清除 Cookie 与本地存储", color = palette.danger, fontSize = 12.5.sp) }
                    }
                }
                else -> {
                    SectionCard(palette) {
                        Text("Coskrib", color = palette.ink, fontSize = 24.sp, fontFamily = FontFamily.Serif, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(4.dp))
                        Text("v${BuildConfig.VERSION_NAME}", color = palette.inkSoft, fontSize = 13.sp, fontFamily = FontFamily.Monospace)
                        Spacer(Modifier.height(6.dp))
                        Text("原生外壳 + WebView · 单 Rust 后端", color = palette.inkFaint, fontSize = 12.sp)
                        Spacer(Modifier.height(14.dp))
                        OutlinedButton(
                            onClick = { onOpenPath("/privacy") },
                            shape = RoundedCornerShape(999.dp),
                            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
                        ) { Text("隐私说明", color = palette.ink, fontSize = 12.5.sp) }
                    }
                }
            }
            Spacer(Modifier.height(20.dp))
        }
    }

    if (showAdd) {
        AddServerDialog(
            palette = palette,
            store = store,
            onDismiss = { showAdd = false },
            onAdded = { entry ->
                showAdd = false
                onRefresh(entry.id)
                onSwitch(entry)
            },
        )
    }
    if (showOpenTarget) {
        OpenTargetDialog(
            palette = palette,
            onDismiss = { showOpenTarget = false },
            onSubmit = { raw ->
                if (onOpenTarget(raw)) {
                    showOpenTarget = false
                    true
                } else {
                    false
                }
            },
        )
    }
    renameTarget?.let { target ->
        RenameDialog(
            palette = palette,
            store = store,
            server = target,
            onDismiss = { renameTarget = null },
            onRenamed = {
                renameTarget = null
                onRefresh(activeServer.id)
            },
        )
    }
    removeTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { removeTarget = null },
            containerColor = palette.surface,
            title = { Text("移除服务器", color = palette.ink) },
            text = {
                Text(
                    "确定移除「${target.name}」？它的本地服务器配置会删除；如需清除 Cookie 请使用「清除 Cookie 与本地存储」。",
                    color = palette.inkSoft,
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    store.removeServer(target.id)
                    removeTarget = null
                    val remaining = store.loadServers()
                    if (remaining.isEmpty()) {
                        onRefresh(null)
                    } else {
                        val next = store.loadCurrentServerId() ?: remaining.first().id
                        onRefresh(next)
                        if (target.id == activeServer.id) {
                            remaining.firstOrNull { it.id == next }?.let(onSwitch)
                        }
                    }
                }) { Text("移除", color = palette.danger) }
            },
            dismissButton = {
                TextButton(onClick = { removeTarget = null }) { Text("取消", color = palette.inkSoft) }
            },
        )
    }
}

@Composable
private fun SettingsNavRow(
    title: String,
    value: String,
    palette: Palette,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(vertical = 12.dp, horizontal = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, color = palette.ink, fontWeight = FontWeight.Bold, fontSize = 14.5.sp)
            if (value.isNotBlank()) {
                Text(
                    value,
                    color = palette.inkFaint,
                    fontSize = 11.5.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Text("›", color = palette.inkFaint, fontSize = 22.sp, fontWeight = FontWeight.Light)
    }
}

@Composable
private fun SettingsSubpageHeader(
    title: String,
    palette: Palette,
    onBack: () -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        TextButton(
            onClick = onBack,
            contentPadding = PaddingValues(horizontal = 2.dp, vertical = 4.dp),
        ) {
            Text("‹ 返回", color = palette.accent, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
        }
        Spacer(Modifier.width(8.dp))
        Text(
            text = title,
            fontFamily = FontFamily.Serif,
            fontWeight = FontWeight.Bold,
            fontSize = 26.sp,
            color = palette.ink,
        )
    }
}

@Composable
private fun ThemeModeChip(
    label: String,
    selected: Boolean,
    palette: Palette,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(999.dp))
            .background(if (selected) palette.accent.copy(alpha = 0.16f) else palette.surface2)
            .border(
                1.dp,
                if (selected) palette.accent else palette.line,
                RoundedCornerShape(999.dp),
            )
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 10.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = if (selected) palette.accent else palette.inkSoft,
            fontSize = 12.5.sp,
            fontWeight = if (selected) FontWeight.Bold else FontWeight.SemiBold,
            maxLines = 1,
        )
    }
}

@Composable
private fun SectionCard(palette: Palette, content: @Composable () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .background(palette.surface)
            .border(1.dp, palette.line, RoundedCornerShape(18.dp))
            .padding(16.dp),
    ) { content() }
}

@Composable
private fun AddServerDialog(
    palette: Palette,
    store: ServerStore,
    onDismiss: () -> Unit,
    onAdded: (ServerEntry) -> Unit,
) {
    var url by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = palette.surface,
        title = { Text("添加服务器", color = palette.ink) },
        text = {
            Column {
                OutlinedTextField(
                    value = url,
                    onValueChange = { url = it; error = null },
                    singleLine = true,
                    placeholder = { Text("http://192.0.2.1:3100", color = palette.inkFaint) },
                    shape = RoundedCornerShape(12.dp),
                    colors = fieldColors(palette),
                    keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(
                        autoCorrectEnabled = false,
                        capitalization = androidx.compose.ui.text.input.KeyboardCapitalization.None,
                        keyboardType = KeyboardType.Uri,
                    ),
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(10.dp))
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    singleLine = true,
                    placeholder = { Text("显示名称（可选）", color = palette.inkFaint) },
                    shape = RoundedCornerShape(12.dp),
                    colors = fieldColors(palette),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (error != null) {
                    Spacer(Modifier.height(8.dp))
                    Text(error ?: "", color = palette.danger, fontSize = 12.sp)
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                val entry = store.addOrSelect(url, name)
                if (entry == null) error = "地址无效" else onAdded(entry)
            }) { Text("添加", color = palette.accent, fontWeight = FontWeight.Bold) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消", color = palette.inkSoft) } },
    )
}

@Composable
private fun RenameDialog(
    palette: Palette,
    store: ServerStore,
    server: ServerEntry,
    onDismiss: () -> Unit,
    onRenamed: () -> Unit,
) {
    var name by remember { mutableStateOf(server.name) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = palette.surface,
        title = { Text("重命名服务器", color = palette.ink) },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                colors = fieldColors(palette),
                modifier = Modifier.fillMaxWidth(),
            )
        },
        confirmButton = {
            TextButton(onClick = {
                val trimmed = name.trim()
                if (trimmed.isNotEmpty()) {
                    store.updateServers(
                        store.loadServers().map { if (it.id == server.id) it.copy(name = trimmed) else it },
                    )
                    onRenamed()
                }
            }) { Text("保存", color = palette.accent, fontWeight = FontWeight.Bold) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消", color = palette.inkSoft) } },
    )
}

@Composable
private fun OpenTargetDialog(
    palette: Palette,
    onDismiss: () -> Unit,
    onSubmit: (String) -> Boolean,
) {
    var value by remember { mutableStateOf("") }
    var error by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = palette.surface,
        title = { Text("打开文稿地址", color = palette.ink) },
        text = {
            Column {
                Text(
                    "输入文稿地址（如 test、/test 或完整链接），或 48 位配对码。",
                    color = palette.inkSoft,
                    fontSize = 12.5.sp,
                    lineHeight = 18.sp,
                )
                Spacer(Modifier.height(10.dp))
                OutlinedTextField(
                    value = value,
                    onValueChange = { value = it; error = false },
                    singleLine = true,
                    placeholder = { Text("https://… 或 my-article", color = palette.inkFaint) },
                    shape = RoundedCornerShape(12.dp),
                    colors = fieldColors(palette),
                    keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(
                        autoCorrectEnabled = false,
                        capitalization = androidx.compose.ui.text.input.KeyboardCapitalization.None,
                        keyboardType = KeyboardType.Uri,
                        imeAction = ImeAction.Done,
                    ),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (error) {
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "无法识别。请输入文稿地址（如 test、/test 或完整链接）或 48 位配对码。",
                        color = palette.danger,
                        fontSize = 12.sp,
                        lineHeight = 17.sp,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                if (!onSubmit(value)) error = true
            }) { Text("打开", color = palette.accent, fontWeight = FontWeight.Bold) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消", color = palette.inkSoft) } },
    )
}

@Composable
private fun rememberQrScanner(onResult: (String?) -> Unit): () -> Unit {
    val context = LocalContext.current
    var pendingPath by rememberSaveable { mutableStateOf("") }
    val currentOnResult by rememberUpdatedState(onResult)
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val path = pendingPath.takeIf { it.isNotEmpty() }
        pendingPath = ""
        val text = if (ok && path != null) decodeQrFromFile(path) else null
        if (path != null) File(path).delete()
        currentOnResult(text)
    }
    return {
        val dir = File(context.cacheDir, "qr-scan").apply { mkdirs() }
        val file = runCatching { File.createTempFile("scan-", ".jpg", dir) }.getOrNull()
        if (file == null) {
            Toast.makeText(context, "无法创建临时照片文件", Toast.LENGTH_SHORT).show()
        } else {
            pendingPath = file.absolutePath
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
            try {
                launcher.launch(uri)
            } catch (_: ActivityNotFoundException) {
                pendingPath = ""
                file.delete()
                Toast.makeText(context, "没有可用的相机应用", Toast.LENGTH_SHORT).show()
            } catch (_: Throwable) {
                pendingPath = ""
                file.delete()
                Toast.makeText(context, "无法启动相机", Toast.LENGTH_SHORT).show()
            }
        }
    }
}

private fun decodeQrFromFile(path: String): String? = try {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(path, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
        null
    } else {
        var sample = 1
        val maxDim = maxOf(bounds.outWidth, bounds.outHeight)
        while (maxDim / sample > 2000) sample *= 2
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        val decoded = BitmapFactory.decodeFile(path, options)
        if (decoded == null) {
            null
        } else {
            val orientation = runCatching {
                ExifInterface(path).getAttributeInt(
                    ExifInterface.TAG_ORIENTATION,
                    ExifInterface.ORIENTATION_NORMAL,
                )
            }.getOrDefault(ExifInterface.ORIENTATION_NORMAL)
            val matrix = Matrix()
            when (orientation) {
                ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
                ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
                ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
                ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
                ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
                ExifInterface.ORIENTATION_TRANSPOSE -> { matrix.postRotate(90f); matrix.postScale(-1f, 1f) }
                ExifInterface.ORIENTATION_TRANSVERSE -> { matrix.postRotate(270f); matrix.postScale(-1f, 1f) }
            }
            val bitmap = if (orientation == ExifInterface.ORIENTATION_NORMAL) {
                decoded
            } else {
                val rotated = Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, matrix, true)
                if (rotated !== decoded) decoded.recycle()
                rotated
            }
            try {
                val width = bitmap.width
                val height = bitmap.height
                val pixels = IntArray(width * height)
                bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
                val source = RGBLuminanceSource(width, height, pixels)
                val image = BinaryBitmap(HybridBinarizer(source))
                val hints = mapOf(
                    DecodeHintType.TRY_HARDER to true,
                    DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
                    DecodeHintType.CHARACTER_SET to "UTF-8",
                )
                MultiFormatReader().apply { setHints(hints) }.decodeWithState(image).text
            } finally {
                bitmap.recycle()
            }
        }
    }
} catch (_: Throwable) {
    null
}

@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun WebContainer(
    server: ServerEntry,
    initialPath: String,
    navRequest: NavigationRequest?,
    palette: Palette,
    desiredDark: Boolean,
    backEnabled: Boolean,
    onTheme: (Boolean) -> Unit,
    onRoute: (String) -> Unit,
) {
    val context = LocalContext.current
    var webView by remember { mutableStateOf<WebView?>(null) }
    var currentRoute by remember { mutableStateOf(initialPath.ifBlank { "/library" }) }
    var loading by remember { mutableStateOf(true) }
    var progress by remember { mutableIntStateOf(0) }
    var error by remember { mutableStateOf<String?>(null) }
    var reloadKey by remember { mutableIntStateOf(0) }
    var pendingFileCallback by remember { mutableStateOf<ValueCallback<Array<Uri>>?>(null) }
    val currentOnTheme by rememberUpdatedState(onTheme)
    val currentOnRoute by rememberUpdatedState(onRoute)
    val currentDesiredDark by rememberUpdatedState(desiredDark)
    fun finishFilePick(uris: List<Uri>?) {
        val callback = pendingFileCallback
        pendingFileCallback = null
        callback?.onReceiveValue(if (uris.isNullOrEmpty()) null else uris.toTypedArray())
    }
    val imagePicker = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        finishFilePick(uris)
    }
    val docPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        finishFilePick(uris)
    }

    LaunchedEffect(desiredDark, webView) {
        webView?.evaluateJavascript(themeScript(desiredDark), null)
    }

    LaunchedEffect(navRequest?.id) {
        val request = navRequest ?: return@LaunchedEffect
        val target = request.path.ifBlank { "/library" }
        val view = webView ?: return@LaunchedEffect
        if (target == currentRoute) return@LaunchedEffect
        val needsFullLoad = target.contains("pair=") || target.contains("share=") || loading || error != null
        if (needsFullLoad) {
            view.loadUrl(server.url + target)
        } else {
            val quoted = JSONObject.quote(target)
            view.evaluateJavascript(
                """
                (function () {
                  var target = $quoted;
                  if (location.pathname + location.search !== target) {
                    history.pushState(null, "", target);
                    window.dispatchEvent(new PopStateEvent("popstate"));
                    window.scrollTo(0, 0);
                  }
                })();
                """.trimIndent(),
                null,
            )
        }
    }

    BackHandler(enabled = backEnabled) {
        val view = webView
        when {
            view != null && view.canGoBack() -> view.goBack()
            currentRoute != "/library" && !currentRoute.startsWith("/library?") -> {
                val quoted = JSONObject.quote("/library")
                view?.evaluateJavascript(
                    """
                    (function () {
                      history.pushState(null, "", $quoted);
                      window.dispatchEvent(new PopStateEvent("popstate"));
                    })();
                    """.trimIndent(),
                    null,
                )
            }
            else -> (context as? Activity)?.finish()
        }
    }

    Box(Modifier.fillMaxSize().background(palette.bg)) {
        key(server.id, reloadKey) {
            AndroidView(
                modifier = Modifier.fillMaxSize(),
                factory = { ctx ->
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
                            useWideViewPort = true
                            builtInZoomControls = false
                            displayZoomControls = false
                            cacheMode = WebSettings.LOAD_DEFAULT
                            mediaPlaybackRequiresUserGesture = true
                            allowFileAccess = false
                            allowContentAccess = true
                            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
                            userAgentString = "$userAgentString CoskribShell/${BuildConfig.VERSION_NAME}"
                        }
                        CookieManager.getInstance().setAcceptCookie(true)
                        CookieManager.getInstance().setAcceptThirdPartyCookies(this, false)

                        addJavascriptInterface(
                            ShellBridge(
                                onTheme = { dark -> currentOnTheme(dark) },
                                onDownload = { url, name ->
                                    enqueueShellDownload(ctx, server.url, url, name, null, null)
                                },
                                onOpenUrl = { url -> openUrlInShell(ctx, server.url, url, this) },
                                onRoute = { route ->
                                    currentRoute = route
                                    currentOnRoute(route)
                                },
                                onPrint = { printWebView(ctx, this) },
                            ),
                            BRIDGE_NAME,
                        )

                        webViewClient = object : WebViewClient() {
                            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                                val uri = request.url
                                val scheme = uri.scheme?.lowercase()
                                if (scheme == "http" || scheme == "https") {
                                    if (sameOrigin(uri, Uri.parse(server.url))) return false
                                    openExternal(ctx, uri)
                                    return true
                                }
                                if (scheme == "mailto") {
                                    openExternal(ctx, uri)
                                    return true
                                }
                                return true
                            }

                            override fun onPageStarted(view: WebView, url: String?, favicon: android.graphics.Bitmap?) {
                                loading = true
                                error = null
                            }

                            override fun onPageFinished(view: WebView, url: String?) {
                                loading = false
                                view.evaluateJavascript(BRIDGE_SCRIPT, null)
                                view.evaluateJavascript(themeScript(currentDesiredDark), null)
                            }

                            override fun onReceivedError(
                                view: WebView,
                                request: WebResourceRequest,
                                err: WebResourceError,
                            ) {
                                if (request.isForMainFrame) {
                                    loading = false
                                    error = err.description?.toString()?.takeIf { it.isNotBlank() } ?: "无法连接到服务器"
                                }
                            }
                        }
                        webChromeClient = object : WebChromeClient() {
                            override fun onProgressChanged(view: WebView?, newProgress: Int) {
                                progress = newProgress
                                if (newProgress >= 100) loading = false
                            }

                            override fun onShowFileChooser(
                                webView: WebView?,
                                filePathCallback: ValueCallback<Array<Uri>>?,
                                fileChooserParams: FileChooserParams?,
                            ): Boolean {
                                if (filePathCallback == null) return false
                                pendingFileCallback?.onReceiveValue(null)
                                pendingFileCallback = filePathCallback
                                val accepts = fileChooserParams?.acceptTypes
                                    ?.filter { it.isNotBlank() }
                                    ?.joinToString(" ")
                                    ?.lowercase()
                                    .orEmpty()
                                val wantsText = accepts.contains("markdown") ||
                                    accepts.contains(".md") ||
                                    accepts.contains("text/plain")
                                val wantsImage = accepts.contains("image/")
                                return try {
                                    if (wantsText && !wantsImage) {
                                        docPicker.launch(
                                            arrayOf("text/markdown", "text/plain", "text/*", "application/octet-stream"),
                                        )
                                    } else {
                                        imagePicker.launch("image/*")
                                    }
                                    true
                                } catch (_: Throwable) {
                                    pendingFileCallback = null
                                    filePathCallback.onReceiveValue(null)
                                    false
                                }
                            }
                        }
                        setDownloadListener { url, userAgent, contentDisposition, mimeType, _ ->
                            enqueueShellDownload(ctx, server.url, url, null, userAgent, mimeType, contentDisposition)
                        }
                        loadUrl(server.url + initialPath.ifBlank { "/library" })
                        webView = this
                    }
                },
                onRelease = { view ->
                    if (webView === view) webView = null
                    view.removeJavascriptInterface(BRIDGE_NAME)
                    view.stopLoading()
                    view.destroy()
                },
            )
        }
        if (loading && error == null) {
            LinearProgressIndicator(
                progress = { progress / 100f },
                modifier = Modifier.fillMaxWidth().height(3.dp).align(Alignment.TopStart),
                color = palette.accent,
                trackColor = Color.Transparent,
            )
        }
        val currentError = error
        if (currentError != null) {
            Column(
                modifier = Modifier.fillMaxSize().background(palette.bg).padding(28.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                BrandHeader(palette)
                Spacer(Modifier.height(20.dp))
                Text("没能连上 Coskrib", fontFamily = FontFamily.Serif, fontWeight = FontWeight.Bold, fontSize = 26.sp, color = palette.ink)
                Spacer(Modifier.height(8.dp))
                Text(currentError, color = palette.inkSoft, fontSize = 14.sp, textAlign = TextAlign.Center)
                Text(server.url, color = palette.inkFaint, fontFamily = FontFamily.Monospace, fontSize = 12.sp)
                Spacer(Modifier.height(20.dp))
                Button(
                    onClick = {
                        error = null
                        loading = true
                        reloadKey += 1
                    },
                    shape = RoundedCornerShape(999.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = palette.ink, contentColor = palette.surface),
                ) { Text("重试", fontWeight = FontWeight.Bold) }
            }
        }
    }
}

private const val BRIDGE_NAME = "CoskribAndroid"

private val BRIDGE_SCRIPT = """
(function () {
  function reportTheme() {
    try {
      window.CoskribAndroid.setTheme(document.documentElement.classList.contains('dark') ? 'dark' : 'light');
    } catch (err) {}
  }
  function reportRoute() {
    try {
      window.CoskribAndroid.setRoute(location.pathname + location.search);
    } catch (err) {}
  }
  if (!window.__coskribShellBridge) {
    window.__coskribShellBridge = true;
    try {
      var originalPrint = typeof window.print === 'function' ? window.print.bind(window) : null;
      window.print = function () {
        try {
          if (window.CoskribAndroid && window.CoskribAndroid.printPage) {
            window.CoskribAndroid.printPage();
            return;
          }
        } catch (err) {}
        if (originalPrint) originalPrint();
      };
    } catch (err) {}
    try {
      var origPush = history.pushState;
      history.pushState = function () {
        var result = origPush.apply(this, arguments);
        reportRoute();
        return result;
      };
      var origReplace = history.replaceState;
      history.replaceState = function () {
        var result = origReplace.apply(this, arguments);
        reportRoute();
        return result;
      };
      window.addEventListener('popstate', reportRoute);
      window.addEventListener('hashchange', reportRoute);
    } catch (err) {}
    document.addEventListener('click', function (e) {
      var el = e.target;
      var a = el && el.closest ? el.closest('a[href]') : null;
      if (!a) return;
      var href = a.getAttribute('href') || '';
      if (!href) return;
      var resolved;
      try { resolved = new URL(href, location.href).href; } catch (err) { return; }
      var isPdfView = /[?&]format=pdf(?:&|$)/.test(href);
      if (!isPdfView && (href.indexOf('/export?') !== -1 || href.indexOf('download=1') !== -1 || a.hasAttribute('download'))) {
        e.preventDefault();
        e.stopPropagation();
        try { window.CoskribAndroid.download(resolved, a.getAttribute('download') || ''); } catch (err) {}
        return;
      }
      if (a.target === '_blank') {
        e.preventDefault();
        e.stopPropagation();
        try { window.CoskribAndroid.openUrl(resolved); } catch (err) {}
      }
    }, true);
    try {
      new MutationObserver(reportTheme).observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
    } catch (err) {}
  }
  reportTheme();
  reportRoute();
})();
""".trimIndent()

private class ShellBridge(
    private val onTheme: (Boolean) -> Unit,
    private val onPrint: () -> Unit,
    private val onDownload: (String, String) -> Unit,
    private val onOpenUrl: (String) -> Unit,
    private val onRoute: (String) -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())

    @JavascriptInterface
    fun setTheme(theme: String?) {
        main.post { onTheme(theme == "dark") }
    }

    @JavascriptInterface
    fun printPage() {
        main.post { onPrint() }
    }

    @JavascriptInterface
    fun setRoute(route: String?) {
        val value = route?.takeIf { it.startsWith("/") && it.length <= 512 && it.none { ch -> ch.code < 0x20 } } ?: return
        main.post { onRoute(value) }
    }

    @JavascriptInterface
    fun download(url: String?, filename: String?) {
        if (url.isNullOrBlank()) return
        main.post { onDownload(url, filename.orEmpty()) }
    }

    @JavascriptInterface
    fun openUrl(url: String?) {
        if (url.isNullOrBlank()) return
        main.post { onOpenUrl(url) }
    }
}

private fun themeScript(dark: Boolean): String {
    val mode = if (dark) "dark" else "light"
    return "(function(){try{if(window.__coskribSetTheme){window.__coskribSetTheme('$mode');}else{localStorage.setItem('writer-theme','$mode');document.documentElement.classList.toggle('dark','$mode'==='dark');document.documentElement.style.colorScheme='$mode';}}catch(e){}})();"
}

private fun printWebView(context: Context, webView: WebView) {
    try {
        val printManager = context.getSystemService(Context.PRINT_SERVICE) as? PrintManager
        if (printManager == null) {
            Toast.makeText(context, "系统打印服务不可用", Toast.LENGTH_SHORT).show()
            return
        }
        val adapter = webView.createPrintDocumentAdapter("Coskrib")
        printManager.print("Coskrib", adapter, PrintAttributes.Builder().build())
    } catch (_: Throwable) {
        Toast.makeText(context, "无法启动打印", Toast.LENGTH_SHORT).show()
    }
}

private fun snapshotServerCookies(store: ServerStore, server: ServerEntry) {
    val header = runCatching { CookieManager.getInstance().getCookie(server.url) }.getOrNull().orEmpty()
    store.saveCookies(server.id, header)
}

private fun clearHostCookies(url: String) {
    val manager = CookieManager.getInstance()
    val header = runCatching { manager.getCookie(url) }.getOrNull().orEmpty()
    if (header.isBlank()) return
    for ((name, _) in parseCookieHeader(header)) {
        manager.setCookie(url, "$name=; Max-Age=0; Path=/")
    }
}

private fun restoreServerCookies(store: ServerStore, server: ServerEntry) {
    val manager = CookieManager.getInstance()
    clearHostCookies(server.url)
    val saved = store.loadCookies(server.id)
    if (saved.isNotBlank()) {
        val secure = server.url.startsWith("https://", ignoreCase = true)
        for ((name, value) in parseCookieHeader(saved)) {
            manager.setCookie(server.url, cookieRestoreLine(name, value, secure))
        }
    }
    manager.flush()
}

private fun openExternal(context: Context, uri: Uri) {
    try {
        context.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(context, "没有可以打开这个链接的应用", Toast.LENGTH_SHORT).show()
    } catch (_: Throwable) {
        Toast.makeText(context, "无法打开链接", Toast.LENGTH_SHORT).show()
    }
}

private fun openUrlInShell(context: Context, serverUrl: String, url: String, webView: WebView) {
    val uri = runCatching { Uri.parse(url) }.getOrNull() ?: return
    when (uri.scheme?.lowercase()) {
        "http", "https" -> {
            if (sameOrigin(uri, Uri.parse(serverUrl))) webView.loadUrl(url) else openExternal(context, uri)
        }
        "mailto", "tel" -> openExternal(context, uri)
    }
}

private fun enqueueShellDownload(
    context: Context,
    serverUrl: String,
    url: String,
    preferredName: String?,
    userAgent: String?,
    mimeType: String?,
    contentDisposition: String? = null,
) {
    val uri = runCatching { Uri.parse(url) }.getOrNull() ?: return
    if (!sameOrigin(uri, Uri.parse(serverUrl))) {
        openExternal(context, uri)
        return
    }
    val filename = deriveDownloadFilename(url, preferredName, contentDisposition, mimeType)
    try {
        val cookie = CookieManager.getInstance().getCookie(url)
        val request = DownloadManager.Request(uri)
            .setTitle(filename)
            .setDescription("Coskrib 下载")
            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
            .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, "Coskrib/$filename")
            .setAllowedOverMetered(true)
            .setAllowedOverRoaming(false)
        if (!cookie.isNullOrBlank()) request.addRequestHeader("Cookie", cookie)
        if (!userAgent.isNullOrBlank()) {
            request.addRequestHeader("User-Agent", userAgent)
        } else {
            request.addRequestHeader("User-Agent", "CoskribShell/${BuildConfig.VERSION_NAME}")
        }
        val manager = context.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
        manager.enqueue(request)
        Toast.makeText(context, "开始下载 $filename", Toast.LENGTH_SHORT).show()
    } catch (err: Throwable) {
        Toast.makeText(context, "下载失败：${err.message ?: "未知错误"}", Toast.LENGTH_LONG).show()
    }
}
