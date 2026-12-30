use crate::repo;
use rusqlite::{params, Connection};

/// Appends one redacted audit/security event. Never pass secrets, PINs, tokens
/// or document body content in `detail`.
#[allow(clippy::too_many_arguments)]
pub fn log_event(
    conn: &Connection,
    article_id: Option<&str>,
    slug: Option<&str>,
    identity_id: Option<&str>,
    actor: Option<&str>,
    ip: Option<&str>,
    event: &str,
    severity: &str,
    detail: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO audit_logs (ts, article_id, slug, identity_id, actor, ip, event, severity, detail)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            repo::now_secs(),
            article_id,
            slug,
            identity_id,
            actor,
            ip,
            event,
            severity,
            detail
        ],
    )?;
    Ok(())
}
