use crate::auth::{cookie_value, identity_cookie, IDENTITY_COOKIE};
use crate::error::{ApiError, ApiResult};
use crate::models::Identity;
use crate::repo;
use crate::routes::append_set_cookie;
use crate::state::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rand::seq::SliceRandom;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct IdentifyBody {
    fingerprint: String,
}

fn normalize_fingerprint(raw: &str) -> ApiResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    let valid_len = (16..=128).contains(&value.len());
    let valid_chars = value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if valid_len && valid_chars {
        Ok(value)
    } else {
        Err(ApiError::bad_request(
            "invalid_fingerprint",
            "fingerprint must be 16-128 characters of [a-z0-9_-]",
        ))
    }
}

fn allocate_anon_number(conn: &rusqlite::Connection) -> ApiResult<i64> {
    let mut stmt = conn.prepare("SELECT anon_number FROM identities")?;
    let used: std::collections::HashSet<i64> = stmt
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<Result<_, _>>()?;
    let mut free: Vec<i64> = (0..10_000)
        .filter(|number| !used.contains(number))
        .collect();
    if free.is_empty() {
        free = (10_000..100_000)
            .filter(|number| !used.contains(number))
            .collect();
    }
    let mut rng = rand::thread_rng();
    free.choose(&mut rng)
        .copied()
        .ok_or_else(|| ApiError::internal("no anonymous numbers left"))
}

/// POST /api/identity
///
/// Maps a browser fingerprint hash to a stable `AnonNNNN` number and sets an
/// HttpOnly identity cookie. Repeating the call with the cookie keeps the same
/// identity even if the fingerprint changes; clearing cookies falls back to the
/// fingerprint mapping.
pub async fn identify(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<IdentifyBody>,
) -> ApiResult<Response> {
    let fingerprint = normalize_fingerprint(&body.fingerprint)?;
    let cookie_id = cookie_value(&headers, IDENTITY_COOKIE);
    let now = repo::now_secs();

    let (identity, should_set_cookie) = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;

            if let Some(id) = cookie_id {
                if let Some(identity) = repo::load_identity(&tx, &id)? {
                    tx.execute(
                        "UPDATE identities SET last_seen_at = ?1 WHERE id = ?2",
                        params![now, identity.id],
                    )?;
                    // Keep the fingerprint mapping fresh for browsers whose
                    // fingerprint drifted slightly between sessions.
                    let fp_owner: Option<String> = tx
                        .query_row(
                            "SELECT id FROM identities WHERE fingerprint = ?1",
                            [&fingerprint],
                            |row| row.get(0),
                        )
                        .optional()?;
                    if fp_owner.is_none() {
                        tx.execute(
                            "UPDATE identities SET fingerprint = ?1 WHERE id = ?2",
                            params![fingerprint, identity.id],
                        )?;
                    }
                    tx.commit()?;
                    return Ok((identity, false));
                }
            }

            if let Some(identity) = repo::load_identity_by_fingerprint(&tx, &fingerprint)? {
                tx.execute(
                    "UPDATE identities SET last_seen_at = ?1 WHERE id = ?2",
                    params![now, identity.id],
                )?;
                tx.commit()?;
                return Ok((identity, true));
            }

            let anon_number = allocate_anon_number(&tx)?;
            let id = repo::random_hex(16);
            tx.execute(
                "INSERT INTO identities (id, fingerprint, anon_number, created_at, last_seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![id, fingerprint, anon_number, now],
            )?;
            tx.commit()?;
            Ok((
                Identity {
                    id,
                    anon_number,
                    nickname: None,
                    avatar_key: None,
                },
                true,
            ))
        })
        .await?;

    let mut response = Json(json!({
        "anonName": identity.anon_name(),
        "anonNumber": identity.anon_number,
        "nickname": identity.nickname,
        "avatarUrl": identity.avatar_url(),
    }))
    .into_response();
    if should_set_cookie {
        append_set_cookie(
            &mut response,
            identity_cookie(&identity.id, state.config.secure_cookies),
        );
    }
    Ok(response)
}
