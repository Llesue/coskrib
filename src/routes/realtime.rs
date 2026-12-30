use crate::auth::{owner_request_hash_matches, share_access_for_request, CurrentUser};
use crate::crdt;
use crate::error::{ApiError, ApiResult};
use crate::models::Identity;
use crate::realtime::{
    ApplyError, ArticleUpdateDto, AwarenessError, Room, ServerEvent, SnapshotError, SnapshotTicket,
};
use crate::repo;
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use yrs::StateVector;

const MAX_WS_MESSAGE_SIZE: usize = 8 * 1024 * 1024;
const MAX_UPDATE_B64_LEN: usize = 3 * 1024 * 1024;
const MAX_UPDATE_BYTES: usize = 2 * 1024 * 1024;
const MAX_AWARENESS_B64_LEN: usize = 64 * 1024;
const MAX_SNAPSHOT_CHARS: usize = 250_000;
const PING_INTERVAL: Duration = Duration::from_secs(25);
const PONG_TIMEOUT: Duration = Duration::from_secs(70);
const RATE_CAPACITY: f64 = 300.0;
const RATE_PER_SECOND: f64 = 100.0;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WsClientMessage {
    /// Incremental Yjs update (base64, update v1).
    Update { update: String, seq: Option<u64> },
    /// Yjs awareness update for the local client (base64).
    Awareness {
        #[serde(rename = "clientId")]
        client_id: u64,
        update: String,
    },
    /// Markdown + plain-text snapshot for export, SEO and sitemap metadata.
    Snapshot {
        markdown: String,
        text: String,
        #[serde(rename = "stateVector")]
        state_vector: Option<String>,
        seq: Option<u64>,
    },
    /// Application-level heartbeat response.
    Pong,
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
    share_token: Option<String>,
    owner_tokens: Vec<String>,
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
    let share_token = if !access.is_owner && !access.is_member {
        share_access_for_request(&access.article, headers).map(|(_, hash)| hash)
    } else {
        None
    };
    let can_edit = access.can_edit();
    let owner_tokens = if access.is_owner {
        owner_request_hash_matches(&access.article, headers)
    } else {
        Vec::new()
    };
    let room = state.ensure_room(&access.article).await?;
    Ok(Subscription {
        is_owner: access.is_owner,
        can_edit,
        room,
        share_token,
        owner_tokens,
    })
}

async fn shutdown_requested(rx: &mut tokio::sync::watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
}

fn access_error_event(err: &ApiError) -> ServerEvent {
    match err.code {
        "banned" => ServerEvent::IdentityBanned,
        "not_found" => ServerEvent::ArticleDeleted,
        _ => ServerEvent::AccessRevoked,
    }
}

struct RateLimiter {
    tokens: f64,
    last: Instant,
    limited_notified: bool,
}

impl RateLimiter {
    fn new() -> Self {
        Self {
            tokens: RATE_CAPACITY,
            last: Instant::now(),
            limited_notified: false,
        }
    }

    fn allow(&mut self) -> bool {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * RATE_PER_SECOND).min(RATE_CAPACITY);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            self.limited_notified = false;
            true
        } else {
            false
        }
    }

    fn should_notify_limit(&mut self) -> bool {
        if self.limited_notified {
            false
        } else {
            self.limited_notified = true;
            true
        }
    }
}

async fn send_direct(sender: &mut SplitSink<WebSocket, Message>, event: &ServerEvent) {
    if let Ok(text) = serde_json::to_string(event) {
        let _ = sender.send(Message::Text(text.into())).await;
    }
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
    let sub_id = subscription
        .room
        .add_subscriber(
            user.id.clone(),
            subscription.is_owner,
            subscription.can_edit,
            subscription.share_token.clone(),
            subscription.owner_tokens.clone(),
            tx,
        )
        .ok_or_else(|| ApiError::not_found("not_found", "article not found"))?;
    // Re-check after registration so a ban, member removal or delete that
    // raced the handshake cannot leave a stale subscription behind.
    let fresh = match state.view_context(&slug, &user, &headers).await {
        Ok(access) => access,
        Err(err) => {
            subscription.room.remove_subscriber(sub_id);
            return Err(err);
        }
    };
    if fresh.is_owner != subscription.is_owner || fresh.can_edit() != subscription.can_edit {
        subscription
            .room
            .update_subscriber_permissions(sub_id, fresh.is_owner, fresh.can_edit());
    }
    subscription.room.send_initial_state(sub_id, None).await;
    let guard = SseGuard {
        room: subscription.room.clone(),
        sub_id,
    };

    let shutdown_rx = state.shutdown.subscribe();
    let stream = futures_util::stream::unfold(
        (rx, guard, shutdown_rx),
        |(mut rx, guard, mut shutdown_rx)| async move {
            if *shutdown_rx.borrow() {
                return None;
            }
            tokio::select! {
                _ = shutdown_requested(&mut shutdown_rx) => None,
                maybe_event = rx.recv() => match maybe_event {
                    Some(event) => match serde_json::to_string(&event) {
                        Ok(data) => Some((
                            Ok::<Event, Infallible>(Event::default().data(data)),
                            (rx, guard, shutdown_rx),
                        )),
                        Err(err) => {
                            tracing::warn!(error = %err, "failed to serialize room event for SSE");
                            None
                        }
                    },
                    None => None,
                }
            }
        },
    );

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

#[derive(Deserialize)]
pub struct WsQuery {
    /// Client state vector for incremental reconnect sync.
    sv: Option<String>,
}

/// GET /api/articles/{slug}/ws — primary realtime channel. Clients send Yjs
/// document updates, awareness updates and content snapshots; the server
/// merges updates authoritatively and fans them out.
pub async fn ws_events(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    let subscription = prepare_subscription(&state, &slug, &user, &headers).await?;
    let room = subscription.room;
    let is_owner = subscription.is_owner;
    let can_edit = subscription.can_edit;
    let share_token = subscription.share_token;
    let owner_tokens = subscription.owner_tokens;
    let client_state_vector = query
        .sv
        .as_deref()
        .and_then(|value| crdt::decode_state_vector_b64(value).ok());
    let upgrade = ws
        .max_message_size(MAX_WS_MESSAGE_SIZE)
        .max_frame_size(MAX_WS_MESSAGE_SIZE)
        .on_upgrade(move |socket| {
            handle_ws_socket(
                socket,
                state,
                slug,
                headers,
                user,
                room,
                is_owner,
                can_edit,
                share_token,
                owner_tokens,
                client_state_vector,
            )
        });
    Ok(upgrade.into_response())
}

#[allow(clippy::too_many_arguments)]
async fn handle_ws_socket(
    socket: WebSocket,
    state: AppState,
    slug: String,
    headers: HeaderMap,
    user: Identity,
    room: Arc<Room>,
    is_owner: bool,
    can_edit: bool,
    share_token: Option<String>,
    owner_tokens: Vec<String>,
    client_state_vector: Option<StateVector>,
) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::channel::<ServerEvent>(512);
    let Some(sub_id) = room.add_subscriber(
        user.id.clone(),
        is_owner,
        can_edit,
        share_token,
        owner_tokens,
        tx,
    ) else {
        return;
    };

    // Re-validate after registration to close the handshake/kick race: if a ban
    // or permission change committed before the subscriber existed, its kick
    // could not have found this connection.
    let fresh = match state.view_context(&slug, &user, &headers).await {
        Ok(access) => access,
        Err(err) => {
            let event = access_error_event(&err);
            send_direct(&mut sender, &event).await;
            room.remove_subscriber(sub_id);
            return;
        }
    };
    if fresh.is_owner != is_owner || fresh.can_edit() != can_edit {
        room.update_subscriber_permissions(sub_id, fresh.is_owner, fresh.can_edit());
        if can_edit && !fresh.can_edit() {
            room.send_to(sub_id, ServerEvent::AccessRevoked);
        } else if !can_edit && fresh.can_edit() {
            room.send_to(
                sub_id,
                ServerEvent::ArticleUpdated {
                    article: ArticleUpdateDto {
                        visibility: fresh.article.visibility.clone(),
                        locked: fresh.article.locked,
                        ownerless: fresh.article.owner_hash.is_none(),
                        indexable: fresh.article.is_indexable(),
                    },
                },
            );
        }
    }
    room.send_initial_state(sub_id, client_state_vector).await;

    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping.tick().await;
    let mut last_pong = Instant::now();
    let mut limiter = RateLimiter::new();
    let mut shutdown_rx = state.shutdown.subscribe();

    loop {
        tokio::select! {
            _ = shutdown_requested(&mut shutdown_rx) => break,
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
                        if !limiter.allow() {
                            if limiter.should_notify_limit() {
                                room.send_to(sub_id, error_event("rate_limited", "too many messages"));
                            }
                            continue;
                        }
                        let Ok(message) = serde_json::from_str::<WsClientMessage>(text.as_str()) else {
                            room.send_to(sub_id, error_event("invalid_message", "invalid WebSocket message"));
                            continue;
                        };
                        match message {
                            WsClientMessage::Update { update, seq } => {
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
                                match room.apply_update_from(sub_id, bytes).await {
                                    Ok(generation) => {
                                        room.broadcast_update_except(sub_id, update, generation);
                                        if let Some(seq) = seq {
                                            room.send_to(sub_id, ServerEvent::UpdateAck { seq });
                                        }
                                    }
                                    Err(ApplyError::Removed) => break,
                                    Err(ApplyError::ReadOnly) => {
                                        room.send_to(sub_id, error_event("read_only", "this article is read-only for you"));
                                    }
                                    Err(ApplyError::Stale) => {
                                        room.send_to(sub_id, error_event("stale_doc", "document was replaced"));
                                    }
                                    Err(ApplyError::Invalid(err)) => {
                                        tracing::debug!(error = %err, "rejected malformed Yjs update");
                                        room.send_to(sub_id, error_event("invalid_update", "document update could not be merged"));
                                    }
                                    Err(ApplyError::Internal(err)) => {
                                        tracing::error!(error = %err, "failed to apply Yjs update");
                                        room.send_to(sub_id, error_event("internal_error", "failed to apply document update"));
                                    }
                                }
                            }
                            WsClientMessage::Awareness { client_id, update } => {
                                if update.len() > MAX_AWARENESS_B64_LEN {
                                    continue;
                                }
                                let Ok(bytes) = crdt::decode_b64(&update) else {
                                    room.send_to(sub_id, error_event("invalid_awareness", "awareness update is not valid base64"));
                                    continue;
                                };
                                let Ok(ids) = crdt::awareness_client_ids(&bytes) else {
                                    room.send_to(sub_id, error_event("invalid_awareness", "awareness update is malformed"));
                                    continue;
                                };
                                match room.set_awareness_from(sub_id, client_id, update, &ids) {
                                    Ok(()) => {}
                                    Err(AwarenessError::Removed) => break,
                                    Err(AwarenessError::ReadOnly)
                                    | Err(AwarenessError::Stale)
                                    | Err(AwarenessError::ClientMismatch)
                                    | Err(AwarenessError::Invalid) => {
                                        room.send_to(sub_id, error_event("invalid_awareness", "awareness update rejected"));
                                    }
                                }
                            }
                            WsClientMessage::Snapshot { markdown, text, state_vector, seq } => {
                                if markdown.chars().count() > MAX_SNAPSHOT_CHARS
                                    || text.chars().count() > MAX_SNAPSHOT_CHARS
                                {
                                    room.send_to(sub_id, error_event("snapshot_too_large", "document is too large to snapshot"));
                                    continue;
                                }
                                let client_sv = match state_vector.as_deref() {
                                    Some(value) => match crdt::decode_state_vector_b64(value) {
                                        Ok(sv) => Some(sv),
                                        Err(_) => {
                                            room.send_to(sub_id, error_event("invalid_state_vector", "snapshot state vector is invalid"));
                                            continue;
                                        }
                                    },
                                    None => None,
                                };
                                let persist_guard = room.persistence_guard().await;
                                match room.prepare_snapshot(Some(sub_id), None, client_sv.as_ref()) {
                                    Ok(ticket) => {
                                        let saved = store_snapshot(
                                            &state,
                                            &room,
                                            &markdown,
                                            &text,
                                            ticket,
                                        )
                                        .await;
                                        drop(persist_guard);
                                        match saved {
                                            Ok(stored) => {
                                                if stored {
                                                    room.note_snapshot_stored(ticket.version);
                                                }
                                                if let Some(seq) = seq {
                                                    room.send_to(sub_id, ServerEvent::SnapshotAck { seq });
                                                }
                                                if stored {
                                                    crate::routes::history::maybe_auto_snapshot(
                                                        &state,
                                                        &room,
                                                        ticket.version,
                                                        &markdown,
                                                        &text,
                                                    )
                                                    .await;
                                                }
                                            }
                                            Err(err) => {
                                                tracing::error!(error = %err, "failed to save document snapshot");
                                                room.send_to(sub_id, error_event("snapshot_failed", "failed to save document snapshot"));
                                            }
                                        }
                                    }
                                    Err(SnapshotError::Removed) => {
                                        drop(persist_guard);
                                        break;
                                    }
                                    Err(SnapshotError::ReadOnly) => {
                                        drop(persist_guard);
                                        room.send_to(sub_id, error_event("read_only", "this article is read-only for you"));
                                    }
                                    Err(SnapshotError::Stale) => {
                                        drop(persist_guard);
                                        room.send_to(sub_id, error_event("stale_doc", "document was replaced"));
                                    }
                                    Err(SnapshotError::Superseded) => {
                                        drop(persist_guard);
                                        if let Some(seq) = seq {
                                            room.send_to(sub_id, ServerEvent::SnapshotAck { seq });
                                        }
                                    }
                                }
                            }
                            WsClientMessage::Pong => {
                                last_pong = Instant::now();
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if sender.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {
                        last_pong = Instant::now();
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
            _ = ping.tick() => {
                if last_pong.elapsed() > PONG_TIMEOUT {
                    break;
                }
                if sender.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
                if sender
                    .send(Message::Text("{\"type\":\"ping\"}".into()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        }
    }

    room.remove_subscriber(sub_id);
}

async fn store_snapshot(
    state: &AppState,
    room: &Arc<Room>,
    markdown: &str,
    text: &str,
    ticket: SnapshotTicket,
) -> ApiResult<bool> {
    let article_id = room.article_id.clone();
    let markdown_for_db = markdown.to_string();
    let text_for_db = text.to_string();
    let version = ticket.version.min(i64::MAX as u64) as i64;
    let now = repo::now_secs();
    state
        .db
        .call(move |conn| {
            repo::save_document_snapshot(
                conn,
                &article_id,
                &markdown_for_db,
                &text_for_db,
                version,
                now,
            )
            .map_err(ApiError::from)
        })
        .await
}

#[derive(Deserialize)]
pub struct SnapshotBody {
    markdown: String,
    text: String,
    #[serde(rename = "stateVector")]
    state_vector: Option<String>,
    generation: Option<u64>,
}

/// POST /api/articles/{slug}/snapshot — reliable snapshot flush for page
/// unload/navigation where the WebSocket may be torn down immediately.
pub async fn post_snapshot(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<SnapshotBody>,
) -> ApiResult<Json<serde_json::Value>> {
    if body.markdown.chars().count() > MAX_SNAPSHOT_CHARS
        || body.text.chars().count() > MAX_SNAPSHOT_CHARS
    {
        return Err(ApiError::payload_too_large(
            "document is too large to snapshot",
        ));
    }
    let access = state.authorize_edit(&slug, &user, &headers).await?;
    let room = state.ensure_room(&access.article).await?;
    let client_sv = match body.state_vector.as_deref() {
        Some(value) => Some(crdt::decode_state_vector_b64(value).map_err(|_| {
            ApiError::bad_request("invalid_state_vector", "state vector is invalid")
        })?),
        None => None,
    };
    let persist_guard = room.persistence_guard().await;
    let ticket = match room.prepare_snapshot(None, body.generation, client_sv.as_ref()) {
        Ok(ticket) => ticket,
        Err(SnapshotError::Stale) => {
            drop(persist_guard);
            return Err(ApiError::conflict("stale_doc", "document was replaced"));
        }
        Err(SnapshotError::Superseded) => {
            drop(persist_guard);
            return Ok(Json(serde_json::json!({ "ok": true, "stored": false })));
        }
        Err(SnapshotError::ReadOnly) => {
            drop(persist_guard);
            return Err(ApiError::forbidden("read_only", "read only"));
        }
        Err(SnapshotError::Removed) => {
            drop(persist_guard);
            return Err(ApiError::not_found("not_found", "article not found"));
        }
    };
    let stored = store_snapshot(&state, &room, &body.markdown, &body.text, ticket).await?;
    drop(persist_guard);
    if stored {
        room.note_snapshot_stored(ticket.version);
        crate::routes::history::maybe_auto_snapshot(
            &state,
            &room,
            ticket.version,
            &body.markdown,
            &body.text,
        )
        .await;
    }
    Ok(Json(serde_json::json!({ "ok": true, "stored": stored })))
}

fn error_event(code: &str, message: &str) -> ServerEvent {
    ServerEvent::Error {
        code: code.to_string(),
        message: message.to_string(),
    }
}
