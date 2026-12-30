use crate::audit::log_event;
use crate::auth::{client_ip, is_owner_request, CurrentUser};
use crate::config::MAX_UPLOAD_BYTES;
use crate::error::{ApiError, ApiResult};
use crate::models::Identity;
use crate::repo;
use crate::routes::append_set_cookie;
use crate::routes::document::process_avatar;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{ConnectInfo, Multipart, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::net::SocketAddr;
use std::time::Duration;

fn profile_json(identity: &Identity) -> Value {
    json!({
        "anonName": identity.anon_name(),
        "anonNumber": identity.anon_number,
        "nickname": identity.nickname,
        "avatarUrl": identity.avatar_url(),
    })
}

/// GET /api/me/profile
pub async fn get_profile(CurrentUser(user): CurrentUser) -> Json<Value> {
    Json(profile_json(&user))
}

/// PATCH /api/me/profile — set or clear the optional nickname.
pub async fn patch_profile(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Json(body): Json<Map<String, Value>>,
) -> ApiResult<Json<Value>> {
    if !body.contains_key("nickname") {
        return Err(ApiError::bad_request("empty_patch", "nothing to update"));
    }
    let nickname: Option<String> = match body.get("nickname") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                let count = trimmed.chars().count();
                if count > 32 {
                    return Err(ApiError::bad_request(
                        "nickname_too_long",
                        "nickname must be at most 32 characters",
                    ));
                }
                if trimmed.chars().any(|ch| ch.is_control()) {
                    return Err(ApiError::bad_request(
                        "invalid_nickname",
                        "nickname contains invalid characters",
                    ));
                }
                Some(trimmed.to_string())
            }
        }
        Some(_) => {
            return Err(ApiError::bad_request(
                "invalid_nickname",
                "nickname must be a string or null",
            ))
        }
    };
    let user_id = user.id.clone();
    let nickname_for_db = nickname.clone();
    let updated = state
        .db
        .call(move |conn| {
            conn.execute(
                "UPDATE identities SET nickname = ?1 WHERE id = ?2",
                params![nickname_for_db, user_id],
            )?;
            repo::load_identity(conn, &user_id)
                .map_err(ApiError::from)?
                .ok_or_else(|| ApiError::unauthorized("identity_required", "identity missing"))
        })
        .await?;
    Ok(Json(profile_json(&updated)))
}

fn upload_error(err: axum::extract::multipart::MultipartError) -> ApiError {
    if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::payload_too_large(format!(
            "image is larger than the {} MB limit",
            MAX_UPLOAD_BYTES / (1024 * 1024)
        ))
    } else {
        ApiError::bad_request(
            "invalid_multipart",
            format!("invalid upload: {}", err.body_text()),
        )
    }
}

/// POST /api/me/avatar — multipart (`file`) square WebP avatar.
pub async fn upload_avatar(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    let mut uploaded: Option<Vec<u8>> = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => return Err(upload_error(err)),
        };
        if field.name() != Some("file") {
            continue;
        }
        let bytes = field.bytes().await.map_err(upload_error)?;
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(ApiError::payload_too_large(format!(
                "image is larger than the {} MB limit",
                MAX_UPLOAD_BYTES / (1024 * 1024)
            )));
        }
        uploaded = Some(bytes.to_vec());
        break;
    }
    let Some(bytes) = uploaded else {
        return Err(ApiError::bad_request(
            "missing_file",
            "multipart field 'file' is required",
        ));
    };
    if bytes.is_empty() {
        return Err(ApiError::bad_request("empty_file", "the image is empty"));
    }
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&format!("avatar:{}", user.id), 30, Duration::from_secs(600))
    {
        return Err(
            ApiError::too_many("rate_limited", "too many avatar updates, try again later")
                .with_extra("retryAfterSecs", serde_json::json!(retry_after)),
        );
    }
    let webp = {
        let _permit = state
            .image_semaphore
            .acquire()
            .await
            .map_err(|_| ApiError::internal("image processor unavailable"))?;
        tokio::task::spawn_blocking(move || process_avatar(&bytes)).await??
    };
    let avatars_dir = state.config.uploads_dir().join("avatars");
    tokio::fs::create_dir_all(&avatars_dir).await?;
    let user_id = user.id.clone();
    if !user_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(ApiError::internal("invalid identity id"));
    }
    let path = avatars_dir.join(format!("{user_id}.webp"));
    tokio::fs::write(&path, &webp).await?;
    let key = "avatar.webp".to_string();
    state
        .db
        .call(move |conn| {
            conn.execute(
                "UPDATE identities SET avatar_key = ?1 WHERE id = ?2",
                params![key, user_id],
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({
        "avatarUrl": format!("/api/avatars/{}", user.id),
    })))
}

/// GET /api/avatars/{identity_id}
pub async fn get_avatar(
    State(state): State<AppState>,
    Path(identity_id): Path<String>,
) -> ApiResult<Response> {
    if identity_id.is_empty()
        || identity_id.len() > 64
        || !identity_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(ApiError::not_found("avatar_not_found", "avatar not found"));
    }
    let lookup = identity_id.clone();
    let has_avatar = state
        .db
        .call(move |conn| {
            let key: Option<Option<String>> = conn
                .query_row(
                    "SELECT avatar_key FROM identities WHERE id = ?1",
                    [&lookup],
                    |row| row.get(0),
                )
                .ok();
            Ok(key.flatten().is_some())
        })
        .await?;
    if !has_avatar {
        return Err(ApiError::not_found("avatar_not_found", "avatar not found"));
    }
    let path = state
        .config
        .uploads_dir()
        .join("avatars")
        .join(format!("{identity_id}.webp"));
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::not_found("avatar_not_found", "avatar not found"));
        }
        Err(err) => return Err(ApiError::from(err)),
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/webp")
        .header(header::CONTENT_LENGTH, bytes.len().to_string())
        .header(header::CACHE_CONTROL, "public, max-age=60")
        .header("x-content-type-options", "nosniff")
        .body(Body::from(bytes))
        .map_err(|_| ApiError::internal("failed to build avatar response"))
}

struct MeRow {
    article_id: String,
    slug: String,
    visibility: String,
    locked: bool,
    indexable: bool,
    created_at: i64,
    updated_at: i64,
    joined_at: Option<i64>,
    last_opened_at: Option<i64>,
    favorite: bool,
    pinned: bool,
    owner_identity_id: Option<String>,
}

async fn load_me_rows(state: &AppState, user_id: String) -> ApiResult<Vec<MeRow>> {
    state
        .db
        .call(move |conn| {
                let mut stmt = conn.prepare(
                    "SELECT a.id, a.slug, a.visibility, a.locked, a.indexable, a.created_at, a.updated_at,
                            m.joined_at, m.last_opened_at, COALESCE(m.favorite, 0), COALESCE(m.pinned, 0),
                            a.owner_identity_id
                     FROM articles a
                     LEFT JOIN article_members m ON m.article_id = a.id AND m.identity_id = ?1
                     WHERE a.deleted_at IS NULL
                       AND (a.owner_identity_id = ?1 OR m.identity_id IS NOT NULL)
                     ORDER BY COALESCE(m.pinned, 0) DESC,
                              COALESCE(m.last_opened_at, a.updated_at) DESC,
                              a.updated_at DESC",
                )?;
                let rows = stmt
                    .query_map([&user_id], |row| {
                        Ok(MeRow {
                            article_id: row.get(0)?,
                            slug: row.get(1)?,
                            visibility: row.get(2)?,
                            locked: row.get::<_, i64>(3)? != 0,
                            indexable: row.get::<_, i64>(4)? != 0,
                            created_at: row.get(5)?,
                            updated_at: row.get(6)?,
                            joined_at: row.get(7)?,
                            last_opened_at: row.get(8)?,
                            favorite: row.get::<_, i64>(9)? != 0,
                            pinned: row.get::<_, i64>(10)? != 0,
                            owner_identity_id: row.get(11)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })
            .await
}

async fn entries_for_user(
    state: &AppState,
    user: &Identity,
    headers: &HeaderMap,
) -> ApiResult<Vec<Value>> {
    let rows = load_me_rows(state, user.id.clone()).await?;
    let mut entries = Vec::new();
    for row in rows {
        let article_id = row.article_id.clone();
        let article = state
            .db
            .call(move |conn| repo::find_article_by_id(conn, &article_id).map_err(ApiError::from))
            .await?;
        let owner_by_identity = row.owner_identity_id.as_deref() == Some(user.id.as_str());
        let owner_by_token = article
            .as_ref()
            .is_some_and(|article| is_owner_request(article, headers));
        let role = if owner_by_identity || owner_by_token {
            "owner"
        } else {
            "editor"
        };
        let unread = row
            .last_opened_at
            .map(|opened| row.updated_at > opened)
            .unwrap_or(true);
        entries.push(json!({
            "slug": row.slug,
            "role": role,
            "visibility": row.visibility,
            "locked": row.locked,
            "indexable": row.indexable && row.visibility != "private",
            "createdAt": row.created_at,
            "updatedAt": row.updated_at,
            "joinedAt": row.joined_at,
            "lastOpenedAt": row.last_opened_at,
            "favorite": row.favorite,
            "pinned": row.pinned,
            "unread": unread,
        }));
    }
    Ok(entries)
}

/// GET /api/me/articles — created and joined articles with favorite/pin flags.
pub async fn my_articles(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let entries = entries_for_user(&state, &user, &headers).await?;
    Ok(Json(json!({ "articles": entries })))
}

#[derive(Deserialize)]
pub struct UpdateMeArticleBody {
    favorite: Option<bool>,
    pinned: Option<bool>,
}

/// PATCH /api/me/articles/{slug} — toggle favorite/pinned for the caller.
pub async fn patch_my_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<UpdateMeArticleBody>,
) -> ApiResult<Json<Value>> {
    if body.favorite.is_none() && body.pinned.is_none() {
        return Err(ApiError::bad_request("empty_patch", "nothing to update"));
    }
    let article = state.fetch_article(&slug).await?;
    let is_owner = is_owner_request(&article, &headers)
        || article.owner_identity_id.as_deref() == Some(user.id.as_str());
    let article_id = article.id.clone();
    let user_id = user.id.clone();
    let is_member = state
        .db
        .call(move |conn| repo::is_member(conn, &article_id, &user_id).map_err(ApiError::from))
        .await?;
    if !is_owner && !is_member {
        return Err(ApiError::forbidden(
            "not_a_member",
            "only members can favorite or pin this article",
        ));
    }
    let article_id = article.id.clone();
    let user_id = user.id.clone();
    let now = repo::now_secs();
    let favorite = body.favorite;
    let pinned = body.pinned;
    let (fav, pin) = state
        .db
        .call(move |conn| {
            repo::add_member(conn, &article_id, &user_id, now)?;
            conn.execute(
                "UPDATE article_members
                 SET favorite = COALESCE(?1, favorite), pinned = COALESCE(?2, pinned)
                 WHERE article_id = ?3 AND identity_id = ?4",
                params![
                    favorite.map(|v| if v { 1 } else { 0 }),
                    pinned.map(|v| if v { 1 } else { 0 }),
                    article_id,
                    user_id
                ],
            )?;
            let (fav, pin): (i64, i64) = conn.query_row(
                "SELECT favorite, pinned FROM article_members WHERE article_id = ?1 AND identity_id = ?2",
                params![article_id, user_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok((fav != 0, pin != 0))
        })
        .await?;
    Ok(Json(json!({
        "slug": article.slug,
        "favorite": fav,
        "pinned": pin,
    })))
}

/// GET /api/me/activity — recent articles plus audit events for this identity.
pub async fn my_activity(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let mut entries = entries_for_user(&state, &user, &headers).await?;
    entries.truncate(8);
    let user_id = user.id.clone();
    let events = state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT ts, slug, event, detail FROM audit_logs
                 WHERE identity_id = ?1 ORDER BY ts DESC, id DESC LIMIT 20",
            )?;
            let rows = stmt
                .query_map([&user_id], |row| {
                    Ok(json!({
                        "ts": row.get::<_, i64>(0)?,
                        "slug": row.get::<_, Option<String>>(1)?,
                        "event": row.get::<_, String>(2)?,
                        "detail": row.get::<_, String>(3)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    Ok(Json(json!({
        "recentArticles": entries,
        "events": events,
    })))
}

/// GET /api/me/trash — soft-deleted articles the caller can restore.
pub async fn my_trash(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user_id = user.id.clone();
    let candidate_ids = state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id FROM articles WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC LIMIT 200",
            )?;
            let ids = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(ids)
        })
        .await?;
    let mut items = Vec::new();
    for id in candidate_ids {
        let article = {
            let id = id.clone();
            state
                .db
                .call(move |conn| {
                    repo::find_article_by_id_including_deleted(conn, &id).map_err(ApiError::from)
                })
                .await?
        };
        let Some(article) = article else { continue };
        let by_identity = article.owner_identity_id.as_deref() == Some(user.id.as_str());
        if !by_identity && !is_owner_request(&article, &headers) {
            continue;
        }
        items.push(json!({
            "slug": article.slug,
            "visibility": article.visibility,
            "locked": article.locked,
            "createdAt": article.created_at,
            "updatedAt": article.updated_at,
            "deletedAt": article.deleted_at,
        }));
    }
    let _ = user_id;
    Ok(Json(json!({ "articles": items })))
}

/// POST /api/articles/{slug}/restore — restore a soft-deleted article (owner).
pub async fn restore_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> ApiResult<Json<Value>> {
    let article = {
        let slug = slug.clone();
        state
            .db
            .call(move |conn| {
                repo::find_article_by_slug_including_deleted(conn, &slug).map_err(ApiError::from)
            })
            .await?
            .ok_or_else(|| ApiError::not_found("not_found", "article not found"))?
    };
    let by_identity = article.owner_identity_id.as_deref() == Some(user.id.as_str());
    if !is_owner_request(&article, &headers) && !by_identity {
        return Err(ApiError::forbidden(
            "owner_only",
            "only the owner can restore this article",
        ));
    }
    if article.deleted_at.is_none() {
        return Err(ApiError::conflict(
            "not_deleted",
            "this article is not in the trash",
        ));
    }
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, Some(ConnectInfo(addr)), state.config.trust_proxy);
    let now = repo::now_secs();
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
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "article_restored",
                "info",
                "article restored from trash",
            )?;
            repo::find_article_by_id(conn, &article_id)
                .map_err(ApiError::from)?
                .ok_or_else(|| ApiError::not_found("not_found", "article not found"))
        })
        .await?;
    Ok(Json(json!({
        "article": restored.public_dto_with_role(true, false, "owner"),
    })))
}

/// Helper used when a share/pair/recover cookie needs to be appended.
pub fn attach_cookie(response: &mut Response, cookie: String) {
    append_set_cookie(response, cookie);
}

pub fn no_content() -> Response {
    StatusCode::NO_CONTENT.into_response()
}
