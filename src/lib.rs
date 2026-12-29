pub mod auth;
pub mod config;
pub mod crdt;
pub mod db;
pub mod error;
pub mod markdown;
pub mod models;
pub mod realtime;
pub mod repo;
pub mod routes;
pub mod seo;
pub mod state;

use crate::auth::PinRateLimiter;
use crate::config::Config;
use crate::db::Db;
use crate::realtime::RoomManager;
use crate::state::AppState;
use axum::extract::{DefaultBodyLimit, Request};
use axum::middleware::{self, Next};
use axum::response::{Redirect, Response};
use axum::routing::get;
use axum::Router;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

/// Opens the database, loads/creates the app secret and assembles shared state.
pub async fn build_state(
    config: Config,
) -> Result<AppState, Box<dyn std::error::Error + Send + Sync>> {
    std::fs::create_dir_all(&config.data_dir)?;
    config.ensure_dirs()?;
    let db = Db::open(&config)?;
    let secret = db
        .call(|conn| crate::db::load_or_create_secret(conn))
        .await?;
    Ok(AppState {
        db,
        rooms: Arc::new(RoomManager::new()),
        config: Arc::new(config),
        secret,
        pin_limiter: Arc::new(PinRateLimiter::new()),
    })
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
        .with_state(state)
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    seo::set_security_headers(&mut response);
    response
}

/// Periodically removes uploads that are older than 24 hours and no longer
/// referenced by the document's persisted Markdown snapshot.
pub fn spawn_background_tasks(state: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        loop {
            cleanup_orphan_attachments(&state).await;
            tokio::time::sleep(Duration::from_secs(3600)).await;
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

/// Runs the HTTP server until Ctrl-C / SIGTERM.
pub async fn serve(config: Config) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let state = build_state(config.clone()).await?;
    spawn_background_tasks(state.clone());
    let app = build_app(state);
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    let local_addr = listener.local_addr()?;
    tracing::info!(%local_addr, "writer listening on http://{local_addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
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
}
