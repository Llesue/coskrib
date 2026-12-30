use crate::auth::identity_id_from_headers;
use crate::models::DocumentRow;
use crate::repo;
use crate::seo;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rust_embed::RustEmbed;
use serde_json::json;
use std::net::SocketAddr;

#[derive(RustEmbed)]
#[folder = "web/dist/"]
struct Assets;

fn content_type(path: &str) -> &'static str {
    let extension = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match extension.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "webmanifest" => "application/manifest+json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "wasm" => "application/wasm",
        "map" => "application/json",
        _ => "application/octet-stream",
    }
}

fn asset_response(path: &str) -> Option<Response> {
    let file = Assets::get(path)?;
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    };
    let mut response = Response::new(Body::from(file.data.into_owned()));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(path)),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    Some(response)
}

/// Injects server-generated head tags and body into the Vite-built
/// `index.html` template. Markers: `<title>Coskrib</title>` and
/// `<div id="root"></div>`.
pub fn build_shell(head: &str, root: &str) -> Option<String> {
    let file = Assets::get("index.html")?;
    let template = String::from_utf8_lossy(&file.data);
    let with_head = template.replace("<title>Coskrib</title>", head);
    let with_root = with_head.replace(
        "<div id=\"root\"></div>",
        &format!("<div id=\"root\">{root}</div>"),
    );
    Some(with_root)
}

fn internal_error(message: &str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        message.to_string(),
    )
        .into_response()
}

fn api_not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": "not_found", "message": "API route not found" })),
    )
        .into_response()
}

fn shell_response(status: StatusCode, head: &str, root: &str) -> Response {
    match build_shell(head, root) {
        Some(html) => seo::html_response(status, html),
        None => internal_error("frontend is not built"),
    }
}

/// Page fallback: serves embedded assets, real SSR HTML for public articles and
/// SPA shells for the interactive routes. Unknown API paths get JSON 404s and
/// unknown pages get a real 404 status.
pub async fn page_handler(
    State(state): State<AppState>,
    uri: Uri,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Response {
    let path = uri.path();
    if path == "/api" || path.starts_with("/api/") {
        return api_not_found();
    }

    let trimmed = path.trim_start_matches('/');
    if trimmed.starts_with("assets/") || (trimmed.contains('.') && !trimmed.ends_with('/')) {
        return match asset_response(trimmed) {
            Some(response) => response,
            None => (StatusCode::NOT_FOUND, "Not found").into_response(),
        };
    }

    let normalized = trimmed.trim_end_matches('/');
    if normalized == "new" {
        let mut response = shell_response(StatusCode::OK, &seo::new_page_head(), "");
        seo::noindex_header(&mut response);
        return response;
    }
    if normalized == "privacy" {
        return shell_response(StatusCode::OK, &seo::privacy_head(), &seo::privacy_body());
    }
    if normalized == "admin" {
        let mut response = shell_response(StatusCode::OK, &seo::admin_head(), "");
        seo::noindex_header(&mut response);
        return response;
    }
    if normalized == "me" {
        let mut response = shell_response(StatusCode::OK, &seo::me_head(), "");
        seo::noindex_header(&mut response);
        return response;
    }
    if normalized.is_empty() || normalized.contains('/') {
        let mut response = shell_response(
            StatusCode::NOT_FOUND,
            &seo::not_found_head(),
            &seo::not_found_body(),
        );
        seo::noindex_header(&mut response);
        return response;
    }

    let slug = normalized.to_string();
    let lookup = {
        let slug = slug.clone();
        state
            .db
            .call(move |conn| {
                let article = repo::find_article_by_slug(conn, &slug)?;
                let Some(article) = article else {
                    return Ok(None);
                };
                let document = repo::find_document(conn, &article.id)?;
                Ok(Some((article, document)))
            })
            .await
    };

    let (article, document) = match lookup {
        Ok(Some(found)) => found,
        Ok(None) => {
            let mut response = shell_response(
                StatusCode::NOT_FOUND,
                &seo::not_found_head(),
                &seo::not_found_body(),
            );
            seo::noindex_header(&mut response);
            return response;
        }
        Err(err) => {
            tracing::error!(error = %err, "failed to load article for page render");
            return internal_error("failed to render page");
        }
    };

    if article.is_private() {
        let mut response = shell_response(StatusCode::OK, &seo::private_page_head(), "");
        seo::noindex_header(&mut response);
        return response;
    }

    let document = document.unwrap_or(DocumentRow {
        state: vec![0, 0],
        content_md: String::new(),
        content_text: String::new(),
        updated_at: article.updated_at,
        generation: 0,
        snapshot_version: 0,
        state_version: 0,
    });
    let visitor_key =
        identity_id_from_headers(&state.secret, &headers).unwrap_or_else(|| addr.ip().to_string());
    crate::routes::history::record_visit_for_article(&state, &article, &visitor_key).await;
    let base = seo::base_url(&state, &headers);
    let page = seo::render_public_page(&article, &document, &base);
    let mut response = shell_response(StatusCode::OK, &page.head, &page.body);
    if !article.is_indexable() {
        seo::noindex_header(&mut response);
    }
    response
}
