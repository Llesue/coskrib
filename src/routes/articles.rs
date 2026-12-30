use crate::audit::log_event;
use crate::auth::{
    access_cookie, client_ip, hash_owner_token, hash_pin, is_owner_request, owner_cookie,
    pin_blocked_error, validate_pin, verify_pin, CurrentUser,
};
use crate::error::{ApiError, ApiResult};
use crate::models::{Article, ArticleStateDto, DocumentSnapshotDto, MeDto};
use crate::realtime::{ArticleUpdateDto, ServerEvent};
use crate::repo;
use crate::routes::append_set_cookie;
use crate::state::AppState;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rand::Rng;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::json;
use std::net::SocketAddr;

const RESERVED_SLUGS: &[&str] = &[
    "api",
    "assets",
    "ws",
    "health",
    "new",
    "privacy",
    "admin",
    "favicon.ico",
    "robots.txt",
    "index.html",
    "og-default.png",
    "sitemap.xml",
    "me",
];

const ADJECTIVES: &[&str] = &[
    "quiet", "amber", "gentle", "brave", "misty", "lunar", "tidal", "velvet", "clever", "sunny",
    "hidden", "paper", "wild", "silver", "copper", "mossy", "distant", "kind", "still", "lively",
];

const NOUNS: &[&str] = &[
    "otter", "heron", "fox", "willow", "harbor", "meadow", "comet", "lantern", "sparrow", "river",
    "ember", "clover", "wren", "pebble", "orchard", "koi", "pine", "atlas", "echo", "moth",
];

pub fn validate_slug(slug: &str) -> ApiResult<()> {
    let valid_len = (2..=48).contains(&slug.len());
    let valid_chars = slug
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    let valid_edges = slug
        .as_bytes()
        .first()
        .map(|byte| byte.is_ascii_alphanumeric())
        .unwrap_or(false)
        && slug
            .as_bytes()
            .last()
            .map(|byte| byte.is_ascii_alphanumeric())
            .unwrap_or(false);
    if !valid_len || !valid_chars || !valid_edges || slug.contains("--") {
        return Err(ApiError::bad_request(
            "invalid_slug",
            "URL must be 2-48 lowercase letters, digits or single hyphens, starting and ending with a letter or digit",
        ));
    }
    if RESERVED_SLUGS.contains(&slug) {
        return Err(ApiError::bad_request(
            "reserved_slug",
            "this URL is reserved by the app",
        ));
    }
    Ok(())
}

fn random_slug(rng: &mut impl Rng) -> String {
    let adjective = ADJECTIVES[rng.gen_range(0..ADJECTIVES.len())];
    let noun = NOUNS[rng.gen_range(0..NOUNS.len())];
    format!("{adjective}-{noun}-{:04}", rng.gen_range(0..10_000))
}

fn slug_exists(conn: &rusqlite::Connection, slug: &str) -> rusqlite::Result<bool> {
    let found: Option<i64> = conn
        .query_row("SELECT 1 FROM articles WHERE slug = ?1", [slug], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(found.is_some())
}

#[derive(Deserialize)]
pub struct CreateArticleBody {
    slug: Option<String>,
    visibility: Option<String>,
    pin: Option<String>,
}

/// POST /api/articles — creates an empty shared document, makes the caller its
/// Owner and returns the one-time owner token (also set as an HttpOnly cookie).
pub async fn create_article(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<CreateArticleBody>,
) -> ApiResult<Response> {
    let visibility = body
        .visibility
        .unwrap_or_else(|| "public".to_string())
        .trim()
        .to_ascii_lowercase();
    if visibility != "public" && visibility != "private" {
        return Err(ApiError::bad_request(
            "invalid_visibility",
            "visibility must be 'public' or 'private'",
        ));
    }
    let requested_slug = body
        .slug
        .map(|slug| slug.trim().to_string())
        .filter(|slug| !slug.is_empty());
    if let Some(slug) = &requested_slug {
        validate_slug(slug)?;
    }

    let pin_upgraded = body
        .pin
        .as_deref()
        .map(|pin| pin.chars().count() > 4)
        .unwrap_or(false);
    let pin_hash = if visibility == "private" {
        let pin = body.pin.unwrap_or_default();
        if !validate_pin(&pin) {
            return Err(ApiError::bad_request(
                "invalid_pin",
                "private articles require a 4-digit PIN or a 6-10 character alphanumeric password",
            ));
        }
        Some(hash_pin(pin).await?)
    } else {
        if body.pin.as_deref().is_some_and(|pin| !pin.is_empty()) {
            return Err(ApiError::bad_request(
                "pin_not_allowed",
                "a PIN can only be set on private articles",
            ));
        }
        None
    };

    let owner_token = repo::random_hex(32);
    let owner_hash = hash_owner_token(&owner_token);
    let pin_version = if visibility == "private" { 1 } else { 0 };
    let now = repo::now_secs();
    let visibility_for_db = visibility.clone();
    let owner_hash_for_db = owner_hash.clone();
    let owner_identity_id = user.id.clone();
    let actor_name = user.anon_name();
    let ip_for_log = client_ip(&headers, Some(ConnectInfo(addr)), state.config.trust_proxy);

    let article = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let slug = if let Some(slug) = requested_slug {
                if slug_exists(&tx, &slug)? {
                    return Err(ApiError::conflict(
                        "slug_taken",
                        "that URL is already taken",
                    ));
                }
                slug
            } else {
                let mut rng = rand::thread_rng();
                let mut chosen = None;
                for _ in 0..24 {
                    let candidate = random_slug(&mut rng);
                    if !slug_exists(&tx, &candidate)? {
                        chosen = Some(candidate);
                        break;
                    }
                }
                match chosen {
                    Some(slug) => slug,
                    None => loop {
                        let candidate = repo::random_hex(4);
                        if !slug_exists(&tx, &candidate)? {
                            break candidate;
                        }
                    },
                }
            };
            let id = repo::random_hex(8);
            tx.execute(
                "INSERT INTO articles (id, slug, owner_hash, visibility, pin_hash, pin_version, locked, indexable, created_at, updated_at, owner_identity_id, pin_upgraded)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 1, ?7, ?7, ?8, ?9)",
                params![
                    id,
                    slug,
                    owner_hash_for_db,
                    visibility_for_db,
                    pin_hash,
                    pin_version,
                    now,
                    owner_identity_id,
                    if pin_upgraded { 1 } else { 0 }
                ],
            )?;
            repo::create_document(&tx, &id, now)?;
            repo::add_member(&tx, &id, &owner_identity_id, now)?;
            log_event(
                &tx,
                Some(&id),
                Some(&slug),
                Some(&owner_identity_id),
                Some(&actor_name),
                Some(&ip_for_log),
                "article_created",
                "info",
                &format!("visibility={visibility}"),
            )?;
            tx.commit()?;
            Ok(Article {
                id,
                slug,
                owner_hash: Some(owner_hash),
                visibility,
                pin_hash: None,
                pin_version,
                locked: false,
                indexable: true,
                deleted_at: None,
                owner_identity_id: Some(owner_identity_id),
                pin_upgraded,
                created_at: now,
                updated_at: now,
                owner_tokens: Vec::new(),
                share_tokens: Vec::new(),
            })
        })
        .await?;

    let mut response = (
        StatusCode::CREATED,
        Json(json!({
            "ownerToken": owner_token,
            "article": article.public_dto(true, false),
        })),
    )
        .into_response();
    append_set_cookie(
        &mut response,
        owner_cookie(&article.id, &owner_token, state.config.secure_cookies),
    );
    Ok(response)
}

/// GET /api/articles/{slug}
pub async fn get_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Json<ArticleStateDto>> {
    let access = state.view_context(&slug, &user, &headers).await?;
    let article = access.article.clone();
    let document = state
        .db
        .call(move |conn| repo::load_document(conn, &article.id))
        .await?;
    if !access.article.is_private() {
        crate::routes::history::record_visit_for_article(&state, &access.article, &user.id).await;
    }
    Ok(Json(ArticleStateDto {
        article: access.public_dto(),
        me: MeDto::from(&user),
        document: DocumentSnapshotDto {
            markdown: document.content_md,
            text: document.content_text,
            updated_at: document.updated_at,
        },
    }))
}

/// POST /api/articles/{slug}/unlock — verifies the 4-digit PIN, rate limits
/// brute-force attempts and sets an access cookie bound to this browser.
#[derive(Deserialize)]
pub struct UnlockBody {
    pin: String,
}

pub async fn unlock_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<UnlockBody>,
) -> ApiResult<Response> {
    let article = state.fetch_article(&slug).await?;
    state.ensure_not_banned(&article, &user).await?;
    if is_owner_request(&article, &headers) || !article.is_private() {
        return Ok(Json(json!({ "ok": true })).into_response());
    }
    if !validate_pin(&body.pin) {
        return Err(ApiError::bad_request(
            "invalid_pin_format",
            "PIN must be 4 digits or a 6-10 character alphanumeric password",
        ));
    }

    let client = client_ip(&headers, Some(ConnectInfo(addr)), state.config.trust_proxy);
    if let Err(retry_after) = state.pin_limiter.check(&article.id, &client) {
        return Err(pin_blocked_error(retry_after));
    }
    if let Err(retry_after) = state.pin_limiter.check_global(&article.id) {
        return Err(pin_blocked_error(retry_after));
    }
    let Some(pin_hash) = article.pin_hash.clone() else {
        tracing::error!(article_id = %article.id, "private article has no PIN hash");
        return Err(ApiError::internal("private article is misconfigured"));
    };
    if !verify_pin(body.pin, pin_hash).await {
        state.pin_limiter.record_failure(&article.id, &client);
        state.pin_limiter.record_global_failure(&article.id);
        let _ = state
            .db
            .call({
                let article_id = article.id.clone();
                let slug = article.slug.clone();
                let identity_id = user.id.clone();
                let actor = user.anon_name();
                let ip = client.clone();
                move |conn| {
                    log_event(
                        conn,
                        Some(&article_id),
                        Some(&slug),
                        Some(&identity_id),
                        Some(&actor),
                        Some(&ip),
                        "pin_failed",
                        "warning",
                        "incorrect PIN/password",
                    )?;
                    Ok(())
                }
            })
            .await;
        return Err(ApiError::unauthorized("invalid_pin", "incorrect PIN"));
    }
    state.pin_limiter.record_success(&article.id, &client);
    let _ = state
        .db
        .call({
            let article_id = article.id.clone();
            let slug = article.slug.clone();
            let identity_id = user.id.clone();
            let actor = user.anon_name();
            let ip = client.clone();
            move |conn| {
                log_event(
                    conn,
                    Some(&article_id),
                    Some(&slug),
                    Some(&identity_id),
                    Some(&actor),
                    Some(&ip),
                    "pin_unlocked",
                    "info",
                    "PIN/password accepted",
                )?;
                Ok(())
            }
        })
        .await;

    if !article.locked {
        let article_id = article.id.clone();
        let identity_id = user.id.clone();
        state
            .db
            .call(move |conn| {
                repo::add_member(conn, &article_id, &identity_id, repo::now_secs())?;
                Ok(())
            })
            .await?;
    }

    let mut response = Json(json!({ "ok": true })).into_response();
    append_set_cookie(
        &mut response,
        access_cookie(&state, &article, &user, state.config.secure_cookies),
    );
    Ok(response)
}

/// POST /api/articles/{slug}/claim — claims an ownerless article (the seeded
/// /main) for the calling browser.
pub async fn claim_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let article = state.fetch_article(&slug).await?;
    state.check_view_access(&article, &user, &headers)?;
    state.ensure_not_banned(&article, &user).await?;
    if article.owner_hash.is_some() {
        return Err(ApiError::conflict(
            "already_owned",
            "this article already has an owner",
        ));
    }

    let owner_token = repo::random_hex(32);
    let owner_hash = hash_owner_token(&owner_token);
    let article_id = article.id.clone();
    let slug_for_lookup = article.slug.clone();
    let now = repo::now_secs();
    let owner_identity = user.id.clone();
    let actor = user.anon_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let updated = state
        .db
        .call(move |conn| {
            let changed = conn.execute(
                "UPDATE articles SET owner_hash = ?1, owner_identity_id = ?4, updated_at = ?2
                 WHERE id = ?3 AND owner_hash IS NULL",
                params![owner_hash, now, article_id, owner_identity],
            )?;
            if changed == 0 {
                return Err(ApiError::conflict(
                    "already_owned",
                    "this article already has an owner",
                ));
            }
            repo::add_member(conn, &article_id, &owner_identity, now)?;
            let updated = repo::find_article_by_slug(conn, &slug_for_lookup)
                .map_err(ApiError::from)?
                .ok_or_else(|| ApiError::not_found("not_found", "article not found"))?;
            log_event(
                conn,
                Some(&updated.id),
                Some(&updated.slug),
                Some(&owner_identity),
                Some(&actor),
                Some(&ip),
                "article_claimed",
                "info",
                "owner claimed article",
            )?;
            Ok(updated)
        })
        .await?;

    if let Some(room) = state.rooms.get(&updated.id) {
        room.promote_owner(&user.id);
        room.broadcast(ServerEvent::ArticleUpdated {
            article: ArticleUpdateDto {
                visibility: updated.visibility.clone(),
                locked: updated.locked,
                ownerless: false,
                indexable: updated.is_indexable(),
            },
        });
    }

    let mut response = Json(json!({
        "ownerToken": owner_token,
        "article": updated.public_dto_with_role(true, false, "owner"),
    }))
    .into_response();
    append_set_cookie(
        &mut response,
        owner_cookie(&updated.id, &owner_token, state.config.secure_cookies),
    );
    Ok(response)
}

#[derive(Deserialize)]
pub struct PatchArticleBody {
    visibility: Option<String>,
    pin: Option<String>,
    locked: Option<bool>,
    indexable: Option<bool>,
}

/// PATCH /api/articles/{slug} — Owner-only settings: visibility, PIN, lock and
/// search-engine indexing.
pub async fn patch_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<PatchArticleBody>,
) -> ApiResult<Json<serde_json::Value>> {
    let article = state.fetch_article(&slug).await?;
    if !is_owner_request(&article, &headers) {
        return Err(ApiError::forbidden(
            "owner_only",
            "only the owner can change article settings",
        ));
    }
    if body.visibility.is_none()
        && body.pin.is_none()
        && body.locked.is_none()
        && body.indexable.is_none()
    {
        return Err(ApiError::bad_request("empty_patch", "nothing to update"));
    }

    let target_visibility = match body.visibility.as_deref() {
        Some(value) if value == "public" || value == "private" => value.to_string(),
        Some(_) => {
            return Err(ApiError::bad_request(
                "invalid_visibility",
                "visibility must be 'public' or 'private'",
            ))
        }
        None => article.visibility.clone(),
    };
    let target_private = target_visibility == "private";
    let was_private = article.is_private();

    if let Some(pin) = body.pin.as_deref() {
        if !validate_pin(pin) {
            return Err(ApiError::bad_request(
                "invalid_pin",
                "PIN must be 4 digits or a 6-10 character alphanumeric password",
            ));
        }
    }
    if !target_private && body.pin.is_some() {
        return Err(ApiError::bad_request(
            "pin_not_allowed",
            "a PIN can only be set on private articles",
        ));
    }
    if target_private && !was_private && body.pin.is_none() {
        return Err(ApiError::bad_request(
            "pin_required",
            "switching to private requires a 4-digit PIN or password",
        ));
    }

    let pin_provided = body.pin.is_some();
    let pin_upgraded = if let Some(pin) = body.pin.as_deref() {
        pin.chars().count() > 4
    } else {
        article.pin_upgraded
    };
    let pin_hash = if target_private {
        match body.pin {
            Some(pin) => Some(hash_pin(pin).await?),
            None => article.pin_hash.clone(),
        }
    } else {
        None
    };

    let pin_changed = target_private && (pin_provided || !was_private);
    let pin_version = if pin_changed || (was_private && !target_private) {
        article.pin_version + 1
    } else {
        article.pin_version
    };
    let locked = body.locked.unwrap_or(article.locked);
    let indexable = body.indexable.unwrap_or(article.indexable);
    let now = repo::now_secs();

    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor_name = user.anon_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let visibility_for_row = target_visibility.clone();
    let summary = format!(
        "visibility={target_visibility} locked={locked} indexable={indexable} pinChanged={pin_changed} pinUpgraded={pin_upgraded}"
    );
    let updated = state
        .db
        .call(move |conn| {
            let changed = conn.execute(
                "UPDATE articles
                 SET visibility = ?1, pin_hash = ?2, pin_version = ?3, locked = ?4,
                     indexable = ?5, updated_at = ?6, pin_upgraded = ?8
                 WHERE id = ?7",
                params![
                    visibility_for_row,
                    pin_hash,
                    pin_version,
                    if locked { 1 } else { 0 },
                    if indexable { 1 } else { 0 },
                    now,
                    article_id,
                    if pin_upgraded { 1 } else { 0 }
                ],
            )?;
            if changed == 0 {
                return Err(ApiError::not_found("not_found", "article not found"));
            }
            let updated = repo::find_article_by_id(conn, &article_id)
                .map_err(ApiError::from)?
                .ok_or_else(|| ApiError::not_found("not_found", "article not found"))?;
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor_name),
                Some(&ip),
                if pin_provided && target_private {
                    "pin_changed"
                } else {
                    "settings_changed"
                },
                "info",
                &summary,
            )?;
            Ok(updated)
        })
        .await?;

    if let Some(room) = state.rooms.get(&updated.id) {
        if pin_changed {
            room.revoke_non_owners();
        }
        room.broadcast(ServerEvent::ArticleUpdated {
            article: ArticleUpdateDto {
                visibility: updated.visibility.clone(),
                locked: updated.locked,
                ownerless: updated.owner_hash.is_none(),
                indexable: updated.is_indexable(),
            },
        });
    }

    Ok(Json(json!({
        "article": updated.public_dto_with_role(true, false, "owner"),
    })))
}

#[derive(Deserialize)]
pub struct DeleteArticleBody {
    confirm: String,
}

/// DELETE /api/articles/{slug} — Owner-only, requires `confirm == slug`.
/// Soft-deletes the article: it disappears from every query immediately and is
/// purged together with its uploads after 30 days unless restored.
pub async fn delete_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<DeleteArticleBody>,
) -> ApiResult<StatusCode> {
    let article = state.fetch_article(&slug).await?;
    if !is_owner_request(&article, &headers) {
        return Err(ApiError::forbidden(
            "owner_only",
            "only the owner can delete this article",
        ));
    }
    if body.confirm != article.slug {
        return Err(ApiError::bad_request(
            "confirm_mismatch",
            "type the article URL to confirm deletion",
        ));
    }

    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let now = repo::now_secs();
    state
        .db
        .call(move |conn| {
            let changed = conn.execute(
                "UPDATE articles SET deleted_at = ?1, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NULL",
                params![now, article_id],
            )?;
            if changed == 0 {
                return Err(ApiError::not_found("not_found", "article not found"));
            }
            log_event(
                conn,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "article_deleted",
                "info",
                "article moved to trash",
            )?;
            Ok(())
        })
        .await?;

    state
        .rooms
        .close_article(&article.id, ServerEvent::ArticleDeleted);

    Ok(StatusCode::NO_CONTENT)
}
