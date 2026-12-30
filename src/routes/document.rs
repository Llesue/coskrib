use crate::auth::{identity_id_from_headers, CurrentUser};
use crate::config::{MAX_ATTACHMENT_DIMENSION, MAX_ATTACHMENT_PIXELS, MAX_UPLOAD_BYTES};
use crate::error::{ApiError, ApiResult};
use crate::models::{AttachmentDto, Identity};
use crate::repo;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rusqlite::params;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::io::Cursor;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

const THUMB_SIZE: u32 = 96;
const PREVIEW_MAX: u32 = 1600;
const MAX_ATTACHMENTS_PER_ARTICLE: usize = 200;
const MAX_ARTICLE_ATTACHMENT_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ZIP_ATTACHMENTS: usize = 100;
const MAX_ZIP_TOTAL_BYTES: u64 = 64 * 1024 * 1024;

struct ProcessedImage {
    extension: &'static str,
    mime: &'static str,
    width: u32,
    height: u32,
    original: Vec<u8>,
    thumb: Vec<u8>,
    preview: Vec<u8>,
}

fn encode_webp(image: &image::DynamicImage) -> ApiResult<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, image::ImageFormat::WebP)
        .map_err(|_| ApiError::internal("failed to encode image preview"))?;
    Ok(cursor.into_inner())
}

/// Decodes the upload under strict resource limits, strips metadata by
/// re-encoding (except GIF, where animation must be preserved), and produces
/// tiny square thumbnails plus a bounded WebP preview for the lightbox.
fn process_image(bytes: &[u8]) -> ApiResult<ProcessedImage> {
    let format = image::guess_format(bytes).map_err(|_| {
        ApiError::bad_request(
            "invalid_image_type",
            "only PNG, JPEG, GIF and WebP images are allowed",
        )
    })?;
    let (extension, mime) = match format {
        image::ImageFormat::Png => ("png", "image/png"),
        image::ImageFormat::Jpeg => ("jpg", "image/jpeg"),
        image::ImageFormat::Gif => ("gif", "image/gif"),
        image::ImageFormat::WebP => ("webp", "image/webp"),
        _ => {
            return Err(ApiError::bad_request(
                "invalid_image_type",
                "only PNG, JPEG, GIF and WebP images are allowed",
            ))
        }
    };
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    limits.max_image_width = Some(MAX_ATTACHMENT_DIMENSION);
    limits.max_image_height = Some(MAX_ATTACHMENT_DIMENSION);
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits.clone());
    let (width, height) = reader.into_dimensions().map_err(|_| {
        ApiError::bad_request("invalid_image", "image file is corrupted or unreadable")
    })?;
    let pixels = width as u64 * height as u64;
    if width == 0
        || height == 0
        || width > MAX_ATTACHMENT_DIMENSION
        || height > MAX_ATTACHMENT_DIMENSION
        || pixels > MAX_ATTACHMENT_PIXELS
    {
        return Err(ApiError::bad_request(
            "image_too_large",
            "image dimensions exceed the limit (10000 px per side, 40 megapixels)",
        ));
    }
    let mut decode_reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    decode_reader.limits(limits);
    let image = decode_reader.decode().map_err(|_| {
        ApiError::bad_request("invalid_image", "image file is corrupted or unreadable")
    })?;

    let original = match format {
        image::ImageFormat::Gif => bytes.to_vec(),
        image::ImageFormat::Jpeg => {
            let mut out = Vec::new();
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88);
            encoder
                .encode_image(&image.to_rgb8())
                .map_err(|_| ApiError::internal("failed to re-encode image"))?;
            out
        }
        image::ImageFormat::Png => {
            let mut cursor = Cursor::new(Vec::new());
            image
                .write_to(&mut cursor, image::ImageFormat::Png)
                .map_err(|_| ApiError::internal("failed to re-encode image"))?;
            cursor.into_inner()
        }
        _ => encode_webp(&image)?,
    };

    let thumb_image = image.resize_to_fill(
        THUMB_SIZE,
        THUMB_SIZE,
        image::imageops::FilterType::Lanczos3,
    );
    let thumb = encode_webp(&thumb_image)?;
    let preview_image = if image.width() > PREVIEW_MAX || image.height() > PREVIEW_MAX {
        image.resize(
            PREVIEW_MAX,
            PREVIEW_MAX,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        image.clone()
    };
    let preview = encode_webp(&preview_image)?;

    Ok(ProcessedImage {
        extension,
        mime,
        width,
        height,
        original,
        thumb,
        preview,
    })
}

/// Processes an avatar upload: same strict validation as attachments, then a
/// small 256px square WebP with metadata stripped by re-encoding.
pub fn process_avatar(bytes: &[u8]) -> ApiResult<Vec<u8>> {
    let processed = process_image(bytes)?;
    let decoded = image::load_from_memory_with_format(&processed.preview, image::ImageFormat::WebP)
        .map_err(|_| ApiError::internal("failed to decode avatar preview"))?;
    let square = decoded.resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3);
    encode_webp(&square)
}

fn referer_host(referer: &str) -> Option<String> {
    let (_, rest) = referer.split_once("://")?;
    let authority = rest.split('/').next()?.trim();
    if authority.is_empty() {
        return None;
    }
    Some(authority.to_ascii_lowercase())
}

/// Blocks third-party hotlinking while allowing same-origin pages, direct
/// navigation/downloads and crawlers that send no Referer.
fn hotlink_denied(headers: &HeaderMap) -> bool {
    if headers
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.eq_ignore_ascii_case("cross-site"))
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(referer) = headers
        .get(header::REFERER)
        .and_then(|value| value.to_str().ok())
    {
        if let Some(ref_host) = referer_host(referer) {
            if let Some(host) = headers
                .get(header::HOST)
                .and_then(|value| value.to_str().ok())
            {
                if !ref_host.eq_ignore_ascii_case(host.trim()) {
                    return true;
                }
            }
        }
    }
    false
}

fn upload_error(err: axum::extract::multipart::MultipartError) -> ApiError {
    if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::payload_too_large(format!(
            "image is larger than the {} MB limit",
            MAX_UPLOAD_BYTES / (1024 * 1024)
        ))
    } else {
        ApiError::bad_request(
            "invalid_multipart",
            format!("invalid upload: {}", err.body_text()),
        )
    }
}

/// POST /api/articles/{slug}/attachments — multipart upload (`file` field).
pub async fn upload_attachment(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> ApiResult<Response> {
    let access = state.authorize_edit(&slug, &user, &headers).await?;
    let article = access.article;
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&format!("upload:{}", user.id), 60, Duration::from_secs(600))
    {
        return Err(
            ApiError::too_many("rate_limited", "too many uploads, try again later")
                .with_extra("retryAfterSecs", json!(retry_after)),
        );
    }

    let mut uploaded: Option<Vec<u8>> = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => return Err(upload_error(err)),
        };
        if field.name() != Some("file") {
            continue;
        }
        let bytes = field.bytes().await.map_err(upload_error)?;
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(ApiError::payload_too_large(format!(
                "image is larger than the {} MB limit",
                MAX_UPLOAD_BYTES / (1024 * 1024)
            )));
        }
        uploaded = Some(bytes.to_vec());
        break;
    }
    let Some(bytes) = uploaded else {
        return Err(ApiError::bad_request(
            "missing_file",
            "multipart field 'file' is required",
        ));
    };
    if bytes.is_empty() {
        return Err(ApiError::bad_request("empty_file", "the image is empty"));
    }

    let article_id_for_quota = article.id.clone();
    state
        .db
        .call(move |conn| {
            let (count, total): (i64, i64) = conn.query_row(
                "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM attachments WHERE article_id = ?1",
                [&article_id_for_quota],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            if count as usize >= MAX_ATTACHMENTS_PER_ARTICLE
                || total as u64 >= MAX_ARTICLE_ATTACHMENT_BYTES
            {
                return Err(ApiError::payload_too_large(
                    "article attachment quota exceeded",
                ));
            }
            Ok(())
        })
        .await?;
    let processed = {
        let _permit = state
            .image_semaphore
            .acquire()
            .await
            .map_err(|_| ApiError::internal("image processor unavailable"))?;
        tokio::task::spawn_blocking(move || process_image(&bytes)).await??
    };
    let attachment_id = repo::random_hex(8);
    let short_name = format!("image-{}.{}", &attachment_id[..8], processed.extension);
    let storage_key = format!("{}/{}.{}", article.id, attachment_id, processed.extension);
    let thumb_key = format!("{}/{}.thumb.webp", article.id, attachment_id);
    let preview_key = format!("{}/{}.preview.webp", article.id, attachment_id);
    let article_dir = state.config.uploads_dir().join(&article.id);
    let cache_article_dir = state.config.cache_dir().join(&article.id);
    tokio::fs::create_dir_all(&article_dir).await?;
    tokio::fs::create_dir_all(&cache_article_dir).await?;
    let original_path = article_dir.join(format!("{}.{}", attachment_id, processed.extension));
    let thumb_path = cache_article_dir.join(format!("{}.thumb.webp", attachment_id));
    let preview_path = cache_article_dir.join(format!("{}.preview.webp", attachment_id));
    tokio::fs::write(&original_path, &processed.original).await?;
    tokio::fs::write(&thumb_path, &processed.thumb).await?;
    tokio::fs::write(&preview_path, &processed.preview).await?;

    let dto = AttachmentDto {
        url: repo::attachment_url(&article.slug, &attachment_id),
        id: attachment_id.clone(),
        filename: short_name,
        mime: processed.mime.to_string(),
        width: processed.width,
        height: processed.height,
        size_bytes: processed.original.len() as u32,
    };

    let insert_result = {
        let dto = dto.clone();
        let article_id = article.id.clone();
        let uploader_id = user.id.clone();
        let storage_key = storage_key.clone();
        let thumb_key = thumb_key.clone();
        let preview_key = preview_key.clone();
        state
            .db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO attachments
                     (id, article_id, uploader_id, filename, mime, size_bytes, width, height, storage_key, created_at, thumb_key, preview_key)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        dto.id,
                        article_id,
                        uploader_id,
                        dto.filename,
                        dto.mime,
                        dto.size_bytes,
                        dto.width,
                        dto.height,
                        storage_key,
                        repo::now_secs(),
                        thumb_key,
                        preview_key
                    ],
                )?;
                Ok(())
            })
            .await
    };
    if let Err(err) = insert_result {
        let _ = tokio::fs::remove_file(&original_path).await;
        let _ = tokio::fs::remove_file(&thumb_path).await;
        let _ = tokio::fs::remove_file(&preview_path).await;
        return Err(err);
    }

    Ok((StatusCode::CREATED, Json(dto)).into_response())
}

#[derive(Deserialize)]
pub struct MediaQuery {
    download: Option<String>,
    variant: Option<String>,
}

/// Resolves the browser identity from the cookie for routes where it is only
/// required for private articles (public media must be fetchable by social
/// crawlers and search engines without cookies).
async fn optional_identity(state: &AppState, headers: &HeaderMap) -> Option<Identity> {
    let id = identity_id_from_headers(&state.secret, headers)?;
    state
        .db
        .call(move |conn| Ok(repo::load_identity(conn, &id)?))
        .await
        .ok()
        .flatten()
}

/// GET /api/articles/{slug}/attachments/{attachment_id} — serves the original
/// image. Public articles are readable without cookies (so crawlers and link
/// previews work); private articles require PIN-authenticated access.
pub async fn get_attachment(
    State(state): State<AppState>,
    Path((slug, attachment_id)): Path<(String, String)>,
    headers: HeaderMap,
    Query(query): Query<MediaQuery>,
) -> ApiResult<Response> {
    let article = state.fetch_article(&slug).await?;
    if article.is_private() {
        let Some(identity) = optional_identity(&state, &headers).await else {
            return Err(ApiError::unauthorized(
                "identity_required",
                "browser identity is not initialized",
            ));
        };
        state.check_view_access(&article, &identity, &headers)?;
        state.ensure_not_banned(&article, &identity).await?;
    }
    if hotlink_denied(&headers) {
        return Err(ApiError::forbidden(
            "hotlink_blocked",
            "image hotlinking from other sites is not allowed",
        ));
    }

    let article_id = article.id.clone();
    let lookup_id = attachment_id.clone();
    let slug_for_lookup = article.slug.clone();
    let attachment = state
        .db
        .call(move |conn| {
            repo::find_attachment(conn, &article_id, &lookup_id, &slug_for_lookup)
                .map_err(ApiError::from)?
                .ok_or_else(|| ApiError::not_found("attachment_not_found", "attachment not found"))
        })
        .await?;

    let variant = query.variant.as_deref().unwrap_or("original");
    let (key, content_type) = match variant {
        "thumb" if attachment.thumb_key.is_some() => (
            attachment.thumb_key.clone().unwrap_or_default(),
            "image/webp".to_string(),
        ),
        "preview" if attachment.preview_key.is_some() => (
            attachment.preview_key.clone().unwrap_or_default(),
            "image/webp".to_string(),
        ),
        _ => (attachment.storage_key.clone(), attachment.dto.mime.clone()),
    };
    let variant_tag = match variant {
        "thumb" if attachment.thumb_key.is_some() => "thumb",
        "preview" if attachment.preview_key.is_some() => "preview",
        _ => "orig",
    };
    let etag = format!(
        "\"att-{}-{}-{}-{}\"",
        attachment.dto.id,
        attachment.dto.size_bytes,
        variant_tag,
        key.len()
    );
    let cache_control = if article.is_private() {
        "private, max-age=3600"
    } else {
        "public, max-age=3600"
    };
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim() == etag)
        .unwrap_or(false)
    {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, etag)
            .header(header::CACHE_CONTROL, cache_control)
            .body(Body::empty())
            .map_err(|_| ApiError::internal("failed to build response"));
    }

    let file_name = std::path::Path::new(&key)
        .file_name()
        .ok_or_else(|| ApiError::internal("invalid stored attachment key"))?;
    let base_dir = if variant_tag == "orig" {
        state.config.uploads_dir()
    } else {
        state.config.cache_dir()
    };
    let disk_path = base_dir.join(&article.id).join(file_name);
    let bytes = match tokio::fs::read(&disk_path).await {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && variant_tag != "orig" => {
            let legacy_path = state.config.uploads_dir().join(&article.id).join(file_name);
            match tokio::fs::read(&legacy_path).await {
                Ok(bytes) => bytes,
                Err(legacy_err) if legacy_err.kind() == std::io::ErrorKind::NotFound => {
                    return Err(ApiError::not_found(
                        "attachment_not_found",
                        "attachment file is missing",
                    ));
                }
                Err(legacy_err) => return Err(ApiError::from(legacy_err)),
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::not_found(
                "attachment_not_found",
                "attachment file is missing",
            ));
        }
        Err(err) => return Err(ApiError::from(err)),
    };

    let filename = &attachment.dto.filename;
    let ascii_fallback: String = filename
        .chars()
        .map(|ch| {
            if ch.is_ascii_graphic() && ch != '"' && ch != '\\' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let encoded = utf8_percent_encode(filename, NON_ALPHANUMERIC).to_string();
    let disposition_type = if query.download.as_deref() == Some("1") && variant_tag == "orig" {
        "attachment"
    } else {
        "inline"
    };
    let disposition =
        format!("{disposition_type}; filename=\"{ascii_fallback}\"; filename*=UTF-8''{encoded}");

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, bytes.len().to_string())
        .header(header::CONTENT_DISPOSITION, disposition)
        .header(header::CACHE_CONTROL, cache_control)
        .header(header::ETAG, etag)
        .header("x-content-type-options", "nosniff")
        .body(Body::from(bytes))
        .map_err(|_| ApiError::internal("failed to build response"))
}

/// DELETE /api/articles/{slug}/attachments/{attachment_id} — removes one of
/// the caller's own uploads that is no longer referenced by the document.
pub async fn delete_attachment(
    State(state): State<AppState>,
    Path((slug, attachment_id)): Path<(String, String)>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let article = state.fetch_article(&slug).await?;
    state.check_view_access(&article, &user, &headers)?;

    let article_id = article.id.clone();
    let uploader_id = user.id.clone();
    let lookup_id = attachment_id.clone();
    let slug_for_lookup = article.slug.clone();
    let storage_key = state
        .db
        .call(move |conn| {
            let Some(attachment) =
                repo::find_attachment(conn, &article_id, &lookup_id, &slug_for_lookup)?
            else {
                return Err(ApiError::not_found(
                    "attachment_not_found",
                    "attachment not found",
                ));
            };
            if attachment.uploader_id != uploader_id {
                return Err(ApiError::forbidden(
                    "not_allowed",
                    "you can only remove your own uploads",
                ));
            }
            if let Some(document) = repo::find_document(conn, &article_id)? {
                if document.state_version > document.snapshot_version {
                    return Err(ApiError::conflict(
                        "attachment_in_use",
                        "wait for the document snapshot to refresh before deleting uploads",
                    ));
                }
                if document.content_md.contains(&attachment.dto.id) {
                    return Err(ApiError::conflict(
                        "attachment_in_use",
                        "remove the image from the document before deleting the upload",
                    ));
                }
            }
            conn.execute(
                "DELETE FROM attachments WHERE id = ?1",
                [&attachment.dto.id],
            )?;
            Ok(attachment.storage_key)
        })
        .await?;

    remove_upload_files(&state, &article.id, &[storage_key]).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_upload_files(state: &AppState, article_id: &str, storage_keys: &[String]) {
    let article_dir = state.config.uploads_dir().join(article_id);
    let cache_dir = state.config.cache_dir().join(article_id);
    for storage_key in storage_keys {
        let Some(file_name) = std::path::Path::new(storage_key).file_name() else {
            continue;
        };
        let file_name = file_name.to_string_lossy();
        let stem = file_name.split('.').next().unwrap_or(&file_name);
        for path in [
            article_dir.join(file_name.as_ref()),
            cache_dir.join(format!("{stem}.thumb.webp")),
            cache_dir.join(format!("{stem}.preview.webp")),
            article_dir.join(format!("{stem}.thumb.webp")),
            article_dir.join(format!("{stem}.preview.webp")),
        ] {
            match tokio::fs::remove_file(&path).await {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => tracing::warn!(error = %err, "failed to remove attachment file"),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ExportQuery {
    format: Option<String>,
    lang: Option<String>,
}

fn attachment_refs(slug: &str, markdown: &str) -> Vec<String> {
    let prefix = format!("/api/articles/{slug}/attachments/");
    let mut ids = Vec::new();
    let mut search_from = 0usize;
    while search_from < markdown.len() {
        let Some(rel) = markdown[search_from..].find(&prefix) else {
            break;
        };
        let start = search_from + rel + prefix.len();
        let rest = &markdown[start..];
        let id_len = rest
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
            .count();
        if id_len > 0 && id_len <= 64 {
            let id = rest[..id_len].to_string();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let advance = if id_len > 0 {
            id_len
        } else {
            rest.chars().next().map(char::len_utf8).unwrap_or(1)
        };
        search_from = start + advance;
    }
    ids
}

fn export_markdown(
    article: &crate::models::Article,
    body: &str,
    exported_at: &str,
    lang: &str,
) -> String {
    let mut out = format!("# /{}\n\n", article.slug);
    if lang == "en" {
        out.push_str(&format!(
            "> Shared document · Exported at {exported_at}\n\n---\n\n"
        ));
    } else {
        out.push_str(&format!("> 共享文档 · 导出于 {exported_at}\n\n---\n\n"));
    }
    let body = body.trim_end();
    if body.is_empty() {
        out.push_str(if lang == "en" {
            "_This document is still empty_\n"
        } else {
            "_这篇文档还是空的_\n"
        });
    } else {
        out.push_str(body);
        out.push('\n');
    }
    out
}

fn export_html_document(
    article: &crate::models::Article,
    markdown: &str,
    base: &str,
    printable: bool,
    lang: &str,
) -> String {
    let en = lang == "en";
    let rendered = crate::markdown::render_document_html(markdown, &article.slug);
    let body_html = if rendered.html.is_empty() {
        if en {
            "<p class=\"empty\">This document is still empty.</p>".to_string()
        } else {
            "<p class=\"empty\">这篇文档还是空的。</p>".to_string()
        }
    } else {
        rendered
            .html
            .replace("=\"/api/", &format!("=\"{base}/api/"))
    };
    let title = format!("/{} · Coskrib", article.slug);
    let print_css = if printable {
        "@media print { body { margin: 0; } .sheet { box-shadow: none; border: 0; max-width: none; } .print-toolbar { display: none; } .print-hint { display: none; } .print-btn { display: none; } }"
    } else {
        ""
    };
    let print_toolbar = if printable {
        if en {
            "<div class=\"print-toolbar\"><button class=\"print-btn\" type=\"button\" data-print-page>Print / Save as PDF</button><span class=\"print-hint\">Use the browser or system print dialog to save this page as PDF.</span></div>"
        } else {
            "<div class=\"print-toolbar\"><button class=\"print-btn\" type=\"button\" data-print-page>打印 / 另存为 PDF</button><span class=\"print-hint\">使用浏览器或系统打印对话框即可保存为 PDF。</span></div>"
        }
    } else {
        ""
    };
    let print_script = if printable {
        "<script src=\"/print-export.js\" defer></script>"
    } else {
        ""
    };
    let kicker = if en {
        "Coskrib · Shared document"
    } else {
        "Coskrib · 共享文档"
    };
    format!(
        r#"<!doctype html>
<html lang="{lang_attr}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
:root {{ color-scheme: light; }}
body {{ margin: 0; background: #f1ecdf; color: #1f1c18; font-family: Georgia, "Songti SC", serif; line-height: 1.75; }}
.sheet {{ max-width: 760px; margin: 32px auto; padding: 48px 56px; background: #fffdf8; border: 1px solid #d9cfb9; border-radius: 8px; box-shadow: 0 8px 30px rgba(60,40,20,.08); }}
.kicker {{ font: 12px/1.4 ui-monospace, monospace; letter-spacing: .18em; color: #a45a3c; text-transform: uppercase; }}
h1.title {{ font-size: 34px; margin: 8px 0 28px; }}
h2, h3, h4 {{ font-family: inherit; line-height: 1.3; margin: 1.4em 0 .5em; }}
h2 {{ font-size: 26px; }} h3 {{ font-size: 21px; }} h4 {{ font-size: 17px; }}
.md-anchor {{ text-decoration: none; color: #b5a58c; margin-left: .35em; font-weight: 400; }}
blockquote {{ margin: 1em 0; padding: .4em 1em; border-left: 3px solid #c25430; color: #5a5043; }}
pre {{ background: #f4efe4; padding: 14px 16px; border-radius: 6px; overflow-x: auto; }}
code {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: .92em; }}
img {{ max-width: 100%; height: auto; border-radius: 4px; }}
hr {{ border: 0; border-top: 1px solid #d9cfb9; margin: 2em 0; }}
a {{ color: #8a3d24; }}
.md-spoiler {{ background: #e8dfcf; padding: 0 .2em; border-radius: 3px; }}
.print-toolbar {{ display: flex; align-items: center; gap: 12px; flex-wrap: wrap; margin: 0 0 20px; }}
.print-btn {{ font: 600 13px/1.2 ui-monospace, monospace; padding: 9px 14px; border-radius: 8px; border: 1px solid #b58b72; background: #f4e7d9; color: #5a2c18; cursor: pointer; }}
.print-btn:hover {{ background: #eedccb; }}
.print-hint {{ font: 13px/1.5 ui-monospace, monospace; color: #8a7b66; }}
{print_css}
</style>
</head>
<body>
<main class="sheet">
<p class="kicker">{kicker}</p>
<h1 class="title">/{slug}</h1>
{print_toolbar}
<div class="content">{body_html}</div>
</main>
{print_script}
</body>
</html>
"#,
        lang_attr = if en { "en" } else { "zh-CN" },
        title = crate::seo::escape_html(&title),
        slug = crate::seo::escape_html(&article.slug),
        body_html = body_html,
        kicker = kicker,
        print_toolbar = print_toolbar,
        print_script = print_script,
        print_css = print_css,
    )
}

/// GET /api/articles/{slug}/export?format=md|txt|html|pdf|zip
pub async fn export_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Query(query): Query<ExportQuery>,
) -> ApiResult<Response> {
    let article = state.fetch_article(&slug).await?;
    state.check_view_access(&article, &user, &headers)?;
    state.ensure_not_banned(&article, &user).await?;

    let format = query
        .format
        .unwrap_or_else(|| "md".to_string())
        .trim()
        .to_ascii_lowercase();
    let lang = if query.lang.as_deref() == Some("en") {
        "en"
    } else {
        "zh"
    };
    if !matches!(format.as_str(), "md" | "txt" | "html" | "pdf" | "zip") {
        return Err(ApiError::bad_request(
            "invalid_format",
            "format must be 'md', 'txt', 'html', 'pdf' or 'zip'",
        ));
    }

    let article_for_query = article.clone();
    let document = state
        .db
        .call(move |conn| repo::load_document(conn, &article_for_query.id))
        .await?;
    let exported_at = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();

    if format == "zip" {
        if let Err(retry_after) =
            state
                .rate_limiter
                .check(&format!("export:{}", user.id), 60, Duration::from_secs(600))
        {
            return Err(
                ApiError::too_many("rate_limited", "too many exports, try again later")
                    .with_extra("retryAfterSecs", json!(retry_after)),
            );
        }
        let refs = attachment_refs(&article.slug, &document.content_md);
        if refs.len() > MAX_ZIP_ATTACHMENTS {
            return Err(ApiError::payload_too_large(
                "too many attachments to export in one archive",
            ));
        }
        let article_id = article.id.clone();
        let refs_for_db = refs.clone();
        let attachments = state
            .db
            .call(move |conn| {
                let mut map: HashMap<String, (String, String, u64)> = HashMap::new();
                let mut total_bytes = 0u64;
                for id in refs_for_db {
                    if let Some(found) = repo::find_attachment(conn, &article_id, &id, &slug)
                        .map_err(ApiError::from)?
                    {
                        total_bytes = total_bytes.saturating_add(found.dto.size_bytes as u64);
                        if total_bytes > MAX_ZIP_TOTAL_BYTES {
                            return Err(ApiError::payload_too_large(
                                "export archive exceeds the size limit",
                            ));
                        }
                        map.insert(
                            id,
                            (
                                found.dto.filename,
                                found.storage_key,
                                found.dto.size_bytes as u64,
                            ),
                        );
                    }
                }
                Ok(map)
            })
            .await?;

        let mut rewritten = document.content_md.clone();
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut exported_bytes = 0u64;
        let zip_permit = state
            .zip_semaphore
            .acquire()
            .await
            .map_err(|_| ApiError::internal("export service unavailable"))?;
        for id in &refs {
            let Some((filename, storage_key, _)) = attachments.get(id) else {
                continue;
            };
            let Some(file_name) = std::path::Path::new(storage_key).file_name() else {
                continue;
            };
            let path = state.config.uploads_dir().join(&article.id).join(file_name);
            let bytes = match tokio::fs::read(&path).await {
                Ok(bytes) => bytes,
                Err(_) => continue,
            };
            exported_bytes = exported_bytes.saturating_add(bytes.len() as u64);
            if exported_bytes > MAX_ZIP_TOTAL_BYTES {
                return Err(ApiError::payload_too_large(
                    "export archive exceeds the size limit",
                ));
            }
            let relative = format!("images/{filename}");
            let full = format!("/api/articles/{}/attachments/{}", article.slug, id);
            rewritten = rewritten.replace(&full, &relative);
            files.push((relative, bytes));
        }
        let markdown_export = export_markdown(&article, &rewritten, &exported_at, lang);
        let archive_name = format!("{}.md", article.slug);
        let archive = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
            let mut zip = crate::zip::ZipWriter::new();
            zip.add_file(&archive_name, markdown_export.as_bytes())?;
            for (name, bytes) in files {
                zip.add_file(&name, &bytes)?;
            }
            zip.finish()
        })
        .await
        .map_err(ApiError::from)?
        .map_err(ApiError::internal)?;
        drop(zip_permit);
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/zip")
            .header(
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}.zip\"", article.slug),
            )
            .header(header::CACHE_CONTROL, "no-store")
            .body(Body::from(archive))
            .map_err(|_| ApiError::internal("failed to build export"));
    }

    if format == "html" || format == "pdf" {
        let base = crate::seo::base_url(&state, &headers);
        let html =
            export_html_document(&article, &document.content_md, &base, format == "pdf", lang);
        let disposition = if format == "html" {
            format!("attachment; filename=\"{}.html\"", article.slug)
        } else {
            format!("inline; filename=\"{}.html\"", article.slug)
        };
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CONTENT_DISPOSITION, disposition)
            .header(header::CACHE_CONTROL, "no-store")
            .body(Body::from(html))
            .map_err(|_| ApiError::internal("failed to build export"));
    }

    let (content, content_type, filename) = if format == "md" {
        (
            export_markdown(&article, &document.content_md, &exported_at, lang),
            "text/markdown; charset=utf-8",
            format!("{}.md", article.slug),
        )
    } else {
        let mut out = format!("/{}\n", article.slug);
        if lang == "en" {
            out.push_str(&format!("Shared document · Exported at {exported_at}\n"));
        } else {
            out.push_str(&format!("共享文档 · 导出于 {exported_at}\n"));
        }
        out.push_str("========================================\n\n");
        let body = document.content_text.trim_end();
        if body.is_empty() {
            out.push_str(if lang == "en" {
                "(This document is still empty)\n"
            } else {
                "（这篇文档还是空的）\n"
            });
        } else {
            out.push_str(body);
            out.push('\n');
        }
        (
            out,
            "text/plain; charset=utf-8",
            format!("{}.txt", article.slug),
        )
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(content))
        .map_err(|_| ApiError::internal("failed to build export"))
}
