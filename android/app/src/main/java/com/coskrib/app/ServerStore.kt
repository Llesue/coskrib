package com.coskrib.app

import android.content.Context
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.net.URI
import java.net.URLDecoder
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

data class ServerEntry(
    val id: String,
    val name: String,
    val url: String,
)

/** Encrypts per-server cookie snapshots with an Android Keystore AES-GCM key. */
private class CookieVault(context: Context) {
    private val prefs = context.getSharedPreferences("coskrib_cookies", Context.MODE_PRIVATE)
    private val alias = "coskrib_cookie_vault"

    private fun key(): SecretKey {
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val existing = keyStore.getEntry(alias, null) as? KeyStore.SecretKeyEntry
        if (existing != null) return existing.secretKey
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    fun save(id: String, header: String) {
        if (header.isBlank()) {
            remove(id)
            return
        }
        runCatching {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key())
            val iv = cipher.iv
            val encrypted = cipher.doFinal(header.toByteArray(Charsets.UTF_8))
            val combined = ByteArray(iv.size + encrypted.size)
            System.arraycopy(iv, 0, combined, 0, iv.size)
            System.arraycopy(encrypted, 0, combined, iv.size, encrypted.size)
            val encoded = Base64.encodeToString(combined, Base64.NO_WRAP)
            prefs.edit().putString(id, encoded).apply()
        }
    }

    fun load(id: String): String {
        val raw = prefs.getString(id, null).orEmpty()
        if (raw.isEmpty()) return ""
        return runCatching {
            val combined = Base64.decode(raw, Base64.NO_WRAP)
            if (combined.size <= 12) return@runCatching ""
            val iv = combined.copyOfRange(0, 12)
            val encrypted = combined.copyOfRange(12, combined.size)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, iv))
            String(cipher.doFinal(encrypted), Charsets.UTF_8)
        }.getOrDefault("")
    }

    fun remove(id: String) {
        prefs.edit().remove(id).apply()
    }
}

class ServerStore(context: Context) {
    private val prefs = context.getSharedPreferences("coskrib_shell", Context.MODE_PRIVATE)
    private val cookieVault = CookieVault(context)

    fun loadServers(): List<ServerEntry> {
        val raw = prefs.getString("servers", null) ?: return emptyList()
        val servers = try {
            val array = JSONArray(raw)
            buildList {
                for (index in 0 until array.length()) {
                    val item = array.optJSONObject(index) ?: continue
                    val id = item.optString("id")
                    val url = item.optString("url")
                    if (id.isBlank() || url.isBlank()) continue
                    add(
                        ServerEntry(
                            id = id,
                            name = item.optString("name").ifBlank { defaultServerName(url) },
                            url = url,
                        ),
                    )
                }
            }
        } catch (_: Exception) {
            emptyList()
        }
        // Migrate old default names that dropped the port ("192.0.2.1" twice).
        val duplicateNames = servers.groupingBy { it.name }.eachCount().filterValues { it > 1 }.keys
        if (duplicateNames.isEmpty()) return servers
        var changed = false
        val migrated = servers.map { entry ->
            if (entry.name in duplicateNames && entry.name.equals(hostOnlyName(entry.url), ignoreCase = true)) {
                val withPort = defaultServerName(entry.url)
                if (withPort != entry.name) {
                    changed = true
                    entry.copy(name = withPort)
                } else {
                    entry
                }
            } else {
                entry
            }
        }
        if (changed) saveServers(migrated)
        return migrated
    }

    fun saveServers(servers: List<ServerEntry>) {
        val array = JSONArray()
        servers.forEach { server ->
            array.put(
                JSONObject()
                    .put("id", server.id)
                    .put("name", server.name)
                    .put("url", server.url),
            )
        }
        prefs.edit().putString("servers", array.toString()).apply()
    }

    fun loadCurrentServerId(): String? = prefs.getString("current_server_id", null)

    fun saveCurrentServerId(id: String?) {
        prefs.edit().apply {
            if (id == null) remove("current_server_id") else putString("current_server_id", id)
        }.apply()
    }

    fun loadThemeMode(): String {
        val mode = prefs.getString("theme_mode", "system")
        return if (mode == "light" || mode == "dark" || mode == "system") mode else "system"
    }

    fun saveThemeMode(mode: String) {
        val normalized = if (mode == "light" || mode == "dark" || mode == "system") mode else "system"
        prefs.edit().putString("theme_mode", normalized).apply()
    }

    fun saveCookies(serverId: String, cookieHeader: String) {
        cookieVault.save(serverId, cookieHeader)
    }

    fun loadCookies(serverId: String): String = cookieVault.load(serverId)

    fun removeCookies(serverId: String) {
        cookieVault.remove(serverId)
    }

    fun addOrSelect(rawUrl: String, displayName: String = ""): ServerEntry? {
        val normalized = normalizeServerUrl(rawUrl) ?: return null
        val servers = loadServers()
        val existing = servers.firstOrNull { it.url == normalized }
        if (existing != null) {
            saveCurrentServerId(existing.id)
            return existing
        }
        val entry = ServerEntry(
            id = UUID.randomUUID().toString(),
            name = displayName.trim().ifBlank { defaultServerName(normalized) },
            url = normalized,
        )
        saveServers(servers + entry)
        saveCurrentServerId(entry.id)
        return entry
    }

    fun updateServers(servers: List<ServerEntry>) = saveServers(servers)

    fun removeServer(id: String) {
        val servers = loadServers().filterNot { it.id == id }
        saveServers(servers)
        cookieVault.remove(id)
        if (loadCurrentServerId() == id) {
            saveCurrentServerId(servers.firstOrNull()?.id)
        }
    }
}

fun normalizeServerUrl(raw: String): String? {
    var value = raw.trim()
    if (value.isEmpty()) return null
    if (value.contains("://")) {
        if (!value.startsWith("http://", ignoreCase = true) && !value.startsWith("https://", ignoreCase = true)) {
            return null
        }
    } else {
        value = "http://$value"
    }
    val uri = runCatching { URI(value) }.getOrNull() ?: return null
    val scheme = uri.scheme?.lowercase()
    if (scheme != "http" && scheme != "https") return null
    if (!uri.userInfo.isNullOrEmpty()) return null
    val host = uri.host?.lowercase()?.takeIf { it.isNotBlank() } ?: return null
    val port = uri.port
    val authority = if (port > 0) "$host:$port" else host
    return "$scheme://$authority"
}

fun hostOnlyName(url: String): String {
    val host = runCatching { URI(url).host }.getOrNull()?.takeIf { !it.isNullOrBlank() } ?: return "Coskrib"
    return host.removePrefix("www.")
}

fun isKnownServer(servers: List<ServerEntry>, rawUrl: String): Boolean {
    val normalized = normalizeServerUrl(rawUrl) ?: return false
    return servers.any { it.url == normalized }
}

fun defaultServerName(url: String): String {
    val uri = runCatching { URI(url) }.getOrNull() ?: return "Coskrib"
    val host = uri.host?.takeIf { !it.isNullOrBlank() }?.removePrefix("www.") ?: return "Coskrib"
    return if (uri.port > 0) "$host:${uri.port}" else host
}

fun parseCookieHeader(header: String?): List<Pair<String, String>> {
    return header.orEmpty().split(';').mapNotNull { part ->
        val index = part.indexOf('=')
        if (index <= 0) return@mapNotNull null
        val name = part.substring(0, index).trim()
        val value = part.substring(index + 1).trim()
        if (name.isEmpty() || value.isEmpty()) null else name to value
    }
}

fun cookieRestoreLine(name: String, value: String, secure: Boolean): String {
    val base = "$name=$value; Path=/; HttpOnly; SameSite=Lax"
    return if (secure) "$base; Secure" else base
}

fun sameOrigin(a: Uri, b: Uri): Boolean {
    val schemeA = a.scheme?.lowercase() ?: return false
    val schemeB = b.scheme?.lowercase() ?: return false
    if (schemeA != schemeB) return false
    if (!a.host.equals(b.host, ignoreCase = true)) return false
    fun effectivePort(uri: Uri): Int = if (uri.port > 0) uri.port else if (uri.scheme.equals("https", true)) 443 else 80
    return effectivePort(a) == effectivePort(b)
}

fun sameOriginUrls(a: String, b: String): Boolean {
    val ua = runCatching { URI(a) }.getOrNull() ?: return false
    val ub = runCatching { URI(b) }.getOrNull() ?: return false
    val sa = ua.scheme?.lowercase() ?: return false
    val sb = ub.scheme?.lowercase() ?: return false
    if (sa != sb) return false
    if (!ua.host.equals(ub.host, ignoreCase = true)) return false
    fun port(u: URI): Int = if (u.port > 0) u.port else if (u.scheme.equals("https", true)) 443 else 80
    return port(ua) == port(ub)
}

private fun queryParam(query: String?, name: String): String? {
    if (query.isNullOrBlank()) return null
    return query.split('&').mapNotNull { part ->
        val index = part.indexOf('=')
        if (index <= 0) null else {
            val key = runCatching { URLDecoder.decode(part.substring(0, index), "UTF-8") }.getOrNull() ?: return@mapNotNull null
            if (key != name) null else runCatching { URLDecoder.decode(part.substring(index + 1), "UTF-8") }.getOrDefault("")
        }
    }.firstOrNull()
}

fun deriveDownloadFilename(url: String, preferredName: String?, contentDisposition: String?, mimeType: String?): String {
    var name = preferredName?.trim().orEmpty()
    if (name.isNotEmpty()) {
        name = name.substringAfterLast('/').substringAfterLast('\\')
    }
    if (name.isEmpty() && contentDisposition != null) {
        val star = Regex("filename\\*=UTF-8''([^;]+)", RegexOption.IGNORE_CASE).find(contentDisposition)
        val plain = Regex("filename=\"?([^\";]+)\"?", RegexOption.IGNORE_CASE).find(contentDisposition)
        name = (star?.groupValues?.getOrNull(1) ?: plain?.groupValues?.getOrNull(1)).orEmpty().trim()
        name = runCatching { URLDecoder.decode(name, "UTF-8") }.getOrDefault(name)
        name = name.substringAfterLast('/').substringAfterLast('\\')
    }
    val uri = runCatching { URI(url) }.getOrNull()
    val path = uri?.rawPath.orEmpty()
    if (name.isEmpty()) {
        val slugMatch = Regex("/api/articles/([^/]+)/export").find(path)
        if (slugMatch != null) {
            val format = queryParam(uri?.rawQuery, "format")?.lowercase()
            name = "${slugMatch.groupValues[1]}.${if (format == "txt") "txt" else "md"}"
        }
    }
    if (name.isEmpty()) {
        val attachment = Regex("/api/articles/[^/]+/attachments/([^/]+)").find(path)
        if (attachment != null) {
            val ext = when (mimeType?.lowercase()) {
                "image/png" -> "png"
                "image/jpeg" -> "jpg"
                "image/gif" -> "gif"
                "image/webp" -> "webp"
                else -> null
            }
            name = if (ext != null) "image-${attachment.groupValues[1]}.$ext" else "image-${attachment.groupValues[1]}"
        }
    }
    if (name.isEmpty()) {
        val last = path.split('/').lastOrNull { it.isNotBlank() }
        if (!last.isNullOrBlank() && last.contains('.')) name = last
    }
    if (name.isEmpty()) name = "coskrib-download-${System.currentTimeMillis()}"
    name = name.replace(Regex("[\\\\/:*?\"<>|\\u0000-\\u001F]"), "_").trim().take(120)
    return name.ifBlank { "coskrib-download" }
}

fun extractSlugOrUrl(raw: String, serverUrl: String?): Pair<String?, String?> {
    val value = raw.trim()
    if (value.isEmpty()) return null to null
    val urlMatch = Regex("https?://[^\\s\"'<>]+", RegexOption.IGNORE_CASE).find(value)
    if (urlMatch != null) {
        val uri = runCatching { URI(urlMatch.value) }.getOrNull() ?: return null to null
        val scheme = uri.scheme?.lowercase() ?: return null to null
        val host = uri.host ?: return null to null
        val origin = "$scheme://$host${if (uri.port > 0) ":${uri.port}" else ""}"
        val path = uri.rawPath?.takeIf { it.isNotBlank() && it != "/" } ?: "/main"
        val fullPath = if (uri.rawQuery != null) "$path?${uri.rawQuery}" else path
        return origin to fullPath
    }
    val cleaned = value.trim('/')
    if (Regex("^[a-z0-9][a-z0-9-]{1,47}$").matches(cleaned)) {
        return serverUrl to "/$cleaned"
    }
    return null to null
}
