use crate::audit::log_event;
use crate::auth::{client_ip, is_owner_request, visit_hash, CurrentUser};
use crate::crdt;
use crate::error::{ApiError, ApiResult};
use crate::models::Article;
use crate::realtime::{Room, ServerEvent};
use crate::repo;
use crate::seo::escape_html;
use crate::state::AppState;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

const AUTO_SNAPSHOT_INTERVAL_SECS: i64 = 300;
const MAX_SNAPSHOTS_PER_ARTICLE: i64 = 100;

fn require_owner(article: &Article, headers: &HeaderMap) -> ApiResult<()> {
    if !is_owner_request(article, headers) {
        return Err(ApiError::forbidden(
            "owner_only",
            "only the owner can access history and stats",
        ));
    }
    Ok(())
}

/// Records a hashed public visit, deduplicated per visitor within an hour.
pub async fn record_visit_for_article(state: &AppState, article: &Article, visitor_key: &str) {
    if article.is_private() {
        return;
    }
    let now = repo::now_secs();
    let day = now / 86_400;
    let hash = visit_hash(&state.secret, &article.id, day, visitor_key);
    let article_id = article.id.clone();
    let _ = state
        .db
        .call(move |conn| {
            let recent: Option<i64> = conn
                .query_row(
                    "SELECT MAX(ts) FROM visit_log WHERE article_id = ?1 AND visitor_hash = ?2",
                    params![article_id, hash],
                    |row| row.get(0),
                )
                .ok()
                .flatten();
            if recent.is_some_and(|ts| now - ts < 3600) {
                return Ok(());
            }
            conn.execute(
                "INSERT INTO visit_log (article_id, visitor_hash, ts) VALUES (?1, ?2, ?3)",
                params![article_id, hash, now],
            )?;
            Ok(())
        })
        .await;
}

fn trim_snapshots(conn: &rusqlite::Connection, article_id: &str) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM doc_snapshots
         WHERE article_id = ?1 AND id NOT IN (
             SELECT id FROM doc_snapshots WHERE article_id = ?1
             ORDER BY created_at DESC, id DESC LIMIT ?2
         )",
        params![article_id, MAX_SNAPSHOTS_PER_ARTICLE],
    )?;
    Ok(())
}

struct NewSnapshot {
    article_id: String,
    state: Vec<u8>,
    markdown: String,
    text: String,
    label: String,
    kind: &'static str,
    now: i64,
}

async fn insert_snapshot(state: &AppState, snapshot: NewSnapshot) -> ApiResult<i64> {
    state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT INTO doc_snapshots (article_id, state, content_md, content_text, label, kind, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    snapshot.article_id,
                    snapshot.state,
                    snapshot.markdown,
                    snapshot.text,
                    snapshot.label,
                    snapshot.kind,
                    snapshot.now
                ],
            )?;
            let id = conn.last_insert_rowid();
            trim_snapshots(conn, &snapshot.article_id)?;
            Ok(id)
        })
        .await
}

/// Called from the snapshot handlers: stores an automatic snapshot when the
/// content changed and at least five minutes passed since the last one (or when
/// the article has no snapshot yet). The document state is only used when the
/// room is still at `version`, keeping the state and Markdown consistent.
pub async fn maybe_auto_snapshot(
    state: &AppState,
    room: &Arc<Room>,
    version: u64,
    markdown: &str,
    text: &str,
) {
    let article_id = room.article_id.clone();
    let markdown_for_db = markdown.to_string();
    let text_for_db = text.to_string();
    let latest = state
        .db
        .call({
            let article_id = article_id.clone();
            move |conn| {
                let row: Option<(i64, String, String)> = conn
                    .query_row(
                        "SELECT created_at, content_md, content_text FROM doc_snapshots
                         WHERE article_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
                        [&article_id],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .ok();
                Ok(row)
            }
        })
        .await;
    let latest = match latest {
        Ok(value) => value,
        Err(err) => {
            tracing::warn!(error = %err, "failed to read latest snapshot metadata");
            return;
        }
    };
    let now = repo::now_secs();
    if let Some((created_at, last_md, last_text)) = &latest {
        if last_md == &markdown_for_db && last_text == &text_for_db {
            return;
        }
        if now - *created_at < AUTO_SNAPSHOT_INTERVAL_SECS {
            return;
        }
    }
    let Some(state_bytes) = room.state_bytes_for_version(version).await else {
        return;
    };
    let label = if latest.is_none() {
        "初始快照"
    } else {
        "自动快照"
    };
    if let Err(err) = insert_snapshot(
        state,
        NewSnapshot {
            article_id: article_id.clone(),
            state: state_bytes,
            markdown: markdown_for_db,
            text: text_for_db,
            label: label.to_string(),
            kind: "auto",
            now,
        },
    )
    .await
    {
        tracing::warn!(error = %err, "failed to store automatic snapshot");
        return;
    }
    let _ = state
        .db
        .call(move |conn| {
            log_event(
                conn,
                Some(&article_id),
                None,
                None,
                Some("system"),
                None,
                "snapshot_created",
                "info",
                "automatic snapshot",
            )?;
            Ok(())
        })
        .await;
}

#[derive(Deserialize, Default)]
pub struct SnapshotBody {
    #[serde(default)]
    label: String,
}

async fn snapshot_list(state: &AppState, article_id: String) -> ApiResult<Vec<Value>> {
    state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, label, kind, created_at, content_md, content_text
                 FROM doc_snapshots WHERE article_id = ?1
                 ORDER BY created_at DESC, id DESC",
            )?;
            let rows = stmt
                .query_map([&article_id], |row| {
                    let md: String = row.get(4)?;
                    let text: String = row.get(5)?;
                    let preview_source = if text.trim().is_empty() { &md } else { &text };
                    let preview: String = preview_source
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(140)
                        .collect();
                    Ok(json!({
                        "id": row.get::<_, i64>(0)?,
                        "label": row.get::<_, String>(1)?,
                        "kind": row.get::<_, String>(2)?,
                        "createdAt": row.get::<_, i64>(3)?,
                        "chars": preview_source.chars().count(),
                        "preview": preview,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await
}

/// GET /api/articles/{slug}/history — owner-only snapshot list.
pub async fn list_history(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    require_owner(&article, &headers)?;
    let snapshots = snapshot_list(&state, article.id.clone()).await?;
    Ok(Json(json!({
        "snapshots": snapshots,
        "autoIntervalSecs": AUTO_SNAPSHOT_INTERVAL_SECS,
    })))
}

/// POST /api/articles/{slug}/history — creates a manual snapshot.
pub async fn create_snapshot(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> ApiResult<Response> {
    let body: SnapshotBody = crate::routes::parse_optional_json(&bytes)?;
    let article = state.fetch_article(&slug).await?;
    require_owner(&article, &headers)?;
    let room = state.ensure_room(&article).await?;
    let state_bytes = room
        .current_state_bytes()
        .await
        .map_err(|_| ApiError::internal("failed to encode document state"))?;
    let article_id = article.id.clone();
    let document = state
        .db
        .call(move |conn| repo::load_document(conn, &article_id))
        .await?;
    let label_raw = body.label.trim();
    let label = if label_raw.is_empty() {
        "手动快照".to_string()
    } else {
        label_raw.chars().take(120).collect()
    };
    let now = repo::now_secs();
    let snapshot_id = insert_snapshot(
        &state,
        NewSnapshot {
            article_id: article.id.clone(),
            state: state_bytes,
            markdown: document.content_md,
            text: document.content_text,
            label: label.clone(),
            kind: "manual",
            now,
        },
    )
    .await?;
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let _ = state
        .db
        .call(move |conn| {
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "snapshot_created",
                "info",
                "manual snapshot",
            )?;
            Ok(())
        })
        .await;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": snapshot_id,
            "snapshot": {
                "id": snapshot_id,
                "label": label,
                "kind": "manual",
                "createdAt": now,
            },
            "snapshots": snapshot_list(&state, article.id.clone()).await?,
        })),
    )
        .into_response())
}

fn line_diff(old: &str, new: &str, max_cells: usize) -> (Vec<(String, String)>, usize, usize) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let n = old_lines.len();
    let m = new_lines.len();
    let mut out: Vec<(String, String)> = Vec::new();
    if n * m > max_cells {
        let mut additions = 0;
        for line in &old_lines {
            out.push(("del".to_string(), (*line).to_string()));
        }
        for line in &new_lines {
            out.push(("add".to_string(), (*line).to_string()));
            additions += 1;
        }
        return (out, additions, n);
    }
    // LCS length table.
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old_lines[i] == new_lines[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut i = 0usize;
    let mut j = 0usize;
    let mut additions = 0usize;
    let mut deletions = 0usize;
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            out.push(("equal".to_string(), old_lines[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(("del".to_string(), old_lines[i].to_string()));
            deletions += 1;
            i += 1;
        } else {
            out.push(("add".to_string(), new_lines[j].to_string()));
            additions += 1;
            j += 1;
        }
    }
    while i < n {
        out.push(("del".to_string(), old_lines[i].to_string()));
        deletions += 1;
        i += 1;
    }
    while j < m {
        out.push(("add".to_string(), new_lines[j].to_string()));
        additions += 1;
        j += 1;
    }
    (out, additions, deletions)
}

#[derive(Deserialize)]
pub struct DiffQuery {
    against: Option<String>,
}

struct SnapshotRow {
    id: i64,
    content_md: String,
    label: String,
    created_at: i64,
}

fn load_snapshot_row(
    conn: &rusqlite::Connection,
    article_id: &str,
    id: i64,
) -> rusqlite::Result<Option<SnapshotRow>> {
    match conn.query_row(
        "SELECT id, content_md, label, created_at FROM doc_snapshots
         WHERE id = ?1 AND article_id = ?2",
        params![id, article_id],
        |row| {
            Ok(SnapshotRow {
                id: row.get(0)?,
                content_md: row.get(1)?,
                label: row.get(2)?,
                created_at: row.get(3)?,
            })
        },
    ) {
        Ok(row) => Ok(Some(row)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(err) => Err(err),
    }
}

/// GET /api/articles/{slug}/history/{snapshot_id}/diff?against=current|{id}
pub async fn diff_snapshot(
    State(state): State<AppState>,
    Path((slug, snapshot_id)): Path<(String, i64)>,
    Query(query): Query<DiffQuery>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    require_owner(&article, &headers)?;
    let article_id = article.id.clone();
    let against = query.against.unwrap_or_else(|| "current".to_string());
    let diff = state
        .db
        .call(move |conn| {
            let Some(from) = load_snapshot_row(conn, &article_id, snapshot_id)? else {
                return Err(ApiError::not_found(
                    "snapshot_not_found",
                    "snapshot not found",
                ));
            };
            let (to_label, to_id, to_md, to_created_at) =
                if against.is_empty() || against == "current" {
                    let doc = repo::load_document(conn, &article_id)?;
                    (
                        "当前版本".to_string(),
                        Value::String("current".to_string()),
                        doc.content_md,
                        Value::from(doc.updated_at),
                    )
                } else {
                    let other_id: i64 = against.parse().map_err(|_| {
                        ApiError::bad_request(
                            "invalid_against",
                            "against must be 'current' or a snapshot id",
                        )
                    })?;
                    let Some(to) = load_snapshot_row(conn, &article_id, other_id)? else {
                        return Err(ApiError::not_found(
                            "snapshot_not_found",
                            "comparison snapshot not found",
                        ));
                    };
                    (
                        to.label.clone(),
                        Value::from(to.id),
                        to.content_md.clone(),
                        Value::from(to.created_at),
                    )
                };
            let (lines, additions, deletions) = line_diff(&from.content_md, &to_md, 4_000_000);
            let diff_lines: Vec<Value> = lines
                .iter()
                .map(|(op, text)| json!({ "op": op, "type": op, "text": text }))
                .collect();
            let changes = diff_lines.clone();
            let mut unified = String::new();
            for (op, text) in &lines {
                let prefix = match op.as_str() {
                    "add" => "+ ",
                    "del" => "- ",
                    _ => "  ",
                };
                unified.push_str(prefix);
                unified.push_str(text);
                unified.push('\n');
            }
            Ok(json!({
                "from": {
                    "id": from.id,
                    "label": from.label,
                    "createdAt": from.created_at,
                },
                "to": {
                    "id": to_id,
                    "label": to_label,
                    "createdAt": to_created_at,
                },
                "against": against,
                "lines": diff_lines,
                "changes": changes,
                "additions": additions,
                "deletions": deletions,
                "unified": unified,
                "diff": unified,
            }))
        })
        .await?;
    Ok(Json(diff))
}

/// POST /api/articles/{slug}/history/{snapshot_id}/restore — owner-only
/// rollback. Replaces the stored document and live room state, then tells
/// connected clients to reload.
pub async fn restore_snapshot(
    State(state): State<AppState>,
    Path((slug, snapshot_id)): Path<(String, i64)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    require_owner(&article, &headers)?;
    let article_id = article.id.clone();
    let snapshot = {
        let article_id = article_id.clone();
        state
            .db
            .call(move |conn| {
                let Some(row) = load_snapshot_row(conn, &article_id, snapshot_id)? else {
                    return Err(ApiError::not_found(
                        "snapshot_not_found",
                        "snapshot not found",
                    ));
                };
                let full: (Vec<u8>, String, String, i64, String) = conn.query_row(
                    "SELECT state, content_md, content_text, created_at, label FROM doc_snapshots
                     WHERE id = ?1 AND article_id = ?2",
                    params![snapshot_id, article_id],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )?;
                Ok((row, full))
            })
            .await?
    };
    let (_meta, (snapshot_state, snapshot_md, snapshot_text, _created_at, snapshot_label)) =
        snapshot;
    let room = state.ensure_room(&article).await?;
    let new_doc = crdt::doc_from_state(&snapshot_state)
        .map_err(|_| ApiError::internal("snapshot state is corrupted"))?;
    let persist_guard = room.persistence_guard().await;
    let new_generation = room.generation() + 1;
    let new_version = room.current_version() + 1;

    let now = repo::now_secs();
    let article_id_db = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let md_db = snapshot_md.clone();
    let text_db = snapshot_text.clone();
    let state_db = snapshot_state.clone();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO documents (article_id, state, content_md, content_text, updated_at, generation, snapshot_version, state_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(article_id) DO UPDATE SET
                   state = excluded.state,
                   content_md = excluded.content_md,
                   content_text = excluded.content_text,
                   updated_at = excluded.updated_at,
                   generation = excluded.generation,
                   snapshot_version = excluded.snapshot_version,
                   state_version = excluded.state_version",
                params![
                    article_id_db,
                    state_db,
                    md_db,
                    text_db,
                    now,
                    new_generation as i64,
                    new_version as i64,
                    new_version as i64
                ],
            )?;
            tx.execute(
                "UPDATE articles SET updated_at = ?1 WHERE id = ?2",
                params![now, article_id_db],
            )?;
            log_event(
                &tx,
                Some(&article_id_db),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "snapshot_restored",
                "info",
                &format!("restored snapshot #{snapshot_id}"),
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    let update_b64 = room
        .install_replaced_doc(new_doc, new_generation, new_version)
        .await
        .map_err(|_| ApiError::internal("failed to encode restored snapshot"))?;
    drop(persist_guard);

    room.broadcast(ServerEvent::DocReplaced {
        update: update_b64,
        generation: new_generation,
    });
    room.broadcast(ServerEvent::ContentSnapshot {
        markdown: snapshot_md.clone(),
        updated_at: now,
    });

    Ok(Json(json!({
        "ok": true,
        "snapshotId": snapshot_id,
        "snapshotLabel": snapshot_label,
        "document": {
            "markdown": snapshot_md,
            "text": snapshot_text,
            "updatedAt": now,
        },
    })))
}

/// GET /api/articles/{slug}/stats — owner-only visit statistics.
pub async fn article_stats(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    require_owner(&article, &headers)?;
    let article_id = article.id.clone();
    let now = repo::now_secs();
    let day_start = (now / 86_400) * 86_400;
    let stats = state
        .db
        .call(move |conn| {
            let (views, unique): (i64, i64) = conn.query_row(
                "SELECT COUNT(*), COUNT(DISTINCT visitor_hash) FROM visit_log WHERE article_id = ?1",
                [&article_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let (today_views, today_unique): (i64, i64) = conn.query_row(
                "SELECT COUNT(*), COUNT(DISTINCT visitor_hash) FROM visit_log
                 WHERE article_id = ?1 AND ts >= ?2",
                params![article_id, day_start],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let members: i64 = conn.query_row(
                "SELECT COUNT(*) FROM article_members WHERE article_id = ?1",
                [&article_id],
                |row| row.get(0),
            )?;
            let comments: i64 = conn.query_row(
                "SELECT COUNT(*) FROM comments WHERE article_id = ?1",
                [&article_id],
                |row| row.get(0),
            )?;
            let snapshots: i64 = conn.query_row(
                "SELECT COUNT(*) FROM doc_snapshots WHERE article_id = ?1",
                [&article_id],
                |row| row.get(0),
            )?;
            Ok((
                views,
                unique,
                today_views,
                today_unique,
                members,
                comments,
                snapshots,
            ))
        })
        .await?;
    Ok(Json(json!({
        "views": stats.0,
        "unique": stats.1,
        "todayViews": stats.2,
        "todayUnique": stats.3,
        "members": stats.4,
        "comments": stats.5,
        "snapshots": stats.6,
    })))
}

fn wrap_svg_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lines = Vec::new();
    let mut current = String::new();
    for ch in collapsed.chars() {
        if current.chars().count() >= max_chars {
            lines.push(current.trim().to_string());
            current.clear();
            if lines.len() >= max_lines {
                break;
            }
        }
        current.push(ch);
    }
    if lines.len() < max_lines && !current.trim().is_empty() {
        lines.push(current.trim().to_string());
    }
    if lines.is_empty() {
        lines.push("一张实时的共享纸".to_string());
    }
    lines
}

/// GET /api/articles/{slug}/og.svg — dynamic Open Graph cover for public
/// articles. Private/deleted articles return 404 so nothing leaks.
pub async fn og_svg(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> ApiResult<Response> {
    let article = {
        let slug_for_db = slug.clone();
        state
            .db
            .call(move |conn| {
                repo::find_article_by_slug(conn, &slug_for_db).map_err(ApiError::from)
            })
            .await?
    };
    let Some(article) = article else {
        return Err(ApiError::not_found("not_found", "article not found"));
    };
    if article.is_private() {
        return Err(ApiError::not_found("not_found", "article not found"));
    }
    let article_id = article.id.clone();
    let document = state
        .db
        .call(move |conn| repo::find_document(conn, &article_id).map_err(ApiError::from))
        .await?;
    let snippet = document
        .as_ref()
        .map(|doc| {
            if doc.content_text.trim().is_empty() {
                doc.content_md.clone()
            } else {
                doc.content_text.clone()
            }
        })
        .unwrap_or_default();
    let lines = wrap_svg_lines(&snippet, 34, 2);
    let title = format!("/{slug}");
    let title_size = if title.chars().count() > 28 { 44 } else { 58 };
    let mut body_text = String::new();
    for (index, line) in lines.iter().enumerate() {
        let y = 438 + index * 46;
        body_text.push_str(&format!(
            "<text x=\"96\" y=\"{y}\" font-family=\"Georgia, 'Noto Serif SC', 'Songti SC', serif\" font-size=\"28\" fill=\"#5f5548\">{}</text>",
            escape_html(line)
        ));
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630" role="img" aria-label="{alt}">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#f6f1e4"/>
      <stop offset="100%" stop-color="#eadfc9"/>
    </linearGradient>
  </defs>
  <rect width="1200" height="630" fill="url(#bg)"/>
  <circle cx="1090" cy="90" r="150" fill="#c25430" opacity="0.12"/>
  <circle cx="1120" cy="560" r="90" fill="#2f6f8f" opacity="0.10"/>
  <rect x="64" y="56" width="1072" height="518" rx="28" fill="#fffdf8" stroke="#d9cfb9" stroke-width="2"/>
  <text x="96" y="122" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="20" letter-spacing="4" fill="#a4583a">COSKRIB · SHARED DOCUMENT</text>
  <text x="96" y="246" font-family="Georgia, 'Noto Serif SC', serif" font-size="{title_size}" font-weight="700" fill="#1f1c18">{title}</text>
  <line x1="96" y1="292" x2="270" y2="292" stroke="#c25430" stroke-width="4" stroke-linecap="round"/>
  {body}
  <text x="96" y="538" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="18" fill="#94836b">实时协作 · 所见即所得 · 匿名署名</text>
  <text x="1104" y="538" text-anchor="end" font-family="Georgia, serif" font-size="26" font-weight="700" fill="#c25430">c.</text>
</svg>"##,
        alt = escape_html(&title),
        title = escape_html(&title),
        title_size = title_size,
        body = body_text,
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")
        .header(header::CACHE_CONTROL, "public, max-age=600")
        .header("x-content-type-options", "nosniff")
        .body(Body::from(svg))
        .map_err(|_| ApiError::internal("failed to build og image"))
}
