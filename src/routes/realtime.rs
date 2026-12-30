use crate::auth::CurrentUser;
use crate::crdt;
use crate::error::{ApiError, ApiResult};
use crate::models::Identity;
use crate::realtime::{Room, ServerEvent};
use crate::repo;
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

const MAX_WS_MESSAGE_SIZE: usize = 8 * 1024 * 1024;
const MAX_UPDATE_B64_LEN: usize = 3 * 1024 * 1024;
const MAX_UPDATE_BYTES: usize = 2 * 1024 * 1024;
const MAX_AWARENESS_B64_LEN: usize = 64 * 1024;
const MAX_SNAPSHOT_CHARS: usize = 250_000;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WsClientMessage {
    /// Incremental Yjs update (base64, update v1).
    Update { update: String },
    /// Yjs awareness update for the local client (base64).
    Awareness {
        #[serde(rename = "clientId")]
        client_id: u64,
        update: String,
    },
    /// Markdown + plain-text snapshot for export, SEO and sitemap metadata.
    Snapshot { markdown: String, text: String },
}

struct SseGuard {
    room: Arc<Room>,
    sub_id: u64,
}

impl Drop for SseGuard {
    fn drop(&mut self) {
        self.room.remove_subscriber(self.sub_id);
    }
}

struct Subscription {
    is_owner: bool,
    can_edit: bool,
    room: Arc<Room>,
}

async fn prepare_subscription(
    state: &AppState,
    slug: &str,
    user: &Identity,
    headers: &HeaderMap,
) -> ApiResult<Subscription> {
    // view_context auto-joins unlocked public/private rooms as a member and
    // checks PIN access for private rooms.
    let access = state.view_context(slug, user, headers).await?;
    let can_edit = access.can_edit();
    let room = state.ensure_room(&access.article).await?;
    Ok(Subscription {
        is_owner: access.is_owner,
        can_edit,
        room,
    })
}

/// GET /api/articles/{slug}/events — read-only Server-Sent Events stream.
///
/// On connect it emits `sync_state` with the full Yjs document, cached
/// awareness updates, and presence; afterwards incremental `doc_update`,
/// `awareness`, `article_updated`, `access_revoked` and `article_deleted`
/// events. Also used as the automatic fallback when WebSocket is blocked.
pub async fn sse_events(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let subscription = prepare_subscription(&state, &slug, &user, &headers).await?;
    let (tx, rx) = mpsc::channel::<ServerEvent>(512);
    let sub_id = subscription.room.add_subscriber(
        user.id.clone(),
        subscription.is_owner,
        subscription.can_edit,
        tx,
    );
    subscription.room.send_initial_state(sub_id).await;
    let guard = SseGuard {
        room: subscription.room.clone(),
        sub_id,
    };

    let stream = futures_util::stream::unfold((rx, guard), |(mut rx, guard)| async move {
        match rx.recv().await {
            Some(event) => match serde_json::to_string(&event) {
                Ok(data) => Some((
                    Ok::<Event, Infallible>(Event::default().data(data)),
                    (rx, guard),
                )),
                Err(err) => {
                    tracing::warn!(error = %err, "failed to serialize room event for SSE");
                    None
                }
            },
            None => {
                drop(guard);
                None
            }
        }
    });

    let sse = Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    );
    let mut response = sse.into_response();
    response.headers_mut().insert(
        "x-accel-buffering",
        axum::http::HeaderValue::from_static("no"),
    );
    Ok(response)
}

/// GET /api/articles/{slug}/ws — primary realtime channel. Clients send Yjs
/// document updates, awareness updates and content snapshots; the server
/// merges updates authoritatively and fans them out.
pub async fn ws_events(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    let subscription = prepare_subscription(&state, &slug, &user, &headers).await?;
    let room = subscription.room;
    let is_owner = subscription.is_owner;
    let can_edit = subscription.can_edit;
    let upgrade = ws
        .max_message_size(MAX_WS_MESSAGE_SIZE)
        .max_frame_size(MAX_WS_MESSAGE_SIZE)
        .on_upgrade(move |socket| handle_ws_socket(socket, state, room, user, is_owner, can_edit));
    let _ = (slug, headers);
    Ok(upgrade.into_response())
}

async fn handle_ws_socket(
    socket: WebSocket,
    state: AppState,
    room: Arc<Room>,
    user: Identity,
    is_owner: bool,
    can_edit: bool,
) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::channel::<ServerEvent>(512);
    let sub_id = room.add_subscriber(user.id.clone(), is_owner, can_edit, tx);
    room.send_initial_state(sub_id).await;

    let mut ping = tokio::time::interval(Duration::from_secs(25));
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping.tick().await;

    loop {
        tokio::select! {
            maybe_event = rx.recv() => {
                match maybe_event {
                    Some(event) => {
                        let Ok(text) = serde_json::to_string(&event) else {
                            continue;
                        };
                        if sender.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        let Ok(message) = serde_json::from_str::<WsClientMessage>(text.as_str()) else {
                            room.send_to(sub_id, error_event("invalid_message", "invalid WebSocket message"));
                            continue;
                        };
                        match message {
                            WsClientMessage::Update { update } => {
                                if !can_edit {
                                    room.send_to(sub_id, error_event("read_only", "this article is read-only for you"));
                                    continue;
                                }
                                if update.len() > MAX_UPDATE_B64_LEN {
                                    room.send_to(sub_id, error_event("update_too_large", "document update is too large"));
                                    continue;
                                }
                                let Ok(bytes) = crdt::decode_b64(&update) else {
                                    room.send_to(sub_id, error_event("invalid_update", "update is not valid base64"));
                                    continue;
                                };
                                if bytes.len() > MAX_UPDATE_BYTES {
                                    room.send_to(sub_id, error_event("update_too_large", "document update is too large"));
                                    continue;
                                }
                                match room.apply_update(bytes).await {
                                    Ok(()) => room.broadcast_update_except(sub_id, update),
                                    Err(err) => {
                                        tracing::debug!(error = %err, "rejected malformed Yjs update");
                                        room.send_to(sub_id, error_event("invalid_update", "document update could not be merged"));
                                    }
                                }
                            }
                            WsClientMessage::Awareness { client_id, update } => {
                                if !can_edit || update.len() > MAX_AWARENESS_B64_LEN {
                                    continue;
                                }
                                if crdt::decode_b64(&update).is_err() {
                                    continue;
                                }
                                room.set_awareness(sub_id, client_id, update);
                            }
                            WsClientMessage::Snapshot { markdown, text } => {
                                if !can_edit {
                                    room.send_to(sub_id, error_event("read_only", "this article is read-only for you"));
                                    continue;
                                }
                                if markdown.chars().count() > MAX_SNAPSHOT_CHARS
                                    || text.chars().count() > MAX_SNAPSHOT_CHARS
                                {
                                    room.send_to(sub_id, error_event("snapshot_too_large", "document is too large to snapshot"));
                                    continue;
                                }
                                let article_id = room.article_id.clone();
                                let markdown_for_db = markdown.clone();
                                let text_for_db = text.clone();
                                let saved = state
                                    .db
                                    .call(move |conn| {
                                        repo::save_document_snapshot(
                                            conn,
                                            &article_id,
                                            &markdown_for_db,
                                            &text_for_db,
                                            repo::now_secs(),
                                        )
                                        .map_err(ApiError::from)
                                    })
                                    .await;
                                if let Err(err) = saved {
                                    tracing::error!(error = %err, "failed to save document snapshot");
                                    room.send_to(sub_id, error_event("snapshot_failed", "failed to save document snapshot"));
                                } else {
                                    crate::routes::history::maybe_auto_snapshot(
                                        &state, &room, &markdown, &text,
                                    )
                                    .await;
                                    room.broadcast(ServerEvent::ContentSnapshot {
                                        markdown,
                                        updated_at: repo::now_secs(),
                                    });
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if sender.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
            _ = ping.tick() => {
                if sender.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }

    room.remove_subscriber(sub_id);
}

fn error_event(code: &str, message: &str) -> ServerEvent {
    ServerEvent::Error {
        code: code.to_string(),
        message: message.to_string(),
    }
}
