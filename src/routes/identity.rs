use crate::auth::{client_ip, identity_cookie, identity_id_from_headers};
use crate::error::{ApiError, ApiResult};
use crate::models::Identity;
use crate::repo;
use crate::routes::append_set_cookie;
use crate::state::AppState;
use axum::extract::{ConnectInfo, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rand::Rng;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::json;
use std::net::SocketAddr;
use std::time::Duration;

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
    let mut rng = rand::thread_rng();
    for range in [0..10_000i64, 10_000..100_000i64] {
        for _ in 0..64 {
            let number: i64 = rng.gen_range(range.clone());
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM identities WHERE anon_number = ?1",
                    [number],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Ok(number);
            }
        }
    }
    let max: i64 = conn.query_row(
        "SELECT COALESCE(MAX(anon_number), -1) FROM identities",
        [],
        |row| row.get(0),
    )?;
    Ok(max.saturating_add(1))
}

/// POST /api/identity
///
/// Returns the signed-cookie identity when present, otherwise creates a fresh
/// `AnonNNNN` identity. The client fingerprint is cosmetic only and is never
/// accepted as proof of an existing identity.
pub async fn identify(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<IdentifyBody>,
) -> ApiResult<Response> {
    let fingerprint = normalize_fingerprint(&body.fingerprint)?;
    let signed_cookie_id = identity_id_from_headers(&state.secret, &headers);
    if signed_cookie_id.is_none() {
        let ip = client_ip(&headers, Some(ConnectInfo(addr)), state.config.trust_proxy);
        if let Err(retry_after) =
            state
                .rate_limiter
                .check(&format!("identity:{ip}"), 120, Duration::from_secs(600))
        {
            return Err(ApiError::too_many(
                "rate_limited",
                "too many new identities from this address, try again later",
            )
            .with_extra("retryAfterSecs", json!(retry_after)));
        }
    }
    let now = repo::now_secs();

    let (identity, should_set_cookie) = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;

            if let Some(id) = signed_cookie_id {
                if let Some(identity) = repo::load_identity(&tx, &id)? {
                    tx.execute(
                        "UPDATE identities SET last_seen_at = ?1 WHERE id = ?2",
                        params![now, identity.id],
                    )?;
                    tx.commit()?;
                    return Ok((identity, false));
                }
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
            identity_cookie(&state.secret, &identity.id, state.config.secure_cookies),
        );
    }
    Ok(response)
}
