# Changelog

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
