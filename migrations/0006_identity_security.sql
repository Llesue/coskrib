CREATE TABLE identities_new (
    id TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL,
    anon_number INTEGER NOT NULL UNIQUE,
    nickname TEXT,
    avatar_key TEXT,
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL
);
INSERT INTO identities_new (id, fingerprint, anon_number, nickname, avatar_key, created_at, last_seen_at)
SELECT id, fingerprint, anon_number, nickname, avatar_key, created_at, last_seen_at FROM identities;
DROP TABLE identities;
ALTER TABLE identities_new RENAME TO identities;

ALTER TABLE article_owners ADD COLUMN identity_id TEXT;
CREATE INDEX IF NOT EXISTS idx_article_owners_identity ON article_owners(article_id, identity_id);
