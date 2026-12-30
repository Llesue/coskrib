# Coskrib

[English](README.md) | [Chinese README](README.zh-CN.md)

![Coskrib web and mobile clients](docs/screenshot.png)

A real-time shared sheet for editing **the same document** together: a Google Docs-like WYSIWYG editor with H1–H3 headings and an outline rail, anonymous `AnonNNNN` identities, live remote cursors and presence, tidy square image thumbnails with a zoomable lightbox, Owner/private-PIN controls, lock editing, comments, history snapshots, member management, exports, and Rust-rendered SEO pages. The Android client is a Kotlin + Jetpack Compose native shell around the system WebView, so the UI, editor, and Yjs WebSocket collaboration stay 100% consistent across Web and Android.

- **Single Rust binary**: HTTP API, WebSocket/SSE, SQLite persistence, authoritative Yjs (`yrs`) merge, SEO pages, and static assets all run in one `writer` process with no Node runtime dependency.
- **Pure JavaScript frontend**: Svelte 5 + Bits UI + Tailwind CSS v4 + Vite + ProseMirror + Yjs. There is no TypeScript code or `tsconfig` in the repository.
- **Real-time collaboration**: Yjs in the browser ↔ `yrs` on the server. WebSocket is the only editable channel; SSE is a read-only live stream and automatic fallback when WebSocket is unavailable.

## Quick start

Prerequisites: Rust (1.85+, verified with 1.100), Bun (or npm/pnpm); SQLite is compiled in through `rusqlite`, so no system SQLite package is required.

```bash
# 1. Build the frontend (output in web/dist, embedded into the binary at build time)
cd web
bun install
bun run build
cd ..

# 2. Build and run the Rust service
cargo build --release
BIND_ADDR=0.0.0.0:3000 DATA_DIR=./data ./target/release/writer
```

Opening `http://localhost:3000` redirects to `/main`. `DATA_DIR` stores `writer.db` (SQLite), `uploads/` (original images), and `.cache/` (generated thumbnails and lightbox previews). Persist and back up that directory in production.

> For local frontend development, run `bun run dev` in `web/` (default port 5173, proxying `/api` and WebSocket to `VITE_API_TARGET`, default `http://127.0.0.1:3000`) and `cargo run` for the backend.

### Run as a systemd service

The repository includes `deploy/writer.service` as an example (binary under `/opt/writer/bin/writer`, data under `/var/lib/writer`, listening on `0.0.0.0:3100`):

```bash
install -d /opt/writer/bin /var/lib/writer
install -m 755 target/release/writer /opt/writer/bin/writer
cp deploy/writer.service /etc/systemd/system/writer.service
systemctl daemon-reload
systemctl enable --now writer.service
systemctl status writer.service --no-pager
```

Logs and restarts:

```bash
journalctl -u writer.service -f
systemctl restart writer.service
```

For a LAN IP deployment without a domain, `PUBLIC_BASE_URL` may stay empty (canonical/sitemap URLs are derived from the request `Host`). For a public HTTPS deployment, set `PUBLIC_BASE_URL=https://example.com` and `SECURE_COOKIES=true`.

### Build the Android client

The Android project lives in `android/` (Kotlin + Compose native shell + system WebView, package `com.coskrib.app`, minSdk 29 / targetSdk 36, R8 shrinking and resource optimization enabled). The version comes from the root `VERSION` file. Signing config is read from local `android/keystore.properties` and a keystore file (both gitignored; never commit them):

```bash
cd android
export ANDROID_HOME="$HOME/android-sdk" ANDROID_SDK_ROOT="$HOME/android-sdk"
./gradlew --no-daemon assembleRelease
# Output: app/build/outputs/apk/release/app-release.apk (signed)
adb install -r app/build/outputs/apk/release/app-release.apk
```

You can also offload heavy builds to a remote build host:

```bash
WRITER_BUILD_HOST=build-box \
  ./scripts/remote.sh 'cd android && ANDROID_HOME="$HOME/android-sdk" ./gradlew --no-daemon assembleRelease'
```

The Android client loads the full Coskrib web app from the selected server (editor, comments, history, sharing, settings, admin console, and real-time collaboration are identical to Web). The native shell owns first-run server setup, multi-server add/switch/rename/remove, server-scoped encrypted cookie snapshots, theme and system-bar sync, the bottom tabs **Documents / Me / Settings** (native labels), system back handling (closing in-page menus, panels, and dialogs layer by layer first), image and Markdown file picking, system downloads, external links, `writer://` deep links/share targets/shortcuts, opening a document address, QR pairing, and native printing through `PrintManager` for PDF/print views. The signed APK is published as a GitHub Release asset; the local `bin/coskrib-android.apk` build product is gitignored.

## Features

| Area | Behavior |
| --- | --- |
| Real-time document | Everyone edits one ProseMirror rich-text document; character-level merge, no submit button, no per-person threads; `Ctrl/⌘+Z` only undoes your own changes. |
| Anonymous identity | Browser fingerprint (hashed locally) + HttpOnly identity cookie → `AnonNNNN` (stable random number); the fingerprint is only used to assign a nickname and is not an authorization credential. |
| Presence and typing | Yjs awareness: remote carets show `AnonNNNN` labels and selection colors; labels stay opaque while typing and fade to `opacity: .42` after 5 seconds idle; losing focus hides that caret. Online avatars use two-digit `NN` circles and show “AnonNNNN is typing…”. |
| WYSIWYG formatting | Bold, italic, underline, red strikethrough, spoiler, inline code, code blocks with languages, blockquotes, links, inline images, headings H1–H3, and horizontal rules. Spoilers stay hidden until clicked and re-cover after 5 seconds away. Tables, lists, and raw HTML are not supported; pasted rich text is filtered. |
| Headings and outline | Markdown shortcuts `# `/`## `/`### ` or `Ctrl/⌘+Alt+1/2/3` create headings (`Ctrl/⌘+Alt+0` returns to paragraph). At ≥960px a sticky outline rail appears beside the editor and aligns with the sheet top; narrower screens open an outline drawer from the header, highlighting the active section and jumping on click. |
| Markdown shortcuts | `**bold**`, `*italic*`, `__underline__`, `~~strike~~`, `||spoiler||`, `` `code` ``, `[text](https://…)`, `# ` headings, `> ` quotes, `----` rules, and fenced code blocks. The toolbar only keeps undo/redo, B/I/U/S, link, and image; keyboard shortcuts remain available. |
| Images and lightbox | Upload from the context menu, toolbar, paste, or drag-and-drop. Inline images use 32×32 square WebP thumbnails; clicking opens a lightbox with compressed preview, wheel/pinch zoom around the pointer/touch midpoint, drag panning, reset, and zoom percentage. Originals can be downloaded from the lightbox; the server strips EXIF, generates WebP derivatives, blocks hotlinking, and hides original filenames. |
| Context menu | Right-click in the editor for image/link actions, image upload, bold/italic/underline/strikethrough, copy as Markdown or rich text, and Markdown import. Hidden formatting entries remain accessible through shortcuts and Markdown input. |
| Header menu and downloads | The header shows live status, claim Owner, outline (narrow screens), comments, copy link, theme toggle, New, and `⋯`. The menu contains focus mode, high contrast, language, profile, downloads, member management (Owner, with pending request count), lock, article settings, history, and delete. Downloads open a floating submenu on desktop (collision-aware, flips left when needed) or a separate secondary panel on mobile. Copy/find/comments are not duplicated in the menu. The footer centers `COSKRIB · PUBLIC/PRIVATE/LOCKED · PRIVACY · version` and shows only the character count on the right. The article header always shows only `/slug`, never the host or port. On mobile the header is fully transparent at rest and gains a full-width glass background only when stuck; presence keeps only small avatars, and an existing comment count appears as a header badge with a small pulse animation for new remote comments. |
| Version and privacy | The sheet footer shows Privacy and version; New, PIN gate, 404, loading, SEO footer, and `/api/health` also expose version/privacy. `/privacy` is rendered by Rust SSR and usable as SPA. `VERSION` at the repository root is the single source of truth (currently `0.0.2`). |
| Create article | `/new` accepts a custom URL or generates a random one; any missing single-segment URL shows “Create this article” and makes the creator Owner; `/main` starts ownerless until someone clicks Claim Owner. |
| Public / Private | Public: anyone with the link can view and, while unlocked, automatically joins as an editable member. Private: requires a 4-digit PIN or 6–10 character alphanumeric password; rotating the PIN or making an article private disconnects non-Owner realtime connections immediately. |
| Locking | When locked, existing members and the Owner keep editing, while new visitors are read-only; unlocking upgrades already-open read-only visitors automatically. |
| Owner controls | Change public/private access and PIN/password, lock/unlock, toggle search indexing, manage members/bans/edit requests, restore history, delete the article, and edit/delete body content like any member. |
| Delete | Settings or `⋯` → Delete Article requires typing the slug to confirm; online members are returned to the documents list (desktop `/main`, mobile `/library`). |
| SEO | Rust-rendered public article pages with `<title>`, description, canonical, Open Graph, Twitter Card, JSON-LD, and published body HTML; private pages return a generic shell with `X-Robots-Tag: noindex, nofollow`; missing slugs return real 404s; dynamic `/robots.txt` and `/sitemap.xml`; public images are fetchable without cookies for social cards, private images require authentication. |
| Indexing switch | Public articles are indexable by default; Owner can disable indexing, which adds `noindex` and removes the article from `sitemap.xml`. Private articles are never indexed. |
| Themes and responsiveness | Warm paper light theme and dark theme (persisted locally), responsive desktop/tablet/mobile layout, loading-to-content cross-fade, 300 ms remote cursor label glide, keyboard-docked formatting bar on mobile, hover/focus states, and `prefers-reduced-motion` support. Thin custom scrollbars; modals scroll inside an inner clipped layer so scrollbar ends never poke outside rounded corners. Full Chinese/English UI with browser-language default, manual override persisted, API error localization, and localized logs/exports. |
| Profile (`/me`) | Nickname, avatar, article list (created/joined/favorite/pinned/search), trash, recent activity, and Owner recovery. On mobile it becomes a current-server profile card with expandable edit actions, `AnonNNNN`, joined/Owner/favorite counts, and an Owner recovery secondary panel. Back button returns to the previous in-app page with `/main` fallback. |
| Comments | Desktop comment button shows count only while the panel is open; mobile header shows a persistent badge when comments exist and pulses on new remote comments. Cards keep avatar, author, time, quote, and body; delete sits at top-right for the author/Owner. |
| Admin console | `/admin` logs in with `ADMIN_TOKEN`: overview stats (articles, trash, identities, attachments, comments, members, shares, snapshots, storage), document management (search, status filter, pagination, open, confirm-to-trash, restore), trash, identity directory with usage counts, filterable/paginated audit logs, and grouped site settings with validation. |
| Android client | Kotlin + Compose shell + system WebView: bottom tabs Documents / Me / Settings with edge-to-edge background under the gesture bar; mobile-first Documents list with document-address opener, New, and More (trash/activity/privacy); minimal article header (back + `/slug` + more, comment badge, long-press-style keyboard formatting dock, minimal presence and save-only footer); current-server Me profile; five-row grouped Settings with subpages; multi-server add/switch/rename/remove (default names include ports, per-server cookies encrypted with Android Keystore snapshots); system/light/dark theme synced live; layered system back; file/image picking, downloads, external links, deep links/shortcuts, camera QR pairing, native `PrintManager` printing; aligned Co launcher/shortcut icon; R8-shrunk APK about 2.4 MB. |

### Permission model

| Scenario | View | Edit | Notes |
| --- | --- | --- | --- |
| Public, unlocked | Everyone | Opening the page auto-joins as a member and allows editing | First GET of document state joins the member table. |
| Public, locked | Everyone | Owner + existing members only | New visitors are read-only; unlocking lets new visitors join on their next visit. |
| Private, unlocked | Owner or browsers with the correct PIN/password | Auto-joins after PIN/password entry | 5 failures per article + IP locks entry for 10 minutes. |
| Private, locked | Owner or browsers with the correct PIN/password | Owner + existing members only | New PIN-verified visitors are read-only while locked. |

**Owner identity** is recognized by the HttpOnly `wr_o_<articleId>` cookie issued when creating an article. The Owner can generate a one-time recovery code or pair another device (Web shows the pairing QR code; Android scans it) to inherit Owner access; paired devices are listed and revocable in article settings → Owner recovery & device pairing.

**Anonymous names** are derived from a local fingerprint hash sent to the server, but the fingerprint is cosmetic only: the identity is authenticated by an HMAC-signed HttpOnly `wr_id` cookie. Clearing cookies creates a new identity; a client-supplied fingerprint can never reclaim an existing identity. Uploads are limited to 60 per 10 minutes per identity, 200 attachments / 256 MB per article, and ZIP exports to 100 attachments / 64 MB.

## Markdown dialect (exports and SEO rendering)

| Syntax | Rendering |
| --- | --- |
| `**text**` / `***text***` | Bold / bold italic |
| `*text*` | Italic |
| `__text__` | Underline |
| `~~text~~` | Strikethrough (red line) |
| `----` / `***` / `___` | Horizontal rule (`<hr class="md-hr" />` in SEO pages) |
| `\|\|text\|\|` | Spoiler (hover/click to reveal in viewer) |
| `` `code` `` | Inline code |
| ```` ```lang ... ``` ```` | Fenced code block (fences grow automatically when needed) |
| `# Heading` / `## Heading` / `### Heading` | H1–H3 (rendered as `h2`/`h3`/`h4` in SEO pages) |
| `> text` | Blockquote |
| `[text](https://…)` / `[text](mailto:…)` | Safe links (`rel="nofollow ugc noopener noreferrer"`) |
| `![alt](/api/articles/<slug>/attachments/<id>)` | Only attachments from the same article are allowed; external images degrade to text in SEO rendering |

Markdown control characters in plain text are escaped in snapshots. Server-side `src/markdown.rs` strictly escapes snapshots again (never trusts client HTML) and keeps `.md`/`.txt` exports and SEO rendering consistent.

## Configuration

| Environment variable | Default | Description |
| --- | --- | --- |
| `BIND_ADDR` | `0.0.0.0:3000` (or `0.0.0.0:$PORT`) | Listen address; `PORT` also works |
| `DATA_DIR` | `./data` | Directory for `writer.db`, original images in `uploads/`, and derivative cache in `.cache/` |
| `PUBLIC_BASE_URL` | Derived from request `Host` | Absolute base URL for canonical/OG/sitemap/exports; strongly recommended in production, e.g. `https://example.com` |
| `SECURE_COOKIES` | `false` | Set `true` on HTTPS deployments (adds `Secure` to cookies and affects derived URL scheme) |
| `TRUST_PROXY` | `false` | Only enable behind a trusted reverse proxy to honor `X-Forwarded-Proto`/`X-Forwarded-For` (URL scheme and PIN rate-limit IPs) |
| `APP_SECRET` | Generated on first run and stored in DB | At least 32 bytes of hex (64 hex chars); HMAC key for private access tokens; only needed explicitly when multiple instances share a database |
| `RUST_LOG` | `writer=info` | Tracing log filter |

Health check: `GET /api/health` returns `{"status":"ok","version":"0.0.2"}`. The version is injected from the root `VERSION` file by `build.rs` and matches frontend, SEO footer, and Android `versionName`.

### Reverse proxy notes

- WebSocket: `/api/articles/<slug>/ws` requires `Upgrade` and `Connection` headers.
- SSE: `/api/articles/<slug>/events` needs response buffering disabled (Nginx `proxy_buffering off;` / `X-Accel-Buffering: no` is set by the response).
- Preserve the original `Host` header and set `PUBLIC_BASE_URL=https://your-domain`, `SECURE_COOKIES=true`, `TRUST_PROXY=true`.
- Upload size limit is 8 MB per image (9 MB request body cap); adjust reverse proxy `client_max_body_size` if needed.

## Architecture

```
Browser
  ProseMirror (WYSIWYG) + Yjs (CRDT) + Awareness
      │ WebSocket  /api/articles/:slug/ws       (editing: document update / awareness / snapshot)
      │ EventSource /api/articles/:slug/events  (read-only fallback: sync_state + updates + events)
      ▼
Rust single process (Axum)
  ├─ identity: fingerprint → AnonNNNN, HttpOnly cookie
  ├─ auth: Owner cookies, PIN (Argon2), HMAC access tokens, rate limits
  ├─ Room: in-memory yrs::Doc + awareness cache + subscriber broadcast + debounced persistence
  ├─ SQLite: articles / documents (state BLOB, content_md, content_text) / attachments / members / identities / snapshots / comments / shares
  ├─ files: DATA_DIR/uploads/<articleId>/<attachmentId>.<ext> (originals)
  │         DATA_DIR/.cache/<articleId>/(*.thumb.webp, *.preview.webp)
  ├─ SEO: Markdown → safe HTML; per-article SSR shell; robots / sitemap / 404 / noindex
  └─ static assets: Vite build output embedded with rust-embed
```

### Realtime protocol highlights

- On connect the server sends `sync_state { update, generation, stateVector }` (full Yjs state) plus cached awareness. Reconnects send the client's `?sv=` state vector and receive only the missing diff; editors upload only their local state-vector diff (read-only clients upload nothing). A document-generation mismatch after snapshot restore or native overwrite makes the client discard stale local CRDT state and reload; the server rejects updates/snapshots from old-generation subscribers.
- Client sends `update` (incremental Yjs with sequence number), `awareness` (validated y-protocols binary bound to one client ID per subscription), `snapshot` (single-writer, 1.8 s first-change delay and at least 3 s apart: Markdown + plain text + state vector + sequence number) and `pong`. The server acknowledges applied edits with `update_ack` (driving the live save label), validates snapshot state vectors/versions, stores only non-stale snapshots and replies `snapshot_ack`; page hide/unload only flush when snapshot-dirty via `POST /api/articles/<slug>/snapshot`, and downloads force a fresh HTTP snapshot.
- Server pushes `sync_state` (including `snapshotStale`), `doc_update`, `update_ack`, `awareness`, `awareness_remove`, `presence` (unique identities), `article_updated`, `comments_updated`, `snapshot_ack`, `snapshot_requested`, `access_granted`, `access_revoked`, `article_deleted`, `identity_banned`, `doc_replaced`, and `error`.
- Server sends an application-level ping every 25 s; the client replies pong and force-reconnects if no server activity arrives for 60 s, while the server drops connections that fail to pong within 70 s. Connections are rate-limited (burst 300, 100 msg/s).
- Read-only or revoked connections cannot submit `update`/`snapshot`/`awareness`; permission and generation checks are re-validated atomically for every message and against room lifecycle races. Revoking a share link kicks only sessions relying on that token; PIN rotation kicks non-owners (clients re-check access rather than blindly showing the PIN gate); member removal sends `identity_banned`; approving an edit request sends `access_granted`.
- When WebSocket disconnects or fails to connect within 2.2 s, the client opens SSE read-only sync and reconnects in the background with backoff; editing is disabled in SSE mode until WebSocket recovers.

### Data and persistence

- Yjs document state is merged authoritatively in memory by `yrs` and flushed to `documents.state` (with persisted `state_version`) after roughly 180 ms of debounce changes; graceful shutdown flushes every dirty room, and rooms idle without subscribers for 30 minutes are flushed and evicted. Article deletion stops flushing.
- Markdown/plain-text snapshots are single-writer and throttled, versioned and state-vector validated (`documents.snapshot_version`) so stale snapshots cannot overwrite newer content; auto snapshots only capture matching state/version. If the editing client disconnects before flushing, the server watchdog sends `snapshot_requested` to one online editor or the next connection sees `snapshotStale` in `sync_state`. Snapshots update `articles.updated_at` (sitemap `lastmod`).
- Uploaded attachments older than 24 hours that are no longer referenced by the Markdown snapshot are cleaned by a background task (first run 2 minutes after startup, then hourly).
- Deleting an article cascades document, members, attachments, and derivative files and removes the article's uploads and cache directories.
- Legacy thumbnails/previews found in `uploads/` are moved into `.cache/` automatically at startup; backups include both `uploads/` and `.cache/`.

## Development and testing

```bash
# Backend format / lint / unit + integration tests (22 unit + 18 integration, real WS/SSE protocol tests)
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked

# Frontend lint / unit tests / production build (21 tests covering Markdown serialization, i18n and realtime provider state/epoch/heartbeat behavior)
cd web
bun run lint
bun test tests
bun run build
```

The end-to-end browser QA script lives in `scripts/e2e.mjs` (Playwright/Chromium; covers multi-client live merge, concurrent typing, cursors/typing/5-second fade/focus hiding/300ms label glide, headings and outline, header alignment and `/slug`-only display, spoilers/strikethrough/rules, context menu, toolbar/undo/redo, image upload and 32px thumbnails, lightbox zoom/pan, More menu downloads/locking/settings, modal scrolling and clipped corners, version/privacy, SEO, locking/unlock upgrades, private PINs/wrong PIN/PIN rotation, SSE fallback and recovery, dark/mobile layouts, admin login/documents/trash/identities/logs/settings validation, mobile document-address opener, member management and unban, mobile comment badge and pulse, layered system back, download secondary panels, loading transition, mobile IME composition buffering during remote edits and snapshot isolation, fresh library default `/main`, and deletion — **219 assertions**):

```bash
# 1. Start a fresh server with an empty DATA_DIR (port 3000; admin tests expect the same token)
ADMIN_TOKEN=e2e-admin-token DATA_DIR=/tmp/writer-e2e-data BIND_ADDR=127.0.0.1:3000 ./target/debug/writer &

# 2. Run in an environment with Playwright + Chromium installed
cd web && bun install && cd ..   # if dependencies are not installed yet
E2E_BASE=http://127.0.0.1:3000 E2E_ADMIN_TOKEN=e2e-admin-token E2E_SHOTS=/tmp/writer-e2e-shots \
  PLAYWRIGHT_MODULE=playwright CHROME_PATH=/path/to/chrome \
  node scripts/e2e.mjs
```

`scripts/remote.sh` syncs the repository to a remote build host for heavy tasks (compile, tests, browser QA); it reads `WRITER_BUILD_HOST` or local `.build-host` (gitignored — never commit build host details).

## Repository layout

```
src/
  main.rs / lib.rs       startup, router assembly, background cleanup, derivative migration, security headers
  config.rs              environment config and constants (uploads/ and .cache/ paths)
  db.rs                  SQLite connection, migrations (0001–0006), secrets
  repo.rs                identity / article / document / attachment / member SQL
  crdt.rs                yrs wrapper (Yjs update v1 encoding/state vectors and awareness validation)
  realtime.rs            Room / subscribers / awareness cache / debounced persistence / event enum
  auth.rs                fingerprint identity, Owner cookie, PIN (Argon2), HMAC access tokens, rate limits
  routes/                identity, articles, attachments/exports, WS/SSE, comments, history, members, admin, static pages
  markdown.rs            Markdown snapshot → safe HTML (SEO / no-JS first paint)
  seo.rs                 head/OG/JSON-LD, robots.txt, sitemap.xml, public page HTML
  native_doc.rs / zip.rs native snapshot and ZIP export helpers
  audit.rs / models.rs / error.rs / state.rs
migrations/0001–0006     initial schema, media derivatives, collaboration features, English site defaults, document generations/snapshot versions, signed-identity/device schema
tests/api.rs             backend integration tests (real TCP + reqwest + tokio-tungstenite + SSE)
web/
  index.html             SPA shell and server-injected markers
  src/lib/               api / fingerprint / format / realtime / i18n / theme / site / backstack
  src/lib/editor/        ProseMirror schema, input rules, Markdown serializer, spoiler, image view, search, CollabEditor
  src/components/        Svelte 5 components (Workspace, LibraryPage, MePage, AdminPage, MembersDialog, HistoryDialog…)
  src/app.css            Tailwind v4 + design tokens, light/dark themes, responsive layout, animations
  tests/                 markdown / i18n tests (bun:test)
docs/                    deployment/API/OpenAPI docs and the README screenshot
scripts/
  remote.sh              sync to a remote build host and run a command
  e2e.mjs                Playwright end-to-end QA (219 assertions)
  backup.sh / restore.sh consistent SQLite backup and restore (includes uploads/ and .cache/)
android/                 Kotlin + Compose native shell + system WebView Android client
CHANGELOG.md / CHANGELOG.zh-CN.md / release-notes/
VERSION                  single source of truth for the version (currently 0.0.2)
```

## Known boundaries

- **Single process**: rooms and debounced persistence workers live in-process; horizontal scaling of multiple instances is not supported (single binary + SQLite is the intended deployment shape).
- **Offline editing merge**: PWA manifest and Service Worker shell caching exist, but offline state only shows “offline”; merging offline edits automatically is not implemented yet.
- **Server-rendered language**: the SPA fully supports Chinese/English switching; Rust-rendered SEO/404/privacy first paint is primarily Chinese and switches to the selected language once the SPA boots.
- **Android client shape**: Kotlin + Compose shell + system WebView; offline pages and IME animations are handled by WebView; per-server cookies are isolated by origin in WebView (same host with different ports shares cookies, while identity/history storage is origin-scoped). The earlier pure-native editor/CRDT experiment was removed.
- **No public directory**: there is no `/explore` index; indexable public articles are discovered through `sitemap.xml` and share links.
- **Syntax highlighting**: code blocks use monospace styling without syntax coloring.
- **PIN gate state**: while sitting on a PIN gate, changing the article back to public or deleting it from the Owner side does not update that screen automatically; refresh for the latest state (connected realtime members receive broadcasts and redirect automatically).
- **Permission boundary**: browser fingerprints are only for nickname assignment and can be forged; real permissions rely on server-issued HttpOnly cookies and random tokens.

## Security notes

- All cookies are `HttpOnly; SameSite=Lax; Path=/`, with `Secure` added on HTTPS.
- PINs are stored as Argon2 hashes; 4-digit PINs are lightweight gates, so wrong attempts are rate-limited per article + client IP (5 attempts / 10 minutes → 10-minute lock); `X-Forwarded-For` is trusted only when `TRUST_PROXY=true`.
- Private access tokens use HMAC-SHA256 bound to the article, identity, PIN version, and expiry; changing PIN or switching to private increments the version and invalidates old tokens.
- Images are validated by magic bytes (PNG/JPEG/GIF/WebP) and dimensions; originals live in `DATA_DIR/uploads/` and derivatives in `DATA_DIR/.cache/`, neither directly web-accessible; public article images are fetchable without cookies, private images require identity/access tokens.
- SEO rendering accepts only same-article attachment image URLs and safe link schemes; all other HTML is escaped; snapshots cap at 250,000 characters.
- Responses include CSP (`script-src 'self'`, `connect-src 'self' ws: wss:`, etc.), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: strict-origin-when-cross-origin`, and `Permissions-Policy`.
- Logs never record cookies, PINs, access tokens, or document bodies.
