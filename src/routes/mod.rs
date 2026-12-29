pub mod articles;
pub mod document;
pub mod identity;
pub mod realtime;
pub mod static_assets;

use crate::config::{JSON_BODY_LIMIT, UPLOAD_BODY_LIMIT};
use crate::state::AppState;
use axum::extract::DefaultBodyLimit;
use axum::http::HeaderValue;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/api/health", get(health))
        .route(
            "/api/identity",
            post(identity::identify).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            "/api/articles",
            post(articles::create_article).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            "/api/articles/{slug}",
            get(articles::get_article)
                .patch(articles::patch_article)
                .delete(articles::delete_article)
                .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            "/api/articles/{slug}/claim",
            post(articles::claim_article).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            "/api/articles/{slug}/unlock",
            post(articles::unlock_article).layer(DefaultBodyLimit::max(JSON_BODY_LIMIT)),
        )
        .route(
            "/api/articles/{slug}/attachments",
            post(document::upload_attachment).layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/api/articles/{slug}/attachments/{attachment_id}",
            get(document::get_attachment).delete(document::delete_attachment),
        )
        .route("/api/articles/{slug}/export", get(document::export_article))
        .route("/api/articles/{slug}/events", get(realtime::sse_events))
        .route("/api/articles/{slug}/ws", get(realtime::ws_events))
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "version": env!("WRITER_APP_VERSION") }))
}

pub fn append_set_cookie(response: &mut Response, cookie: String) {
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append("set-cookie", value);
    }
}
