# Changelog

## v0.0.2 - 2026-12-31

### Added

- Document generations and state-vector diff sync on WebSocket reconnects, with hard resets for stale clients after history restore or native overwrite.
- Application-level ping/pong heartbeats with client watchdog and server timeout, `snapshot_ack` / `snapshot_requested`, `snapshotStale` in `sync_state`, and a page-unload snapshot keepalive endpoint.
- `access_granted` realtime notifications for approved edit requests and share-token-level live subscription tracking for selective revocation.

### Changed

- Snapshot persistence is single-writer and throttled (1.8 s after the first dirty change, at most once every 3 s), versioned and state-vector validated, and exports force a fresh snapshot before downloading.
- Live save status follows lightweight `update_ack` acknowledgements, presence counts distinct identities, idle rooms flush and evict after 30 minutes, and graceful shutdown closes active SSE/WebSocket streams and flushes dirty rooms within 8 seconds.
- The document library always lists `/main` first for new identities, locked-article edit approval upgrades online applicants without reload, and PIN changes let kicked share-link viewers re-check access instead of sticking on the PIN gate.

### Fixed

- Mobile IME composition buffers remote document and awareness updates, keeps intermediate text out of snapshots and full-state uploads, and recovers if `compositionend` is missed.
- Mobile editor cards fill the available WebView height via a flexible column layout instead of a fixed `100dvh - 190px` minimum, removing the empty band above the bottom navigation.
- Attachment deletion and orphan cleanup respect snapshot freshness, ZIP export attachment scanning no longer panics on UTF-8 boundaries, and stale or duplicate snapshots cannot overwrite newer content.

### Performance

- Android keyboard animation uses edge-to-edge `adjustNothing` with single-source layout-phase IME geometry, freezes WebView layout during IME transitions and resizes once with clipping, keeps the bottom navigation behind the IME, disables Web `visualViewport` keyboard heuristics inside the shell, removes fixed header/dock blur, and coalesces viewport updates with `requestAnimationFrame`.
- Upload processing and ZIP archive creation run in background workers behind semaphores with per-identity rate limits and per-article quotas, keeping blocking work off the async runtime.

### Security

- Identity cookies (`wr_id`) are HMAC-signed and bound to the app secret so fingerprints only assign nicknames, comments no longer expose identity IDs, identity creation is rate-limited, and anonymous numbers are allocated without full-table scans.
- Admin session cookies are bound to the current `ADMIN_TOKEN`, PIN unlock drops the cross-IP global lockout while retaining per-IP rate limits, and Android external deep links require confirmation before adding an unknown server.
- Revoking an owner device kicks its live realtime subscriptions and removes orphaned memberships, while active owner-device identities cannot be removed as ordinary members.
- Markdown rendering has a nesting-depth cap and linear work budget against quadratic parsing, and realtime awareness payloads are validated and bound to one client ID per subscription with WebSocket message rate limits and atomic per-message permission checks.

## v0.0.1 - 2026-12-30

Initial public release.

### Added

- Realtime shared-document workspace with ProseMirror WYSIWYG editing, Yjs CRDT merge over WebSocket, SSE read-only fallback, live remote cursors (`AnonNNNN`) and presence.
- Anonymous identity, public/private PIN access, lock editing, Owner claim/recovery/pairing/multi-device support, member management with bans and edit requests.
- Comments, history snapshots with diff/restore, audit logs, read/comment share links, trash restore, favorites/pinning and per-server profile.
- Markdown import/export (Markdown, plain text, HTML, PDF view, ZIP), image uploads with WebP thumbnails, zoomable lightbox, EXIF removal and hotlink protection.
- SEO/OG metadata, dynamic sitemap/robots, PWA manifest/service worker, bilingual Chinese/English UI and privacy page.
- Admin console with overview, document management, trash, identity directory, filterable logs and validated site settings.
- Native Android client (Kotlin + Compose shell + system WebView) with multi-server management, encrypted cookie snapshots, IME formatting dock, native printing, QR pairing and Co brand icon.

### Changed

- Mobile experience simplified around 文稿 / 我的 / 设置, a 文稿地址 opener, minimal article header and grouped settings while keeping the full desktop layout.
- Downloads use a collision-aware floating submenu on desktop and a separate secondary panel on mobile; the loading screen cross-fades into content and remote cursor labels glide over 300ms.

### Fixed

- Settings-to-文稿 navigation, layered system back handling, modal scrollbar corners, member unban, comment count sync and article restore workflows now behave correctly.

### Performance

- Yjs incremental updates with debounced SQLite snapshots, server-side WebP derivatives and a single embedded Rust binary with no Node runtime dependency.

### Security

- HttpOnly/SameSite cookies, Argon2 PIN hashes, HMAC private-access tokens, origin checks, rate limiting, EXIF stripping, CSP and secret-free logs.
