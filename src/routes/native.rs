use crate::audit::log_event;
use crate::auth::{client_ip, CurrentUser};
use crate::error::{ApiError, ApiResult};
use crate::realtime::ServerEvent;
use crate::repo;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub struct NativeContentBody {
    markdown: String,
}

/// PUT /api/articles/{slug}/native-content — native clients submit Markdown;
/// the server rebuilds the ProseMirror-compatible Yjs XML document, replaces
/// the live room state and broadcasts a doc_replaced event to connected web
/// clients so both clients converge.
pub async fn put_native_content(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<NativeContentBody>,
) -> ApiResult<Json<Value>> {
    if body.markdown.chars().count() > 250_000 {
        return Err(ApiError::payload_too_large(
            "document exceeds the 250,000 character limit",
        ));
    }
    let article = state.fetch_article(&slug).await?;
    let access = state.authorize_edit(&slug, &user, &headers).await?;
    if !access.can_edit() {
        return Err(ApiError::forbidden(
            "read_only",
            "this role cannot edit the document",
        ));
    }
    let parsed = crate::native_doc::markdown_to_doc(&body.markdown, &article.slug)
        .map_err(|err| ApiError::bad_request("invalid_content", err))?;
    let room = state.ensure_room(&article).await?;
    let update_b64 = room
        .replace_doc_from_state(parsed.state.clone())
        .await
        .map_err(|_| ApiError::internal("failed to encode native document"))?;

    let now = repo::now_secs();
    let article_id = article.id.clone();
    let article_slug = article.slug.clone();
    let actor_id = user.id.clone();
    let actor = user.display_name();
    let ip = client_ip(&headers, None, state.config.trust_proxy);
    let state_bytes = parsed.state.clone();
    let md = parsed.markdown.clone();
    let text = parsed.text.clone();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO documents (article_id, state, content_md, content_text, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(article_id) DO UPDATE SET
                   state = excluded.state,
                   content_md = excluded.content_md,
                   content_text = excluded.content_text,
                   updated_at = excluded.updated_at",
                params![article_id, state_bytes, md, text, now],
            )?;
            tx.execute(
                "UPDATE articles SET updated_at = ?1 WHERE id = ?2",
                params![now, article_id],
            )?;
            log_event(
                &tx,
                Some(&article_id),
                Some(&article_slug),
                Some(&actor_id),
                Some(&actor),
                Some(&ip),
                "native_content_updated",
                "info",
                "document replaced from native client",
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;

    room.broadcast(ServerEvent::DocReplaced { update: update_b64 });
    room.broadcast(ServerEvent::ContentSnapshot {
        markdown: parsed.markdown.clone(),
        updated_at: now,
    });

    Ok(Json(json!({
        "ok": true,
        "document": {
            "markdown": parsed.markdown,
            "text": parsed.text,
            "updatedAt": now,
        }
    })))
}
