pub mod admin;
pub mod articles;
pub mod collab;
pub mod device;
pub mod document;
pub mod history;
pub mod identity;
pub mod me;
pub mod native;
pub mod realtime;
pub mod static_assets;

use crate::config::{JSON_BODY_LIMIT, SNAPSHOT_BODY_LIMIT, UPLOAD_BODY_LIMIT};
use crate::state::AppState;
use axum::extract::DefaultBodyLimit;
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::{json, Value};

fn api_routes(prefix: &str) -> Router<AppState> {
    let p = |path: &str| format!("{prefix}{path}");
    Router::new()
        .route(&p("/health"), get(health))
        .route(&p("/openapi.yaml"), get(openapi_yaml))
        .route(&p("/site"), get(admin::site_info))
        .route(
            &p("/admin/login"),
            post(admin::admin_login).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(&p("/admin/logout"), post(admin::admin_logout))
        .route(&p("/admin/overview"), get(admin::admin_overview))
        .route(&p("/admin/logs"), get(admin::admin_logs))
        .route(
            &p("/admin/settings"),
            get(admin::admin_get_settings)
                .patch(admin::admin_patch_settings)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(&p("/admin/articles"), get(admin::admin_articles))
        .route(
            &p("/admin/articles/{slug}"),
            axum::routing::delete(admin::admin_delete_article)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(&p("/admin/identities"), get(admin::admin_identities))
        .route(&p("/admin/trash"), get(admin::admin_trash))
        .route(
            &p("/admin/trash/{slug}/restore"),
            post(admin::admin_restore_article),
        )
        .route(&p("/articles/{slug}/logs"), get(admin::owner_logs))
        .route(
            &p("/identity"),
            post(identity::identify).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles"),
            post(articles::create_article).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}"),
            get(articles::get_article)
                .patch(articles::patch_article)
                .delete(articles::delete_article)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/restore"),
            post(me::restore_article).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/claim"),
            post(articles::claim_article).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/unlock"),
            post(articles::unlock_article).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/attachments"),
            post(document::upload_attachment).layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/attachments/{attachment_id}"),
            get(document::get_attachment).delete(document::delete_attachment),
        )
        .route(
            &p("/articles/{slug}/native-content"),
            put(native::put_native_content).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(&p("/articles/{slug}/export"), get(document::export_article))
        .route(&p("/articles/{slug}/events"), get(realtime::sse_events))
        .route(&p("/articles/{slug}/ws"), get(realtime::ws_events))
        .route(
            &p("/articles/{slug}/snapshot"),
            post(realtime::post_snapshot).layer(DefaultBodyLimit::max(SNAPSHOT_BODY_LIMIT)),
        )
        // M3: profile, avatars, "my articles", trash
        .route(
            &p("/me/profile"),
            get(me::get_profile)
                .patch(me::patch_profile)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/me/avatar"),
            post(me::upload_avatar).layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT)),
        )
        .route(&p("/avatars/{identity_id}"), get(me::get_avatar))
        .route(
            &p("/me/device-tokens"),
            get(device::list_device_tokens).post(device::create_device_token),
        )
        .route(
            &p("/me/device-tokens/{device_id}"),
            axum::routing::delete(device::revoke_device_token),
        )
        .route(&p("/me/articles"), get(me::my_articles))
        .route(
            &p("/me/articles/{slug}"),
            axum::routing::patch(me::patch_my_article)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(&p("/me/activity"), get(me::my_activity))
        .route(&p("/me/trash"), get(me::my_trash))
        .route(&p("/trash"), get(me::my_trash))
        // M3: members, bans, edit requests
        .route(&p("/articles/{slug}/members"), get(collab::list_members))
        .route(
            &p("/articles/{slug}/members/{identity_id}"),
            axum::routing::delete(collab::remove_member),
        )
        .route(
            &p("/articles/{slug}/bans/{identity_id}"),
            axum::routing::delete(collab::unban_member),
        )
        .route(
            &p("/articles/{slug}/request-edit"),
            post(collab::request_edit).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(&p("/articles/{slug}/requests"), get(collab::list_requests))
        .route(
            &p("/articles/{slug}/requests/{identity_id}/approve"),
            post(collab::approve_request),
        )
        .route(
            &p("/articles/{slug}/requests/{identity_id}/reject"),
            post(collab::reject_request),
        )
        // M3: recovery, pairing, devices
        .route(
            &p("/articles/{slug}/recovery"),
            get(collab::recovery_status)
                .post(collab::generate_recovery)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/recovery/generate"),
            post(collab::generate_recovery).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/recover"),
            post(collab::recover_owner).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/pair"),
            post(collab::create_pair_token).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/pair"),
            post(collab::exchange_pair_token).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(&p("/articles/{slug}/devices"), get(collab::list_devices))
        .route(
            &p("/articles/{slug}/devices/{device_id}"),
            axum::routing::delete(collab::revoke_device),
        )
        // M3: share links and comments
        .route(
            &p("/articles/{slug}/shares"),
            get(collab::list_share_links)
                .post(collab::create_share_link)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/shares/{share_id}"),
            axum::routing::delete(collab::revoke_share_link),
        )
        .route(
            &p("/share"),
            post(collab::exchange_share_token).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/comments"),
            get(collab::list_comments)
                .post(collab::create_comment)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/comments/{comment_id}"),
            axum::routing::delete(collab::delete_comment),
        )
        .route(
            &p("/articles/{slug}/comments/{comment_id}/resolve"),
            post(collab::resolve_comment).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        // M3: history, stats, dynamic OG cover
        .route(
            &p("/articles/{slug}/history"),
            get(history::list_history)
                .post(history::create_snapshot)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            &p("/articles/{slug}/history/{snapshot_id}/diff"),
            get(history::diff_snapshot),
        )
        .route(
            &p("/articles/{slug}/history/{snapshot_id}/restore"),
            post(history::restore_snapshot),
        )
        .route(&p("/articles/{slug}/stats"), get(history::article_stats))
        .route(&p("/articles/{slug}/og.svg"), get(history::og_svg))
}

pub fn api_router() -> Router<AppState> {
    api_routes("/api").merge(api_routes("/api/v1"))
}

async fn openapi_yaml() -> Response {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/yaml; charset=utf-8",
        )],
        include_str!("../../docs/openapi.yaml"),
    )
        .into_response()
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "version": env!("WRITER_APP_VERSION") }))
}

/// Parses an optional JSON body, treating an empty body as `T::default()`.
pub fn parse_optional_json<T: serde::de::DeserializeOwned + Default>(
    bytes: &[u8],
) -> crate::error::ApiResult<T> {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(T::default());
    }
    serde_json::from_slice(bytes).map_err(|_| {
        crate::error::ApiError::bad_request("invalid_json", "invalid JSON request body")
    })
}

pub fn append_set_cookie(response: &mut Response, cookie: String) {
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append("set-cookie", value);
    }
}
