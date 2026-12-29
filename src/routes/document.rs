use crate::auth::{cookie_value, CurrentUser, IDENTITY_COOKIE};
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
use std::io::Cursor;

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

fn sanitize_filename(raw: &str, extension: &str) -> String {
    let normalized = raw.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|ch| !ch.is_control() && !matches!(ch, '"' | '<' | '>' | ':' | '|' | '?' | '*'))
        .take(120)
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        format!("image.{extension}")
    } else {
        trimmed.to_string()
    }
}

fn validate_image(bytes: &[u8]) -> ApiResult<(&'static str, &'static str, u32, u32)> {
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
    let reader = image::ImageReader::with_format(Cursor::new(bytes), format);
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
    Ok((extension, mime, width, height))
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

    let mut uploaded: Option<(Vec<u8>, String)> = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => return Err(upload_error(err)),
        };
        if field.name() != Some("file") {
            continue;
        }
        let original_name = field
            .file_name()
            .map(str::to_string)
            .unwrap_or_else(|| "image".to_string());
        let bytes = field.bytes().await.map_err(upload_error)?;
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(ApiError::payload_too_large(format!(
                "image is larger than the {} MB limit",
                MAX_UPLOAD_BYTES / (1024 * 1024)
            )));
        }
        uploaded = Some((bytes.to_vec(), original_name));
        break;
    }
    let Some((bytes, original_name)) = uploaded else {
        return Err(ApiError::bad_request(
            "missing_file",
            "multipart field 'file' is required",
        ));
    };
    if bytes.is_empty() {
        return Err(ApiError::bad_request("empty_file", "the image is empty"));
    }

    let (extension, mime, width, height) = validate_image(&bytes)?;
    let filename = sanitize_filename(&original_name, extension);
    let attachment_id = repo::random_hex(8);
    let storage_key = format!("{}/{}.{}", article.id, attachment_id, extension);
    let article_dir = state.config.uploads_dir().join(&article.id);
    tokio::fs::create_dir_all(&article_dir).await?;
    let disk_path = article_dir.join(format!("{attachment_id}.{extension}"));
    tokio::fs::write(&disk_path, &bytes).await?;

    let dto = AttachmentDto {
        url: repo::attachment_url(&article.slug, &attachment_id),
        id: attachment_id.clone(),
        filename: filename.clone(),
        mime: mime.to_string(),
        width,
        height,
        size_bytes: bytes.len() as u32,
    };

    let insert_result = {
        let dto = dto.clone();
        let article_id = article.id.clone();
        let uploader_id = user.id.clone();
        let storage_key = storage_key.clone();
        state
            .db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO attachments
                     (id, article_id, uploader_id, filename, mime, size_bytes, width, height, storage_key, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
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
                        repo::now_secs()
                    ],
                )?;
                Ok(())
            })
            .await
    };
    if let Err(err) = insert_result {
        let _ = tokio::fs::remove_file(&disk_path).await;
        return Err(err);
    }

    Ok((StatusCode::CREATED, Json(dto)).into_response())
}

#[derive(Deserialize)]
pub struct MediaQuery {
    download: Option<String>,
}

/// Resolves the browser identity from the cookie for routes where it is only
/// required for private articles (public media must be fetchable by social
/// crawlers and search engines without cookies).
async fn optional_identity(state: &AppState, headers: &HeaderMap) -> Option<Identity> {
    let id = cookie_value(headers, IDENTITY_COOKIE)?;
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

    let etag = format!(
        "\"att-{}-{}\"",
        attachment.dto.id, attachment.dto.size_bytes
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

    let file_name = std::path::Path::new(&attachment.storage_key)
        .file_name()
        .ok_or_else(|| ApiError::internal("invalid stored attachment key"))?;
    let disk_path = state.config.uploads_dir().join(&article.id).join(file_name);
    let bytes = match tokio::fs::read(&disk_path).await {
        Ok(bytes) => bytes,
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
    let disposition_type = if query.download.as_deref() == Some("1") {
        "attachment"
    } else {
        "inline"
    };
    let disposition =
        format!("{disposition_type}; filename=\"{ascii_fallback}\"; filename*=UTF-8''{encoded}");

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, attachment.dto.mime.as_str())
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
    for storage_key in storage_keys {
        let Some(file_name) = std::path::Path::new(storage_key).file_name() else {
            continue;
        };
        let path = article_dir.join(file_name);
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => tracing::warn!(error = %err, "failed to remove attachment file"),
        }
    }
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ExportQuery {
    format: Option<String>,
}

/// GET /api/articles/{slug}/export?format=md|txt — downloads the latest
/// persisted snapshot of the shared document.
pub async fn export_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Query(query): Query<ExportQuery>,
) -> ApiResult<Response> {
    let article = state.fetch_article(&slug).await?;
    state.check_view_access(&article, &user, &headers)?;

    let format = query
        .format
        .unwrap_or_else(|| "md".to_string())
        .trim()
        .to_ascii_lowercase();
    if format != "md" && format != "txt" {
        return Err(ApiError::bad_request(
            "invalid_format",
            "format must be 'md' or 'txt'",
        ));
    }

    let article_for_query = article.clone();
    let document = state
        .db
        .call(move |conn| repo::load_document(conn, &article_for_query.id))
        .await?;
    let exported_at = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();

    let (content, content_type, filename) = if format == "md" {
        let mut out = format!("# /{}\n\n", article.slug);
        out.push_str(&format!("> 共享文档 · 导出于 {exported_at}\n\n---\n\n"));
        let body = document.content_md.trim_end();
        if body.is_empty() {
            out.push_str("_这篇文档还是空的_\n");
        } else {
            out.push_str(body);
            out.push('\n');
        }
        (
            out,
            "text/markdown; charset=utf-8",
            format!("{}.md", article.slug),
        )
    } else {
        let mut out = format!("/{}\n", article.slug);
        out.push_str(&format!("共享文档 · 导出于 {exported_at}\n"));
        out.push_str("========================================\n\n");
        let body = document.content_text.trim_end();
        if body.is_empty() {
            out.push_str("（这篇文档还是空的）\n");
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
