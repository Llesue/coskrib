package com.coskrib.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShellUtilsTest {
    @Test
    fun normalizesServerUrls() {
        assertEquals("http://192.0.2.1:3100", normalizeServerUrl("192.0.2.1:3100/"))
        assertEquals("https://writer.example.com", normalizeServerUrl("https://WRITER.example.com/path?x=1"))
        assertNull(normalizeServerUrl("ftp://example.com"))
        assertNull(normalizeServerUrl(""))
    }

    @Test
    fun imeAwareContentReservesKeyboardOrBottomBar() {
        assertEquals(720, imeAwareContentHeight(800, 80, 0))
        assertEquals(720, imeAwareContentHeight(800, 80, 40))
        assertEquals(500, imeAwareContentHeight(800, 80, 300))
        assertEquals(0, imeAwareContentHeight(200, 80, 300))
    }

    @Test
    fun imeAnimationFreezesWebViewSizeUntilKeyboardSettles() {
        // Showing: keep full-height layout while the container shrinks.
        assertEquals(720, imeAwareContentChildHeight(800, 80, 120, 0, 300))
        assertEquals(500, imeAwareContentChildHeight(800, 80, 300, 0, 300))
        // Hiding: expand to the final size immediately.
        assertEquals(720, imeAwareContentChildHeight(800, 80, 120, 300, 0))
        assertEquals(720, imeAwareContentChildHeight(800, 80, 0, 300, 0))
        // Resting: match the visible container.
        assertEquals(520, imeAwareContentChildHeight(800, 80, 280, 280, 280))
        assertEquals(720, imeAwareContentChildHeight(800, 80, 0, 0, 0))
    }

    @Test
    fun identifiesKnownServersForDeepLinkConfirmation() {
        val servers = listOf(ServerEntry("1", "main", "http://192.0.2.1:3100"))
        assertTrue(isKnownServer(servers, "http://192.0.2.1:3100/"))
        assertFalse(isKnownServer(servers, "http://evil.example:3100"))
        assertFalse(isKnownServer(servers, "not a url"))
    }

    @Test
    fun comparesOrigins() {
        assertTrue(sameOriginUrls("http://192.0.2.1:3100/a", "http://192.0.2.1:3100/b"))
        assertTrue(sameOriginUrls("https://example.com/a", "https://example.com:443/b"))
        assertFalse(sameOriginUrls("http://192.0.2.1:3100/a", "https://192.0.2.1:3100/a"))
        assertFalse(sameOriginUrls("http://192.0.2.1:3100/a", "http://evil.example/a"))
    }

    @Test
    fun derivesDownloadFilenames() {
        assertEquals(
            "main.md",
            deriveDownloadFilename("http://192.0.2.1:3100/api/articles/main/export?format=md", null, null, null),
        )
        assertEquals(
            "main.txt",
            deriveDownloadFilename("http://192.0.2.1:3100/api/articles/main/export?format=txt", null, null, null),
        )
        assertEquals(
            "attachment-123.png",
            deriveDownloadFilename("http://x/api/articles/a/attachments/123", "attachment-123.png", null, "image/png"),
        )
        assertTrue(deriveDownloadFilename("http://x/download", "evil/../name.txt", null, null).indexOf('/') == -1)
    }

    @Test
    fun extractsLinksFromSharedText() {
        val (origin, path) = extractSlugOrUrl("看这个 http://192.0.2.1:3100/demo-doc?x=1 不错", "http://192.0.2.1:3100")
        assertEquals("http://192.0.2.1:3100", origin)
        assertEquals("/demo-doc?x=1", path)
        val (_, slugPath) = extractSlugOrUrl("my-note", "http://192.0.2.1:3100")
        assertEquals("/my-note", slugPath)
        val (pairOrigin, pairPath) = extractSlugOrUrl(
            "http://192.0.2.1:3100/main?pair=abc123",
            "http://192.0.2.1:3100",
        )
        assertEquals("http://192.0.2.1:3100", pairOrigin)
        assertEquals("/main?pair=abc123", pairPath)
        val (_, invalidPath) = extractSlugOrUrl("not a slug", "http://192.0.2.1:3100")
        assertNull(invalidPath)
    }
    @Test
    fun serverDefaultNamesKeepPorts() {
        assertEquals("192.0.2.1:3100", defaultServerName("http://192.0.2.1:3100"))
        assertEquals("writer.example.com", defaultServerName("https://writer.example.com"))
        assertEquals("192.0.2.1", hostOnlyName("http://192.0.2.1:3100"))
    }

    @Test
    fun cookieHeadersRoundTrip() {
        val parsed = parseCookieHeader("wr_id=abc123; wr_o_main=deadbeef; wr_p_main=xyz")
        assertEquals(3, parsed.size)
        assertEquals("wr_id" to "abc123", parsed[0])
        assertEquals("wr_id=abc123; Path=/; HttpOnly; SameSite=Lax", cookieRestoreLine("wr_id", "abc123", false))
        assertEquals(
            "wr_id=abc123; Path=/; HttpOnly; SameSite=Lax; Secure",
            cookieRestoreLine("wr_id", "abc123", true),
        )
        assertTrue(parseCookieHeader("").isEmpty())
        assertTrue(parseCookieHeader("bad; =v; name=").isEmpty())
    }

}
