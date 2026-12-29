CREATE TABLE IF NOT EXISTS identities (
    id TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL UNIQUE,
    anon_number INTEGER NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS articles (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    owner_hash TEXT,
    visibility TEXT NOT NULL DEFAULT 'public' CHECK (visibility IN ('public', 'private')),
    pin_hash TEXT,
    pin_version INTEGER NOT NULL DEFAULT 0,
    locked INTEGER NOT NULL DEFAULT 0,
    indexable INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS article_members (
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    identity_id TEXT NOT NULL,
    joined_at INTEGER NOT NULL,
    PRIMARY KEY (article_id, identity_id)
);

CREATE TABLE IF NOT EXISTS documents (
    article_id TEXT PRIMARY KEY REFERENCES articles(id) ON DELETE CASCADE,
    state BLOB NOT NULL,
    content_md TEXT NOT NULL DEFAULT '',
    content_text TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS attachments (
    id TEXT PRIMARY KEY,
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    uploader_id TEXT NOT NULL,
    filename TEXT NOT NULL,
    mime TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    storage_key TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_attachments_article ON attachments(article_id);
CREATE INDEX IF NOT EXISTS idx_attachments_uploader ON attachments(article_id, uploader_id);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- /main exists out of the box and can be claimed by the first visitor who wants
-- to own it. Every other article gets an owner when it is created.
INSERT OR IGNORE INTO articles (id, slug, owner_hash, visibility, pin_hash, pin_version, locked, indexable, created_at, updated_at)
VALUES (
    'main',
    'main',
    NULL,
    'public',
    NULL,
    0,
    0,
    1,
    CAST(strftime('%s', 'now') AS INTEGER),
    CAST(strftime('%s', 'now') AS INTEGER)
);

-- Empty Yjs document update v1 is the two-byte payload 0x00 0x00.
INSERT OR IGNORE INTO documents (article_id, state, content_md, content_text, updated_at)
VALUES (
    'main',
    X'0000',
    '',
    '',
    CAST(strftime('%s', 'now') AS INTEGER)
);
