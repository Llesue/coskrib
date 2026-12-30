use crate::audit::log_event;
use crate::auth::{client_ip, cookie_value, is_owner_request, CurrentUser};
use crate::error::{ApiError, ApiResult};
use crate::models::anon_name;
use crate::state::AppState;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hmac::{Hmac, Mac};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sha2::Sha256;
use std::net::SocketAddr;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

pub const ADMIN_COOKIE: &str = "wr_admin";
const ADMIN_SESSION_TTL: i64 = 8 * 60 * 60;

const SITE_DEFAULTS: &[(&str, &str)] = &[
    ("site.name", "Coskrib"),
    ("site.tagline", "A real-time shared sheet"),
    ("site.accent", "#c25430"),
    ("site.footer", "A real-time shared sheet"),
    ("site.language", "zh"),
    ("site.privacy_contact", ""),
    ("site.logo_url", ""),
];

fn admin_token() -> Option<String> {
    std::env::var("ADMIN_TOKEN")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn sign(secret: &[u8; 32], payload: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(payload.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

fn session_cookie(secret: &[u8; 32], token: &str, secure: bool) -> String {
    let expires = crate::repo::now_secs() + ADMIN_SESSION_TTL;
    let payload = format!("admin:{expires}:{token}");
    let value = format!("{expires}.{}", sign(secret, &payload));
    let mut cookie = format!(
        "{ADMIN_COOKIE}={value}; Path=/; Max-Age={ADMIN_SESSION_TTL}; HttpOnly; SameSite=Strict"
    );
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

fn clear_admin_cookie(secure: bool) -> String {
    let mut cookie = format!("{ADMIN_COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict");
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

fn verify_admin(secret: &[u8; 32], token: &str, headers: &HeaderMap) -> bool {
    let Some(value) = cookie_value(headers, ADMIN_COOKIE) else {
        return false;
    };
    let Some((expires_raw, signature)) = value.split_once('.') else {
        return false;
    };
    let Ok(expires) = expires_raw.parse::<i64>() else {
        return false;
    };
    if expires <= crate::repo::now_secs() {
        return false;
    }
    let expected = sign(secret, &format!("admin:{expires}:{token}"));
    expected.as_bytes().ct_eq(signature.as_bytes()).into()
}

fn ensure_admin(state: &AppState, headers: &HeaderMap) -> ApiResult<()> {
    let Some(token) = admin_token() else {
        return Err(ApiError::not_found(
            "admin_disabled",
            "admin console is disabled (ADMIN_TOKEN is not configured)",
        ));
    };
    if !verify_admin(&state.secret, &token, headers) {
        return Err(ApiError::unauthorized(
            "admin_auth_required",
            "admin login required",
        ));
    }
    Ok(())
}

fn storage_bytes(state: &AppState) -> u64 {
    fn dir_size(path: &std::path::Path) -> u64 {
        let Ok(entries) = std::fs::read_dir(path) else {
            return 0;
        };
        entries
            .flatten()
            .map(|entry| {
                let path = entry.path();
                if path.is_dir() {
                    dir_size(&path)
                } else {
                    entry.metadata().map(|meta| meta.len()).unwrap_or(0)
                }
            })
            .sum()
    }
    dir_size(&state.config.uploads_dir()) + dir_size(&state.config.cache_dir())
}

#[derive(Deserialize)]
pub struct AdminLoginBody {
    token: String,
}

pub async fn admin_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<AdminLoginBody>,
) -> ApiResult<Response> {
    let Some(expected) = admin_token() else {
        return Err(ApiError::not_found(
            "admin_disabled",
            "admin console is disabled (ADMIN_TOKEN is not configured)",
        ));
    };
    let ip = client_ip(&headers, Some(ConnectInfo(addr)), state.config.trust_proxy);
    if let Err(retry_after) = state.pin_limiter.check("admin-login", &ip) {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_attempts",
            "too many login attempts, try again later",
        )
        .with_extra("retryAfterSecs", json!(retry_after)));
    }
    let provided = body.token.trim().as_bytes();
    if expected.as_bytes().ct_eq(provided).into() {
        state.pin_limiter.record_success("admin-login", &ip);
        if let Err(err) = state
            .db
            .call({
                let ip = ip.clone();
                move |conn| {
                    log_event(
                        conn,
                        None,
                        None,
                        None,
                        Some("admin"),
                        Some(&ip),
                        "admin_login",
                        "info",
                        "admin console login",
                    )?;
                    Ok(())
                }
            })
            .await
        {
            tracing::warn!(error = %err, "failed to write admin login audit log");
        }
        let mut response = Json(json!({ "ok": true })).into_response();
        append_cookie(
            &mut response,
            session_cookie(&state.secret, &expected, state.config.secure_cookies),
        );
        return Ok(response);
    }
    state.pin_limiter.record_failure("admin-login", &ip);
    let _ = state
        .db
        .call({
            let ip = ip.clone();
            move |conn| {
                log_event(
                    conn,
                    None,
                    None,
                    None,
                    Some("admin"),
                    Some(&ip),
                    "admin_login_failed",
                    "warning",
                    "invalid admin token",
                )?;
                Ok(())
            }
        })
        .await;
    Err(ApiError::unauthorized(
        "invalid_admin_token",
        "invalid admin token",
    ))
}

pub async fn admin_logout(State(state): State<AppState>) -> Response {
    let mut response = Json(json!({ "ok": true })).into_response();
    append_cookie(
        &mut response,
        clear_admin_cookie(state.config.secure_cookies),
    );
    response
}

pub async fn admin_overview(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    ensure_admin(&state, &headers)?;
    let stats = state
        .db
        .call(|conn| {
            let articles: i64 = conn.query_row(
                "SELECT COUNT(*) FROM articles WHERE deleted_at IS NULL",
                [],
                |row| row.get(0),
            )?;
            let trashed: i64 = conn.query_row(
                "SELECT COUNT(*) FROM articles WHERE deleted_at IS NOT NULL",
                [],
                |row| row.get(0),
            )?;
            let identities: i64 =
                conn.query_row("SELECT COUNT(*) FROM identities", [], |row| row.get(0))?;
            let attachments: i64 =
                conn.query_row("SELECT COUNT(*) FROM attachments", [], |row| row.get(0))?;
            let comments: i64 =
                conn.query_row("SELECT COUNT(*) FROM comments", [], |row| row.get(0))?;
            let members: i64 =
                conn.query_row("SELECT COUNT(*) FROM article_members", [], |row| row.get(0))?;
            let shares: i64 = conn.query_row(
                "SELECT COUNT(*) FROM share_links WHERE revoked_at IS NULL",
                [],
                |row| row.get(0),
            )?;
            let snapshots: i64 =
                conn.query_row("SELECT COUNT(*) FROM doc_snapshots", [], |row| row.get(0))?;
            Ok((
                articles,
                trashed,
                identities,
                attachments,
                comments,
                members,
                shares,
                snapshots,
            ))
        })
        .await?;
    Ok(Json(json!({
        "articles": stats.0,
        "trashed": stats.1,
        "identities": stats.2,
        "attachments": stats.3,
        "comments": stats.4,
        "members": stats.5,
        "shares": stats.6,
        "snapshots": stats.7,
        "storageBytes": storage_bytes(&state),
        "adminTokenConfigured": admin_token().is_some(),
    })))
}

fn like_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    for ch in raw.chars() {
        match ch {
            '%' | '_' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    format!("%{out}%")
}

fn valid_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

#[derive(Deserialize)]
pub struct LogsQuery {
    limit: Option<i64>,
    offset: Option<i64>,
    event: Option<String>,
    severity: Option<String>,
    query: Option<String>,
}

pub async fn admin_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<LogsQuery>,
) -> ApiResult<Json<Value>> {
    ensure_admin(&state, &headers)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 300);
    let offset = query.offset.unwrap_or(0).max(0);
    let event = query.event.unwrap_or_default().trim().to_string();
    let severity = query.severity.unwrap_or_default().trim().to_string();
    let search = query.query.unwrap_or_default().trim().to_string();
    let pattern = like_escape(&search);
    let payload = state
        .db
        .call(move |conn| {
            const WHERE_SQL: &str = "WHERE (?1 = '' OR event = ?1)
                 AND (?2 = '' OR severity = ?2)
                 AND (?3 = '' OR event LIKE ?4 ESCAPE '\\'
                      OR COALESCE(slug, '') LIKE ?4 ESCAPE '\\'
                      OR COALESCE(actor, '') LIKE ?4 ESCAPE '\\'
                      OR COALESCE(ip, '') LIKE ?4 ESCAPE '\\'
                      OR detail LIKE ?4 ESCAPE '\\'
                      OR COALESCE(identity_id, '') LIKE ?4 ESCAPE '\\')";
            let sql = format!(
                "SELECT id, ts, article_id, slug, identity_id, actor, ip, event, severity, detail
                 FROM audit_logs {WHERE_SQL}
                 ORDER BY ts DESC, id DESC LIMIT ?5 OFFSET ?6"
            );
            let mut stmt = conn.prepare(&sql)?;
            let items = stmt
                .query_map(
                    params![event, severity, search, pattern, limit, offset],
                    |row| {
                        Ok(json!({
                            "id": row.get::<_, i64>(0)?,
                            "ts": row.get::<_, i64>(1)?,
                            "articleId": row.get::<_, Option<String>>(2)?,
                            "slug": row.get::<_, Option<String>>(3)?,
                            "identityId": row.get::<_, Option<String>>(4)?,
                            "actor": row.get::<_, Option<String>>(5)?,
                            "ip": row.get::<_, Option<String>>(6)?,
                            "event": row.get::<_, String>(7)?,
                            "severity": row.get::<_, String>(8)?,
                            "detail": row.get::<_, String>(9)?,
                        }))
                    },
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let count_sql = format!("SELECT COUNT(*) FROM audit_logs {WHERE_SQL}");
            let total: i64 = conn.query_row(
                &count_sql,
                params![event, severity, search, pattern],
                |row| row.get(0),
            )?;
            let mut ev_stmt =
                conn.prepare("SELECT DISTINCT event FROM audit_logs ORDER BY event ASC")?;
            let events = ev_stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((items, total, events))
        })
        .await?;
    Ok(Json(json!({
        "logs": payload.0,
        "total": payload.1,
        "limit": limit,
        "offset": offset,
        "events": payload.2,
    })))
}

#[derive(Deserialize)]
pub struct AdminArticlesQuery {
    query: Option<String>,
    status: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

/// GET /api/admin/articles — searchable article table for administrators.
pub async fn admin_articles(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminArticlesQuery>,
) -> ApiResult<Json<Value>> {
    ensure_admin(&state, &headers)?;
    let status = query.status.unwrap_or_else(|| "active".to_string());
    if !matches!(status.as_str(), "active" | "trashed" | "all") {
        return Err(ApiError::bad_request(
            "invalid_status",
            "status must be active, trashed or all",
        ));
    }
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let search = query.query.unwrap_or_default().trim().to_string();
    let pattern = like_escape(&search);
    let payload = state
        .db
        .call(move |conn| {
            let where_sql = "WHERE (?1 = 'all'
                    OR (?1 = 'active' AND a.deleted_at IS NULL)
                    OR (?1 = 'trashed' AND a.deleted_at IS NOT NULL))
                 AND (?2 = '' OR a.slug LIKE ?3 ESCAPE '\\')";
            let sql = format!(
                "SELECT a.slug, a.visibility, a.locked, a.indexable, a.created_at, a.updated_at,
                        a.deleted_at, a.owner_identity_id, i.anon_number, i.nickname,
                        (SELECT COUNT(*) FROM comments c WHERE c.article_id = a.id),
                        (SELECT COUNT(*) FROM article_members m WHERE m.article_id = a.id),
                        (SELECT COUNT(*) FROM attachments at WHERE at.article_id = a.id)
                 FROM articles a LEFT JOIN identities i ON i.id = a.owner_identity_id
                 {where_sql}
                 ORDER BY COALESCE(a.deleted_at, a.updated_at) DESC, a.updated_at DESC
                 LIMIT ?4 OFFSET ?5"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map(params![status, search, pattern, limit, offset], |row| {
                    let owner_id: Option<String> = row.get(7)?;
                    let anon_number: Option<i64> = row.get(8)?;
                    let nickname: Option<String> = row.get(9)?;
                    Ok(json!({
                        "slug": row.get::<_, String>(0)?,
                        "visibility": row.get::<_, String>(1)?,
                        "locked": row.get::<_, i64>(2)? != 0,
                        "indexable": row.get::<_, i64>(3)? != 0,
                        "createdAt": row.get::<_, i64>(4)?,
                        "updatedAt": row.get::<_, i64>(5)?,
                        "deletedAt": row.get::<_, Option<i64>>(6)?,
                        "ownerIdentityId": owner_id,
                        "ownerAnonName": anon_number.map(anon_name),
                        "ownerNickname": nickname,
                        "comments": row.get::<_, i64>(10)?,
                        "members": row.get::<_, i64>(11)?,
                        "attachments": row.get::<_, i64>(12)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let count_sql = format!("SELECT COUNT(*) FROM articles a {where_sql}");
            let total: i64 =
                conn.query_row(&count_sql, params![status, search, pattern], |row| {
                    row.get(0)
                })?;
            Ok((rows, total))
        })
        .await?;
    Ok(Json(json!({
        "articles": payload.0,
        "total": payload.1,
        "limit": limit,
        "offset": offset,
    })))
}

#[derive(Deserialize)]
pub struct AdminDeleteArticleBody {
    confirm: String,
}

/// DELETE /api/admin/articles/{slug} — administrator soft delete to trash.
pub async fn admin_delete_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    Json(body): Json<AdminDeleteArticleBody>,
) -> ApiResult<StatusCode> {
    ensure_admin(&state, &headers)?;
    let article = state.fetch_article(&slug).await?;
    if body.confirm.trim() != article.slug {
        return Err(ApiError::bad_request(
            "confirm_mismatch",
            "type the article URL to confirm deletion",
        ));
    }
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let now = crate::repo::now_secs();
    let id_for_db = article_id.clone();
    state
        .db
        .call(move |conn| {
            let changed = conn.execute(
                "UPDATE articles SET deleted_at = ?1, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NULL",
                params![now, id_for_db],
            )?;
            if changed == 0 {
                return Err(ApiError::not_found("not_found", "article not found"));
            }
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                None,
                Some("admin"),
                None,
                "article_deleted",
                "info",
                "article moved to trash by admin",
            )?;
            Ok(())
        })
        .await?;
    state
        .rooms
        .close_article(&article.id, crate::realtime::ServerEvent::ArticleDeleted);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct AdminIdentitiesQuery {
    query: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

/// GET /api/admin/identities — searchable identity directory with usage counts.
pub async fn admin_identities(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminIdentitiesQuery>,
) -> ApiResult<Json<Value>> {
    ensure_admin(&state, &headers)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let search = query.query.unwrap_or_default().trim().to_string();
    let pattern = like_escape(&search);
    let payload = state
        .db
        .call(move |conn| {
            let where_sql = "WHERE (?1 = ''
                    OR COALESCE(i.nickname, '') LIKE ?2 ESCAPE '\\'
                    OR CAST(i.anon_number AS TEXT) LIKE ?2 ESCAPE '\\'
                    OR ('Anon' || CAST(i.anon_number AS TEXT)) LIKE ?2 ESCAPE '\\'
                    OR i.id LIKE ?2 ESCAPE '\\')";
            let sql = format!(
                "SELECT i.id, i.anon_number, i.nickname, i.avatar_key, i.created_at, i.last_seen_at,
                        (SELECT COUNT(*) FROM articles a WHERE a.owner_identity_id = i.id AND a.deleted_at IS NULL),
                        (SELECT COUNT(*) FROM article_members m JOIN articles a ON a.id = m.article_id
                         WHERE m.identity_id = i.id AND a.deleted_at IS NULL),
                        (SELECT COUNT(*) FROM comments c WHERE c.identity_id = i.id)
                 FROM identities i {where_sql}
                 ORDER BY i.last_seen_at DESC LIMIT ?3 OFFSET ?4"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map(params![search, pattern, limit, offset], |row| {
                    let id: String = row.get(0)?;
                    let anon_number: i64 = row.get(1)?;
                    let avatar_key: Option<String> = row.get(3)?;
                    Ok(json!({
                        "identityId": id,
                        "anonName": anon_name(anon_number),
                        "anonNumber": anon_number,
                        "nickname": row.get::<_, Option<String>>(2)?,
                        "avatarUrl": avatar_key.as_ref().map(|_| format!("/api/avatars/{id}")),
                        "createdAt": row.get::<_, i64>(4)?,
                        "lastSeenAt": row.get::<_, i64>(5)?,
                        "ownedArticles": row.get::<_, i64>(6)?,
                        "joinedArticles": row.get::<_, i64>(7)?,
                        "comments": row.get::<_, i64>(8)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let count_sql = format!("SELECT COUNT(*) FROM identities i {where_sql}");
            let total: i64 =
                conn.query_row(&count_sql, params![search, pattern], |row| row.get(0))?;
            Ok((rows, total))
        })
        .await?;
    Ok(Json(json!({
        "identities": payload.0,
        "total": payload.1,
        "limit": limit,
        "offset": offset,
    })))
}

pub async fn admin_get_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    ensure_admin(&state, &headers)?;
    let values = load_site_settings(&state).await?;
    Ok(Json(json!({ "settings": values })))
}

pub async fn admin_patch_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> ApiResult<Json<Value>> {
    ensure_admin(&state, &headers)?;
    let allowed = [
        "site.name",
        "site.tagline",
        "site.accent",
        "site.footer",
        "site.language",
        "site.privacy_contact",
        "site.logo_url",
    ];
    let mut updates = Vec::new();
    for (key, value) in body {
        if !allowed.contains(&key.as_str()) {
            continue;
        }
        let text = value.as_str().unwrap_or_default().trim().to_string();
        if text.chars().count() > 500 {
            return Err(ApiError::bad_request(
                "setting_too_long",
                "setting value is too long",
            ));
        }
        let valid = match key.as_str() {
            "site.name" => !text.is_empty() && text.chars().count() <= 64,
            "site.tagline" => text.chars().count() <= 120,
            "site.footer" => text.chars().count() <= 200,
            "site.privacy_contact" => text.chars().count() <= 500,
            "site.accent" => valid_hex_color(&text),
            "site.language" => text == "zh" || text == "en",
            "site.logo_url" => {
                text.is_empty()
                    || text.starts_with('/')
                    || text.starts_with("http://")
                    || text.starts_with("https://")
            }
            _ => false,
        };
        if !valid {
            return Err(ApiError::bad_request(
                "invalid_setting",
                format!("invalid value for {key}"),
            ));
        }
        updates.push((key, text));
    }
    if updates.is_empty() {
        return Err(ApiError::bad_request("empty_patch", "nothing to update"));
    }
    let summary = updates
        .iter()
        .map(|(key, _)| key.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    state
        .db
        .call(move |conn| {
            for (key, value) in &updates {
                conn.execute(
                    "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, value],
                )?;
            }
            log_event(
                conn,
                None,
                None,
                None,
                Some("admin"),
                None,
                "site_settings_changed",
                "info",
                &format!("updated: {summary}"),
            )?;
            Ok(())
        })
        .await?;
    let values = load_site_settings(&state).await?;
    Ok(Json(json!({ "settings": values })))
}

pub async fn load_site_settings(state: &AppState) -> ApiResult<Map<String, Value>> {
    let stored = state
        .db
        .call(|conn| {
            let mut stmt =
                conn.prepare("SELECT key, value FROM app_settings WHERE key LIKE 'site.%'")?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    let mut map = Map::new();
    for (key, value) in SITE_DEFAULTS {
        map.insert((*key).to_string(), Value::String((*value).to_string()));
    }
    for (key, value) in stored {
        if map.contains_key(&key) {
            map.insert(key, Value::String(value));
        }
    }
    Ok(map)
}

pub async fn site_info(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let settings = load_site_settings(&state).await?;
    let get = |key: &str| {
        settings
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    Ok(Json(json!({
        "name": get("site.name"),
        "tagline": get("site.tagline"),
        "accent": get("site.accent"),
        "footer": get("site.footer"),
        "language": get("site.language"),
        "privacyContact": get("site.privacy_contact"),
        "logoUrl": get("site.logo_url"),
    })))
}

/// GET /api/articles/{slug}/logs — Owner-scoped recent security/audit events
/// and the PIN upgrade hint.
pub async fn owner_logs(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    if !is_owner_request(&article, &headers) {
        return Err(ApiError::forbidden(
            "owner_only",
            "only the owner can view logs",
        ));
    }
    let article_id = article.id.clone();
    let logs = state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, ts, actor, event, severity, detail
                 FROM audit_logs WHERE article_id = ?1
                 ORDER BY ts DESC, id DESC LIMIT 100",
            )?;
            let rows = stmt
                .query_map([&article_id], |row| {
                    Ok(json!({
                        "id": row.get::<_, i64>(0)?,
                        "ts": row.get::<_, i64>(1)?,
                        "actor": row.get::<_, Option<String>>(2)?,
                        "event": row.get::<_, String>(3)?,
                        "severity": row.get::<_, String>(4)?,
                        "detail": row.get::<_, String>(5)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    let failures_recent = count_recent_pin_failures(&state, &article.id).await?;
    let upgrade_suggested = !article.pin_upgraded && failures_recent >= 10;
    Ok(Json(json!({
        "logs": logs,
        "failuresRecent": failures_recent,
        "upgradeSuggested": upgrade_suggested,
        "pinUpgraded": article.pin_upgraded,
    })))
}

pub async fn count_recent_pin_failures(state: &AppState, article_id: &str) -> ApiResult<i64> {
    let article_id = article_id.to_string();
    let since = crate::repo::now_secs() - 10 * 60;
    state
        .db
        .call(move |conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM audit_logs
                 WHERE article_id = ?1 AND event = 'pin_failed' AND ts >= ?2",
                params![article_id, since],
                |row| row.get(0),
            )?;
            Ok(count)
        })
        .await
}

/// GET /api/admin/trash — soft-deleted articles visible to administrators.
pub async fn admin_trash(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    ensure_admin(&state, &headers)?;
    let rows = state
        .db
        .call(|conn| {
            let mut stmt = conn.prepare(
                "SELECT slug, visibility, locked, created_at, updated_at, deleted_at, owner_identity_id
                 FROM articles WHERE deleted_at IS NOT NULL
                 ORDER BY deleted_at DESC LIMIT 500",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(json!({
                        "slug": row.get::<_, String>(0)?,
                        "visibility": row.get::<_, String>(1)?,
                        "locked": row.get::<_, i64>(2)? != 0,
                        "createdAt": row.get::<_, i64>(3)?,
                        "updatedAt": row.get::<_, i64>(4)?,
                        "deletedAt": row.get::<_, Option<i64>>(5)?,
                        "ownerIdentityId": row.get::<_, Option<String>>(6)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    Ok(Json(json!({ "articles": rows })))
}

/// POST /api/admin/trash/{slug}/restore — admin restore of a trashed article.
pub async fn admin_restore_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    ensure_admin(&state, &headers)?;
    let lookup_slug = slug.clone();
    let article = state
        .db
        .call(move |conn| {
            crate::repo::find_article_by_slug_including_deleted(conn, &lookup_slug)
                .map_err(ApiError::from)
        })
        .await?
        .ok_or_else(|| ApiError::not_found("not_found", "article not found"))?;
    if article.deleted_at.is_none() {
        return Err(ApiError::conflict(
            "not_deleted",
            "this article is not in the trash",
        ));
    }
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let now = crate::repo::now_secs();
    let restored = state
        .db
        .call(move |conn| {
            conn.execute(
                "UPDATE articles SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, article_id],
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                None,
                Some("admin"),
                None,
                "article_restored",
                "info",
                "article restored by admin",
            )?;
            crate::repo::find_article_by_id(conn, &article_id)
                .map_err(ApiError::from)?
                .ok_or_else(|| ApiError::not_found("not_found", "article not found"))
        })
        .await?;
    Ok(Json(json!({
        "ok": true,
        "article": restored.public_dto_with_role(true, false, "owner"),
    })))
}

fn append_cookie(response: &mut Response, cookie: String) {
    if let Ok(value) = axum::http::HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn admin_session_is_bound_to_current_token() {
        let secret = [7u8; 32];
        let cookie = session_cookie(&secret, "token-a", false);
        let value = cookie
            .strip_prefix("wr_admin=")
            .and_then(|raw| raw.split(';').next())
            .expect("cookie value");
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            HeaderValue::from_str(&format!("wr_admin={value}")).expect("header"),
        );
        assert!(verify_admin(&secret, "token-a", &headers));
        assert!(!verify_admin(&secret, "token-b", &headers));
    }
}
