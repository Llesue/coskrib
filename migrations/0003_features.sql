ALTER TABLE identities ADD COLUMN nickname TEXT;
ALTER TABLE identities ADD COLUMN avatar_key TEXT;

ALTER TABLE articles ADD COLUMN deleted_at INTEGER;
ALTER TABLE articles ADD COLUMN owner_identity_id TEXT;
ALTER TABLE articles ADD COLUMN pin_upgraded INTEGER NOT NULL DEFAULT 0;

ALTER TABLE article_members ADD COLUMN last_opened_at INTEGER;
ALTER TABLE article_members ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;
ALTER TABLE article_members ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS audit_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts INTEGER NOT NULL,
    article_id TEXT,
    slug TEXT,
    identity_id TEXT,
    actor TEXT,
    ip TEXT,
    event TEXT NOT NULL,
    severity TEXT NOT NULL DEFAULT 'info',
    detail TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_audit_article_ts ON audit_logs(article_id, ts DESC);
CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_logs(ts DESC);

CREATE TABLE IF NOT EXISTS doc_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    state BLOB NOT NULL,
    content_md TEXT NOT NULL DEFAULT '',
    content_text TEXT NOT NULL DEFAULT '',
    label TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL DEFAULT 'auto',
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_snapshots_article ON doc_snapshots(article_id, created_at DESC);

CREATE TABLE IF NOT EXISTS edit_requests (
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    identity_id TEXT NOT NULL,
    message TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected')),
    created_at INTEGER NOT NULL,
    decided_at INTEGER,
    PRIMARY KEY (article_id, identity_id)
);

CREATE TABLE IF NOT EXISTS article_bans (
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    identity_id TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (article_id, identity_id)
);

CREATE TABLE IF NOT EXISTS article_owners (
    id TEXT PRIMARY KEY,
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL,
    label TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER,
    revoked_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_owner_devices_article ON article_owners(article_id);

CREATE TABLE IF NOT EXISTS pair_tokens (
    token_hash TEXT PRIMARY KEY,
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    role TEXT NOT NULL DEFAULT 'owner',
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER
);

CREATE TABLE IF NOT EXISTS owner_recovery (
    article_id TEXT PRIMARY KEY REFERENCES articles(id) ON DELETE CASCADE,
    code_hash TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS share_links (
    id TEXT PRIMARY KEY,
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('read', 'comment')),
    token_hash TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    revoked_at INTEGER
);

CREATE TABLE IF NOT EXISTS comments (
    id TEXT PRIMARY KEY,
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    identity_id TEXT NOT NULL,
    quote TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL,
    resolved INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_comments_article ON comments(article_id, created_at);

CREATE TABLE IF NOT EXISTS visit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    article_id TEXT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    visitor_hash TEXT NOT NULL,
    ts INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_visit_article_ts ON visit_log(article_id, ts);

CREATE TABLE IF NOT EXISTS device_tokens (
    id TEXT PRIMARY KEY,
    identity_id TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER,
    revoked_at INTEGER
);
