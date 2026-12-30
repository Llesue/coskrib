use crate::auth::{hash_owner_token, CurrentUser};
use crate::error::{ApiError, ApiResult};
use crate::repo;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub struct CreateDeviceTokenBody {
    label: Option<String>,
}

fn device_label(headers: &HeaderMap, fallback: Option<&str>) -> String {
    let raw = fallback
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            headers
                .get(axum::http::header::USER_AGENT)
                .and_then(|value| value.to_str().ok())
                .map(|value| value.chars().take(48).collect::<String>())
        })
        .unwrap_or_else(|| "设备令牌".to_string());
    raw.chars().filter(|ch| !ch.is_control()).take(64).collect()
}

/// POST /api/me/device-tokens — creates a per-identity bearer token for native
/// or automated clients. The plaintext token is returned only once.
pub async fn create_device_token(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<CreateDeviceTokenBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let token = repo::random_hex(32);
    let token_hash = hash_owner_token(&token);
    let id = repo::random_hex(8);
    let label = device_label(&headers, body.label.as_deref());
    let identity_id = user.id.clone();
    let now = repo::now_secs();
    let id_db = id.clone();
    let hash_db = token_hash.clone();
    let label_db = label.clone();
    state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT INTO device_tokens (id, identity_id, token_hash, label, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id_db, identity_id, hash_db, label_db, now],
            )?;
            Ok(())
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "token": token,
            "label": label,
            "createdAt": now,
            "note": "保存此令牌；它只显示一次"
        })),
    ))
}

pub async fn list_device_tokens(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Value>> {
    let identity_id = user.id.clone();
    let tokens = state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, label, created_at, last_seen_at, revoked_at
                 FROM device_tokens WHERE identity_id = ?1
                 ORDER BY created_at DESC LIMIT 100",
            )?;
            let rows = stmt
                .query_map([identity_id], |row| {
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "label": row.get::<_, String>(1)?,
                        "createdAt": row.get::<_, i64>(2)?,
                        "lastSeenAt": row.get::<_, Option<i64>>(3)?,
                        "revokedAt": row.get::<_, Option<i64>>(4)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    Ok(Json(json!({ "tokens": tokens })))
}

pub async fn revoke_device_token(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(device_id): Path<String>,
) -> ApiResult<StatusCode> {
    let identity_id = user.id.clone();
    state
        .db
        .call(move |conn| {
            let changed = conn.execute(
                "UPDATE device_tokens SET revoked_at = ?1
                 WHERE id = ?2 AND identity_id = ?3 AND revoked_at IS NULL",
                params![repo::now_secs(), device_id, identity_id],
            )?;
            if changed == 0 {
                return Err(ApiError::not_found(
                    "device_token_not_found",
                    "device token not found",
                ));
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
