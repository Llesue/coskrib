pub mod audit;
pub mod auth;
pub mod config;
pub mod crdt;
pub mod db;
pub mod error;
pub mod markdown;
pub mod models;
pub mod native_doc;
pub mod realtime;
pub mod repo;
pub mod routes;
pub mod seo;
pub mod state;
pub mod zip;

use crate::auth::{ActionLimiter, PinRateLimiter};
use crate::config::Config;
use crate::db::Db;
use crate::realtime::RoomManager;
use crate::state::AppState;
use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{header, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Json, Router};
use std::future::IntoFuture;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

/// Opens the database, loads/creates the app secret and assembles shared state.
pub async fn build_state(
    config: Config,
) -> Result<AppState, Box<dyn std::error::Error + Send + Sync>> {
    std::fs::create_dir_all(&config.data_dir)?;
    config.ensure_dirs()?;
    migrate_legacy_derivatives(&config)?;
    let db = Db::open(&config)?;
    let secret = db
        .call(|conn| crate::db::load_or_create_secret(conn))
        .await?;
    let (shutdown, _) = tokio::sync::watch::channel(false);
    Ok(AppState {
        db,
        rooms: Arc::new(RoomManager::new()),
        config: Arc::new(config),
        secret,
        pin_limiter: Arc::new(PinRateLimiter::new()),
        rate_limiter: Arc::new(ActionLimiter::new()),
        image_semaphore: Arc::new(tokio::sync::Semaphore::new(1)),
        zip_semaphore: Arc::new(tokio::sync::Semaphore::new(1)),
        shutdown: Arc::new(shutdown),
    })
}

/// Moves legacy `.thumb.webp` / `.preview.webp` files from `uploads/` into
/// `.cache/`, preserving the per-article layout.
fn migrate_legacy_derivatives(config: &Config) -> std::io::Result<()> {
    let uploads = config.uploads_dir();
    if !uploads.exists() {
        return Ok(());
    }
    let cache = config.cache_dir();
    for article_entry in std::fs::read_dir(&uploads)? {
        let article_entry = article_entry?;
        if !article_entry.file_type()?.is_dir() {
            continue;
        }
        let article_name = article_entry.file_name();
        if article_name == "avatars" {
            continue;
        }
        let article_path = article_entry.path();
        for file_entry in std::fs::read_dir(&article_path)? {
            let file_entry = file_entry?;
            if !file_entry.file_type()?.is_file() {
                continue;
            }
            let file_name = file_entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            if !name.ends_with(".thumb.webp") && !name.ends_with(".preview.webp") {
                continue;
            }
            let target_dir = cache.join(&article_name);
            std::fs::create_dir_all(&target_dir)?;
            let target = target_dir.join(&file_name);
            if target.exists() {
                let _ = std::fs::remove_file(file_entry.path());
                continue;
            }
            if std::fs::rename(file_entry.path(), &target).is_err() {
                std::fs::copy(file_entry.path(), &target)?;
                let _ = std::fs::remove_file(file_entry.path());
            }
        }
    }
    Ok(())
}

pub fn build_app(state: AppState) -> Router {
    Router::new()
        .merge(routes::api_router())
        .route("/", get(|| async { Redirect::to("/main") }))
        .route("/robots.txt", get(seo::robots_txt))
        .route("/sitemap.xml", get(seo::sitemap_xml))
        .route(
            "/favicon.ico",
            get(|| async { Redirect::permanent("/favicon.svg") }),
        )
        .fallback(routes::static_assets::page_handler)
        .layer(DefaultBodyLimit::max(config::UPLOAD_BODY_LIMIT))
        .layer(middleware::from_fn(security_headers))
        .layer(middleware::from_fn(origin_guard))
        .with_state(state)
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    seo::set_security_headers(&mut response);
    response
}

fn origin_authority(origin: &str) -> Option<String> {
    let (_, rest) = origin.split_once("://")?;
    let authority = rest.split('/').next()?.trim();
    if authority.is_empty() {
        None
    } else {
        Some(authority.to_ascii_lowercase())
    }
}

/// Same-origin guard for mutating API requests and realtime handshakes.
/// Requests without Origin (CLI, native clients, tests) remain allowed; any
/// browser Origin must match the request Host.
async fn origin_guard(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let guarded = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS)
        || path.ends_with("/ws")
        || path.ends_with("/events");
    if guarded {
        if let Some(origin) = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
        {
            let host = request
                .headers()
                .get(header::HOST)
                .and_then(|value| value.to_str().ok())
                .map(|value| value.trim().to_ascii_lowercase());
            let allowed = matches!(
                (origin_authority(origin), host),
                (Some(origin_host), Some(request_host)) if origin_host == request_host
            );
            if !allowed {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "error": "origin_forbidden",
                        "message": "cross-site request blocked"
                    })),
                )
                    .into_response();
            }
        }
    }
    next.run(request).await
}

const ROOM_IDLE_TTL_SECS: u64 = 30 * 60;

/// Periodically removes uploads that are older than 24 hours and no longer
/// referenced by the document's persisted Markdown snapshot.
pub fn spawn_background_tasks(state: AppState) {
    let cleanup_state = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        loop {
            cleanup_orphan_attachments(&cleanup_state).await;
            purge_deleted_articles(&cleanup_state, repo::now_secs() - 30 * 24 * 60 * 60).await;
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
    let sweep_state = state;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            let evicted = sweep_state
                .rooms
                .sweep_idle(&sweep_state.db, ROOM_IDLE_TTL_SECS)
                .await;
            if evicted > 0 {
                tracing::info!(evicted, "evicted idle document rooms");
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

async fn cleanup_orphan_attachments(state: &AppState) {
    let cutoff = repo::now_secs() - 24 * 60 * 60;
    let rows = state
        .db
        .call(move |conn| repo::list_old_attachments(conn, cutoff).map_err(Into::into))
        .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(err) => {
            tracing::warn!(error = %err, "failed to list old attachments for cleanup");
            return;
        }
    };
    for (id, article_id, storage_key, content_md) in rows {
        if content_md.contains(&id) {
            continue;
        }
        let id_for_db = id.clone();
        let deleted = state
            .db
            .call(move |conn| {
                conn.execute("DELETE FROM attachments WHERE id = ?1", [&id_for_db])?;
                Ok(())
            })
            .await;
        if let Err(err) = deleted {
            tracing::warn!(error = %err, "failed to delete orphaned attachment row");
            continue;
        }
        routes::document::remove_upload_files(state, &article_id, &[storage_key]).await;
    }
}

/// Permanently removes soft-deleted articles whose `deleted_at` is older than
/// `cutoff` (normally 30 days ago), including their upload directory and
/// cascaded rows (documents, attachments, snapshots, comments, shares, ...).
pub async fn purge_deleted_articles(state: &AppState, cutoff: i64) -> usize {
    let rows = state
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id FROM articles WHERE deleted_at IS NOT NULL AND deleted_at < ?1",
            )?;
            let ids = stmt
                .query_map([cutoff], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut removed = Vec::new();
            for id in ids {
                let changed = conn.execute(
                    "DELETE FROM articles WHERE id = ?1 AND deleted_at IS NOT NULL",
                    [&id],
                )?;
                if changed > 0 {
                    removed.push(id);
                }
            }
            // Expired or already-consumed one-time pairing tokens.
            let _ = conn.execute(
                "DELETE FROM pair_tokens WHERE expires_at < ?1 OR used_at IS NOT NULL",
                [repo::now_secs() - 24 * 60 * 60],
            );
            Ok(removed)
        })
        .await;
    let ids = match rows {
        Ok(ids) => ids,
        Err(err) => {
            tracing::warn!(error = %err, "failed to purge expired trash articles");
            return 0;
        }
    };
    for article_id in &ids {
        for dir in [
            state.config.uploads_dir().join(article_id),
            state.config.cache_dir().join(article_id),
        ] {
            match tokio::fs::remove_dir_all(&dir).await {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    tracing::warn!(error = %err, "failed to remove purged uploads directory")
                }
            }
        }
    }
    ids.len()
}

/// Runs the HTTP server until Ctrl-C / SIGTERM.
pub async fn serve(config: Config) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let state = build_state(config.clone()).await?;
    spawn_background_tasks(state.clone());
    let app = build_app(state.clone());
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    let local_addr = listener.local_addr()?;
    tracing::info!(%local_addr, "writer listening on http://{local_addr}");
    let mut shutdown_rx = state.shutdown.subscribe();
    let mut serve = Box::pin(
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            wait_shutdown(&mut shutdown_rx).await;
        })
        .into_future(),
    );
    let mut signal = Box::pin(shutdown_signal(state.clone()));
    let result = tokio::select! {
        result = serve.as_mut() => result,
        _ = signal.as_mut() => {
            match tokio::time::timeout(Duration::from_secs(8), serve.as_mut()).await {
                Ok(result) => result,
                Err(_) => {
                    tracing::warn!("graceful shutdown timed out; closing remaining connections");
                    Ok(())
                }
            }
        }
    };
    state.rooms.flush_all(&state.db).await;
    result.map_err(Into::into)
}

async fn wait_shutdown(rx: &mut tokio::sync::watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
}

async fn shutdown_signal(state: AppState) {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            tracing::warn!(error = %err, "failed to listen for Ctrl-C");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(err) => {
                tracing::warn!(error = %err, "failed to listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    let _ = state.shutdown.send_replace(true);
}
