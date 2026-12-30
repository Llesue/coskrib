use crate::audit::log_event;
use crate::auth::{
    client_ip, hash_owner_token, is_owner_request, owner_cookie, owner_request_hash_matches,
    pin_blocked_error, share_cookie, CurrentUser,
};
use crate::error::{ApiError, ApiResult};
use crate::models::{anon_name, Article, Identity};
use crate::realtime::ServerEvent;
use crate::repo;
use crate::routes::append_set_cookie;
use crate::seo;
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::SocketAddr;
use subtle::ConstantTimeEq;

fn owner_only(article: &Article, headers: &HeaderMap, action: &str) -> ApiResult<()> {
    if !is_owner_request(article, headers) {
        return Err(ApiError::forbidden(
            "owner_only",
            format!("only the owner can {action}"),
        ));
    }
    Ok(())
}

fn device_label(headers: &HeaderMap, fallback: &str) -> String {
    let raw = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let cleaned: String = raw.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

fn hashes_equal(a: &str, b: &str) -> bool {
    match (hex::decode(a), hex::decode(b)) {
        (Ok(a), Ok(b)) => a.len() == b.len() && bool::from(a.ct_eq(&b)),
        _ => false,
    }
}

fn normalize_recovery_code(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|ch| *ch != '-' && !ch.is_whitespace())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    if cleaned.len() == 20 && cleaned.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(cleaned)
    } else {
        None
    }
}

fn format_recovery_code(normalized: &str) -> String {
    normalized
        .as_bytes()
        .chunks(4)
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or("").to_string())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_uppercase()
}

// ---------------------------------------------------------------------------
// Members, bans and edit requests
// ---------------------------------------------------------------------------

/// GET /api/articles/{slug}/members — owner-only member + ban lists.
pub async fn list_members(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "view members")?;
    let article_id = article.id.clone();
    let owner_identity = article.owner_identity_id.clone();
    let (members, bans) = state
        .db
        .call(move |conn| {
            let mut member_stmt = conn.prepare(
                "SELECT m.identity_id, i.anon_number, i.nickname, i.avatar_key, m.joined_at, m.last_opened_at
                 FROM article_members m
                 LEFT JOIN identities i ON i.id = m.identity_id
                 WHERE m.article_id = ?1
                 ORDER BY m.joined_at ASC",
            )?;
            let members = member_stmt
                .query_map([&article_id], |row| {
                    let identity_id: String = row.get(0)?;
                    let anon_number: Option<i64> = row.get(1)?;
                    let nickname: Option<String> = row.get(2)?;
                    let avatar_key: Option<String> = row.get(3)?;
                    let is_owner = owner_identity.as_deref() == Some(identity_id.as_str());
                    Ok(json!({
                        "identityId": identity_id,
                        "anonName": anon_name(anon_number.unwrap_or(0)),
                        "nickname": nickname,
                        "avatarUrl": avatar_key.as_ref().map(|_| format!("/api/avatars/{}", row.get::<_, String>(0).unwrap_or_default())),
                        "joinedAt": row.get::<_, i64>(4)?,
                        "lastOpenedAt": row.get::<_, Option<i64>>(5)?,
                        "isOwner": is_owner,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut ban_stmt = conn.prepare(
                "SELECT b.identity_id, i.anon_number, i.nickname, b.created_at
                 FROM article_bans b
                 LEFT JOIN identities i ON i.id = b.identity_id
                 WHERE b.article_id = ?1
                 ORDER BY b.created_at DESC",
            )?;
            let bans = ban_stmt
                .query_map([&article_id], |row| {
                    let anon_number: Option<i64> = row.get(1)?;
                    Ok(json!({
                        "identityId": row.get::<_, String>(0)?,
                        "anonName": anon_name(anon_number.unwrap_or(0)),
                        "nickname": row.get::<_, Option<String>>(2)?,
                        "createdAt": row.get::<_, i64>(3)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((members, bans))
        })
        .await?;
    Ok(Json(json!({ "members": members, "bans": bans })))
}

/// DELETE /api/articles/{slug}/members/{identity_id} — removes membership,
/// bans the identity and kicks their live realtime subscriptions.
pub async fn remove_member(
    State(state): State<AppState>,
    Path((slug, identity_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "remove members")?;
    if article.owner_identity_id.as_deref() == Some(identity_id.as_str()) {
        return Err(ApiError::forbidden(
            "cannot_remove_owner",
            "the article owner cannot be removed",
        ));
    }
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let target = identity_id.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let now = repo::now_secs();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let owns_device: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM article_owners
                     WHERE article_id = ?1 AND identity_id = ?2 AND revoked_at IS NULL LIMIT 1",
                    params![article_id, target],
                    |row| row.get(0),
                )
                .optional()?;
            if owns_device.is_some() {
                return Err(ApiError::forbidden(
                    "cannot_remove_owner",
                    "revoke this identity's owner devices instead of removing the member",
                ));
            }
            let removed = tx.execute(
                "DELETE FROM article_members WHERE article_id = ?1 AND identity_id = ?2",
                params![article_id, target],
            )?;
            if removed == 0 {
                return Err(ApiError::not_found("member_not_found", "member not found"));
            }
            tx.execute(
                "INSERT OR REPLACE INTO article_bans (article_id, identity_id, created_at)
                 VALUES (?1, ?2, ?3)",
                params![article_id, target, now],
            )?;
            tx.execute(
                "UPDATE edit_requests SET status = 'rejected', decided_at = ?1
                 WHERE article_id = ?2 AND identity_id = ?3 AND status = 'pending'",
                params![now, article_id, target],
            )?;
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&target),
                Some(&actor),
                Some(&ip),
                "member_removed",
                "info",
                "member removed and banned",
            )?;
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "member_removed",
                "info",
                "owner removed a member",
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    if let Some(room) = state.rooms.get(&article.id) {
        room.kick_identity(&identity_id, ServerEvent::IdentityBanned);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /api/articles/{slug}/bans/{identity_id} — lifts a ban so the
/// identity can join or request edit access again.
pub async fn unban_member(
    State(state): State<AppState>,
    Path((slug, identity_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "unban members")?;
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let target = identity_id.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    state
        .db
        .call(move |conn| {
            let removed = conn.execute(
                "DELETE FROM article_bans WHERE article_id = ?1 AND identity_id = ?2",
                params![article_id, target],
            )?;
            if removed == 0 {
                return Err(ApiError::not_found("ban_not_found", "ban not found"));
            }
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&target),
                Some(&actor),
                Some(&ip),
                "member_unbanned",
                "info",
                "member unbanned",
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "member_unbanned",
                "info",
                "owner lifted a member ban",
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)]
pub struct RequestEditBody {
    #[serde(default)]
    message: String,
}

/// POST /api/articles/{slug}/request-edit — a non-editor asks the owner for
/// edit permission.
pub async fn request_edit(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let body: RequestEditBody = crate::routes::parse_optional_json(&bytes)?;
    let article = state.fetch_article(&slug).await?;
    state.check_view_access(&article, &user, &headers)?;
    state.ensure_not_banned(&article, &user).await?;
    if is_owner_request(&article, &headers) {
        return Err(ApiError::bad_request(
            "already_editor",
            "you already have edit permission",
        ));
    }
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let user_id = user.id.clone();
    let is_member = state
        .db
        .call({
            let article_id = article_id.clone();
            let user_id = user_id.clone();
            move |conn| repo::is_member(conn, &article_id, &user_id).map_err(ApiError::from)
        })
        .await?;
    let has_share = crate::auth::share_role_for_request(&article, &headers).is_some();
    if is_member || (!article.locked && !has_share) {
        return Err(ApiError::bad_request(
            "already_editor",
            "you already have edit permission",
        ));
    }
    let message = body.message.trim().to_string();
    if message.chars().count() > 500 {
        return Err(ApiError::bad_request(
            "message_too_long",
            "message must be at most 500 characters",
        ));
    }
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let now = repo::now_secs();
    state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT INTO edit_requests (article_id, identity_id, message, status, created_at, decided_at)
                 VALUES (?1, ?2, ?3, 'pending', ?4, NULL)
                 ON CONFLICT(article_id, identity_id) DO UPDATE SET
                   message = excluded.message,
                   status = 'pending',
                   created_at = excluded.created_at,
                   decided_at = NULL",
                params![article_id, user_id, message, now],
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&user_id),
                Some(&actor),
                Some(&ip),
                "edit_requested",
                "info",
                "requested edit access",
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true, "status": "pending" })))
}

/// GET /api/articles/{slug}/requests — owner-only edit request list.
pub async fn list_requests(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "view edit requests")?;
    let article_id = article.id.clone();
    let requests = state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT r.identity_id, i.anon_number, i.nickname, i.avatar_key, r.message, r.status,
                        r.created_at, r.decided_at
                 FROM edit_requests r
                 LEFT JOIN identities i ON i.id = r.identity_id
                 WHERE r.article_id = ?1
                 ORDER BY r.created_at DESC",
            )?;
            let rows = stmt
                .query_map([&article_id], |row| {
                    let identity_id: String = row.get(0)?;
                    let anon_number: Option<i64> = row.get(1)?;
                    let avatar_key: Option<String> = row.get(3)?;
                    Ok(json!({
                        "identityId": identity_id.clone(),
                        "anonName": anon_name(anon_number.unwrap_or(0)),
                        "nickname": row.get::<_, Option<String>>(2)?,
                        "avatarUrl": avatar_key.map(|_| format!("/api/avatars/{identity_id}")),
                        "message": row.get::<_, String>(4)?,
                        "status": row.get::<_, String>(5)?,
                        "createdAt": row.get::<_, i64>(6)?,
                        "decidedAt": row.get::<_, Option<i64>>(7)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    Ok(Json(json!({ "requests": requests })))
}

async fn decide_request(
    state: &AppState,
    slug: &str,
    target_identity: &str,
    user: &Identity,
    headers: &HeaderMap,
    approve: bool,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(slug).await?;
    owner_only(&article, headers, "decide edit requests")?;
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let target = target_identity.to_string();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(headers, None, state.config.trust_proxy);
    let now = repo::now_secs();
    let status = if approve { "approved" } else { "rejected" };
    let article_id_for_notify = article.id.clone();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let current: Option<String> = tx
                .query_row(
                    "SELECT status FROM edit_requests WHERE article_id = ?1 AND identity_id = ?2",
                    params![article_id, target],
                    |row| row.get(0),
                )
                .ok();
            let Some(current) = current else {
                return Err(ApiError::not_found(
                    "request_not_found",
                    "edit request not found",
                ));
            };
            if current != "pending" {
                return Err(ApiError::conflict(
                    "request_decided",
                    "this edit request has already been decided",
                ));
            }
            if approve {
                let banned: Option<i64> = tx
                    .query_row(
                        "SELECT 1 FROM article_bans WHERE article_id = ?1 AND identity_id = ?2",
                        params![article_id, target],
                        |row| row.get(0),
                    )
                    .ok();
                if banned.is_some() {
                    return Err(ApiError::forbidden(
                        "banned",
                        "this identity is banned from the article",
                    ));
                }
                repo::add_member(&tx, &article_id, &target, now)?;
            }
            tx.execute(
                "UPDATE edit_requests SET status = ?1, decided_at = ?2
                 WHERE article_id = ?3 AND identity_id = ?4",
                params![status, now, article_id, target],
            )?;
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&target),
                Some(&actor),
                Some(&ip),
                if approve {
                    "edit_approved"
                } else {
                    "edit_rejected"
                },
                "info",
                if approve {
                    "edit request approved"
                } else {
                    "edit request rejected"
                },
            )?;
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                if approve {
                    "edit_approved"
                } else {
                    "edit_rejected"
                },
                "info",
                "owner decided edit request",
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    if approve {
        if let Some(room) = state.rooms.get(&article_id_for_notify) {
            room.notify_identity(target_identity, ServerEvent::AccessGranted);
        }
    }
    Ok(Json(
        json!({ "ok": true, "identityId": target_identity, "status": status }),
    ))
}

/// POST /api/articles/{slug}/requests/{identity_id}/approve
pub async fn approve_request(
    State(state): State<AppState>,
    Path((slug, identity_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    decide_request(&state, &slug, &identity_id, &user, &headers, true).await
}

/// POST /api/articles/{slug}/requests/{identity_id}/reject
pub async fn reject_request(
    State(state): State<AppState>,
    Path((slug, identity_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    decide_request(&state, &slug, &identity_id, &user, &headers, false).await
}

// ---------------------------------------------------------------------------
// Owner recovery, pairing and devices
// ---------------------------------------------------------------------------

/// GET /api/articles/{slug}/recovery — owner-only recovery-code status.
pub async fn recovery_status(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "manage recovery")?;
    let article_id = article.id.clone();
    let updated_at: Option<i64> = state
        .db
        .call(move |conn| {
            let value: Option<i64> = conn
                .query_row(
                    "SELECT updated_at FROM owner_recovery WHERE article_id = ?1",
                    [&article_id],
                    |row| row.get(0),
                )
                .ok();
            Ok(value)
        })
        .await?;
    Ok(Json(json!({
        "hasRecoveryCode": updated_at.is_some(),
        "updatedAt": updated_at,
    })))
}

/// POST /api/articles/{slug}/recovery — generate (rotate) a hashed recovery
/// code. The plaintext code is returned once and never stored.
pub async fn generate_recovery(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "generate a recovery code")?;
    let normalized = repo::random_hex(10);
    let code = format_recovery_code(&normalized);
    let code_hash = hash_owner_token(&normalized);
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let now = repo::now_secs();
    state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT INTO owner_recovery (article_id, code_hash, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(article_id) DO UPDATE SET
                   code_hash = excluded.code_hash, updated_at = excluded.updated_at",
                params![article_id, code_hash, now],
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "recovery_code_generated",
                "info",
                "owner recovery code rotated",
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({
        "code": code,
        "recoveryCode": code,
        "updatedAt": now,
    })))
}

#[derive(Deserialize)]
pub struct RecoverBody {
    code: String,
}

/// POST /api/articles/{slug}/recover — exchange a recovery code for a new
/// owner device token/cookie. Rate limited per article + IP.
pub async fn recover_owner(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<RecoverBody>,
) -> ApiResult<Response> {
    let article = state.fetch_article(&slug).await?;
    state.ensure_not_banned(&article, &user).await?;
    let ip = client_ip(&headers, Some(ConnectInfo(addr)), state.config.trust_proxy);
    let limit_key = format!("recover-{}", article.id);
    if let Err(retry_after) = state.pin_limiter.check(&limit_key, &ip) {
        return Err(pin_blocked_error(retry_after));
    }
    let Some(normalized) = normalize_recovery_code(&body.code) else {
        state.pin_limiter.record_failure(&limit_key, &ip);
        return Err(ApiError::unauthorized(
            "invalid_recovery_code",
            "recovery code is not valid",
        ));
    };
    let provided_hash = hash_owner_token(&normalized);
    let article_id = article.id.clone();
    let stored_hash: Option<String> = state
        .db
        .call({
            let article_id = article_id.clone();
            move |conn| {
                let hash: Option<String> = conn
                    .query_row(
                        "SELECT code_hash FROM owner_recovery WHERE article_id = ?1",
                        [&article_id],
                        |row| row.get(0),
                    )
                    .ok();
                Ok(hash)
            }
        })
        .await?;
    let stored = stored_hash.unwrap_or_default();
    if stored.is_empty() || !hashes_equal(&provided_hash, &stored) {
        state.pin_limiter.record_failure(&limit_key, &ip);
        let article_slug = article.slug.clone();
        let identity_id = user.id.clone();
        let actor = user.display_name();
        let ip_log = ip.clone();
        let _ = state
            .db
            .call({
                let article_id = article_id.clone();
                move |conn| {
                    log_event(
                        conn,
                        Some(&article_id),
                        Some(&article_slug),
                        Some(&identity_id),
                        Some(&actor),
                        Some(&ip_log),
                        "recovery_failed",
                        "warning",
                        "invalid recovery code",
                    )?;
                    Ok(())
                }
            })
            .await;
        return Err(ApiError::unauthorized(
            "invalid_recovery_code",
            "recovery code is not valid",
        ));
    }
    state.pin_limiter.record_success(&limit_key, &ip);

    let owner_token = repo::random_hex(32);
    let token_hash = hash_owner_token(&owner_token);
    let device_id = repo::random_hex(8);
    let label = device_label(&headers, "恢复的设备");
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let now = repo::now_secs();
    let ip_log = ip.clone();
    let device_id_for_db = device_id.clone();
    let owner_token_hash = token_hash.clone();
    let user_id = user.id.clone();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO article_owners (id, article_id, token_hash, label, created_at, last_seen_at, identity_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                params![
                    device_id_for_db,
                    article_id,
                    owner_token_hash,
                    label,
                    now,
                    user_id
                ],
            )?;
            repo::add_member(&tx, &article_id, &user_id, now)?;
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&user_id),
                Some(&actor),
                Some(&ip_log),
                "owner_recovered",
                "info",
                "owner recovered access with recovery code",
            )?;
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip_log),
                "owner_recovered",
                "info",
                "new owner device added",
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;

    let mut response = Json(json!({
        "ok": true,
        "slug": article.slug,
        "ownerToken": owner_token,
        "deviceId": device_id,
    }))
    .into_response();
    append_set_cookie(
        &mut response,
        owner_cookie(&article.id, &owner_token, state.config.secure_cookies),
    );
    Ok(response)
}

#[derive(Deserialize, Default)]
pub struct PairBody {
    #[serde(default)]
    label: Option<String>,
}

/// POST /api/articles/{slug}/pair — owner creates a one-time pairing token.
pub async fn create_pair_token(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let body: PairBody = crate::routes::parse_optional_json(&bytes)?;
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "create pairing tokens")?;
    let token = repo::random_hex(24);
    let token_hash = hash_owner_token(&token);
    let now = repo::now_secs();
    let expires_at = now + 600;
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let label = body
        .label
        .map(|value| value.trim().chars().take(80).collect::<String>())
        .unwrap_or_default();
    state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT INTO pair_tokens (token_hash, article_id, role, created_at, expires_at, used_at)
                 VALUES (?1, ?2, 'owner', ?3, ?4, NULL)",
                params![token_hash, article_id, now, expires_at],
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "pair_token_created",
                "info",
                "one-time pairing token created",
            )?;
            Ok(())
        })
        .await?;
    let base = seo::base_url(&state, &headers);
    let url = format!("{base}/{slug}?pair={token}");
    Ok(Json(json!({
        "token": token,
        "code": token,
        "url": url,
        "expiresAt": expires_at,
        "label": label,
    })))
}

#[derive(Deserialize)]
pub struct ExchangePairBody {
    token: String,
    #[serde(default)]
    label: Option<String>,
}

/// POST /api/pair — exchange a one-time pairing token for an owner cookie on
/// this device. Rate limited per IP.
pub async fn exchange_pair_token(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<ExchangePairBody>,
) -> ApiResult<Response> {
    let ip = client_ip(&headers, Some(ConnectInfo(addr)), state.config.trust_proxy);
    let limit_key = "pair-exchange";
    if let Err(retry_after) = state.pin_limiter.check(limit_key, &ip) {
        return Err(pin_blocked_error(retry_after));
    }
    let token = body.token.trim().to_string();
    if token.len() < 16 || token.len() > 256 {
        state.pin_limiter.record_failure(limit_key, &ip);
        return Err(ApiError::unauthorized(
            "invalid_pair_token",
            "pairing token is invalid or expired",
        ));
    }
    let token_hash = hash_owner_token(&token);
    let new_owner_token = repo::random_hex(32);
    let new_token_hash = hash_owner_token(&new_owner_token);
    let device_id = repo::random_hex(8);
    let fallback_label = "配对设备";
    let label = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.chars().take(80).collect::<String>())
        .unwrap_or_else(|| device_label(&headers, fallback_label));
    let now = repo::now_secs();
    let user_id = user.id.clone();
    let actor = user.display_name();
    let ip_log = ip.clone();
    let device_id_db = device_id.clone();
    let user_agent_label = label.clone();
    let result = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let found: Option<(String, i64)> = tx
                .query_row(
                    "SELECT article_id, expires_at FROM pair_tokens
                     WHERE token_hash = ?1 AND used_at IS NULL",
                    [&token_hash],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .ok();
            let Some((article_id, expires_at)) = found else {
                return Ok(None);
            };
            if expires_at <= now {
                return Ok(None);
            }
            let article = repo::find_article_by_id(&tx, &article_id)?;
            let Some(article) = article else {
                return Ok(None);
            };
            let changed = tx.execute(
                "UPDATE pair_tokens SET used_at = ?1 WHERE token_hash = ?2 AND used_at IS NULL",
                params![now, token_hash],
            )?;
            if changed == 0 {
                return Ok(None);
            }
            tx.execute(
                "INSERT INTO article_owners (id, article_id, token_hash, label, created_at, last_seen_at, identity_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                params![
                    device_id_db,
                    article.id,
                    new_token_hash,
                    user_agent_label,
                    now,
                    user_id
                ],
            )?;
            repo::add_member(&tx, &article.id, &user_id, now)?;
            log_event(
                &tx,
                Some(&article.id),
                Some(&article.slug),
                Some(&user_id),
                Some(&actor),
                Some(&ip_log),
                "device_paired",
                "info",
                "owner device paired with one-time token",
            )?;
            tx.commit()?;
            Ok(Some((article.id, article.slug)))
        })
        .await;
    let result = match result {
        Ok(value) => value,
        Err(err) => {
            state.pin_limiter.record_failure(limit_key, &ip);
            return Err(err);
        }
    };
    let Some((article_id, slug)) = result else {
        state.pin_limiter.record_failure(limit_key, &ip);
        return Err(ApiError::unauthorized(
            "invalid_pair_token",
            "pairing token is invalid or expired",
        ));
    };
    state.pin_limiter.record_success(limit_key, &ip);
    let mut response = Json(json!({
        "ok": true,
        "slug": slug,
        "ownerToken": new_owner_token,
        "deviceId": device_id,
    }))
    .into_response();
    append_set_cookie(
        &mut response,
        owner_cookie(&article_id, &new_owner_token, state.config.secure_cookies),
    );
    Ok(response)
}

/// GET /api/articles/{slug}/devices — owner-only list of paired devices.
pub async fn list_devices(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "view devices")?;
    let matched_hashes = owner_request_hash_matches(&article, &headers);
    let article_id = article.id.clone();
    let rows = state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, token_hash, label, created_at, last_seen_at
                 FROM article_owners
                 WHERE article_id = ?1 AND revoked_at IS NULL
                 ORDER BY created_at DESC",
            )?;
            let rows = stmt
                .query_map([&article_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    let mut devices = Vec::new();
    if article.owner_hash.is_some() {
        let primary_current = article
            .owner_hash
            .as_deref()
            .is_some_and(|hash| matched_hashes.iter().any(|m| m == hash));
        devices.push(json!({
            "id": "primary",
            "label": "主设备 · Owner 凭证",
            "createdAt": article.created_at,
            "lastSeenAt": Value::Null,
            "current": primary_current,
            "revocable": false,
            "primary": true,
        }));
    }
    for (id, token_hash, label, created_at, last_seen_at) in rows {
        devices.push(json!({
            "id": id,
            "label": label,
            "createdAt": created_at,
            "lastSeenAt": last_seen_at,
            "current": matched_hashes.contains(&token_hash),
            "revocable": true,
            "primary": false,
        }));
    }
    Ok(Json(json!({ "devices": devices })))
}

/// DELETE /api/articles/{slug}/devices/{device_id} — revoke one paired device.
pub async fn revoke_device(
    State(state): State<AppState>,
    Path((slug, device_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "revoke devices")?;
    let matched_hashes = owner_request_hash_matches(&article, &headers);
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let device = device_id.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let now = repo::now_secs();
    let primary_owner_identity = article.owner_identity_id.clone();
    let (token_hash, identity_to_kick) = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let row: Option<(String, Option<String>)> = tx
                .query_row(
                    "SELECT token_hash, identity_id FROM article_owners
                     WHERE id = ?1 AND article_id = ?2 AND revoked_at IS NULL",
                    params![device, article_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((token_hash, identity_id)) = row else {
                return Err(ApiError::not_found("device_not_found", "device not found"));
            };
            if matched_hashes.contains(&token_hash) {
                return Err(ApiError::bad_request(
                    "cannot_revoke_current",
                    "you cannot revoke the device you are currently using",
                ));
            }
            tx.execute(
                "UPDATE article_owners SET revoked_at = ?1 WHERE id = ?2 AND article_id = ?3",
                params![now, device, article_id],
            )?;
            let mut identity_to_kick = None;
            if let Some(identity_id) = identity_id {
                if primary_owner_identity.as_deref() != Some(identity_id.as_str()) {
                    let other_device: Option<i64> = tx
                        .query_row(
                            "SELECT 1 FROM article_owners
                             WHERE article_id = ?1 AND identity_id = ?2 AND revoked_at IS NULL LIMIT 1",
                            params![article_id, identity_id],
                            |row| row.get(0),
                        )
                        .optional()?;
                    if other_device.is_none() {
                        let removed = tx.execute(
                            "DELETE FROM article_members WHERE article_id = ?1 AND identity_id = ?2",
                            params![article_id, identity_id],
                        )?;
                        if removed > 0 {
                            identity_to_kick = Some(identity_id);
                        }
                    }
                }
            }
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "device_revoked",
                "info",
                "owner device revoked",
            )?;
            tx.commit()?;
            Ok((token_hash, identity_to_kick))
        })
        .await?;
    if let Some(room) = state.rooms.get(&article.id) {
        room.kick_owner_token(&token_hash, ServerEvent::AccessRevoked);
        if let Some(identity_id) = identity_to_kick {
            room.kick_identity(&identity_id, ServerEvent::AccessRevoked);
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Share links (read / comment roles)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct CreateShareBody {
    role: String,
    #[serde(default)]
    label: Option<String>,
}

/// POST /api/articles/{slug}/shares — owner creates a read or comment link.
pub async fn create_share_link(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<CreateShareBody>,
) -> ApiResult<Response> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "create share links")?;
    let role = body.role.trim().to_ascii_lowercase();
    if role != "read" && role != "comment" {
        return Err(ApiError::bad_request(
            "invalid_role",
            "role must be 'read' or 'comment'",
        ));
    }
    let label = body
        .label
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(80)
        .collect::<String>();
    let share_id = repo::random_hex(8);
    let token = repo::random_hex(24);
    let token_hash = hash_owner_token(&token);
    let now = repo::now_secs();
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let role_db = role.clone();
    let role_for_log = role.clone();
    let label_db = label.clone();
    let share_id_db = share_id.clone();
    state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT INTO share_links (id, article_id, role, token_hash, label, created_at, revoked_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
                params![share_id_db, article_id, role_db, token_hash, label_db, now],
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "share_created",
                "info",
                &format!("role={role_for_log}"),
            )?;
            Ok(())
        })
        .await?;
    let base = seo::base_url(&state, &headers);
    let url = format!("{base}/{slug}?share={token}");
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": share_id,
            "role": role,
            "label": label,
            "url": url,
            "token": token,
            "createdAt": now,
            "share": {
                "id": share_id,
                "role": role,
                "label": label,
                "url": url,
                "createdAt": now,
                "revokedAt": Value::Null,
            },
        })),
    )
        .into_response())
}

/// GET /api/articles/{slug}/shares — owner-only list of share links.
pub async fn list_share_links(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(_user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "view share links")?;
    let article_id = article.id.clone();
    let shares = state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, role, label, created_at, revoked_at
                 FROM share_links WHERE article_id = ?1
                 ORDER BY created_at DESC",
            )?;
            let rows = stmt
                .query_map([&article_id], |row| {
                    let revoked_at: Option<i64> = row.get(4)?;
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "role": row.get::<_, String>(1)?,
                        "label": row.get::<_, String>(2)?,
                        "createdAt": row.get::<_, i64>(3)?,
                        "revokedAt": revoked_at,
                        "active": revoked_at.is_none(),
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    Ok(Json(json!({ "shares": shares })))
}

/// DELETE /api/articles/{slug}/shares/{share_id} — owner revokes a link.
pub async fn revoke_share_link(
    State(state): State<AppState>,
    Path((slug, share_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let article = state.fetch_article(&slug).await?;
    owner_only(&article, &headers, "revoke share links")?;
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let now = repo::now_secs();
    let revoked_article_id = article.id.clone();
    let token_hash = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let token_hash: Option<String> = tx
                .query_row(
                    "SELECT token_hash FROM share_links
                     WHERE id = ?1 AND article_id = ?2 AND revoked_at IS NULL",
                    params![share_id, article_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(token_hash) = token_hash else {
                return Err(ApiError::not_found(
                    "share_not_found",
                    "share link not found",
                ));
            };
            tx.execute(
                "UPDATE share_links SET revoked_at = ?1
                 WHERE id = ?2 AND article_id = ?3 AND revoked_at IS NULL",
                params![now, share_id, article_id],
            )?;
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "share_revoked",
                "info",
                "share link revoked",
            )?;
            tx.commit()?;
            Ok(token_hash)
        })
        .await?;
    if let Some(room) = state.rooms.get(&revoked_article_id) {
        room.kick_share_token(&token_hash, ServerEvent::AccessRevoked);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ExchangeShareBody {
    token: String,
}

/// POST /api/share — exchange a share token for an HttpOnly share cookie that
/// grants read or comment access even on private/locked articles.
pub async fn exchange_share_token(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<ExchangeShareBody>,
) -> ApiResult<Response> {
    let token = body.token.trim().to_string();
    if token.len() < 16 || token.len() > 256 {
        return Err(ApiError::not_found(
            "share_not_found",
            "share link is invalid or revoked",
        ));
    }
    let token_hash = hash_owner_token(&token);
    let token_hash_for_db = token_hash.clone();
    let article_id = state
        .db
        .call(move |conn| {
            conn.query_row(
                "SELECT article_id FROM share_links
                 WHERE token_hash = ?1 AND revoked_at IS NULL",
                [&token_hash_for_db],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .ok_or_else(|| {
                ApiError::not_found("share_not_found", "share link is invalid or revoked")
            })
        })
        .await?;
    let article = {
        let article_id = article_id.clone();
        state
            .db
            .call(move |conn| {
                repo::find_article_by_id(conn, &article_id)
                    .map_err(ApiError::from)?
                    .ok_or_else(|| ApiError::not_found("share_not_found", "article not found"))
            })
            .await?
    };
    state.ensure_not_banned(&article, &user).await?;
    let base_role = article
        .share_tokens
        .iter()
        .find(|share| hashes_equal(&share.hash, &token_hash))
        .map(|share| share.role.clone())
        .ok_or_else(|| {
            ApiError::not_found("share_not_found", "share link is invalid or revoked")
        })?;
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let identity_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let role_for_log = base_role.clone();
    let _ = state
        .db
        .call(move |conn| {
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&identity_id),
                Some(&actor),
                Some(&ip),
                "share_opened",
                "info",
                &format!("role={role_for_log}"),
            )?;
            Ok(())
        })
        .await;
    let role = base_role;
    let mut response = Json(json!({
        "ok": true,
        "slug": article.slug,
        "role": role,
    }))
    .into_response();
    append_set_cookie(
        &mut response,
        share_cookie(&article.id, &token, state.config.secure_cookies),
    );
    Ok(response)
}

// ---------------------------------------------------------------------------
// Comments
// ---------------------------------------------------------------------------

fn comment_json(
    row: &rusqlite::Row<'_>,
    user: &Identity,
    is_owner: bool,
    can_edit: bool,
) -> rusqlite::Result<Value> {
    let id: String = row.get(0)?;
    let identity_id: String = row.get(1)?;
    let anon_number: Option<i64> = row.get(2)?;
    let nickname: Option<String> = row.get(3)?;
    let avatar_key: Option<String> = row.get(4)?;
    let quote: String = row.get(5)?;
    let body: String = row.get(6)?;
    let resolved = row.get::<_, i64>(7)? != 0;
    let created_at: i64 = row.get(8)?;
    let own = identity_id == user.id;
    Ok(json!({
        "id": id,
        "author": {
            "anonName": anon_name(anon_number.unwrap_or(0)),
            "nickname": nickname,
            "avatarUrl": avatar_key.map(|_| format!("/api/avatars/{identity_id}")),
        },
        "quote": quote,
        "body": body,
        "resolved": resolved,
        "createdAt": created_at,
        "canDelete": own || is_owner,
        "canResolve": own || is_owner || can_edit,
    }))
}

const COMMENT_SELECT: &str = "SELECT c.id, c.identity_id, i.anon_number, i.nickname, i.avatar_key,
        c.quote, c.body, c.resolved, c.created_at
 FROM comments c LEFT JOIN identities i ON i.id = c.identity_id";

/// GET /api/articles/{slug}/comments
pub async fn list_comments(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let access = state.view_context(&slug, &user, &headers).await?;
    let article_id = access.article.id.clone();
    let is_owner = access.is_owner;
    let can_edit = access.can_edit();
    let user_for_query = user.clone();
    let comments = state
        .db
        .call(move |conn| {
            let sql = format!(
                "{COMMENT_SELECT} WHERE c.article_id = ?1 ORDER BY c.created_at ASC, c.id ASC"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map([&article_id], |row| {
                    comment_json(row, &user_for_query, is_owner, can_edit)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    Ok(Json(json!({
        "comments": comments,
        "role": access.role,
        "canComment": access.can_comment(),
    })))
}

#[derive(Deserialize)]
pub struct CreateCommentBody {
    body: String,
    #[serde(default)]
    quote: String,
}

/// POST /api/articles/{slug}/comments — owner/editor/comment-role users can
/// add a comment; read-only viewers cannot.
pub async fn create_comment(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<CreateCommentBody>,
) -> ApiResult<Response> {
    let access = state.view_context(&slug, &user, &headers).await?;
    if !access.can_comment() {
        return Err(ApiError::forbidden(
            "read_only",
            "your share link only allows reading",
        ));
    }
    let text = body.body.trim().to_string();
    let text_len = text.chars().count();
    if !(1..=2000).contains(&text_len) {
        return Err(ApiError::bad_request(
            "invalid_comment",
            "comment body must be 1-2000 characters",
        ));
    }
    let quote = body.quote.trim().to_string();
    if quote.chars().count() > 500 {
        return Err(ApiError::bad_request(
            "quote_too_long",
            "quoted text must be at most 500 characters",
        ));
    }
    let comment_id = repo::random_hex(8);
    let article_id = access.article.id.clone();
    let article_slug = access.article.slug.clone();
    let user_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let now = repo::now_secs();
    let id_for_db = comment_id.clone();
    let quote_db = quote.clone();
    let text_db = text.clone();
    let count_article_id = article_id.clone();
    let count = state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT INTO comments (id, article_id, identity_id, quote, body, resolved, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
                params![id_for_db, article_id, user_id, quote_db, text_db, now],
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&user_id),
                Some(&actor),
                Some(&ip),
                "comment_added",
                "info",
                "comment added",
            )?;
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM comments WHERE article_id = ?1",
                [&count_article_id],
                |row| row.get(0),
            )?;
            Ok(count as usize)
        })
        .await?;
    if let Some(room) = state.rooms.get(&access.article.id) {
        room.broadcast(ServerEvent::CommentsUpdated {
            count,
            added: true,
            by: Some(user.anon_number),
        });
    }
    let comment = json!({
        "id": comment_id,
        "author": {
            "anonName": user.anon_name(),
            "nickname": user.nickname,
            "avatarUrl": user.avatar_url(),
        },
        "quote": quote,
        "body": text,
        "resolved": false,
        "createdAt": now,
        "canDelete": true,
        "canResolve": true,
    });
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": comment_id, "comment": comment })),
    )
        .into_response())
}

#[derive(Deserialize, Default)]
pub struct ResolveCommentBody {
    #[serde(default)]
    resolved: Option<bool>,
}

/// POST /api/articles/{slug}/comments/{comment_id}/resolve
pub async fn resolve_comment(
    State(state): State<AppState>,
    Path((slug, comment_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let body: ResolveCommentBody = crate::routes::parse_optional_json(&bytes)?;
    let access = state.view_context(&slug, &user, &headers).await?;
    let article_id = access.article.id.clone();
    let comment_id_db = comment_id.clone();
    let existing = state
        .db
        .call(move |conn| {
            let row: Option<(String, i64)> = conn
                .query_row(
                    "SELECT identity_id, resolved FROM comments WHERE id = ?1 AND article_id = ?2",
                    params![comment_id_db, article_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .ok();
            Ok(row)
        })
        .await?;
    let Some((author_id, current_resolved)) = existing else {
        return Err(ApiError::not_found(
            "comment_not_found",
            "comment not found",
        ));
    };
    let allowed = access.is_owner || access.can_edit() || author_id == user.id;
    if !allowed {
        return Err(ApiError::forbidden(
            "not_allowed",
            "you cannot resolve this comment",
        ));
    }
    let resolved = body.resolved.unwrap_or(!(current_resolved != 0));
    let article_slug = access.article.slug.clone();
    let identity_id = user.id.clone();
    let actor = user.display_name();
    let comment_id_db = comment_id.clone();
    let article_id = access.article.id.clone();
    state
        .db
        .call(move |conn| {
            conn.execute(
                "UPDATE comments SET resolved = ?1 WHERE id = ?2 AND article_id = ?3",
                params![if resolved { 1 } else { 0 }, comment_id_db, article_id],
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&identity_id),
                Some(&actor),
                None,
                "comment_resolved",
                "info",
                if resolved {
                    "comment resolved"
                } else {
                    "comment reopened"
                },
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({
        "ok": true,
        "id": comment_id,
        "resolved": resolved,
    })))
}

/// DELETE /api/articles/{slug}/comments/{comment_id} — own comment or owner.
pub async fn delete_comment(
    State(state): State<AppState>,
    Path((slug, comment_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let access = state.view_context(&slug, &user, &headers).await?;
    let article_id = access.article.id.clone();
    let comment_id_db = comment_id.clone();
    let author_id: Option<String> = state
        .db
        .call(move |conn| {
            let author: Option<String> = conn
                .query_row(
                    "SELECT identity_id FROM comments WHERE id = ?1 AND article_id = ?2",
                    params![comment_id_db, article_id],
                    |row| row.get(0),
                )
                .ok();
            Ok(author)
        })
        .await?;
    let Some(author_id) = author_id else {
        return Err(ApiError::not_found(
            "comment_not_found",
            "comment not found",
        ));
    };
    if author_id != user.id && !access.is_owner {
        return Err(ApiError::forbidden(
            "not_allowed",
            "you can only delete your own comments",
        ));
    }
    let article_id = access.article.id.clone();
    let article_slug = access.article.slug.clone();
    let identity_id = user.id.clone();
    let actor = user.display_name();
    let comment_id_db = comment_id.clone();
    let count_article_id = article_id.clone();
    let count = state
        .db
        .call(move |conn| {
            conn.execute(
                "DELETE FROM comments WHERE id = ?1 AND article_id = ?2",
                params![comment_id_db, article_id],
            )?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&identity_id),
                Some(&actor),
                None,
                "comment_deleted",
                "info",
                "comment deleted",
            )?;
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM comments WHERE article_id = ?1",
                [&count_article_id],
                |row| row.get(0),
            )?;
            Ok(count as usize)
        })
        .await?;
    if let Some(room) = state.rooms.get(&access.article.id) {
        room.broadcast(ServerEvent::CommentsUpdated {
            count,
            added: false,
            by: Some(user.anon_number),
        });
    }
    Ok(StatusCode::NO_CONTENT)
}
