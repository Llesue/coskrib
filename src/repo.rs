use crate::error::ApiResult;
use crate::models::*;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

pub fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

fn map_identity(row: &Row<'_>) -> rusqlite::Result<Identity> {
    Ok(Identity {
        id: row.get(0)?,
        anon_number: row.get(1)?,
        nickname: row.get(2)?,
        avatar_key: row.get(3)?,
    })
}

const IDENTITY_COLUMNS: &str = "id, anon_number, nickname, avatar_key";

pub fn load_identity(conn: &Connection, id: &str) -> rusqlite::Result<Option<Identity>> {
    conn.query_row(
        &format!("SELECT {IDENTITY_COLUMNS} FROM identities WHERE id = ?1"),
        [id],
        map_identity,
    )
    .optional()
}

pub fn load_identity_by_fingerprint(
    conn: &Connection,
    fingerprint: &str,
) -> rusqlite::Result<Option<Identity>> {
    conn.query_row(
        &format!("SELECT {IDENTITY_COLUMNS} FROM identities WHERE fingerprint = ?1"),
        [fingerprint],
        map_identity,
    )
    .optional()
}

fn map_article(row: &Row<'_>) -> rusqlite::Result<Article> {
    Ok(Article {
        id: row.get(0)?,
        slug: row.get(1)?,
        owner_hash: row.get(2)?,
        visibility: row.get(3)?,
        pin_hash: row.get(4)?,
        pin_version: row.get(5)?,
        locked: row.get::<_, i64>(6)? != 0,
        indexable: row.get::<_, i64>(7)? != 0,
        deleted_at: row.get(10)?,
        owner_identity_id: row.get(11)?,
        pin_upgraded: row.get::<_, i64>(12)? != 0,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        owner_tokens: Vec::new(),
        share_tokens: Vec::new(),
    })
}

const ARTICLE_COLUMNS: &str = "id, slug, owner_hash, visibility, pin_hash, pin_version, locked, indexable, created_at, updated_at, deleted_at, owner_identity_id, pin_upgraded";

fn load_article_tokens(conn: &Connection, article: &mut Article) -> rusqlite::Result<()> {
    let mut owner_stmt = conn.prepare(
        "SELECT token_hash FROM article_owners WHERE article_id = ?1 AND revoked_at IS NULL",
    )?;
    let owner_tokens = owner_stmt
        .query_map([&article.id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut share_stmt = conn.prepare(
        "SELECT token_hash, role FROM share_links WHERE article_id = ?1 AND revoked_at IS NULL",
    )?;
    let share_tokens = share_stmt
        .query_map([&article.id], |row| {
            Ok(ShareToken {
                hash: row.get(0)?,
                role: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    article.owner_tokens = owner_tokens;
    article.share_tokens = share_tokens;
    Ok(())
}

fn query_article(conn: &Connection, sql: &str, param: &str) -> rusqlite::Result<Option<Article>> {
    let mut article: Option<Article> = conn.query_row(sql, [param], map_article).optional()?;
    if let Some(article) = article.as_mut() {
        load_article_tokens(conn, article)?;
    }
    Ok(article)
}

pub fn find_article_by_slug(conn: &Connection, slug: &str) -> rusqlite::Result<Option<Article>> {
    query_article(
        conn,
        &format!("SELECT {ARTICLE_COLUMNS} FROM articles WHERE slug = ?1 AND deleted_at IS NULL"),
        slug,
    )
}

pub fn find_article_by_id(conn: &Connection, id: &str) -> rusqlite::Result<Option<Article>> {
    query_article(
        conn,
        &format!("SELECT {ARTICLE_COLUMNS} FROM articles WHERE id = ?1 AND deleted_at IS NULL"),
        id,
    )
}

pub fn find_article_by_slug_including_deleted(
    conn: &Connection,
    slug: &str,
) -> rusqlite::Result<Option<Article>> {
    query_article(
        conn,
        &format!("SELECT {ARTICLE_COLUMNS} FROM articles WHERE slug = ?1"),
        slug,
    )
}

pub fn find_article_by_id_including_deleted(
    conn: &Connection,
    id: &str,
) -> rusqlite::Result<Option<Article>> {
    query_article(
        conn,
        &format!("SELECT {ARTICLE_COLUMNS} FROM articles WHERE id = ?1"),
        id,
    )
}

pub fn list_indexable_articles(conn: &Connection) -> rusqlite::Result<Vec<(String, i64, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT slug, updated_at, created_at FROM articles
         WHERE visibility = 'public' AND indexable = 1 AND deleted_at IS NULL
         ORDER BY updated_at DESC, created_at DESC",
    )?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    rows.collect()
}

pub fn is_member(conn: &Connection, article_id: &str, identity_id: &str) -> rusqlite::Result<bool> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM article_members WHERE article_id = ?1 AND identity_id = ?2",
            params![article_id, identity_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub fn add_member(
    conn: &Connection,
    article_id: &str,
    identity_id: &str,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO article_members (article_id, identity_id, joined_at, last_opened_at)
         VALUES (?1, ?2, ?3, ?3)",
        params![article_id, identity_id, now],
    )?;
    Ok(())
}

pub fn touch_member_opened(
    conn: &Connection,
    article_id: &str,
    identity_id: &str,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO article_members (article_id, identity_id, joined_at, last_opened_at)
         VALUES (?1, ?2, ?3, ?3)
         ON CONFLICT(article_id, identity_id) DO UPDATE SET last_opened_at = excluded.last_opened_at",
        params![article_id, identity_id, now],
    )?;
    Ok(())
}

pub fn is_banned(conn: &Connection, article_id: &str, identity_id: &str) -> rusqlite::Result<bool> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM article_bans WHERE article_id = ?1 AND identity_id = ?2",
            params![article_id, identity_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

// ---------------------------------------------------------------------------
// Documents (Yjs state + Markdown/plain-text snapshot)
// ---------------------------------------------------------------------------

const EMPTY_YJS_STATE: &[u8] = &[0, 0];

pub fn create_document(conn: &Connection, article_id: &str, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO documents (article_id, state, content_md, content_text, updated_at)
         VALUES (?1, ?2, '', '', ?3)",
        params![article_id, EMPTY_YJS_STATE, now],
    )?;
    Ok(())
}

fn map_document(row: &Row<'_>) -> rusqlite::Result<DocumentRow> {
    Ok(DocumentRow {
        state: row.get(0)?,
        content_md: row.get(1)?,
        content_text: row.get(2)?,
        updated_at: row.get(3)?,
        generation: row.get(4)?,
        snapshot_version: row.get(5)?,
        state_version: row.get(6)?,
    })
}

pub fn find_document(conn: &Connection, article_id: &str) -> rusqlite::Result<Option<DocumentRow>> {
    conn.query_row(
        "SELECT state, content_md, content_text, updated_at, generation, snapshot_version, state_version
         FROM documents WHERE article_id = ?1",
        [article_id],
        map_document,
    )
    .optional()
}

pub fn load_document(conn: &Connection, article_id: &str) -> ApiResult<DocumentRow> {
    if let Some(document) = find_document(conn, article_id)? {
        return Ok(document);
    }
    let now = now_secs();
    create_document(conn, article_id, now)?;
    Ok(DocumentRow {
        state: EMPTY_YJS_STATE.to_vec(),
        content_md: String::new(),
        content_text: String::new(),
        updated_at: now,
        generation: 0,
        snapshot_version: 0,
        state_version: 0,
    })
}

pub fn save_document_state(
    conn: &Connection,
    article_id: &str,
    state: &[u8],
    state_version: i64,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO documents (article_id, state, content_md, content_text, updated_at, state_version)
         VALUES (?1, ?2, '', '', ?3, ?4)
         ON CONFLICT(article_id) DO UPDATE SET
           state = excluded.state,
           updated_at = excluded.updated_at,
           state_version = MAX(documents.state_version, excluded.state_version)",
        params![article_id, state, now, state_version],
    )?;
    Ok(())
}

/// Stores a Markdown/plain-text snapshot only when it is not older than the
/// last stored snapshot version. Returns true when the snapshot was accepted.
pub fn save_document_snapshot(
    conn: &Connection,
    article_id: &str,
    markdown: &str,
    text: &str,
    version: i64,
    now: i64,
) -> rusqlite::Result<bool> {
    let tx = conn.unchecked_transaction()?;
    let changed = tx.execute(
        "UPDATE documents
         SET content_md = ?1, content_text = ?2, updated_at = ?3, snapshot_version = ?4
         WHERE article_id = ?5 AND snapshot_version <= ?4",
        params![markdown, text, now, version, article_id],
    )?;
    if changed == 0 {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM documents WHERE article_id = ?1",
                [article_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        return Ok(false);
    }
    tx.execute(
        "UPDATE articles SET updated_at = ?1 WHERE id = ?2",
        params![now, article_id],
    )?;
    tx.commit()?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

pub fn attachment_url(slug: &str, id: &str) -> String {
    format!("/api/articles/{slug}/attachments/{id}")
}

#[derive(Clone, Debug)]
pub struct StoredAttachment {
    pub dto: AttachmentDto,
    pub article_id: String,
    pub uploader_id: String,
    pub storage_key: String,
    pub thumb_key: Option<String>,
    pub preview_key: Option<String>,
    pub created_at: i64,
}

pub fn find_attachment(
    conn: &Connection,
    article_id: &str,
    attachment_id: &str,
    slug: &str,
) -> rusqlite::Result<Option<StoredAttachment>> {
    conn.query_row(
        "SELECT id, filename, mime, width, height, size_bytes, article_id, uploader_id, storage_key, created_at, thumb_key, preview_key
         FROM attachments WHERE id = ?1 AND article_id = ?2",
        params![attachment_id, article_id],
        |row| {
            let id: String = row.get(0)?;
            Ok(StoredAttachment {
                dto: AttachmentDto {
                    url: attachment_url(slug, &id),
                    id,
                    filename: row.get(1)?,
                    mime: row.get(2)?,
                    width: row.get::<_, i64>(3)? as u32,
                    height: row.get::<_, i64>(4)? as u32,
                    size_bytes: row.get::<_, i64>(5)? as u32,
                },
                article_id: row.get(6)?,
                uploader_id: row.get(7)?,
                storage_key: row.get(8)?,
                created_at: row.get(9)?,
                thumb_key: row.get(10)?,
                preview_key: row.get(11)?,
            })
        },
    )
    .optional()
}

/// Old attachments together with the document snapshot so the cleanup task can
/// drop uploads that are no longer referenced by the document.
pub fn list_old_attachments(
    conn: &Connection,
    cutoff: i64,
) -> rusqlite::Result<Vec<(String, String, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.article_id, a.storage_key, COALESCE(d.content_md, '')
         FROM attachments a
         LEFT JOIN documents d ON d.article_id = a.article_id
         WHERE a.created_at < ?1
           AND (d.article_id IS NULL OR d.state_version <= d.snapshot_version)",
    )?;
    let rows = stmt.query_map([cutoff], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn orphan_attachment_cleanup_skips_stale_documents() {
        let conn = Connection::open_in_memory().expect("memory db");
        conn.execute_batch(
            "CREATE TABLE documents (article_id TEXT PRIMARY KEY, content_md TEXT NOT NULL DEFAULT '',
                state_version INTEGER NOT NULL DEFAULT 0, snapshot_version INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE attachments (id TEXT PRIMARY KEY, article_id TEXT NOT NULL,
                storage_key TEXT NOT NULL, created_at INTEGER NOT NULL);",
        )
        .expect("schema");
        conn.execute(
            "INSERT INTO documents (article_id, content_md, state_version, snapshot_version)
             VALUES ('a', '', 2, 1)",
            [],
        )
        .expect("doc");
        conn.execute(
            "INSERT INTO attachments (id, article_id, storage_key, created_at)
             VALUES ('att1', 'a', 'a/att1.png', 1)",
            [],
        )
        .expect("att");
        assert!(list_old_attachments(&conn, 1000).expect("scan").is_empty());
        conn.execute(
            "UPDATE documents SET snapshot_version = 2 WHERE article_id = 'a'",
            [],
        )
        .expect("fresh snapshot");
        assert_eq!(list_old_attachments(&conn, 1000).expect("scan").len(), 1);
    }
}
